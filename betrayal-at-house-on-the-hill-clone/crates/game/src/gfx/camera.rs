use glam::Vec2;

/// Looks at `center` with `zoom` device pixels per world pixel.
#[derive(Debug, Clone, Copy)]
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
}
