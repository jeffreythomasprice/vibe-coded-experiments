//! Where the minimap sits and how it relates to the world, so that drawing it and
//! clicking on it agree.

use camera::{Camera, Rect};
use glam::{Vec2, vec2};

use crate::map_view::ui_scale;

/// The most of the window it takes, along each axis.
const SHARE: f32 = 0.3;
const MAX_WIDTH: f32 = 320.0;
/// How far the minimap's backing reaches past it.
pub(crate) const MINIMAP_PAD: f32 = 4.0;
/// Space to the right of it and above it.
const RIGHT: f32 = 8.0;
const TOP: f32 = 8.0;

/// A small picture of the whole content, in the top right corner.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Minimap {
    /// In UI units.
    pub rect: Rect,
    content: Rect,
    /// UI units per world pixel.
    per_world: f32,
    /// Device pixels per UI unit.
    ui: f32,
}

impl Minimap {
    pub fn new(content: Rect, viewport: Vec2) -> Self {
        let ui = ui_scale(viewport);
        let window = viewport / ui;
        let room = vec2((window.x * SHARE).min(MAX_WIDTH), window.y * SHARE);
        let per_world = (room / content.size()).min_element();
        let size = content.size() * per_world;
        let min = vec2(window.x - RIGHT - size.x, TOP);
        Self {
            rect: Rect {
                min,
                max: min + size,
            },
            content,
            per_world,
            ui,
        }
    }

    /// Where a world point is on the minimap, in UI units.
    pub fn to_map(self, world: Vec2) -> Vec2 {
        self.rect.min + (world - self.content.min) * self.per_world
    }

    /// Whether a point in device pixels is on the minimap.
    pub fn contains(self, cursor: Vec2) -> bool {
        let at = cursor / self.ui;
        at.cmpge(self.rect.min).all() && at.cmple(self.rect.max).all()
    }

    /// The world point shown at a point in device pixels.
    pub fn world_at(self, cursor: Vec2) -> Vec2 {
        self.content.min + (cursor / self.ui - self.rect.min) / self.per_world
    }

    /// The part of the minimap that `camera` is looking at.
    pub fn view(self, camera: Camera, viewport: Vec2) -> Rect {
        let top_left = camera.top_left(viewport);
        let clip = |world| self.to_map(world).clamp(self.rect.min, self.rect.max);
        Rect {
            min: clip(top_left),
            max: clip(top_left + viewport / camera.zoom),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEWPORT: Vec2 = vec2(1600.0, 900.0);

    fn minimap() -> Minimap {
        Minimap::new(
            Rect {
                min: vec2(-500.0, -300.0),
                max: vec2(9500.0, 2700.0),
            },
            VIEWPORT,
        )
    }

    #[test]
    fn fits_in_the_corner() {
        let rect = minimap().rect;
        assert!(rect.min.abs_diff_eq(vec2(552.0, 8.0), 1e-3));
        assert!(rect.max.abs_diff_eq(vec2(792.0, 80.0), 1e-3));
        assert!(rect.size().abs_diff_eq(vec2(240.0, 72.0), 1e-3));
    }

    #[test]
    fn world_and_minimap_round_trip() {
        let map = minimap();
        let world = vec2(1234.0, 567.0);
        let cursor = map.to_map(world) * ui_scale(VIEWPORT);
        assert!(map.contains(cursor));
        assert!(map.world_at(cursor).abs_diff_eq(world, 0.1));
        assert!(!map.contains(Vec2::ZERO));
    }
}
