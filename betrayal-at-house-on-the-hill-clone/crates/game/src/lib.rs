mod card_view;
mod colors;
// Browser-only for now; a desktop build will need its own way to start and to load files.
#[cfg(target_arch = "wasm32")]
pub mod app;
pub mod demo;
pub mod gfx;
mod layout;
#[cfg(target_arch = "wasm32")]
pub mod loader;
pub mod map;
mod map_view;
mod minimap;
mod panel_view;
mod room_card_view;
mod room_view;
mod select;
mod sheet_view;
mod ui;
