use std::{
    cell::RefCell,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use audio_recorder_core::{
    balance,
    export::{self, ExportError, ExportOptions, Formats, Transcripts},
    jobs::is_active,
    library,
    transcript::RenderOptions,
};
use audio_recorder_schema::{
    from_value,
    ipc::{Empty, ExportFormats, ExportProgressDto, ExportResultDto, ExportSessionArgs, MixChangedDto, NoArgs},
    jobs::JobKind,
    to_value,
};
use serde_json::Value;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;

use crate::{
    AppState, EVENT_EXPORT, EVENT_MIX,
    commands::{CommandError, fail, handle},
    dto, emit_validated,
};

struct Running {
    session: String,
    cancel: Arc<AtomicBool>,
    writing: bool,
}

#[derive(Default)]
pub struct ExportSlot(Mutex<Option<Running>>);

struct Claim<'a> {
    slot: &'a ExportSlot,
    cancel: Arc<AtomicBool>,
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        *self.slot.lock() = None;
    }
}

impl ExportSlot {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<Running>> {
        self.0.lock().expect("export slot lock")
    }

    fn claim(&self, session: &str) -> Result<Claim<'_>, CommandError> {
        let mut slot = self.lock();
        if slot.is_some() {
            return Err(CommandError::ExportRunning);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *slot = Some(Running { session: session.to_string(), cancel: cancel.clone(), writing: false });
        Ok(Claim { slot: self, cancel })
    }

    fn set_writing(&self) {
        if let Some(running) = self.lock().as_mut() {
            running.writing = true;
        }
    }

    pub fn is_writing(&self) -> bool {
        self.lock().as_ref().is_some_and(|r| r.writing)
    }

    pub fn is_exporting(&self, session: &str) -> bool {
        self.lock().as_ref().is_some_and(|r| r.session == session)
    }

    pub fn cancel(&self) {
        if let Some(running) = self.lock().as_ref() {
            running.cancel.store(true, Ordering::Relaxed);
        }
    }
}

fn formats(f: &ExportFormats) -> Formats {
    Formats { compressed: f.compressed, lossless: f.lossless }
}

fn options(a: &ExportSessionArgs) -> ExportOptions {
    ExportOptions {
        mix: formats(&a.mix),
        tracks: formats(&a.tracks),
        transcripts: Transcripts { cleaned: a.transcripts.cleaned, original: a.transcripts.original, live: a.transcripts.live },
        tags: RenderOptions { source: a.tags.source, speaker: a.tags.speaker, timestamps: a.tags.timestamps },
        summary: a.summary,
    }
}

fn run(app: &AppHandle, a: ExportSessionArgs) -> Result<ExportResultDto, CommandError> {
    let cancelled = ExportResultDto { path: None };
    let state = app.state::<AppState>();
    let dir = library::session_dir(&state.config.sessions_dir, &a.name)?;
    if state.recorder.session_status()?.is_some_and(|s| dto::session_name(&s.dir) == a.name) {
        return Err(CommandError::SessionActive(a.name));
    }
    if state.jobs.list()?.iter().any(|j| j.session == a.name && j.kind == JobKind::Compress && is_active(&j.state)) {
        return Err(CommandError::AudioBusy(a.name));
    }
    let claim = state.exports.claim(&a.name)?;

    let mut picker = app.dialog().file().set_title("Export into folder");
    if let Some(window) = app.get_webview_window("main") {
        picker = picker.set_parent(&window);
    }
    let Some(picked) = picker.blocking_pick_folder() else { return Ok(cancelled) };
    let parent = picked.into_path().map_err(|e| CommandError::Task(e.to_string()))?;
    if claim.cancel.load(Ordering::Relaxed) {
        return Ok(cancelled);
    }
    state.exports.set_writing();

    let options = options(&a);
    let last = RefCell::new(None);
    let progress = |stage: &str, fraction: f32| {
        let step = Some((stage.to_string(), (fraction * 100.0) as u32));
        if *last.borrow() != step {
            *last.borrow_mut() = step;
            let payload = ExportProgressDto { name: a.name.clone(), stage: stage.to_string(), fraction: f64::from(fraction.clamp(0.0, 1.0)) };
            emit_validated(app, EVENT_EXPORT, &payload);
        }
    };
    if options.mix != Formats::default() {
        progress("Balancing", 0.0);
        if let Some(settings) = balance::ensure_default(&dir)? {
            emit_validated(app, EVENT_MIX, &MixChangedDto { name: a.name.clone(), mix: dto::mix_to_dto(&settings) });
        }
    }
    match export::export_session(&dir, &parent, &options, &state.config.compression, &progress, &claim.cancel) {
        Ok(folder) => Ok(ExportResultDto { path: Some(folder.to_string_lossy().into_owned()) }),
        Err(ExportError::Cancelled) => Ok(cancelled),
        Err(e) => Err(e.into()),
    }
}

#[tauri::command]
pub async fn export_session(args: Value, app: AppHandle) -> Result<Value, Value> {
    let joined = tauri::async_runtime::spawn_blocking(move || {
        let run = || -> Result<Value, CommandError> { Ok(to_value(&run(&app, from_value(args)?)?)?) };
        run().map_err(fail)
    })
    .await;
    joined.unwrap_or_else(|e| Err(fail(CommandError::Task(e.to_string()))))
}

#[tauri::command]
pub fn cancel_export(args: Value, state: State<'_, AppState>) -> Result<Value, Value> {
    handle(args, |_: NoArgs| {
        state.exports.cancel();
        Ok(Empty {})
    })
}
