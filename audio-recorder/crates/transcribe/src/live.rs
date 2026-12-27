use std::{
    collections::{HashMap, VecDeque},
    path::PathBuf,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use audio_recorder_core::{
    config::{LlmSettings, TranscriptionSettings},
    device::{DeviceKey, Direction},
    llm,
    resample::StreamResampler,
    session::{LiveAudio, manifest},
    transcript::{self, TRANSCRIPT_VERSION, TranscriptError},
};
use audio_recorder_schema::{
    transcript::{Snippet, Transcript, TranscriptSource, TranscriptSourceDirection},
    worker::{WorkerEvent, WorkerRequest},
};
use crossbeam_channel::{Receiver, Sender, select};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use crate::{
    assemble::{DeviceInput, Word, assemble},
    audio::{DeviceAudio, RATE, SegmentSpan},
    child::{self, ChildError, WorkerProcess},
    models::{self, ModelError},
    whisper::WhisperFailure,
};

const SAMPLE_RATE: usize = RATE as usize;
const TRAILING_SILENCE: usize = SAMPLE_RATE * 6 / 10;
const MAX_REGION: usize = SAMPLE_RATE * 20;
const CUT_WINDOW: usize = SAMPLE_RATE * 2;
const MIN_PARTIAL: usize = SAMPLE_RATE / 2;
const MIN_VAD: usize = SAMPLE_RATE / 2;
const KEEP_SILENCE: usize = SAMPLE_RATE;
const MAX_BUFFER: usize = SAMPLE_RATE * 300;
const PARTIAL_EVERY: Duration = Duration::from_millis(1500);
const MAX_PENDING: usize = 4096;
const MAX_BACKLOG_BYTES: usize = 256 << 20;
const TICK_EVERY: Duration = Duration::from_millis(400);

#[derive(Debug, thiserror::Error)]
pub enum LiveError {
    #[error(transparent)]
    Model(#[from] ModelError),
    #[error(transparent)]
    Whisper(#[from] WhisperFailure),
    #[error(transparent)]
    Transcript(#[from] TranscriptError),
    #[error("no live session is active")]
    NoSession,
    #[error("a live session is already active")]
    SessionActive,
    #[error("live model is not available: {0}")]
    Unavailable(String),
    #[error("live transcriber is not running")]
    Gone,
    #[error(transparent)]
    Child(ChildError),
}

impl From<ChildError> for LiveError {
    fn from(e: ChildError) -> Self {
        match e {
            ChildError::Cancelled => Self::Whisper(WhisperFailure::Cancelled),
            other => Self::Child(other),
        }
    }
}

impl LiveError {
    fn engine_lost(&self) -> bool {
        matches!(self, Self::Child(ChildError::Died { .. } | ChildError::Spawn(_) | ChildError::Protocol(_)))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum LiveStatus {
    Downloading { label: String, fraction: Option<f32> },
    Loading,
    Ready,
    Failed(String),
}

#[derive(Debug, Clone)]
pub enum LiveEvent {
    Snippet { snippet: Snippet, description: String },
    Partial { source: String, description: String, start_ns: u64, text: Option<String> },
    Status(LiveStatus),
}

pub(crate) trait Engine {
    fn regions(&mut self, samples: &[f32]) -> Result<Vec<(usize, usize)>, LiveError>;
    fn decode(&mut self, samples: &[f32]) -> Result<Vec<Word>, LiveError>;
}

struct RemoteEngine {
    process: WorkerProcess,
    cancel: Arc<AtomicBool>,
}

impl RemoteEngine {
    fn start(command: Command, settings: &TranscriptionSettings, cancel: Arc<AtomicBool>) -> Result<Self, ChildError> {
        let request = WorkerRequest::LoadLive { settings: child::settings_dto(settings)? };
        let mut process = WorkerProcess::spawn(command)?;
        process.send(&request, &[])?;
        match process.recv(&cancel)? {
            WorkerEvent::Ready => Ok(Self { process, cancel }),
            other => Err(ChildError::Protocol(format!("{other:?}"))),
        }
    }

    fn request(&mut self, request: WorkerRequest, samples: &[f32]) -> Result<WorkerEvent, ChildError> {
        self.process.send(&request, samples)?;
        self.process.recv(&self.cancel)
    }
}

impl Engine for RemoteEngine {
    fn regions(&mut self, samples: &[f32]) -> Result<Vec<(usize, usize)>, LiveError> {
        match self.request(WorkerRequest::Regions { samples: samples.len() as u64 }, samples)? {
            WorkerEvent::Regions { regions } => Ok(regions
                .into_iter()
                .map(|r| ((r.start as usize).min(samples.len()), (r.end as usize).min(samples.len())))
                .collect()),
            other => Err(ChildError::Protocol(format!("{other:?}")).into()),
        }
    }

    fn decode(&mut self, samples: &[f32]) -> Result<Vec<Word>, LiveError> {
        match self.request(WorkerRequest::Decode { samples: samples.len() as u64 }, samples)? {
            WorkerEvent::Words { words } => {
                Ok(words.into_iter().map(|w| Word { start_s: w.start_s, end_s: w.end_s, text: w.text }).collect())
            }
            other => Err(ChildError::Protocol(format!("{other:?}")).into()),
        }
    }
}

type Loader = Box<dyn FnMut() -> Result<Box<dyn Engine>, LiveError> + Send>;

/// Ollama is only asked to give up its model when there is no room otherwise, so that a running
/// summary is left alone when both fit.
fn remote_loader(settings: TranscriptionSettings, llm: LlmSettings, cancel: Arc<AtomicBool>) -> Loader {
    Box::new(move || {
        let start = || RemoteEngine::start(child::worker_command(), &settings, cancel.clone());
        let engine = match start() {
            Err(error @ ChildError::Memory(_)) => match llm::unload_ollama(&llm, &cancel) {
                Ok(true) => start()?,
                Ok(false) => return Err(error.into()),
                Err(e) => {
                    tracing::warn!("could not free the GPU memory held by ollama: {e}");
                    return Err(error.into());
                }
            },
            other => other?,
        };
        Ok(Box::new(engine))
    })
}

#[derive(Debug)]
enum Out {
    Snippet(Snippet),
    Partial { start_ns: u64, text: Option<String> },
}

struct Tracker {
    key: DeviceKey,
    file: String,
    seg_offset_ns: u64,
    resampler: Option<StreamResampler>,
    buf: Vec<f32>,
    origin: usize,
    dirty: bool,
    last_partial: Option<Instant>,
    partial_shown: bool,
}

fn sample_ns(sample: usize) -> u64 {
    sample as u64 * 1_000_000_000 / RATE as u64
}

fn quiet_cut(buf: &[f32], from: usize, to: usize) -> usize {
    const WINDOW: usize = SAMPLE_RATE / 20;
    let mut best = (f32::MAX, to);
    let mut at = from;
    while at + WINDOW <= to {
        let energy: f32 = buf[at..at + WINDOW].iter().map(|s| s * s).sum();
        if energy < best.0 {
            best = (energy, at + WINDOW / 2);
        }
        at += WINDOW / 2;
    }
    best.1
}

impl Tracker {
    fn new(key: DeviceKey, file: String, offset_ns: u64) -> Self {
        Self {
            key,
            file,
            seg_offset_ns: offset_ns,
            resampler: None,
            buf: Vec::new(),
            origin: 0,
            dirty: false,
            last_partial: None,
            partial_shown: false,
        }
    }

    fn append(&mut self, samples: Vec<f32>) {
        self.buf.extend(samples);
        self.dirty = true;
        if self.buf.len() > MAX_BUFFER {
            let drop = self.buf.len() - MAX_BUFFER;
            tracing::warn!("live transcription is behind; dropping {:.1}s of {}", drop as f32 / RATE as f32, self.file);
            self.buf.drain(..drop);
            self.origin += drop;
        }
    }

    fn ingest(&mut self, rate: u32, channels: u32, data: &[f32]) {
        let mono: Vec<f32> = if channels <= 1 {
            data.to_vec()
        } else {
            data.chunks_exact(channels as usize).map(|f| f.iter().sum::<f32>() / channels as f32).collect()
        };
        let resampler = self.resampler.get_or_insert_with(|| StreamResampler::new(rate, RATE));
        let out = resampler.push(&mono);
        self.append(out);
    }

    fn close(&mut self) {
        if let Some(r) = self.resampler.as_mut() {
            let tail = r.finish();
            self.append(tail);
        }
    }

    fn region_ns(&self, start: usize) -> u64 {
        self.seg_offset_ns + sample_ns(self.origin + start)
    }

    fn consume(&mut self, upto: usize) {
        self.buf.drain(..upto);
        self.origin += upto;
    }

    fn commit(&mut self, engine: &mut dyn Engine, from: usize, to: usize) -> Result<Vec<Snippet>, LiveError> {
        let words = match engine.decode(&self.buf[from..to]) {
            Ok(words) => words,
            Err(LiveError::Whisper(WhisperFailure::Cancelled)) => return Err(WhisperFailure::Cancelled.into()),
            Err(e) if e.engine_lost() => return Err(e),
            Err(e) => {
                tracing::warn!("live decode failed: {e}");
                Vec::new()
            }
        };
        let device = self.key.to_string();
        let audio = DeviceAudio {
            samples: Vec::new(),
            spans: vec![SegmentSpan { file: self.file.clone(), start_sample: 0, len: to - from, offset_ns: self.region_ns(from) }],
        };
        let input = DeviceInput { device: &device, audio: &audio, words, turns: Vec::new() };
        Ok(assemble(&[input]).0)
    }

    /// Appends to `out` even when it fails, since that audio is already consumed. If the engine is
    /// lost the rest stays buffered for its replacement.
    fn step(
        &mut self,
        engine: &mut dyn Engine,
        final_: bool,
        partials: bool,
        now: Instant,
        out: &mut Vec<Out>,
    ) -> Result<(), LiveError> {
        if !final_ && (!self.dirty || self.buf.len() < MIN_VAD) {
            return Ok(());
        }
        self.dirty = false;
        while !self.buf.is_empty() {
            let regions = match engine.regions(&self.buf) {
                Ok(r) => r,
                Err(e) => {
                    if e.engine_lost() {
                        self.dirty = true;
                    } else {
                        self.buf.clear();
                    }
                    return Err(e);
                }
            };
            let Some(&(a, b)) = regions.first() else {
                let drop = self.buf.len().saturating_sub(KEEP_SILENCE);
                if drop >= KEEP_SILENCE {
                    self.consume(drop);
                }
                break;
            };
            let closed = regions.len() > 1 || final_ || self.buf.len() - b >= TRAILING_SILENCE;
            let end = if b - a > MAX_REGION {
                quiet_cut(&self.buf, a + MAX_REGION - CUT_WINDOW, a + MAX_REGION)
            } else if closed {
                b
            } else {
                if partials && b - a >= MIN_PARTIAL && self.last_partial.is_none_or(|t| now.duration_since(t) >= PARTIAL_EVERY) {
                    self.last_partial = Some(now);
                    let words = engine.decode(&self.buf[a..b]).unwrap_or_default();
                    let text: String = words.iter().filter(|w| !w.text.trim().starts_with('[')).map(|w| w.text.as_str()).collect();
                    let text = text.trim().to_string();
                    if !text.is_empty() {
                        self.partial_shown = true;
                        out.push(Out::Partial { start_ns: self.region_ns(a), text: Some(text) });
                    }
                }
                break;
            };
            let snippets = self.commit(engine, a, end).inspect_err(|e| self.dirty |= e.engine_lost())?;
            self.consume(end);
            if self.partial_shown {
                self.partial_shown = false;
                out.push(Out::Partial { start_ns: self.seg_offset_ns, text: None });
            }
            self.last_partial = None;
            out.extend(snippets.into_iter().map(Out::Snippet));
        }
        if final_ {
            self.buf.clear();
        }
        Ok(())
    }
}

enum Cmd {
    Start { dir: PathBuf, reply: Sender<Result<(), LiveError>> },
    Finish { reply: Sender<Result<Option<Transcript>, LiveError>> },
    Shutdown,
}

struct Backlog {
    rx: Receiver<LiveAudio>,
    bytes: Arc<AtomicUsize>,
}

fn audio_bytes(msg: &LiveAudio) -> usize {
    match msg {
        LiveAudio::Chunk { data, .. } => data.len() * 4,
        LiveAudio::SegmentEnd { .. } => 0,
    }
}

/// Moves audio off the recorder's bounded queue as fast as it arrives, so a busy decoder never makes the recorder drop it.
fn forward(audio: Receiver<LiveAudio>) -> Backlog {
    let (tx, rx) = crossbeam_channel::unbounded();
    let bytes = Arc::new(AtomicUsize::new(0));
    let counter = bytes.clone();
    std::thread::Builder::new()
        .name("live-audio".into())
        .spawn(move || {
            let mut warned = false;
            while let Ok(msg) = audio.recv() {
                let size = audio_bytes(&msg);
                if size > 0 && counter.load(Ordering::Relaxed) + size > MAX_BACKLOG_BYTES {
                    if !std::mem::replace(&mut warned, true) {
                        tracing::warn!("live transcription is far behind; dropping audio");
                    }
                    continue;
                }
                counter.fetch_add(size, Ordering::Relaxed);
                if tx.send(msg).is_err() {
                    break;
                }
            }
        })
        .expect("spawn live audio thread");
    Backlog { rx, bytes }
}

pub struct LiveTranscriber {
    cmd: Sender<Cmd>,
    events: Receiver<LiveEvent>,
    shutdown: Arc<AtomicBool>,
    join: Option<JoinHandle<()>>,
}

impl LiveTranscriber {
    pub fn spawn(settings: TranscriptionSettings, llm: LlmSettings, audio: Receiver<LiveAudio>) -> Self {
        let shutdown = Arc::new(AtomicBool::new(false));
        let load = remote_loader(settings.clone(), llm, shutdown.clone());
        Self::with_loader(settings, audio, shutdown, load)
    }

    fn with_loader(
        settings: TranscriptionSettings,
        audio: Receiver<LiveAudio>,
        shutdown: Arc<AtomicBool>,
        load: Loader,
    ) -> Self {
        let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded();
        let (event_tx, event_rx) = crossbeam_channel::unbounded();
        let flag = shutdown.clone();
        let audio = forward(audio);
        let join = std::thread::Builder::new()
            .name("live-transcribe".into())
            .spawn(move || {
                Worker {
                    settings,
                    audio,
                    events: event_tx,
                    load,
                    engine: None,
                    restarted: false,
                    loader: None,
                    load_failed: None,
                    shutdown: flag,
                    session: None,
                    pending: VecDeque::new(),
                    last_tick: Instant::now(),
                }
                .run(cmd_rx)
            })
            .expect("spawn live transcriber thread");
        Self { cmd: cmd_tx, events: event_rx, shutdown, join: Some(join) }
    }

    pub fn events(&self) -> Receiver<LiveEvent> {
        self.events.clone()
    }

    fn call<T>(&self, make: impl FnOnce(Sender<T>) -> Cmd) -> Result<T, LiveError> {
        let (tx, rx) = crossbeam_channel::bounded(1);
        self.cmd.send(make(tx)).map_err(|_| LiveError::Gone)?;
        rx.recv().map_err(|_| LiveError::Gone)
    }

    pub fn start_session(&self, dir: PathBuf) -> Result<(), LiveError> {
        self.call(|reply| Cmd::Start { dir, reply })?
    }

    /// Commits whatever audio is still pending and returns the saved live transcript, if it has any text.
    pub fn finish_session(&self) -> Result<Option<Transcript>, LiveError> {
        self.call(|reply| Cmd::Finish { reply })?
    }
}

impl Drop for LiveTranscriber {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        let _ = self.cmd.send(Cmd::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

struct Session {
    dir: PathBuf,
    transcript: Transcript,
    trackers: HashMap<DeviceKey, Tracker>,
    closing: Vec<Tracker>,
    descriptions: HashMap<String, String>,
}

struct Worker {
    settings: TranscriptionSettings,
    audio: Backlog,
    events: Sender<LiveEvent>,
    load: Loader,
    engine: Option<Box<dyn Engine>>,
    restarted: bool,
    loader: Option<Receiver<Result<(), ModelError>>>,
    load_failed: Option<String>,
    shutdown: Arc<AtomicBool>,
    session: Option<Session>,
    pending: VecDeque<LiveAudio>,
    last_tick: Instant,
}

impl Worker {
    fn run(mut self, cmd_rx: Receiver<Cmd>) {
        loop {
            select! {
                recv(cmd_rx) -> cmd => match cmd {
                    Ok(Cmd::Start { dir, reply }) => {
                        let _ = reply.send(self.start(dir));
                    }
                    Ok(Cmd::Finish { reply }) => {
                        let _ = reply.send(self.finish());
                    }
                    Ok(Cmd::Shutdown) | Err(_) => break,
                },
                recv(self.audio.rx) -> msg => match msg {
                    Ok(msg) => {
                        self.audio.bytes.fetch_sub(audio_bytes(&msg), Ordering::Relaxed);
                        self.on_audio(msg)
                    }
                    Err(_) => {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                },
                default(TICK_EVERY) => {}
            }
            self.poll_loader();
            if self.last_tick.elapsed() >= TICK_EVERY {
                self.last_tick = Instant::now();
                self.tick();
            }
        }
    }

    fn status(&self, status: LiveStatus) {
        let _ = self.events.send(LiveEvent::Status(status));
    }

    fn start(&mut self, dir: PathBuf) -> Result<(), LiveError> {
        if self.session.is_some() {
            return Err(LiveError::SessionActive);
        }
        let language = &self.settings.language;
        let model = self
            .settings
            .live
            .whisper_model
            .path
            .file_name()
            .map_or_else(|| "unknown".to_string(), |n| n.to_string_lossy().into_owned());
        let transcript = Transcript {
            version: TRANSCRIPT_VERSION,
            created_at: OffsetDateTime::now_utc().format(&Rfc3339).unwrap_or_default(),
            model,
            language: (language != "auto").then(|| language.clone()),
            diarized: false,
            sources: HashMap::new(),
            speakers: HashMap::new(),
            snippets: Vec::new(),
        };
        self.restarted = false;
        self.session = Some(Session { dir, transcript, trackers: HashMap::new(), closing: Vec::new(), descriptions: HashMap::new() });
        if self.engine.is_some() {
            self.status(LiveStatus::Ready);
        } else if self.loader.is_none() {
            self.begin_load();
        }
        while let Some(msg) = self.pending.pop_front() {
            self.on_audio(msg);
        }
        Ok(())
    }

    fn begin_load(&mut self) {
        self.load_failed = None;
        let files = models::live_required(&self.settings);
        if files.iter().all(|f| f.present()) {
            self.load_engine();
            return;
        }
        let (tx, rx) = crossbeam_channel::bounded(1);
        let events = self.events.clone();
        let cancel = self.shutdown.clone();
        std::thread::spawn(move || {
            let mut last = 0u64;
            let result = models::ensure(
                &files,
                &mut |label, done, total| {
                    if done < last || done - last > 1 << 20 || Some(done) == total {
                        last = done;
                        let _ = events.send(LiveEvent::Status(LiveStatus::Downloading {
                            label: label.to_string(),
                            fraction: total.map(|t| done as f32 / t as f32),
                        }));
                    }
                },
                &|| cancel.load(Ordering::Relaxed),
            );
            let _ = tx.send(result);
        });
        self.loader = Some(rx);
    }

    fn poll_loader(&mut self) {
        let Some(rx) = &self.loader else { return };
        match rx.try_recv() {
            Ok(Ok(())) => {
                self.loader = None;
                self.load_engine();
            }
            Ok(Err(e)) => {
                self.loader = None;
                self.fail_load(e.to_string());
            }
            Err(crossbeam_channel::TryRecvError::Empty) => {}
            Err(crossbeam_channel::TryRecvError::Disconnected) => {
                self.loader = None;
                self.fail_load("model download thread died".into());
            }
        }
    }

    fn fail_load(&mut self, message: String) {
        tracing::error!("live transcription unavailable: {message}");
        self.status(LiveStatus::Failed(message.clone()));
        self.load_failed = Some(message);
    }

    fn load_engine(&mut self) {
        self.status(LiveStatus::Loading);
        match (self.load)() {
            Ok(engine) => {
                self.engine = Some(engine);
                self.status(LiveStatus::Ready);
            }
            Err(e) => self.fail_load(e.to_string()),
        }
    }

    /// Replaces a dead engine, once per recording.
    fn recover(&mut self, error: LiveError) -> Result<(), LiveError> {
        self.engine = None;
        if self.shutdown.load(Ordering::Relaxed) {
            return Err(error);
        }
        if std::mem::replace(&mut self.restarted, true) {
            self.fail_load(error.to_string());
            return Err(LiveError::Unavailable(error.to_string()));
        }
        tracing::warn!("{error}; restarting live transcription");
        self.load_engine();
        match &self.load_failed {
            Some(message) => Err(LiveError::Unavailable(message.clone())),
            None => Ok(()),
        }
    }

    fn steps(&mut self, all_final: bool) -> Result<(), LiveError> {
        loop {
            match self.run_steps(all_final) {
                Err(e) if e.engine_lost() => self.recover(e)?,
                other => return other,
            }
        }
    }

    fn on_audio(&mut self, msg: LiveAudio) {
        let Some(session) = self.session.as_mut() else {
            if self.pending.len() >= MAX_PENDING {
                self.pending.pop_front();
            }
            self.pending.push_back(msg);
            return;
        };
        match msg {
            LiveAudio::Chunk { key, file, offset_ns, rate, channels, data } => {
                if session.trackers.get(&key).is_some_and(|t| t.file != file)
                    && let Some(mut old) = session.trackers.remove(&key)
                {
                    old.close();
                    session.closing.push(old);
                }
                session
                    .trackers
                    .entry(key.clone())
                    .or_insert_with(|| Tracker::new(key, file, offset_ns))
                    .ingest(rate, channels, &data);
            }
            LiveAudio::SegmentEnd { key, file } => {
                if session.trackers.get(&key).is_some_and(|t| t.file == file)
                    && let Some(mut old) = session.trackers.remove(&key)
                {
                    old.close();
                    session.closing.push(old);
                }
            }
        }
    }

    fn tick(&mut self) {
        if self.engine.is_none() || self.session.is_none() {
            return;
        }
        if let Err(e) = self.steps(false) {
            tracing::warn!("live transcription step failed: {e}");
        }
    }

    fn run_steps(&mut self, all_final: bool) -> Result<(), LiveError> {
        let partials = self.settings.live.partials;
        let (Some(engine), Some(session)) = (self.engine.as_mut(), self.session.as_mut()) else { return Ok(()) };
        let now = Instant::now();
        let mut produced: Vec<(DeviceKey, Out)> = Vec::new();
        let mut first_error = None;

        let mut outs = Vec::new();
        for mut tracker in std::mem::take(&mut session.closing) {
            let result = tracker.step(engine.as_mut(), true, partials, now, &mut outs);
            produced.extend(outs.drain(..).map(|o| (tracker.key.clone(), o)));
            if let Err(e) = result {
                if e.engine_lost() {
                    session.closing.push(tracker);
                }
                first_error = first_error.or(Some(e));
            }
        }
        for tracker in session.trackers.values_mut() {
            let result = tracker.step(engine.as_mut(), all_final, partials, now, &mut outs);
            produced.extend(outs.drain(..).map(|o| (tracker.key.clone(), o)));
            if let Err(e) = result {
                first_error = first_error.or(Some(e));
            }
        }
        if all_final && !first_error.as_ref().is_some_and(LiveError::engine_lost) {
            session.trackers.clear();
        }

        let mut changed = false;
        for (key, out) in produced {
            match out {
                Out::Snippet(snippet) => {
                    let description = Self::describe(session, &key);
                    session.transcript.sources.entry(key.to_string()).or_insert_with(|| TranscriptSource {
                        description: description.clone(),
                        direction: match key.direction {
                            Direction::Input => TranscriptSourceDirection::Input,
                            Direction::Output => TranscriptSourceDirection::Output,
                        },
                    });
                    let at = session.transcript.snippets.partition_point(|s| s.start_ns <= snippet.start_ns);
                    session.transcript.snippets.insert(at, snippet.clone());
                    changed = true;
                    let _ = self.events.send(LiveEvent::Snippet { snippet, description });
                }
                Out::Partial { start_ns, text } => {
                    let description = Self::describe(session, &key);
                    let _ = self.events.send(LiveEvent::Partial { source: key.to_string(), description, start_ns, text });
                }
            }
        }
        if changed {
            transcript::save_live(&session.dir, &session.transcript)?;
        }
        first_error.map_or(Ok(()), Err)
    }

    fn describe(session: &mut Session, key: &DeviceKey) -> String {
        let id = key.to_string();
        if let Some(d) = session.descriptions.get(&id) {
            return d.clone();
        }
        match manifest::load_recovering(&session.dir).ok().and_then(|m| m.devices.get(&id).map(|d| d.description.clone())) {
            Some(d) => {
                session.descriptions.insert(id, d.clone());
                d
            }
            None => key.node_name.clone(),
        }
    }

    fn finish(&mut self) -> Result<Option<Transcript>, LiveError> {
        if self.session.is_none() {
            return Err(LiveError::NoSession);
        }
        while let Ok(msg) = self.audio.rx.try_recv() {
            self.audio.bytes.fetch_sub(audio_bytes(&msg), Ordering::Relaxed);
            self.on_audio(msg);
        }
        if let Some(session) = self.session.as_mut() {
            for (_, mut t) in session.trackers.drain() {
                t.close();
                session.closing.push(t);
            }
        }
        while self.engine.is_none() && self.load_failed.is_none() && !self.shutdown.load(Ordering::Relaxed) {
            self.poll_loader();
            std::thread::sleep(Duration::from_millis(50));
        }
        let result = if self.engine.is_some() {
            self.steps(true)
        } else {
            Err(LiveError::Unavailable(self.load_failed.clone().unwrap_or_else(|| "shutting down".into())))
        };
        let session = self.session.take().ok_or(LiveError::NoSession)?;
        result?;
        Ok((!session.transcript.snippets.is_empty()).then_some(session.transcript))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Stub;

    impl Engine for Stub {
        fn regions(&mut self, samples: &[f32]) -> Result<Vec<(usize, usize)>, LiveError> {
            const BLOCK: usize = 160;
            let mut regions: Vec<(usize, usize)> = Vec::new();
            for (i, block) in samples.chunks(BLOCK).enumerate() {
                let rms = (block.iter().map(|s| s * s).sum::<f32>() / block.len() as f32).sqrt();
                if rms > 0.05 {
                    let (start, end) = (i * BLOCK, i * BLOCK + block.len());
                    match regions.last_mut() {
                        Some(last) if start - last.1 < SAMPLE_RATE => last.1 = end,
                        _ => regions.push((start, end)),
                    }
                }
            }
            Ok(regions)
        }

        fn decode(&mut self, samples: &[f32]) -> Result<Vec<Word>, LiveError> {
            Ok(vec![Word { start_s: 0.0, end_s: samples.len() as f64 / RATE as f64, text: " hi".into() }])
        }
    }

    fn tone(secs: f32) -> Vec<f32> {
        (0..(secs * RATE as f32) as usize).map(|i| (i as f32 * 0.3).sin() * 0.5).collect()
    }

    fn silence(secs: f32) -> Vec<f32> {
        vec![0.0; (secs * RATE as f32) as usize]
    }

    fn tracker(offset_ns: u64) -> Tracker {
        Tracker::new(DeviceKey::new(Direction::Input, "mic"), "tracks/mic-0.wav".into(), offset_ns)
    }

    fn feed(t: &mut Tracker, samples: &[f32]) {
        for chunk in samples.chunks(320) {
            t.ingest(RATE, 1, chunk);
        }
    }

    fn snippets(outs: &[Out]) -> Vec<&Snippet> {
        outs.iter().filter_map(|o| if let Out::Snippet(s) = o { Some(s) } else { None }).collect()
    }

    fn step(t: &mut Tracker, final_: bool, partials: bool) -> Vec<Out> {
        let mut out = Vec::new();
        t.step(&mut Stub, final_, partials, Instant::now(), &mut out).unwrap();
        out
    }

    #[test]
    fn commits_after_trailing_silence_with_session_time() {
        let mut t = tracker(5_000_000_000);
        feed(&mut t, &silence(0.5));
        feed(&mut t, &tone(1.0));
        feed(&mut t, &silence(1.0));
        let outs = step(&mut t, false, false);
        let s = snippets(&outs);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].start_ns, 5_500_000_000);
        assert_eq!(s[0].source, "input:mic");
        assert_eq!(s[0].segment, "tracks/mic-0.wav");
        assert_eq!(s[0].text, "hi");
    }

    #[test]
    fn open_speech_waits_then_emits_partial_and_commits_on_final() {
        let mut t = tracker(0);
        feed(&mut t, &tone(2.0));
        let outs = step(&mut t, false, true);
        assert!(snippets(&outs).is_empty());
        assert!(matches!(outs.as_slice(), [Out::Partial { start_ns: 0, text: Some(t) }] if t == "hi"), "{outs:?}");

        let outs = step(&mut t, true, true);
        assert_eq!(snippets(&outs).len(), 1);
        assert!(outs.iter().any(|o| matches!(o, Out::Partial { text: None, .. })));
    }

    #[test]
    fn long_speech_is_cut_before_it_ends() {
        let mut t = tracker(0);
        feed(&mut t, &tone(45.0));
        let outs = step(&mut t, false, false);
        let s = snippets(&outs);
        assert!(s.len() >= 2, "{}", s.len());
        assert!(s.windows(2).all(|w| w[0].start_ns < w[1].start_ns));
    }

    #[test]
    fn leading_silence_is_trimmed_and_time_stays_aligned() {
        let mut t = tracker(0);
        feed(&mut t, &silence(10.0));
        step(&mut t, false, false);
        assert!(t.buf.len() <= KEEP_SILENCE + SAMPLE_RATE);
        feed(&mut t, &tone(1.0));
        feed(&mut t, &silence(1.0));
        let outs = step(&mut t, false, false);
        let start = snippets(&outs)[0].start_ns;
        assert!((10_000_000_000..10_100_000_000).contains(&start), "{start}");
    }

    #[test]
    fn resamples_and_downmixes_chunks() {
        let mut t = tracker(0);
        let stereo: Vec<f32> = (0..96_000).flat_map(|i| [(i as f32 * 0.05).sin() * 0.5, 0.0]).collect();
        for chunk in stereo.chunks(1920) {
            t.ingest(48_000, 2, chunk);
        }
        assert!((t.buf.len() as i64 - 32_000).abs() < 400, "{}", t.buf.len());
    }

    struct Mortal {
        lives: bool,
    }

    impl Engine for Mortal {
        fn regions(&mut self, samples: &[f32]) -> Result<Vec<(usize, usize)>, LiveError> {
            Stub.regions(samples)
        }

        fn decode(&mut self, samples: &[f32]) -> Result<Vec<Word>, LiveError> {
            if !self.lives {
                return Err(ChildError::Died { status: "signal: 6".into(), message: None }.into());
            }
            Stub.decode(samples)
        }
    }

    /// Records one utterance with engines that die on their first decode until `deaths` are used up.
    fn record_with_deaths(tag: &str, deaths: usize) -> (Result<Option<Transcript>, LiveError>, usize, Vec<LiveEvent>) {
        let dir = std::env::temp_dir().join(format!("audio-recorder-live-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let loads = Arc::new(AtomicUsize::new(0));
        let count = loads.clone();
        let load: Loader = Box::new(move || Ok(Box::new(Mortal { lives: count.fetch_add(1, Ordering::SeqCst) >= deaths })));
        let file = dir.join("present");
        std::fs::write(&file, b"x").unwrap();
        let mut settings = TranscriptionSettings::default();
        settings.live.whisper_model.path = file.clone();
        settings.vad_model.path = file;
        let (audio_tx, audio_rx) = crossbeam_channel::unbounded();
        let live = LiveTranscriber::with_loader(settings, audio_rx, Arc::default(), load);
        live.start_session(dir.clone()).unwrap();
        let mut data = tone(1.0);
        data.extend(silence(1.0));
        audio_tx
            .send(LiveAudio::Chunk {
                key: DeviceKey::new(Direction::Input, "mic"),
                file: "tracks/mic-0.wav".into(),
                offset_ns: 0,
                rate: RATE,
                channels: 1,
                data: data.into(),
            })
            .unwrap();
        std::thread::sleep(TICK_EVERY * 4);
        let result = live.finish_session();
        let events = live.events().try_iter().collect();
        let _ = std::fs::remove_dir_all(&dir);
        (result, loads.load(Ordering::SeqCst), events)
    }

    #[test]
    fn a_dead_engine_is_replaced_and_hears_the_same_audio() {
        let (result, loads, _) = record_with_deaths("once", 1);
        assert_eq!(loads, 2);
        assert_eq!(result.unwrap().unwrap().snippets.len(), 1);
    }

    #[test]
    fn a_second_death_gives_up() {
        let (result, loads, events) = record_with_deaths("twice", 2);
        assert_eq!(loads, 2);
        assert!(matches!(result, Err(LiveError::Unavailable(_))));
        assert!(events.iter().any(|e| matches!(e, LiveEvent::Status(LiveStatus::Failed(_)))));
    }
}
