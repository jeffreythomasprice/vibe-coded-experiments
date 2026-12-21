//! A 2D camera with zoom and pan.
//!
//! "World" positions are in world pixels, "screen" positions in device pixels from the top
//! left of the viewport. Both have y pointing down.

mod controller;

use glam::Vec2;

pub use controller::CameraController;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub min: Vec2,
    pub max: Vec2,
}

impl Rect {
    pub fn size(&self) -> Vec2 {
        self.max - self.min
    }

    pub fn center(&self) -> Vec2 {
        (self.min + self.max) / 2.0
    }
}

/// Looks at `center` with `zoom` device pixels per world pixel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    pub center: Vec2,
    pub zoom: f32,
}

impl Camera {
    /// Shows all of a `content`-sized area starting at the origin. Zooms in by whole
    /// numbers only, which keeps pixel art crisp.
    pub fn fit(content: Vec2, viewport: Vec2) -> Self {
        let zoom = (viewport / content).min_element();
        let zoom = if zoom >= 1.0 { zoom.floor() } else { zoom };
        Self {
            center: content / 2.0,
            zoom: zoom.max(f32::EPSILON),
        }
    }

    /// The world position of the viewport's top left, on a device pixel boundary.
    pub fn top_left(&self, viewport: Vec2) -> Vec2 {
        let top_left = self.center - viewport / (2.0 * self.zoom);
        (top_left * self.zoom).round() / self.zoom
    }

    pub fn screen_to_world(&self, screen: Vec2, viewport: Vec2) -> Vec2 {
        self.top_left(viewport) + screen / self.zoom
    }

    pub fn world_to_screen(&self, world: Vec2, viewport: Vec2) -> Vec2 {
        (world - self.top_left(viewport)) * self.zoom
    }
}

#[cfg(test)]
mod tests {
    use glam::vec2;

    use super::*;

    #[test]
    fn zooms_by_whole_numbers_when_enlarging() {
        assert_eq!(
            Camera::fit(vec2(100.0, 100.0), vec2(350.0, 900.0)).zoom,
            3.0
        );
        assert_eq!(Camera::fit(vec2(100.0, 100.0), vec2(50.0, 900.0)).zoom, 0.5);
    }

    #[test]
    fn screen_and_world_round_trip() {
        let camera = Camera {
            center: vec2(13.3, -7.7),
            zoom: 1.7,
        };
        let viewport = vec2(801.0, 599.0);
        let screen = vec2(123.0, 456.0);
        let back = camera.world_to_screen(camera.screen_to_world(screen, viewport), viewport);
        assert!(back.abs_diff_eq(screen, 1e-3), "{back}");
    }
}
