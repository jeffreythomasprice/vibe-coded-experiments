// Browser-only for now; a desktop build will need its own way to start the renderer.
#[cfg(target_arch = "wasm32")]
pub mod app;
pub mod renderer;
