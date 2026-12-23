//! Moving a [`Camera`] over some content, within limits.

use glam::Vec2;

use crate::{Camera, Rect};

/// The most device pixels per world pixel.
const MAX_ZOOM: f32 = 4.0;
/// How far out one may zoom, as a part of the zoom at which all the content fits.
const MIN_ZOOM_OF_FIT: f32 = 0.5;
/// Device pixels per second when panning steadily.
const PAN_SPEED: f32 = 900.0;

/// A camera that stays over its content at a sensible size.
#[derive(Debug, Clone, Copy)]
pub struct CameraController {
    camera: Camera,
    content: Rect,
    /// Where the view is gliding to, and how fast in world pixels a second.
    glide: Option<(Vec2, f32)>,
}

impl CameraController {
    /// Call [`Self::fit`] once the viewport is known.
    pub fn new(content: Rect) -> Self {
        Self {
            camera: Camera {
                center: content.center(),
                zoom: 1.0,
            },
            content,
            glide: None,
        }
    }

    pub fn camera(&self) -> Camera {
        self.camera
    }

    /// Changes what there is to look at, leaving the view alone until [`Self::clamp`].
    pub fn set_content(&mut self, content: Rect) {
        self.content = content;
    }

    /// Shows all of the content.
    pub fn fit(&mut self, viewport: Vec2) {
        self.camera = Camera::fit(self.content.size(), viewport);
        self.camera.center = self.content.center();
        self.clamp(viewport);
    }

    /// The smallest and largest zoom allowed.
    pub fn zoom_limits(&self, viewport: Vec2) -> (f32, f32) {
        let fit = (viewport / self.content.size()).min_element();
        let min = (fit * MIN_ZOOM_OF_FIT).clamp(f32::EPSILON, MAX_ZOOM);
        (min, MAX_ZOOM)
    }

    /// Multiplies the zoom by `factor`, keeping the world point at the screen position
    /// `anchor` where it is, as far as the pan limits allow.
    pub fn zoom_by(&mut self, factor: f32, anchor: Vec2, viewport: Vec2) {
        self.glide = None;
        let held = self.camera.screen_to_world(anchor, viewport);
        let (min, max) = self.zoom_limits(viewport);
        self.camera.zoom = (self.camera.zoom * factor).clamp(min, max);
        self.camera.center = held + (viewport / 2.0 - anchor) / self.camera.zoom;
        self.clamp(viewport);
    }

    /// Moves the content with a pointer that moved by `delta` device pixels.
    pub fn drag(&mut self, delta: Vec2, viewport: Vec2) {
        self.glide = None;
        self.camera.center -= delta / self.camera.zoom;
        self.clamp(viewport);
    }

    /// Moves the view towards `direction` for `dt` seconds.
    pub fn pan(&mut self, direction: Vec2, dt: f32, viewport: Vec2) {
        if direction != Vec2::ZERO {
            self.glide = None;
        }
        let step = direction.normalize_or_zero() * PAN_SPEED * dt;
        self.camera.center += step / self.camera.zoom;
        self.clamp(viewport);
    }

    /// Looks at `world`, or as near to it as the limits allow.
    pub fn center_on(&mut self, world: Vec2, viewport: Vec2) {
        self.glide = None;
        self.camera.center = world;
        self.clamp(viewport);
    }

    /// Starts moving the view to `world` at `speed` world pixels a second, which
    /// [`Self::update`] carries on. Any move by hand or jump to somewhere else ends it.
    pub fn glide_to(&mut self, world: Vec2, speed: f32) {
        self.glide = Some((world, speed));
    }

    /// Whether the view is still on its way somewhere.
    pub fn gliding(&self) -> bool {
        self.glide.is_some()
    }

    /// Carries a glide on for `dt` seconds. It ends on arrival, or where the limits stop
    /// the view short of its goal.
    pub fn update(&mut self, dt: f32, viewport: Vec2) {
        let Some((goal, speed)) = self.glide else {
            return;
        };
        let before = self.camera.center;
        let left = goal - before;
        let step = speed * dt;
        if left.length() <= step {
            self.camera.center = goal;
            self.glide = None;
        } else {
            self.camera.center = before + left.normalize_or_zero() * step;
        }
        self.clamp(viewport);
        if step > 0.0 && self.camera.center.abs_diff_eq(before, 1e-3) {
            self.glide = None;
        }
    }

    /// Brings the zoom and position back within their limits: the view stays inside the
    /// content, or, along an axis where it is the larger of the two, the content stays
    /// inside the view.
    pub fn clamp(&mut self, viewport: Vec2) {
        let (min, max) = self.zoom_limits(viewport);
        self.camera.zoom = self.camera.zoom.clamp(min, max);
        let half = viewport / (2.0 * self.camera.zoom);
        let near = self.content.min + half;
        let far = self.content.max - half;
        self.camera.center = self.camera.center.max(near.min(far)).min(near.max(far));
    }
}

#[cfg(test)]
mod tests {
    use glam::vec2;

    use super::*;

    const VIEWPORT: Vec2 = vec2(800.0, 600.0);

    fn rect(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect {
            min: vec2(x0, y0),
            max: vec2(x1, y1),
        }
    }

    fn controller() -> CameraController {
        let mut controller = CameraController::new(rect(0.0, 0.0, 1600.0, 1200.0));
        controller.fit(VIEWPORT);
        controller
    }

    /// The world rectangle on screen.
    fn view(controller: &CameraController) -> Rect {
        let camera = controller.camera();
        Rect {
            min: camera.screen_to_world(Vec2::ZERO, VIEWPORT),
            max: camera.screen_to_world(VIEWPORT, VIEWPORT),
        }
    }

    #[test]
    fn fit_shows_everything() {
        let camera = controller().camera();
        assert_eq!(camera.zoom, 0.5);
        assert_eq!(camera.center, vec2(800.0, 600.0));
    }

    #[test]
    fn zooming_keeps_the_anchor_still() {
        let mut controller = controller();
        let anchor = vec2(200.0, 150.0);
        let before = controller.camera().screen_to_world(anchor, VIEWPORT);
        controller.zoom_by(2.0, anchor, VIEWPORT);
        let after = controller.camera().screen_to_world(anchor, VIEWPORT);
        assert_eq!(controller.camera().zoom, 1.0);
        assert!(after.abs_diff_eq(before, 1.0), "{before} {after}");
    }

    #[test]
    fn zoom_has_limits() {
        let mut controller = controller();
        controller.zoom_by(1000.0, VIEWPORT / 2.0, VIEWPORT);
        assert_eq!(controller.camera().zoom, MAX_ZOOM);
        controller.zoom_by(0.0001, VIEWPORT / 2.0, VIEWPORT);
        assert_eq!(controller.camera().zoom, 0.25);
    }

    #[test]
    fn zoomed_in_the_view_stays_inside_the_content() {
        let mut controller = controller();
        controller.zoom_by(4.0, VIEWPORT / 2.0, VIEWPORT);
        for direction in [vec2(1.0, 1.0), vec2(-1.0, -1.0)] {
            controller.pan(direction, 1000.0, VIEWPORT);
            let view = view(&controller);
            assert!(view.min.cmpge(Vec2::splat(-1.0)).all(), "{view:?}");
            assert!(view.max.cmple(vec2(1601.0, 1201.0)).all(), "{view:?}");
        }
    }

    #[test]
    fn centering_near_an_edge_stops_short() {
        let mut controller = controller();
        controller.zoom_by(4.0, VIEWPORT / 2.0, VIEWPORT);
        controller.center_on(vec2(700.0, 500.0), VIEWPORT);
        assert_eq!(controller.camera().center, vec2(700.0, 500.0));
        controller.center_on(vec2(1600.0, 0.0), VIEWPORT);
        // Half of the 400 by 300 view in from each edge.
        assert_eq!(controller.camera().center, vec2(1400.0, 150.0));
    }

    #[test]
    fn small_content_stays_wholly_in_view() {
        let mut controller = controller();
        controller.zoom_by(0.5, VIEWPORT / 2.0, VIEWPORT);
        for direction in [vec2(1.0, 1.0), vec2(-1.0, -1.0)] {
            controller.pan(direction, 1000.0, VIEWPORT);
            let view = view(&controller);
            assert!(view.min.cmple(Vec2::splat(1.0)).all(), "{view:?}");
            assert!(view.max.cmpge(vec2(1599.0, 1199.0)).all(), "{view:?}");
        }
    }

    #[test]
    fn empty_space_within_the_content_can_be_looked_at() {
        // Nothing need be there: the content is one rectangle.
        let mut controller = CameraController::new(rect(0.0, 0.0, 9000.0, 2000.0));
        controller.fit(VIEWPORT);
        controller.zoom_by(1000.0, VIEWPORT / 2.0, VIEWPORT);
        controller.center_on(vec2(4500.0, 1000.0), VIEWPORT);
        assert_eq!(controller.camera().center, vec2(4500.0, 1000.0));
    }

    #[test]
    fn dragging_moves_the_content_with_the_pointer() {
        let mut controller = controller();
        controller.zoom_by(2.0, VIEWPORT / 2.0, VIEWPORT);
        let before = controller.camera().world_to_screen(Vec2::ZERO, VIEWPORT);
        controller.drag(vec2(30.0, -20.0), VIEWPORT);
        let after = controller.camera().world_to_screen(Vec2::ZERO, VIEWPORT);
        assert!((after - before).abs_diff_eq(vec2(30.0, -20.0), 1.0));
    }

    #[test]
    fn gliding_arrives_without_overshooting() {
        let mut controller = controller();
        controller.zoom_by(4.0, VIEWPORT / 2.0, VIEWPORT);
        controller.center_on(vec2(500.0, 500.0), VIEWPORT);
        controller.glide_to(vec2(700.0, 500.0), 100.0);
        controller.update(1.0, VIEWPORT);
        assert_eq!(controller.camera().center, vec2(600.0, 500.0));
        assert!(controller.gliding());
        controller.update(5.0, VIEWPORT);
        assert_eq!(controller.camera().center, vec2(700.0, 500.0));
        assert!(!controller.gliding());
    }

    #[test]
    fn a_glide_stops_where_the_limits_do() {
        let mut controller = controller();
        controller.zoom_by(4.0, VIEWPORT / 2.0, VIEWPORT);
        controller.center_on(vec2(1300.0, 500.0), VIEWPORT);
        controller.glide_to(vec2(1600.0, 500.0), 100.0);
        for _ in 0..10 {
            controller.update(1.0, VIEWPORT);
        }
        // Half of the 400 by 300 view in from the edge.
        assert_eq!(controller.camera().center, vec2(1400.0, 500.0));
        assert!(!controller.gliding());
    }

    #[test]
    fn taking_hold_ends_a_glide() {
        for hold in 0..3 {
            let mut controller = controller();
            controller.zoom_by(4.0, VIEWPORT / 2.0, VIEWPORT);
            controller.glide_to(vec2(1000.0, 900.0), 100.0);
            match hold {
                0 => controller.drag(vec2(1.0, 0.0), VIEWPORT),
                1 => controller.pan(vec2(1.0, 0.0), 0.01, VIEWPORT),
                _ => controller.center_on(vec2(600.0, 600.0), VIEWPORT),
            }
            assert!(!controller.gliding(), "{hold}");
        }
        // Standing still with nothing held does not.
        let mut controller = controller();
        controller.glide_to(vec2(1000.0, 900.0), 100.0);
        controller.pan(Vec2::ZERO, 0.01, VIEWPORT);
        assert!(controller.gliding());
    }

    #[test]
    fn clamps_after_the_content_shrinks() {
        let mut controller = controller();
        controller.pan(vec2(1.0, 1.0), 1000.0, VIEWPORT);
        controller.set_content(rect(0.0, 0.0, 100.0, 100.0));
        controller.clamp(VIEWPORT);
        let camera = controller.camera();
        let far = camera.world_to_screen(vec2(100.0, 100.0), VIEWPORT);
        assert!(far.cmpge(Vec2::ZERO).all(), "{far}");
        let near = camera.world_to_screen(Vec2::ZERO, VIEWPORT);
        assert!(near.cmple(VIEWPORT).all(), "{near}");
    }
}
