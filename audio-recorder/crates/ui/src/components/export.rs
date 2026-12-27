use audio_recorder_schema::ipc::{
    AudioState, Empty, ExportFormats, ExportResultDto, ExportSessionArgs, ExportTags, ExportTranscripts, NoArgs, SessionSummaryDto,
};
use leptos::{html, prelude::*, task::spawn_local};

use crate::{
    ipc,
    store::{Store, run},
};

#[derive(Clone, PartialEq)]
enum Phase {
    Options,
    Exporting,
    Done(String),
}

fn check(label: &'static str, flag: RwSignal<bool>) -> AnyView {
    view! {
        <label>
            <input type="checkbox" prop:checked=move || flag.get() on:change=move |ev| flag.set(event_target_checked(&ev)) />
            {label}
        </label>
    }
    .into_any()
}

fn note(text: &'static str) -> AnyView {
    view! { <p class="note">{text}</p> }.into_any()
}

fn check_or_note(available: bool, label: &'static str, flag: RwSignal<bool>, missing: &'static str) -> AnyView {
    if available { check(label, flag) } else { note(missing) }
}

#[component]
pub fn ExportHost(store: Store) -> impl IntoView {
    move || store.export.get().map(|s| view! { <ExportDialog store=store session=s /> })
}

#[component]
fn ExportDialog(store: Store, session: SessionSummaryDto) -> impl IntoView {
    let has_audio = session.audio.state != AudioState::None;
    let has_lossless = session.audio.lossless_bytes > 0;
    let has_compressed = session.audio.compressed_bytes > 0;
    let has_cleaned = session.has_cleanup;
    let has_original = session.has_transcript;
    let has_live = session.has_live_transcript;
    let has_summary = session.has_summary;
    let has_text = has_original || has_live;

    let mix_compressed = RwSignal::new(has_audio);
    let mix_lossless = RwSignal::new(false);
    let tracks_compressed = RwSignal::new(false);
    let tracks_lossless = RwSignal::new(false);
    let cleaned = RwSignal::new(has_cleaned);
    let original = RwSignal::new(!has_cleaned && has_original);
    let live = RwSignal::new(!has_original && has_live);
    let time = RwSignal::new(true);
    let source = RwSignal::new(false);
    let speaker = RwSignal::new(true);
    let summary = RwSignal::new(has_summary);

    let phase = RwSignal::new(Phase::Options);
    let error: RwSignal<Option<String>> = RwSignal::new(None);
    let cancelling = RwSignal::new(false);

    let no_text = move || !(cleaned.get() || original.get() || live.get());
    let nothing = move || {
        !(mix_compressed.get() || mix_lossless.get() || tracks_compressed.get() || tracks_lossless.get() || summary.get()) && no_text()
    };
    let close = move || store.export.set(None);

    let name = StoredValue::new(session.name.clone());
    let start = move |_| {
        let args = ExportSessionArgs {
            name: name.get_value(),
            mix: ExportFormats { compressed: mix_compressed.get_untracked(), lossless: mix_lossless.get_untracked() },
            tracks: ExportFormats { compressed: tracks_compressed.get_untracked(), lossless: tracks_lossless.get_untracked() },
            transcripts: ExportTranscripts {
                cleaned: cleaned.get_untracked(),
                original: original.get_untracked(),
                live: live.get_untracked(),
            },
            tags: ExportTags { timestamps: time.get_untracked(), source: source.get_untracked(), speaker: speaker.get_untracked() },
            summary: summary.get_untracked(),
        };
        error.set(None);
        cancelling.set(false);
        store.export_progress.set(None);
        phase.set(Phase::Exporting);
        spawn_local(async move {
            match ipc::call::<ExportSessionArgs, ExportResultDto>("export_session", &args).await {
                Ok(ExportResultDto { path: Some(path) }) => phase.set(Phase::Done(path)),
                Ok(ExportResultDto { path: None }) => phase.set(Phase::Options),
                Err(e) => {
                    error.set(Some(format!("Export failed: {e}")));
                    phase.set(Phase::Options);
                }
            }
        });
    };
    let cancel_export = move |_| {
        cancelling.set(true);
        run(store, "cancel_export", NoArgs::default(), |_: Empty| {});
    };

    let dialog = NodeRef::<html::Div>::new();
    Effect::new(move |_| {
        phase.track();
        if let Some(el) = dialog.get() {
            let _ = el.focus();
        }
    });
    let dismiss = move || {
        if phase.get_untracked() != Phase::Exporting {
            close();
        }
    };

    let audio = if has_audio {
        view! {
            <fieldset>
                <legend>"Mixed audio (one file)"</legend>
                <div class="row">
                    {check("Compressed (Opus)", mix_compressed)}
                    {check_or_note(has_lossless, "Uncompressed (FLAC)", mix_lossless, "No uncompressed audio.")}
                </div>
            </fieldset>
            <fieldset>
                <legend>"Separate tracks"</legend>
                <div class="row">
                    {check_or_note(has_compressed, "Compressed (Opus)", tracks_compressed, "No compressed tracks.")}
                    {check_or_note(has_lossless, "Uncompressed (FLAC)", tracks_lossless, "No uncompressed tracks.")}
                </div>
            </fieldset>
        }
        .into_any()
    } else {
        view! {
            <fieldset>
                <legend>"Audio"</legend>
                {note("This session has no audio.")}
            </fieldset>
        }
        .into_any()
    };

    let transcripts = if has_text {
        view! {
            <fieldset>
                <legend>"Transcript"</legend>
                {check_or_note(has_cleaned, "Cleaned up", cleaned, "No cleaned-up transcript.")}
                {check_or_note(has_original, "Original", original, "No final transcript.")}
                {check_or_note(has_live, "Live draft", live, "No live draft.")}
            </fieldset>
            <fieldset disabled=no_text>
                <legend>"Include on each line"</legend>
                <div class="row">{check("Time", time)} {check("Source", source)} {check("Speaker", speaker)}</div>
            </fieldset>
        }
        .into_any()
    } else {
        view! {
            <fieldset>
                <legend>"Transcript"</legend>
                {note("This session has no transcript.")}
            </fieldset>
        }
        .into_any()
    };

    let options = view! {
        <div class:hidden=move || phase.get() != Phase::Options>
            {audio}
            {transcripts}
            <fieldset>
                <legend>"Summary"</legend>
                {check_or_note(has_summary, "Include summary", summary, "This session has no summary.")}
            </fieldset>
            {move || error.get().map(|e| view! { <p class="summary-error" role="alert">{e}</p> })}
            <div class="dialog-actions">
                <button class="btn" on:click=move |_| close()>"Cancel"</button>
                <button class="btn" disabled=nothing on:click=start>"Export\u{2026}"</button>
            </div>
        </div>
    };

    let status = move || match phase.get() {
        Phase::Options => None,
        Phase::Exporting => {
            let progress = store.export_progress.get().filter(|p| p.name == name.get_value());
            let percent = progress.as_ref().map_or(0, |p| (p.fraction * 100.0).round() as u32);
            let stage = match &progress {
                _ if cancelling.get() => "Cancelling".to_string(),
                Some(p) => format!("{} · {percent}%", p.stage),
                None => "Choose a folder to export into".to_string(),
            };
            Some(
                view! {
                    <p>{stage}</p>
                    <div class="meter wide" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow=percent>
                        <div class="meter-fill" style:width=format!("{percent}%")></div>
                    </div>
                    <div class="dialog-actions">
                        <button class="btn" disabled=move || cancelling.get() on:click=cancel_export>"Cancel"</button>
                    </div>
                }
                .into_any(),
            )
        }
        Phase::Done(path) => Some(
            view! {
                <p>"Exported to"</p>
                <p class="path">{path}</p>
                <div class="dialog-actions">
                    <button class="btn" on:click=move |_| close()>"Close"</button>
                </div>
            }
            .into_any(),
        ),
    };

    view! {
        <div class="overlay" on:click=move |_| dismiss()>
            <div
                class="dialog export"
                role="dialog"
                aria-modal="true"
                aria-labelledby="export-title"
                tabindex="-1"
                node_ref=dialog
                on:click=|ev| ev.stop_propagation()
                on:keydown=move |ev| {
                    if ev.key() == "Escape" {
                        dismiss();
                    }
                }
            >
                <h2 id="export-title">"Export session"</h2>
                {options}
                {status}
            </div>
        </div>
    }
}
