//! The pieces that screens and overlays are built from. A screen works out where its
//! parts go once, and both draws them and takes clicks from that.

pub(crate) mod dice;
pub(crate) mod layout;
pub(crate) mod scroll;
pub(crate) mod widgets;

use camera::Rect;
use glam::{Vec2, vec2};

use crate::gfx::{Color, DrawList, FontId, SpriteTable, WHITE};

/// The interface's layers, from the bottom up.
pub(crate) const UI_LAYER: i32 = 100;
pub(crate) const CARD_LAYER: i32 = UI_LAYER + 1;
pub(crate) const DICE_LAYER: i32 = UI_LAYER + 2;
pub(crate) const PANEL_LAYER: i32 = UI_LAYER + 3;
pub(crate) const TOOLTIP_LAYER: i32 = UI_LAYER + 4;

/// The colors the interface shares.
pub(crate) mod theme {
    use crate::gfx::Color;

    pub const BACKING: Color = [0, 0, 0, 190];
    /// Nearly solid, for what goes over text.
    pub const PANEL: Color = [10, 10, 14, 245];
    pub const EDGE: Color = [170, 160, 140, 255];
    pub const DIMMED: Color = [150, 145, 135, 255];
    pub const ACCENT: Color = [240, 190, 70, 255];
    pub const HIGHLIGHT: Color = [240, 190, 70, 90];
    pub const BUTTON: Color = [70, 90, 110, 255];
    pub const BUTTON_HOVER: Color = [100, 125, 150, 255];
    pub const GO: Color = [70, 130, 70, 255];
    pub const GO_HOVER: Color = [90, 160, 90, 255];
    pub const OFF: Color = [60, 60, 60, 255];
    pub const OFF_TEXT: Color = [140, 140, 140, 255];
    pub const DANGER: Color = [230, 70, 60, 255];
}

/// Screen space is in units of this many device pixels. Whole, so that text stays crisp.
pub(crate) fn ui_scale(viewport: Vec2) -> f32 {
    if viewport.y >= 720.0 { 2.0 } else { 1.0 }
}

pub(crate) fn contains(rect: Rect, at: Vec2) -> bool {
    at.cmpge(rect.min).all() && at.cmplt(rect.max).all()
}

/// Breaks `text` between words so that no line is wider than `width`, if words allow.
pub(crate) fn wrap(
    table: &SpriteTable,
    font: FontId,
    text: &str,
    scale: f32,
    width: f32,
) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if table.text_width(font, &format!("{line} {word}"), scale) <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

/// Text on a dark box, with the middle of its top at `top`.
pub(crate) fn label(
    list: &mut DrawList,
    font: FontId,
    lines: &[String],
    top: Vec2,
    scale: f32,
    layer: i32,
) {
    let line_height = 10.0 * scale;
    for (row, line) in lines.iter().enumerate() {
        let width = list.text_width(font, line, scale);
        let at = (top + vec2(-width / 2.0, row as f32 * line_height)).round();
        let pad = Vec2::splat(scale);
        let size = vec2(width, 8.0 * scale) + 2.0 * pad;
        list.rect(at - pad, size, theme::BACKING, layer);
        list.text(font, line, at, scale, WHITE, layer);
    }
}

/// Lines of text from `at` down.
pub(crate) fn lines(
    list: &mut DrawList,
    font: FontId,
    lines: &[String],
    at: Vec2,
    color: Color,
    layer: i32,
) {
    scaled_lines(list, font, lines, at, 1.0, color, layer);
}

/// Lines of text at `scale` from `at` down.
pub(crate) fn scaled_lines(
    list: &mut DrawList,
    font: FontId,
    lines: &[String],
    at: Vec2,
    scale: f32,
    color: Color,
    layer: i32,
) {
    for (row, line) in lines.iter().enumerate() {
        let at = at + vec2(0.0, 10.0 * scale * row as f32);
        list.text(font, line, at.round(), scale, color, layer);
    }
}
