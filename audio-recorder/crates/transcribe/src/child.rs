//! Whisper runs in a child process: whisper.cpp aborts on some failures instead of returning them.

use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read, Write},
    os::{fd::FromRawFd, unix::process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, ExitCode, ExitStatus, Stdio},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use audio_recorder_core::{
    ResolvedConfig,
    config::{LiveSettings, ModelPath, TranscriptionSettings},
    logging::{self, LogGuard},
};
use audio_recorder_schema::{
    SchemaError, from_json_str, to_json_string,
    worker::{
        LiveSettingsDto, ModelPathDto, RegionDto, TranscriptionSettingsDto, WordDto, WorkerEvent, WorkerRequest,
    },
};
use crossbeam_channel::{Receiver, RecvTimeoutError};

use crate::{
    Progress, ProgressFn, TranscribeError,
    assemble::Word,
    transcribe_session,
    whisper::{Decoding, Whisper, WhisperFailure},
};

const ARG: &str = "__transcribe-worker";
const CANCEL_POLL: Duration = Duration::from_millis(200);

#[derive(Debug, thiserror::Error)]
pub enum ChildError {
    #[error("could not start the transcription process: {0}")]
    Spawn(io::Error),
    #[error("the transcription process stopped unexpectedly ({status}){}", describe(.message))]
    Died { status: String, message: Option<String> },
    #[error("unexpected message from the transcription process: {0}")]
    Protocol(String),
    #[error("could not build a request for the transcription process: {0}")]
    Serialize(#[from] SchemaError),
    #[error("path is not valid UTF-8: {}", .0.display())]
    BadPath(PathBuf),
    #[error("{0}")]
    Failed(String),
    #[error(transparent)]
    Memory(WhisperFailure),
    #[error("cancelled")]
    Cancelled,
}

fn describe(message: &Option<String>) -> String {
    message.as_ref().map_or_else(String::new, |m| format!(": {m}"))
}

pub fn worker_command() -> Command {
    let mut command = Command::new("/proc/self/exe");
    command.arg(ARG);
    command
}

pub(crate) struct WorkerProcess {
    child: Child,
    stdin: ChildStdin,
    events: Receiver<WorkerEvent>,
    abort_message: Option<String>,
}

impl WorkerProcess {
    pub(crate) fn spawn(mut command: Command) -> Result<Self, ChildError> {
        // Its own process group keeps a terminal's Ctrl-C for the parent, which decides what happens to the job.
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).process_group(0);
        let mut child = command.spawn().map_err(ChildError::Spawn)?;
        let stdin = child.stdin.take().expect("stdin is piped");
        let stdout = child.stdout.take().expect("stdout is piped");
        let (tx, events) = crossbeam_channel::unbounded();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).split(b'\n') {
                let Ok(line) = line else { break };
                match from_json_str::<WorkerEvent>(&String::from_utf8_lossy(&line)) {
                    Ok(event) => {
                        if tx.send(event).is_err() {
                            break;
                        }
                    }
                    Err(e) => tracing::warn!("ignoring output of the transcription process: {e}"),
                }
            }
        });
        Ok(Self { child, stdin, events, abort_message: None })
    }

    pub(crate) fn send(&mut self, request: &WorkerRequest, samples: &[f32]) -> Result<(), ChildError> {
        let mut bytes = to_json_string(request)?.into_bytes();
        bytes.push(b'\n');
        bytes.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
        if self.stdin.write_all(&bytes).and_then(|()| self.stdin.flush()).is_err() {
            return Err(self.died());
        }
        Ok(())
    }

    /// Waits for the next event, killing the process if `cancel` is set.
    pub(crate) fn recv(&mut self, cancel: &AtomicBool) -> Result<WorkerEvent, ChildError> {
        loop {
            if cancel.load(Ordering::Relaxed) {
                let _ = self.child.kill();
                return Err(ChildError::Cancelled);
            }
            match self.events.recv_timeout(CANCEL_POLL) {
                Ok(WorkerEvent::Aborted { message }) => self.abort_message = Some(message),
                Ok(WorkerEvent::InsufficientMemory { needed, free }) => {
                    return Err(ChildError::Memory(WhisperFailure::InsufficientMemory { needed, free }));
                }
                Ok(WorkerEvent::Failed { message }) => return Err(ChildError::Failed(message)),
                Ok(WorkerEvent::Cancelled) => return Err(ChildError::Cancelled),
                Ok(event) => return Ok(event),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(self.died()),
            }
        }
    }

    fn died(&mut self) -> ChildError {
        while let Ok(event) = self.events.recv_timeout(CANCEL_POLL) {
            if let WorkerEvent::Aborted { message } = event {
                self.abort_message = Some(message);
            }
        }
        let _ = self.child.kill();
        let status = self.child.wait().map_or_else(|e| e.to_string(), |s: ExitStatus| s.to_string());
        ChildError::Died { status, message: self.abort_message.take() }
    }
}

impl Drop for WorkerProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn utf8(path: &Path) -> Result<String, ChildError> {
    path.to_str().map(str::to_string).ok_or_else(|| ChildError::BadPath(path.to_path_buf()))
}

fn model_dto(model: &ModelPath) -> Result<ModelPathDto, ChildError> {
    Ok(ModelPathDto { path: utf8(&model.path)?, explicit: model.explicit })
}

fn model_path(model: ModelPathDto) -> ModelPath {
    ModelPath { path: model.path.into(), explicit: model.explicit }
}

pub(crate) fn settings_dto(s: &TranscriptionSettings) -> Result<TranscriptionSettingsDto, ChildError> {
    Ok(TranscriptionSettingsDto {
        auto: s.auto,
        language: s.language.clone(),
        diarize: s.diarize,
        gpu: s.gpu,
        whisper_model: model_dto(&s.whisper_model)?,
        vad_model: model_dto(&s.vad_model)?,
        segmentation_model: model_dto(&s.segmentation_model)?,
        embedding_model: model_dto(&s.embedding_model)?,
        num_speakers: s.num_speakers.map(i64::from),
        cluster_threshold: s.cluster_threshold.map(f64::from),
        live: LiveSettingsDto {
            enabled: s.live.enabled,
            partials: s.live.partials,
            whisper_model: model_dto(&s.live.whisper_model)?,
        },
    })
}

fn settings_from(dto: TranscriptionSettingsDto) -> TranscriptionSettings {
    TranscriptionSettings {
        auto: dto.auto,
        language: dto.language,
        diarize: dto.diarize,
        gpu: dto.gpu,
        whisper_model: model_path(dto.whisper_model),
        vad_model: model_path(dto.vad_model),
        segmentation_model: model_path(dto.segmentation_model),
        embedding_model: model_path(dto.embedding_model),
        num_speakers: dto.num_speakers.and_then(|n| i32::try_from(n).ok()),
        cluster_threshold: dto.cluster_threshold.map(|t| t as f32),
        live: LiveSettings {
            enabled: dto.live.enabled,
            partials: dto.live.partials,
            whisper_model: model_path(dto.live.whisper_model),
        },
    }
}

/// Runs `transcribe_session` in a child process started with `command`.
pub fn transcribe(
    command: Command,
    dir: &Path,
    settings: &TranscriptionSettings,
    progress: ProgressFn,
    cancel: &AtomicBool,
) -> Result<(), ChildError> {
    if cancel.load(Ordering::Relaxed) {
        return Err(ChildError::Cancelled);
    }
    let request = WorkerRequest::Transcribe { dir: utf8(dir)?, settings: settings_dto(settings)? };
    let mut worker = WorkerProcess::spawn(command)?;
    worker.send(&request, &[])?;
    loop {
        match worker.recv(cancel)? {
            WorkerEvent::Progress { stage, fraction } => {
                progress(Progress { stage, fraction: fraction.map(|f| f as f32) });
            }
            WorkerEvent::Done => return Ok(()),
            other => return Err(ChildError::Protocol(format!("{other:?}"))),
        }
    }
}

static PROTOCOL: OnceLock<Mutex<File>> = OnceLock::new();
static LOG: Mutex<Option<LogGuard>> = Mutex::new(None);

fn emit(event: &WorkerEvent) {
    let Some(protocol) = PROTOCOL.get() else { return };
    let line = match to_json_string(event) {
        Ok(line) => line,
        Err(e) => return tracing::error!("invalid worker event: {e}"),
    };
    let mut out = protocol.lock().unwrap_or_else(|e| e.into_inner());
    if let Err(e) = writeln!(out, "{line}").and_then(|()| out.flush()) {
        tracing::error!("could not report to the parent process: {e}");
    }
}

fn flush_log() {
    if let Ok(mut guard) = LOG.try_lock() {
        guard.take();
    }
}

unsafe extern "C" fn on_abort(message: *const std::ffi::c_char) {
    // SAFETY: ggml passes a NUL-terminated buffer that lives for the duration of this call.
    let message = unsafe { std::ffi::CStr::from_ptr(message) }.to_string_lossy().into_owned();
    tracing::error!("whisper.cpp aborted: {message}");
    emit(&WorkerEvent::Aborted { message });
    flush_log();
}

/// Exits without running destructors, which may not be safe while another thread is using the GPU.
fn exit_now(code: i32) -> ! {
    flush_log();
    // SAFETY: `_exit` has no preconditions.
    unsafe { libc::_exit(code) }
}

/// Reads requests on their own thread so that a closed pipe ends the process even mid-transcription.
fn read_requests() -> Receiver<(WorkerRequest, Vec<f32>)> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        loop {
            let mut line = String::new();
            match input.read_line(&mut line) {
                Ok(0) => exit_now(0),
                Ok(_) => {}
                Err(e) => {
                    tracing::error!("could not read a request: {e}");
                    exit_now(1)
                }
            }
            let request = from_json_str::<WorkerRequest>(&line).unwrap_or_else(|e| {
                tracing::error!("invalid request: {e}");
                exit_now(1)
            });
            let count = match &request {
                WorkerRequest::Regions { samples } | WorkerRequest::Decode { samples } => *samples as usize,
                _ => 0,
            };
            let mut bytes = vec![0; count * 4];
            if let Err(e) = input.read_exact(&mut bytes) {
                tracing::error!("could not read audio: {e}");
                exit_now(1)
            }
            let samples = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect();
            if tx.send((request, samples)).is_err() {
                break;
            }
        }
    });
    rx
}

fn failure(error: WhisperFailure) -> WorkerEvent {
    match error {
        WhisperFailure::InsufficientMemory { needed, free } => WorkerEvent::InsufficientMemory { needed, free },
        WhisperFailure::Cancelled => WorkerEvent::Cancelled,
        other => WorkerEvent::Failed { message: other.to_string() },
    }
}

fn run_offline(dir: &Path, settings: &TranscriptionSettings) -> WorkerEvent {
    let progress: ProgressFn = Arc::new(|p: Progress| {
        emit(&WorkerEvent::Progress { stage: p.stage, fraction: p.fraction.filter(|f| f.is_finite()).map(f64::from) });
    });
    match transcribe_session(dir, settings, progress, Arc::new(AtomicBool::new(false))) {
        Ok(_) => WorkerEvent::Done,
        Err(TranscribeError::Whisper(e)) => failure(e),
        Err(TranscribeError::Cancelled) => WorkerEvent::Cancelled,
        Err(e) => WorkerEvent::Failed { message: e.to_string() },
    }
}

fn run_live(settings: &TranscriptionSettings, requests: &Receiver<(WorkerRequest, Vec<f32>)>) -> Result<(), WhisperFailure> {
    let mut whisper =
        Whisper::load(&settings.live.whisper_model.path, &settings.vad_model.path, &settings.language, settings.gpu)?;
    let mut state = whisper.new_state()?;
    let cancel = Arc::new(AtomicBool::new(false));
    emit(&WorkerEvent::Ready);
    for (request, samples) in requests {
        let reply = match request {
            WorkerRequest::Regions { .. } => whisper.regions(&samples).map(|regions| WorkerEvent::Regions {
                regions: regions.into_iter().map(|(start, end)| RegionDto { start: start as u64, end: end as u64 }).collect(),
            }),
            WorkerRequest::Decode { .. } => {
                whisper.decode(&mut state, &samples, Decoding::Greedy, None, &cancel).map(|words| WorkerEvent::Words {
                    words: words.into_iter().map(word_dto).collect(),
                })
            }
            other => Ok(WorkerEvent::Failed { message: format!("unexpected request: {other:?}") }),
        };
        emit(&reply.unwrap_or_else(failure));
    }
    Ok(())
}

fn word_dto(word: Word) -> WordDto {
    WordDto { start_s: word.start_s, end_s: word.end_s, text: word.text }
}

/// Call first in `main`: returns the exit code if this process was started to run Whisper.
pub fn run_if_requested() -> Option<ExitCode> {
    if std::env::args_os().nth(1).is_none_or(|arg| arg != ARG) {
        return None;
    }
    let guard = logging::init_from(ResolvedConfig::load().ok().as_ref());
    *LOG.lock().expect("log lock") = Some(guard);

    // SAFETY: nothing else is running yet; fd 1 is replaced by stderr so that output from native
    // libraries cannot corrupt the protocol, which keeps the original pipe.
    let protocol = unsafe {
        let pipe = libc::dup(libc::STDOUT_FILENO);
        if pipe < 0 || libc::dup2(libc::STDERR_FILENO, libc::STDOUT_FILENO) < 0 {
            tracing::error!("could not set up the worker pipe: {}", io::Error::last_os_error());
            flush_log();
            return Some(ExitCode::FAILURE);
        }
        File::from_raw_fd(pipe)
    };
    let _ = PROTOCOL.set(Mutex::new(protocol));
    // SAFETY: the callback matches ggml's signature and stays valid for the life of the process.
    unsafe { whisper_rs::whisper_rs_sys::ggml_set_abort_callback(Some(on_abort)) };

    let requests = read_requests();
    match requests.recv() {
        Ok((WorkerRequest::Transcribe { dir, settings }, _)) => {
            emit(&run_offline(Path::new(&dir), &settings_from(settings)));
        }
        Ok((WorkerRequest::LoadLive { settings }, _)) => {
            if let Err(e) = run_live(&settings_from(settings), &requests) {
                emit(&failure(e));
            }
        }
        Ok((other, _)) => emit(&WorkerEvent::Failed { message: format!("unexpected request: {other:?}") }),
        Err(_) => {}
    }
    flush_log();
    Some(ExitCode::SUCCESS)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn sh(script: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", script]);
        command
    }

    fn run(script: &str, cancel: &AtomicBool) -> (Result<(), ChildError>, Vec<String>) {
        let stages = Arc::new(Mutex::new(Vec::new()));
        let seen = stages.clone();
        let progress: ProgressFn = Arc::new(move |p: Progress| seen.lock().unwrap().push(p.stage));
        let result = transcribe(sh(script), Path::new("/s"), &TranscriptionSettings::default(), progress, cancel);
        let stages = stages.lock().unwrap().clone();
        (result, stages)
    }

    #[test]
    fn relays_progress_and_ignores_other_output() {
        let script = r#"read request
            echo 'loading...'
            echo '{"type":"progress","stage":"Loading models","fraction":null}'
            echo '{"type":"done"}'"#;
        let (result, stages) = run(script, &AtomicBool::new(false));
        result.unwrap();
        assert_eq!(stages, ["Loading models"]);
    }

    #[test]
    fn an_abort_is_reported_with_its_message() {
        let script = r#"read request
            echo '{"type":"aborted","message":"GGML_ASSERT(buffer) failed"}'
            kill -ABRT $$"#;
        let (result, _) = run(script, &AtomicBool::new(false));
        let error = result.unwrap_err();
        assert!(matches!(&error, ChildError::Died { message: Some(m), .. } if m.contains("buffer")), "{error}");
        assert!(error.to_string().contains("SIGABRT"), "{error}");
    }

    #[test]
    fn reports_failures_and_missing_memory() {
        let (result, _) = run(r#"read request; echo '{"type":"failed","message":"no audio"}'"#, &AtomicBool::new(false));
        assert!(matches!(result, Err(ChildError::Failed(m)) if m == "no audio"));
        let script = r#"read request; echo '{"type":"insufficient_memory","needed":3145728,"free":1048576}'"#;
        let message = run(script, &AtomicBool::new(false)).0.unwrap_err().to_string();
        assert!(message.contains("about 3 MiB needed, 1 MiB free"), "{message}");
    }

    #[test]
    fn cancel_kills_a_hung_process() {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            flag.store(true, Ordering::Relaxed);
        });
        let started = std::time::Instant::now();
        let (result, _) = run("read request; exec sleep 30", &cancel);
        assert!(matches!(result, Err(ChildError::Cancelled)));
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
