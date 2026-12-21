//! Framed boxes, buttons and slots.

use camera::Rect;
use glam::{Vec2, vec2};

use super::{TOOLTIP_LAYER, lines, theme, wrap};
use crate::gfx::{Color, DrawList, FontId, Sprite, SpriteId, WHITE};

/// A dark box with a colored frame.
pub(crate) fn panel(list: &mut DrawList, rect: Rect, edge: Color, layer: i32) {
    let frame = Vec2::splat(2.0);
    let size = rect.max - rect.min;
    list.rect(rect.min - frame, size + 2.0 * frame, edge, layer);
    list.rect(rect.min, size, theme::PANEL, layer);
}

/// A one pixel line around a box.
pub(crate) fn outline(list: &mut DrawList, rect: Rect, color: Color, layer: i32) {
    let Rect { min, max } = rect;
    let corners = [min, vec2(max.x, min.y), max, vec2(min.x, max.y)];
    for (i, &from) in corners.iter().enumerate() {
        list.line(from, corners[(i + 1) % 4], 1.0, color, layer);
    }
}

/// How a button looks apart from the pointer being on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Style {
    Plain,
    /// The one that moves things on.
    Go,
    Disabled,
}

#[derive(Debug, Clone)]
pub(crate) struct Button {
    pub rect: Rect,
    pub text: String,
    pub style: Style,
}

impl Button {
    pub fn new(rect: Rect, text: impl Into<String>, style: Style) -> Self {
        Self {
            rect,
            text: text.into(),
            style,
        }
    }

    /// Whether a click at `at` presses it.
    pub fn hit(&self, at: Vec2) -> bool {
        self.style != Style::Disabled && super::contains(self.rect, at)
    }

    pub fn draw(
        &self,
        list: &mut DrawList,
        font: FontId,
        pointer: Option<Vec2>,
        scale: f32,
        layer: i32,
    ) {
        let over = pointer.is_some_and(|at| self.hit(at));
        let fill = match (self.style, over) {
            (Style::Plain, false) => theme::BUTTON,
            (Style::Plain, true) => theme::BUTTON_HOVER,
            (Style::Go, false) => theme::GO,
            (Style::Go, true) => theme::GO_HOVER,
            (Style::Disabled, _) => theme::OFF,
        };
        let text = if self.style == Style::Disabled {
            theme::OFF_TEXT
        } else {
            WHITE
        };
        let size = self.rect.max - self.rect.min;
        list.rect(self.rect.min, size, fill, layer);
        let width = list.text_width(font, &self.text, scale);
        let at = self.rect.min + (size - vec2(width, 8.0 * scale)) / 2.0;
        list.text(font, &self.text, at.round(), scale, text, layer);
    }
}

/// A square holding a picture, such as an item.
pub(crate) fn slot(list: &mut DrawList, rect: Rect, picture: SpriteId, edge: Color, layer: i32) {
    let size = rect.max - rect.min;
    list.rect(rect.min, size, edge, layer);
    list.rect(rect.min + 1.0, size - 2.0, theme::PANEL, layer);
    image(list, picture, rect.min + 2.0, size - 4.0, layer);
}

/// A sprite stretched to a box.
pub(crate) fn image(list: &mut DrawList, id: SpriteId, at: Vec2, size: Vec2, layer: i32) {
    let Some(native) = list.sprite_size(id) else {
        return;
    };
    let mut sprite = Sprite::new(id, at);
    sprite.scale = size / native;
    sprite.layer = layer;
    list.sprite(sprite);
}

/// A box of text under `anchor`, or over it if there is no room there, kept inside a
/// window of size `window`. Each entry of `text` starts a new line and is wrapped.
pub(crate) fn tooltip(
    list: &mut DrawList,
    font: FontId,
    text: &[String],
    anchor: Rect,
    window: Vec2,
) {
    const WIDTH: f32 = 220.0;
    const PAD: f32 = 6.0;
    let text: Vec<String> = text
        .iter()
        .flat_map(|line| wrap(list.table(), font, line, 1.0, WIDTH - 2.0 * PAD))
        .collect();
    let size = vec2(WIDTH, 10.0 * text.len() as f32 + 2.0 * PAD);
    let below = anchor.max.y + PAD;
    let y = if below + size.y + 4.0 <= window.y {
        below
    } else {
        anchor.min.y - PAD - size.y
    };
    let x = anchor.min.x.min(window.x - size.x - 4.0);
    let min = vec2(x, y).max(Vec2::splat(4.0)).round();
    let rect = Rect {
        min,
        max: min + size,
    };
    panel(list, rect, theme::EDGE, TOOLTIP_LAYER);
    lines(list, font, &text, min + PAD, WHITE, TOOLTIP_LAYER);
}
