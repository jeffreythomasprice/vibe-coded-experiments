use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use audio_recorder_core::{
    ResolvedConfig, cleanup,
    cleanup::CleanupError,
    compress,
    compress::CompressError,
    config::{CleanupSettings, CompressionSettings, ExportSettings, LlmSettings, SummarizationSettings, TranscriptionSettings},
    export::{self, ExportError, ExportOptions},
    jobs::{JobError, JobStore},
    library, llm, summary,
    summary::SummaryError,
    transcript,
};
use audio_recorder_schema::jobs::{Job, JobKind, JobState};

use crate::{
    Progress, ProgressFn,
    child::{self, ChildError},
};

const SAVE_INTERVAL: Duration = Duration::from_millis(500);
const KEEP_FINISHED: usize = 20;

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Failed(String),
}

pub trait Runner: Sync {
    /// Returns what the job wrote outside its session, if anything.
    fn run(&self, job: &Job, progress: ProgressFn, cancel: Arc<AtomicBool>) -> Result<Option<PathBuf>, RunError>;

    fn follow_ups(&self, _job: &Job) -> Vec<(JobKind, bool)> {
        Vec::new()
    }

    fn skip(&self, _job: &Job) -> bool {
        false
    }
}

pub struct JobRunner {
    pub sessions_dir: PathBuf,
    pub transcription: TranscriptionSettings,
    pub compression: CompressionSettings,
    pub llm: LlmSettings,
    pub summarization: SummarizationSettings,
    pub cleanup: CleanupSettings,
    pub export: ExportSettings,
}

impl JobRunner {
    pub fn new(config: &ResolvedConfig) -> Self {
        Self {
            sessions_dir: config.sessions_dir.clone(),
            transcription: config.transcription.clone(),
            compression: config.compression,
            llm: config.llm.clone(),
            summarization: config.summarization.clone(),
            cleanup: config.cleanup,
            export: config.export.clone(),
        }
    }

    fn lacks_speech(&self, session: &str) -> bool {
        library::session_dir(&self.sessions_dir, session)
            .ok()
            .and_then(|dir| transcript::load(&dir).ok())
            .is_some_and(|found| found.is_none_or(|t| t.snippets.is_empty()))
    }

    fn transcribe(&self, job: &Job, progress: ProgressFn, cancel: Arc<AtomicBool>) -> Result<(), RunError> {
        let dir = library::session_dir(&self.sessions_dir, &job.session).map_err(|e| RunError::Failed(e.to_string()))?;
        if !job.replace && transcript::exists(&dir) {
            return Err(RunError::Failed("a transcript already exists; retranscribe to replace it".into()));
        }
        if self.transcription.gpu
            && let Err(e) = llm::unload_ollama(&self.llm, &cancel)
        {
            tracing::warn!("could not free the GPU memory held by ollama: {e}");
        }
        match child::transcribe(child::worker_command(), &dir, &self.transcription, progress, &cancel) {
            Ok(()) => Ok(()),
            Err(ChildError::Cancelled) => Err(RunError::Cancelled),
            Err(e) => Err(RunError::Failed(e.to_string())),
        }
    }

    fn compress(&self, job: &Job, progress: ProgressFn, cancel: Arc<AtomicBool>) -> Result<(), RunError> {
        let dir = library::session_dir(&self.sessions_dir, &job.session).map_err(|e| RunError::Failed(e.to_string()))?;
        let report = |fraction: f32| progress(Progress { stage: "Compressing".into(), fraction: Some(fraction) });
        match compress::compress_session(&dir, &self.compression, &report, &cancel) {
            Ok(summary) => {
                tracing::info!(
                    "compressed {} segments of {}: {} -> {} bytes",
                    summary.segments,
                    job.session,
                    summary.bytes_before,
                    summary.bytes_after
                );
                Ok(())
            }
            Err(CompressError::Cancelled) => Err(RunError::Cancelled),
            Err(e) => Err(RunError::Failed(e.to_string())),
        }
    }

    fn clean(&self, job: &Job, progress: ProgressFn, cancel: Arc<AtomicBool>) -> Result<(), RunError> {
        let dir = library::session_dir(&self.sessions_dir, &job.session).map_err(|e| RunError::Failed(e.to_string()))?;
        let current = transcript::load(&dir).ok().flatten().is_some_and(|t| cleanup::load_current(&dir, &t).is_some());
        if !job.replace && current {
            return Err(RunError::Failed("the transcript is already cleaned up; redo the cleanup to replace it".into()));
        }
        let report = |stage: &str, fraction: Option<f32>| progress(Progress { stage: stage.to_string(), fraction });
        match cleanup::clean_session(&dir, &self.llm, &report, &cancel) {
            Ok(()) => Ok(()),
            Err(CleanupError::Cancelled) => Err(RunError::Cancelled),
            Err(e) => Err(RunError::Failed(e.to_string())),
        }
    }

    fn summarize(&self, job: &Job, progress: ProgressFn, cancel: Arc<AtomicBool>) -> Result<(), RunError> {
        let dir = library::session_dir(&self.sessions_dir, &job.session).map_err(|e| RunError::Failed(e.to_string()))?;
        if !job.replace && summary::exists(&dir) {
            return Err(RunError::Failed("a summary already exists; re-summarize to replace it".into()));
        }
        let report = |stage: &str, fraction: Option<f32>| progress(Progress { stage: stage.to_string(), fraction });
        match summary::summarize_session(&dir, &self.llm, &self.summarization, &report, &cancel) {
            Ok(()) => Ok(()),
            Err(SummaryError::Cancelled) => Err(RunError::Cancelled),
            Err(e) => Err(RunError::Failed(e.to_string())),
        }
    }

    fn export(&self, job: &Job, progress: ProgressFn, cancel: Arc<AtomicBool>) -> Result<PathBuf, RunError> {
        let dir = library::session_dir(&self.sessions_dir, &job.session).map_err(|e| RunError::Failed(e.to_string()))?;
        let request = job.export.as_ref().ok_or_else(|| RunError::Failed("the task has no export options".into()))?;
        let report = |stage: &str, fraction: f32| {
            progress(Progress { stage: stage.to_string(), fraction: Some(fraction.clamp(0.0, 1.0)) });
        };
        let options = ExportOptions::from(request);
        let timezone = self.export.timezone();
        let destination = Path::new(&request.destination);
        match export::export_session(&dir, destination, &options, &self.compression, &timezone, &report, &cancel) {
            Ok(folder) => Ok(folder),
            Err(ExportError::Cancelled) => Err(RunError::Cancelled),
            Err(e) => Err(RunError::Failed(e.to_string())),
        }
    }
}

impl Runner for JobRunner {
    fn run(&self, job: &Job, progress: ProgressFn, cancel: Arc<AtomicBool>) -> Result<Option<PathBuf>, RunError> {
        let done = match job.kind {
            JobKind::Transcribe => self.transcribe(job, progress, cancel),
            JobKind::Compress => self.compress(job, progress, cancel),
            JobKind::Summarize => self.summarize(job, progress, cancel),
            JobKind::Clean => self.clean(job, progress, cancel),
            JobKind::Export => return self.export(job, progress, cancel).map(Some),
        };
        done.map(|()| None)
    }

    fn follow_ups(&self, job: &Job) -> Vec<(JobKind, bool)> {
        let wanted = [(JobKind::Clean, self.cleanup.auto), (JobKind::Summarize, self.summarization.auto)];
        if !matches!(job.kind, JobKind::Transcribe) || wanted.iter().all(|(_, enabled)| !enabled) {
            return Vec::new();
        }
        let readable = library::session_dir(&self.sessions_dir, &job.session).is_ok_and(|dir| transcript::exists(&dir));
        if !readable || self.lacks_speech(&job.session) {
            return Vec::new();
        }
        wanted.into_iter().filter(|(_, enabled)| *enabled).map(|(kind, _)| (kind, true)).collect()
    }

    fn skip(&self, job: &Job) -> bool {
        matches!(job.kind, JobKind::Clean | JobKind::Summarize) && self.lacks_speech(&job.session)
    }
}

pub fn run_until_idle(store: &JobStore, runner: &dyn Runner, stop: &AtomicBool) -> Result<Option<usize>, JobError> {
    let Some(lock) = store.try_lock_worker()? else { return Ok(None) };
    store.requeue_stale(&lock)?;
    let mut processed = 0;
    while !stop.load(Ordering::Relaxed) {
        let Some(mut job) = store.claim_next()? else { break };
        if runner.skip(&job) {
            store.finish(&mut job, JobState::Cancelled, None)?;
            continue;
        }
        run_one(store, runner, job, stop)?;
        processed += 1;
        store.prune_finished(KEEP_FINISHED)?;
    }
    Ok(Some(processed))
}

fn run_one(store: &JobStore, runner: &dyn Runner, job: Job, stop: &AtomicBool) -> Result<(), JobError> {
    let cancel = Arc::new(AtomicBool::new(false));
    let done = AtomicBool::new(false);
    let shared = Arc::new(Mutex::new((job.clone(), Instant::now() - SAVE_INTERVAL)));
    let progress: ProgressFn = {
        let shared = shared.clone();
        let store = store.clone();
        Arc::new(move |p: Progress| {
            let mut guard = shared.lock().expect("progress lock");
            let (job, last) = &mut *guard;
            let changed = job.stage.as_deref() != Some(p.stage.as_str());
            if !changed && last.elapsed() < SAVE_INTERVAL {
                return;
            }
            job.stage = Some(p.stage);
            job.fraction = p.fraction.map(f64::from);
            *last = Instant::now();
            if let Err(e) = store.save(job) {
                tracing::warn!("could not save job progress: {e}");
            }
        })
    };

    let outcome = std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                if store.cancel_requested(&job.id) || stop.load(Ordering::Relaxed) {
                    cancel.store(true, Ordering::Relaxed);
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        });
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| runner.run(&job, progress, cancel.clone())))
            .unwrap_or_else(|_| Err(RunError::Failed("internal error (see log)".into())));
        done.store(true, Ordering::Relaxed);
        outcome
    });

    let mut job = shared.lock().expect("progress lock").0.clone();
    match outcome {
        Ok(output) => {
            job.output = output.map(|p| p.to_string_lossy().into_owned());
            store.finish(&mut job, JobState::Done, None)?;
            for (kind, replace) in runner.follow_ups(&job) {
                if let Err(e) = store.enqueue(kind, &job.session, replace) {
                    tracing::warn!("could not queue a follow-up task for {}: {e}", job.session);
                }
            }
            Ok(())
        }
        Err(RunError::Cancelled) if stop.load(Ordering::Relaxed) && !store.cancel_requested(&job.id) => {
            job.state = JobState::Queued;
            job.started_at = None;
            job.stage = None;
            job.fraction = None;
            store.save(&job)
        }
        Err(RunError::Cancelled) => store.finish(&mut job, JobState::Cancelled, None),
        Err(RunError::Failed(message)) => {
            tracing::error!("job {} failed: {message}", job.id);
            store.finish(&mut job, JobState::Failed, Some(message))
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use audio_recorder_core::{jobs::post_session_kinds, session::manifest};
    use audio_recorder_schema::jobs::{ExportFormats, ExportRequest, ExportTags, ExportTranscripts};
    use jiff::tz::TimeZone;

    use super::*;

    struct Stub {
        order: Mutex<Vec<String>>,
        fail: &'static str,
        hang: &'static str,
        calls: AtomicUsize,
    }

    impl Runner for Stub {
        fn run(&self, job: &Job, progress: ProgressFn, cancel: Arc<AtomicBool>) -> Result<Option<PathBuf>, RunError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.order.lock().unwrap().push(job.session.clone());
            progress(Progress { stage: "working".into(), fraction: Some(0.5) });
            if job.session == self.hang {
                while !cancel.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(20));
                }
                return Err(RunError::Cancelled);
            }
            if job.session == self.fail {
                return Err(RunError::Failed("boom".into()));
            }
            Ok(None)
        }
    }

    fn s_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("audio-recorder-worker-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn store(tag: &str) -> JobStore {
        JobStore::at(s_dir(tag))
    }

    fn stub(fail: &'static str, hang: &'static str) -> Stub {
        Stub { order: Mutex::new(Vec::new()), fail, hang, calls: AtomicUsize::new(0) }
    }

    #[test]
    fn runs_jobs_in_order_and_records_outcomes() {
        let s = store("order");
        for name in ["a", "b", "c"] {
            s.enqueue(JobKind::Transcribe, name, false).unwrap();
        }
        let runner = stub("b", "");
        let stop = AtomicBool::new(false);
        assert_eq!(run_until_idle(&s, &runner, &stop).unwrap(), Some(3));
        assert_eq!(*runner.order.lock().unwrap(), ["a", "b", "c"]);
        let states: Vec<_> = s.list().unwrap().into_iter().map(|j| (j.session, j.state, j.error)).collect();
        assert_eq!(states[0].1, JobState::Done);
        assert_eq!(states[1], ("b".to_string(), JobState::Failed, Some("boom".to_string())));
        assert_eq!(states[2].1, JobState::Done);
    }

    #[test]
    fn a_finished_job_queues_its_follow_ups_which_run_in_the_same_pass() {
        struct Chained(Mutex<Vec<(JobKind, bool)>>);
        impl Runner for Chained {
            fn run(&self, job: &Job, _: ProgressFn, _: Arc<AtomicBool>) -> Result<Option<PathBuf>, RunError> {
                self.0.lock().unwrap().push((job.kind, job.replace));
                if job.session == "bad" { Err(RunError::Failed("boom".into())) } else { Ok(None) }
            }
            fn follow_ups(&self, job: &Job) -> Vec<(JobKind, bool)> {
                if matches!(job.kind, JobKind::Transcribe) { vec![(JobKind::Summarize, true)] } else { Vec::new() }
            }
        }
        let s = store("followups");
        s.enqueue(JobKind::Transcribe, "good", false).unwrap();
        s.enqueue(JobKind::Transcribe, "bad", false).unwrap();
        let runner = Chained(Mutex::new(Vec::new()));
        assert_eq!(run_until_idle(&s, &runner, &AtomicBool::new(false)).unwrap(), Some(3));
        assert_eq!(
            *runner.0.lock().unwrap(),
            [(JobKind::Transcribe, false), (JobKind::Transcribe, false), (JobKind::Summarize, true)]
        );
        let jobs = s.list().unwrap();
        assert_eq!(jobs.iter().filter(|j| matches!(j.kind, JobKind::Summarize)).count(), 1);
    }

    #[test]
    fn transcription_is_followed_by_cleanup_then_summary_as_configured() {
        let s = store("chain");
        let sessions = s_dir("chain-sessions");
        let session = sessions.join("a");
        std::fs::create_dir_all(&session).unwrap();
        std::fs::write(
            session.join(transcript::TRANSCRIPT_FILE),
            r#"{ "version": 1, "created_at": "t", "model": "m", "language": null, "diarized": false, "sources": {}, "speakers": {},
                "snippets": [ { "source": "input:mic", "speaker": null, "segment": "f", "start_ns": 0, "end_ns": 1, "text": "hi" } ] }"#,
        )
        .unwrap();
        std::fs::write(session.join("manifest.json"), "{}").unwrap();
        let (job, _) = s.enqueue(JobKind::Transcribe, "a", false).unwrap();
        for (clean, summarize) in [(true, true), (true, false), (false, true), (false, false)] {
            let mut config = ResolvedConfig::load_from(&[]).unwrap();
            config.sessions_dir = sessions.clone();
            config.cleanup.auto = clean;
            config.summarization.auto = summarize;
            let expected: Vec<_> = [(JobKind::Clean, clean), (JobKind::Summarize, summarize)]
                .into_iter()
                .filter(|(_, enabled)| *enabled)
                .map(|(kind, _)| (kind, true))
                .collect();
            assert_eq!(JobRunner::new(&config).follow_ups(&job), expected);
        }
    }

    struct PostSession {
        runner: JobRunner,
        ran: Mutex<Vec<JobKind>>,
        transcribe: fn() -> Result<(), RunError>,
    }

    impl Runner for PostSession {
        fn run(&self, job: &Job, _: ProgressFn, _: Arc<AtomicBool>) -> Result<Option<PathBuf>, RunError> {
            self.ran.lock().unwrap().push(job.kind);
            let done = if job.kind == JobKind::Transcribe { (self.transcribe)() } else { Ok(()) };
            done.map(|()| None)
        }
        fn follow_ups(&self, job: &Job) -> Vec<(JobKind, bool)> {
            self.runner.follow_ups(job)
        }
        fn skip(&self, job: &Job) -> bool {
            self.runner.skip(job)
        }
    }

    fn post_session(tag: &str, text: Option<&str>, transcribe: fn() -> Result<(), RunError>) -> (JobStore, PostSession) {
        let sessions = s_dir(&format!("{tag}-sessions"));
        let session = sessions.join("a");
        std::fs::create_dir_all(&session).unwrap();
        if let Some(text) = text {
            let snippets = if text.is_empty() {
                String::new()
            } else {
                format!(r#"{{ "source": "input:mic", "speaker": null, "segment": "f", "start_ns": 0, "end_ns": 1, "text": "{text}" }}"#)
            };
            std::fs::write(
                session.join(transcript::TRANSCRIPT_FILE),
                format!(
                    r#"{{ "version": 1, "created_at": "t", "model": "m", "language": null, "diarized": false, "sources": {{}}, "speakers": {{}}, "snippets": [{snippets}] }}"#
                ),
            )
            .unwrap();
        }
        let mut config = ResolvedConfig::load_from(&[]).unwrap();
        config.sessions_dir = sessions;
        let store = store(tag);
        for kind in post_session_kinds(&config) {
            store.enqueue(kind, "a", false).unwrap();
        }
        (store, PostSession { runner: JobRunner::new(&config), ran: Mutex::new(Vec::new()), transcribe })
    }

    fn states(store: &JobStore) -> Vec<(JobKind, JobState)> {
        store.list().unwrap().into_iter().map(|j| (j.kind, j.state)).collect()
    }

    #[test]
    fn post_session_tasks_run_in_order_without_duplicates() {
        let (s, runner) = post_session("post-ok", Some("hi"), || Ok(()));
        assert_eq!(run_until_idle(&s, &runner, &AtomicBool::new(false)).unwrap(), Some(4));
        assert_eq!(*runner.ran.lock().unwrap(), [JobKind::Transcribe, JobKind::Clean, JobKind::Summarize, JobKind::Compress]);
        assert_eq!(s.list().unwrap().len(), 4);
    }

    #[test]
    fn without_a_transcript_the_text_tasks_are_cancelled_and_compression_runs() {
        type Case = (&'static str, Option<&'static str>, fn() -> Result<(), RunError>, JobState);
        let cases: [Case; 3] = [
            ("post-failed", None, || Err(RunError::Failed("boom".into())), JobState::Failed),
            ("post-cancelled", None, || Err(RunError::Cancelled), JobState::Cancelled),
            ("post-silent", Some(""), || Ok(()), JobState::Done),
        ];
        for (tag, text, transcribe, outcome) in cases {
            let (s, runner) = post_session(tag, text, transcribe);
            assert_eq!(run_until_idle(&s, &runner, &AtomicBool::new(false)).unwrap(), Some(2), "{tag}");
            assert_eq!(
                states(&s),
                [
                    (JobKind::Transcribe, outcome),
                    (JobKind::Clean, JobState::Cancelled),
                    (JobKind::Summarize, JobState::Cancelled),
                    (JobKind::Compress, JobState::Done),
                ],
                "{tag}"
            );
        }
    }

    #[test]
    fn cancelling_a_queued_transcription_also_skips_the_text_tasks() {
        let (s, runner) = post_session("post-cancel-queued", None, || Ok(()));
        s.cancel(&s.list().unwrap()[0].id).unwrap();
        assert_eq!(run_until_idle(&s, &runner, &AtomicBool::new(false)).unwrap(), Some(1));
        assert_eq!(*runner.ran.lock().unwrap(), [JobKind::Compress]);
        assert!(states(&s)[..3].iter().all(|(_, state)| *state == JobState::Cancelled));
    }

    #[test]
    fn a_failed_retranscription_keeps_tasks_for_the_older_transcript() {
        let (s, runner) = post_session("post-older", Some("hi"), || Err(RunError::Failed("boom".into())));
        assert_eq!(run_until_idle(&s, &runner, &AtomicBool::new(false)).unwrap(), Some(4));
        assert!(states(&s)[1..].iter().all(|(_, state)| *state == JobState::Done));
    }

    #[test]
    fn stopping_the_worker_during_transcription_keeps_every_task_queued() {
        let (s, runner) = post_session("post-stop", None, || {
            std::thread::sleep(Duration::from_millis(500));
            Err(RunError::Cancelled)
        });
        let stop = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while runner.ran.lock().unwrap().is_empty() {
                    std::thread::sleep(Duration::from_millis(20));
                }
                stop.store(true, Ordering::Relaxed);
            });
            run_until_idle(&s, &runner, &stop).unwrap();
        });
        assert!(states(&s).iter().all(|(_, state)| *state == JobState::Queued));
    }

    #[test]
    fn a_failed_cleanup_does_not_stop_the_summary() {
        struct FailsCleanup;
        impl Runner for FailsCleanup {
            fn run(&self, job: &Job, _: ProgressFn, _: Arc<AtomicBool>) -> Result<Option<PathBuf>, RunError> {
                if job.kind == JobKind::Clean { Err(RunError::Failed("boom".into())) } else { Ok(None) }
            }
        }
        let s = store("failed-clean");
        s.enqueue(JobKind::Clean, "a", true).unwrap();
        s.enqueue(JobKind::Summarize, "a", true).unwrap();
        assert_eq!(run_until_idle(&s, &FailsCleanup, &AtomicBool::new(false)).unwrap(), Some(2));
        let states: Vec<_> = s.list().unwrap().into_iter().map(|j| j.state).collect();
        assert_eq!(states, [JobState::Failed, JobState::Done]);
    }

    #[test]
    fn a_panicking_runner_fails_the_job_but_not_the_worker() {
        struct Panics;
        impl Runner for Panics {
            fn run(&self, job: &Job, _: ProgressFn, _: Arc<AtomicBool>) -> Result<Option<PathBuf>, RunError> {
                if job.session == "a" {
                    panic!("boom");
                }
                Ok(None)
            }
        }
        let s = store("panic");
        s.enqueue(JobKind::Transcribe, "a", false).unwrap();
        s.enqueue(JobKind::Transcribe, "b", false).unwrap();
        assert_eq!(run_until_idle(&s, &Panics, &AtomicBool::new(false)).unwrap(), Some(2));
        let jobs = s.list().unwrap();
        assert_eq!(jobs[0].state, JobState::Failed);
        assert_eq!(jobs[1].state, JobState::Done);
    }

    #[test]
    fn an_export_records_its_folder_and_fails_on_a_missing_item() {
        let sessions = s_dir("export-sessions");
        let session = sessions.join("2026-12-27T01-05-50");
        let out = s_dir("export-out");
        std::fs::create_dir_all(&session).unwrap();
        std::fs::create_dir_all(&out).unwrap();
        manifest::save(&session, &manifest::new_manifest("2026-12-27T01:05:50Z".into())).unwrap();
        std::fs::write(
            session.join(transcript::TRANSCRIPT_FILE),
            r#"{ "version": 1, "created_at": "t", "model": "m", "language": null, "diarized": false, "sources": {}, "speakers": {}, "snippets": [] }"#,
        )
        .unwrap();
        let request = |summary| ExportRequest {
            destination: out.to_string_lossy().into_owned(),
            mix: ExportFormats { compressed: false, lossless: false },
            tracks: ExportFormats { compressed: false, lossless: false },
            transcripts: ExportTranscripts { cleaned: false, original: true, live: false },
            tags: ExportTags { timestamps: true, source: false, speaker: true },
            summary,
        };
        let s = store("export");
        let good = s.enqueue_export("2026-12-27T01-05-50", request(false)).unwrap();
        let bad = s.enqueue_export("2026-12-27T01-05-50", request(true)).unwrap();
        let mut config = ResolvedConfig::load_from(&[]).unwrap();
        config.sessions_dir = sessions;
        config.export.timezone = Some(TimeZone::get("America/New_York").unwrap());
        assert_eq!(run_until_idle(&s, &JobRunner::new(&config), &AtomicBool::new(false)).unwrap(), Some(2));
        let folder = out.join("2026-12-26T20-05-50-0500");
        let done = s.get(&good.id).unwrap();
        assert_eq!((done.state, done.output), (JobState::Done, Some(folder.to_string_lossy().into_owned())));
        assert!(folder.join("transcript-original.txt").is_file());
        let failed = s.get(&bad.id).unwrap();
        assert_eq!((failed.state, failed.output), (JobState::Failed, None));
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 1);
    }

    #[test]
    fn second_worker_exits_while_first_holds_the_lock() {
        let s = store("lock");
        s.enqueue(JobKind::Transcribe, "a", false).unwrap();
        let _held = s.try_lock_worker().unwrap().unwrap();
        let runner = stub("", "");
        assert_eq!(run_until_idle(&s, &runner, &AtomicBool::new(false)).unwrap(), None);
        assert_eq!(runner.calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn cancel_marker_stops_a_running_job() {
        let s = store("cancel");
        let (job, _) = s.enqueue(JobKind::Transcribe, "a", false).unwrap();
        let runner = stub("", "a");
        let stop = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while runner.calls.load(Ordering::SeqCst) == 0 {
                    std::thread::sleep(Duration::from_millis(20));
                }
                s.cancel(&job.id).unwrap();
            });
            run_until_idle(&s, &runner, &stop).unwrap();
        });
        assert_eq!(s.get(&job.id).unwrap().state, JobState::Cancelled);
    }

    #[test]
    fn stop_requeues_the_running_job() {
        let s = store("stop");
        let (job, _) = s.enqueue(JobKind::Transcribe, "a", false).unwrap();
        let runner = stub("", "a");
        let stop = AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while runner.calls.load(Ordering::SeqCst) == 0 {
                    std::thread::sleep(Duration::from_millis(20));
                }
                stop.store(true, Ordering::Relaxed);
            });
            run_until_idle(&s, &runner, &stop).unwrap();
        });
        assert_eq!(s.get(&job.id).unwrap().state, JobState::Queued);
    }
}
