//! Cutting screen space into the places things go.

use camera::Rect;
use glam::{Vec2, vec2};

pub(crate) fn rect(min: Vec2, size: Vec2) -> Rect {
    Rect {
        min,
        max: min + size,
    }
}

/// `rect` grown by `by` on every side.
pub(crate) fn grow(rect: Rect, by: f32) -> Rect {
    Rect {
        min: rect.min - Vec2::splat(by),
        max: rect.max + Vec2::splat(by),
    }
}

/// Stacks things downwards in a fixed width.
#[derive(Debug, Clone)]
pub(crate) struct Column {
    left: f32,
    width: f32,
    y: f32,
    gap: f32,
}

impl Column {
    pub fn new(top_left: Vec2, width: f32, gap: f32) -> Self {
        Self {
            left: top_left.x,
            width,
            y: top_left.y,
            gap,
        }
    }

    pub fn next(&mut self, height: f32) -> Rect {
        let next = rect(vec2(self.left, self.y), vec2(self.width, height));
        self.y += height + self.gap;
        next
    }

    /// How far down the last thing reached.
    pub fn bottom(&self) -> f32 {
        self.y - self.gap
    }
}

/// `count` boxes of `size` side by side, centered on `middle` with their tops at `top`.
pub(crate) fn row(count: usize, size: Vec2, gap: f32, middle: f32, top: f32) -> Vec<Rect> {
    let width = count as f32 * (size.x + gap) - gap;
    let left = (middle - width / 2.0).round();
    (0..count)
        .map(|i| rect(vec2(left + i as f32 * (size.x + gap), top), size))
        .collect()
}
