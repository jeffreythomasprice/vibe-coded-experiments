// Browser-only for now; a desktop build will need its own way to start and to load files.
#[cfg(target_arch = "wasm32")]
pub mod app;
pub mod demo;
pub mod gfx;
#[cfg(target_arch = "wasm32")]
pub mod loader;
mod room_view;
