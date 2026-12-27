use audio_recorder_core::{export::ExportOptions, library};
use audio_recorder_schema::{
    from_value,
    ipc::{EnqueueExportResult, ExportFormats, ExportSessionArgs},
    jobs::{self, ExportRequest},
    to_value,
};
use serde_json::Value;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

use crate::{
    AppState,
    commands::{CommandError, fail},
    dto,
};

fn formats(f: &ExportFormats) -> jobs::ExportFormats {
    jobs::ExportFormats { compressed: f.compressed, lossless: f.lossless }
}

fn request(a: &ExportSessionArgs, destination: String) -> ExportRequest {
    ExportRequest {
        destination,
        mix: formats(&a.mix),
        tracks: formats(&a.tracks),
        transcripts: jobs::ExportTranscripts {
            cleaned: a.transcripts.cleaned,
            original: a.transcripts.original,
            live: a.transcripts.live,
        },
        tags: jobs::ExportTags { timestamps: a.tags.timestamps, source: a.tags.source, speaker: a.tags.speaker },
        summary: a.summary,
    }
}

fn run(app: &AppHandle, a: ExportSessionArgs) -> Result<EnqueueExportResult, CommandError> {
    let state = app.state::<AppState>();
    library::session_dir(&state.config.sessions_dir, &a.name)?;
    if state.recorder.session_status()?.is_some_and(|s| dto::session_name(&s.dir) == a.name) {
        return Err(CommandError::SessionActive(a.name));
    }
    ExportOptions::from(&request(&a, String::new())).check_selection()?;

    let mut picker = app.dialog().file().set_title("Export into folder");
    if let Some(window) = app.get_webview_window("main") {
        picker = picker.set_parent(&window);
    }
    let Some(picked) = picker.blocking_pick_folder() else { return Ok(EnqueueExportResult { job: None }) };
    let destination = picked.into_path().map_err(|e| CommandError::Task(e.to_string()))?;
    let destination = destination.into_os_string().into_string().map_err(|path| CommandError::FolderName(path.into()))?;

    let job = state.jobs.enqueue_export(&a.name, request(&a, destination))?;
    crate::kick_worker(app);
    Ok(EnqueueExportResult { job: Some(dto::job(&job)) })
}

#[tauri::command]
pub async fn enqueue_export(args: Value, app: AppHandle) -> Result<Value, Value> {
    let joined = tauri::async_runtime::spawn_blocking(move || {
        let run = || -> Result<Value, CommandError> { Ok(to_value(&run(&app, from_value(args)?)?)?) };
        run().map_err(fail)
    })
    .await;
    joined.unwrap_or_else(|e| Err(fail(CommandError::Task(e.to_string()))))
}
