use audio_recorder_schema::ipc::{
    AudioState, AudioVersion, Empty, EnqueueCleanupArgs, EnqueueCompressionArgs, EnqueueSummaryArgs, EnqueueTranscriptionArgs, JobDto, JobDtoKind, JobIdArgs,
    SessionSummaryDto,
};
use leptos::prelude::*;

use crate::{
    fmt,
    store::{Confirm, ConfirmAction, Store, job_active, refresh_jobs, run},
};

fn item(open: RwSignal<bool>, label: String, danger: bool, on_select: impl Fn() + 'static) -> AnyView {
    view! {
        <button
            class="menu-item"
            class:danger=danger
            role="menuitem"
            on:click=move |_| {
                open.set(false);
                on_select();
            }
        >
            {label}
        </button>
    }
    .into_any()
}

fn confirm(store: Store, title: &str, body: String, confirm_label: &str, action: ConfirmAction) {
    store.confirm.set(Some(Confirm { title: title.into(), body, confirm_label: confirm_label.into(), action }));
}

fn entries(store: Store, s: &SessionSummaryDto, open: RwSignal<bool>) -> Vec<AnyView> {
    let jobs = store.jobs.get();
    let active = |kind: JobDtoKind| jobs.iter().find(|j| j.kind == kind && j.session == s.name && job_active(j)).map(|j| j.id.clone());
    let transcribe = active(JobDtoKind::Transcribe);
    let summarize = active(JobDtoKind::Summarize);
    let compress = active(JobDtoKind::Compress);
    let clean = active(JobDtoKind::Clean);
    let audio_busy = transcribe.is_some() || compress.is_some() || active(JobDtoKind::Export).is_some();
    let readable = s.error.is_none();
    let mut items = Vec::new();

    if readable && transcribe.is_none() {
        let name = s.name.clone();
        items.push(if s.has_transcript {
            item(open, "Retranscribe".into(), false, move || {
                confirm(
                    store,
                    "Replace transcript?",
                    "The current transcript will be deleted and replaced by a new one. This cannot be undone.".into(),
                    "Replace",
                    ConfirmAction::Retranscribe(name.clone()),
                )
            })
        } else {
            item(open, "Transcribe".into(), false, move || {
                let args = EnqueueTranscriptionArgs { name: name.clone(), replace: false };
                run(store, "enqueue_transcription", args, move |_: JobDto| refresh_jobs(store));
            })
        });
    }

    if readable && s.has_transcript && clean.is_none() {
        let name = s.name.clone();
        items.push(if s.has_cleanup {
            item(open, "Redo cleanup".into(), false, move || {
                confirm(
                    store,
                    "Redo cleanup?",
                    "The current corrections will be replaced by new ones. The original transcript is kept.".into(),
                    "Replace",
                    ConfirmAction::Reclean(name.clone()),
                )
            })
        } else {
            item(open, "Clean up transcript".into(), false, move || {
                let args = EnqueueCleanupArgs { name: name.clone(), replace: false };
                run(store, "enqueue_cleanup", args, move |_: JobDto| refresh_jobs(store));
            })
        });
    }

    if readable && s.has_transcript && summarize.is_none() {
        let name = s.name.clone();
        items.push(if s.has_summary {
            item(open, "Re-summarize".into(), false, move || {
                confirm(
                    store,
                    "Replace summary?",
                    "The current summary will be deleted and replaced by a new one. This cannot be undone.".into(),
                    "Replace",
                    ConfirmAction::Resummarize(name.clone()),
                )
            })
        } else {
            item(open, "Summarize".into(), false, move || {
                let args = EnqueueSummaryArgs { name: name.clone(), replace: false };
                run(store, "enqueue_summary", args, move |_: JobDto| refresh_jobs(store));
            })
        });
    }

    if readable && s.audio.state == AudioState::Lossless && compress.is_none() {
        let name = s.name.clone();
        items.push(item(open, "Compress audio".into(), false, move || {
            run(store, "enqueue_compression", EnqueueCompressionArgs { name: name.clone() }, move |_: JobDto| refresh_jobs(store));
        }));
    }

    let cancellable = [
        (transcribe, "Cancel transcription"),
        (clean, "Cancel cleanup"),
        (summarize, "Cancel summary"),
        (compress, "Cancel compression"),
    ];
    let exports = jobs
        .iter()
        .filter(|j| j.kind == JobDtoKind::Export && j.session == s.name && job_active(j))
        .map(|j| (Some(j.id.clone()), "Cancel export"));
    for (id, label) in cancellable.into_iter().chain(exports) {
        if let Some(id) = id {
            items.push(item(open, label.into(), false, move || {
                run(store, "cancel_job", JobIdArgs { id: id.clone() }, move |_: Empty| refresh_jobs(store));
            }));
        }
    }

    if readable {
        let session = s.clone();
        items.push(item(open, "Export\u{2026}".into(), false, move || {
            store.export.set(Some(session.clone()));
        }));
    }

    if !items.is_empty() {
        items.push(view! { <div class="menu-separator" role="separator"></div> }.into_any());
    }

    if readable && s.audio.state == AudioState::Both && !audio_busy {
        for (version, label, bytes, what, kept) in [
            (
                AudioVersion::Lossless,
                "Delete FLAC",
                s.audio.lossless_bytes,
                "The FLAC tracks",
                "The compressed copy is kept, so the original audio quality is permanently lost.",
            ),
            (
                AudioVersion::Compressed,
                "Delete compressed",
                s.audio.compressed_bytes,
                "The compressed copy of the tracks",
                "The FLAC tracks are kept.",
            ),
        ] {
            let name = s.name.clone();
            items.push(item(open, format!("{label} ({})", fmt::size(bytes)), true, move || {
                confirm(
                    store,
                    &format!("{label}?"),
                    format!("{what} ({}) will be permanently deleted. {kept}", fmt::size(bytes)),
                    "Delete",
                    ConfirmAction::DeleteAudio(name.clone(), version),
                )
            }));
        }
    }

    let session = s.clone();
    items.push(item(open, "Delete session".into(), true, move || {
        let body = format!(
            "{} ({}, {}) will be permanently deleted along with all of its tracks. This cannot be undone.",
            fmt::local_time(&session.started_at),
            fmt::clock(session.duration_ms),
            fmt::size(session.bytes),
        );
        confirm(store, "Delete session?", body, "Delete", ConfirmAction::DeleteSession(session.name.clone()))
    }));

    items
}

#[component]
pub fn SessionActions(store: Store, summary: SessionSummaryDto) -> impl IntoView {
    let open = RwSignal::new(false);
    let recording = summary.recording;
    view! {
        <div
            class="menu"
            on:keydown=move |ev| {
                if ev.key() == "Escape" {
                    open.set(false);
                }
            }
        >
            <button
                class="btn small"
                aria-haspopup="true"
                aria-expanded=move || open.get().to_string()
                disabled=recording
                on:click=move |_| open.update(|o| *o = !*o)
            >
                "Actions ▾"
            </button>
            {move || {
                open.get()
                    .then(|| {
                        view! {
                            <div class="menu-backdrop" on:click=move |_| open.set(false)></div>
                            <div class="menu-popup align-right" role="menu">{entries(store, &summary, open)}</div>
                        }
                    })
            }}
        </div>
    }
}
