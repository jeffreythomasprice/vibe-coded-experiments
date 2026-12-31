mod card_view;
mod colors;
// Browser-only for now; a desktop build will need its own way to start and to load files.
#[cfg(target_arch = "wasm32")]
pub mod app;
pub mod gfx;
mod items_view;
mod layout;
#[cfg(target_arch = "wasm32")]
pub mod loader;
mod log_view;
pub mod map;
mod map_view;
mod minimap;
mod options_view;
mod panel_view;
mod pointer_arrow;
mod room_card_view;
mod room_view;
mod saves;
mod scene;
mod scenes;
mod select;
mod sheet_view;
pub mod stage;
mod ui;

/// The haunt `?haunt=N` asked to start with, set by the page (zero for none).
static DEBUG_HAUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn set_debug_haunt(number: Option<u32>) {
    DEBUG_HAUNT.store(number.unwrap_or(0), std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn debug_haunt() -> Option<u32> {
    Some(DEBUG_HAUNT.load(std::sync::atomic::Ordering::Relaxed)).filter(|&number| number > 0)
}
