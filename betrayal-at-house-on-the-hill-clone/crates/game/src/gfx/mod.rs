//! 2D graphics: atlases, a per-frame draw list and the wgpu renderer.
//!
//! World units are pixels, with y pointing down. Colors are sRGB and are blended as such.

mod atlas;
mod camera;
mod draw;
#[cfg(target_arch = "wasm32")]
mod renderer;

#[cfg(test)]
pub(crate) use self::atlas::tests::bundle as test_bundle;
pub use self::atlas::{FontId, SpriteId, SpriteInfo, SpriteTable};
pub use self::camera::Camera;
pub use self::draw::{Color, DrawList, Quad, Sprite, TILE, WHITE};
#[cfg(target_arch = "wasm32")]
pub use self::renderer::{LoadedBundle, Renderer, RendererError};
