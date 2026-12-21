//! What to draw this frame.
//!
//! Everything becomes textured, tinted quads. Meshes (outlines, explosions) and quads with
//! their own shader (fire, fog) would become further kinds of item beside [`Quad`].

use glam::{Affine2, Vec2, vec2};

use super::atlas::{FontId, SpriteId, SpriteInfo, SpriteTable};

/// The side of a grid tile, in world pixels.
pub const TILE: f32 = 64.0;

/// Straight (not premultiplied) sRGB with alpha.
pub type Color = [u8; 4];

pub const WHITE: Color = [255; 4];

/// How a sprite's pixels are colored.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Paint {
    /// Its own colors, times the tint.
    #[default]
    Image,
    /// Its shape, filled with the tint.
    Silhouette,
    /// The silhouette, less wherever the sprite would show this much further on; the
    /// offset is in parts of the sprite's size. A copy moved by some distance and cut by
    /// that distance leaves only what sticks out from behind the original.
    Rim(Vec2),
}

/// A sprite to draw. By default unscaled, with its top left at `pos`.
#[derive(Debug, Clone, Copy)]
pub struct Sprite {
    pub id: SpriteId,
    /// Where the origin goes.
    pub pos: Vec2,
    pub scale: Vec2,
    /// Radians, clockwise on screen, around the origin.
    pub rotation: f32,
    /// The point of the sprite placed at `pos`: (0, 0) is top left, (1, 1) bottom right.
    pub origin: Vec2,
    pub tint: Color,
    /// Higher layers are drawn over lower ones.
    pub layer: i32,
    pub paint: Paint,
}

impl Sprite {
    pub fn new(id: SpriteId, pos: Vec2) -> Self {
        Self {
            id,
            pos,
            scale: Vec2::ONE,
            rotation: 0.0,
            origin: Vec2::ZERO,
            tint: WHITE,
            layer: 0,
            paint: Paint::Image,
        }
    }

    pub fn at_tile(id: SpriteId, col: u32, row: u32) -> Self {
        Self::new(id, vec2(col as f32, row as f32) * TILE)
    }

    /// Maps the unit square to the sprite's place in the world.
    fn transform(&self, size: Vec2) -> Affine2 {
        Affine2::from_scale_angle_translation(self.scale, self.rotation, self.pos)
            * Affine2::from_translation(-self.origin * size)
            * Affine2::from_scale(size)
    }
}

/// A piece of an atlas page, placed in the world.
#[derive(Debug, Clone, Copy)]
pub struct Quad {
    pub page: usize,
    /// Maps the unit square to the world.
    pub transform: Affine2,
    pub uv_min: Vec2,
    pub uv_size: Vec2,
    pub color: Color,
    pub layer: i32,
    pub paint: Paint,
}

/// Builds a frame's quads. Within a layer, later ones are drawn on top.
pub struct DrawList<'a> {
    table: &'a SpriteTable,
    quads: Vec<Quad>,
}

impl<'a> DrawList<'a> {
    pub fn new(table: &'a SpriteTable) -> Self {
        Self {
            table,
            quads: Vec::new(),
        }
    }

    fn push(&mut self, info: SpriteInfo, transform: Affine2, color: Color, layer: i32) {
        self.quads.push(Quad {
            page: info.page,
            transform,
            uv_min: info.uv_min,
            uv_size: info.uv_size,
            color,
            layer,
            paint: Paint::Image,
        });
    }

    pub fn sprite(&mut self, sprite: Sprite) {
        if let Some(info) = self.table.get(sprite.id) {
            self.push(info, sprite.transform(info.size), sprite.tint, sprite.layer);
            if let Some(quad) = self.quads.last_mut() {
                quad.paint = sprite.paint;
            }
        }
    }

    /// The size in pixels that the sprite is drawn at, unscaled.
    pub fn sprite_size(&self, id: SpriteId) -> Option<Vec2> {
        self.table.get(id).map(|info| info.size)
    }

    pub fn rect(&mut self, min: Vec2, size: Vec2, color: Color, layer: i32) {
        if let Some(white) = self.table.white() {
            let transform = Affine2::from_scale_angle_translation(size, 0.0, min);
            self.push(white, transform, color, layer);
        }
    }

    pub fn line(&mut self, from: Vec2, to: Vec2, width: f32, color: Color, layer: i32) {
        let along = to - from;
        let Some(direction) = along.try_normalize() else {
            return;
        };
        if let Some(white) = self.table.white() {
            let across = direction.perp() * width;
            let transform = Affine2::from_cols(along, across, from - across / 2.0);
            self.push(white, transform, color, layer);
        }
    }

    /// Draws `text` with its top left at `pos`. Draws nothing until the font is loaded,
    /// and skips characters the font lacks.
    pub fn text(
        &mut self,
        font: FontId,
        text: &str,
        pos: Vec2,
        scale: f32,
        color: Color,
        layer: i32,
    ) {
        let table = self.table;
        let Some(font) = table.font(font) else {
            return;
        };
        let mut pen = pos;
        for character in text.chars() {
            if character == '\n' {
                pen = vec2(pos.x, pen.y + font.line_height * scale);
                continue;
            }
            let Some(glyph) = font.glyphs.get(&character) else {
                continue;
            };
            if let Some(info) = glyph.sprite {
                let min = pen + glyph.offset * scale;
                let transform = Affine2::from_scale_angle_translation(info.size * scale, 0.0, min);
                self.push(info, transform, color, layer);
            }
            pen.x += glyph.advance * scale;
        }
    }

    /// How far [`Self::text`] would reach to the right. Zero until the font is loaded.
    pub fn text_width(&self, font: FontId, text: &str, scale: f32) -> f32 {
        let Some(font) = self.table.font(font) else {
            return 0.0;
        };
        let width = |line: &str| {
            line.chars()
                .filter_map(|c| font.glyphs.get(&c))
                .map(|glyph| glyph.advance)
                .sum::<f32>()
        };
        text.lines().map(width).fold(0.0, f32::max) * scale
    }

    /// The quads in drawing order.
    pub fn finish(mut self) -> Vec<Quad> {
        // Stable, so insertion order holds within a layer.
        self.quads.sort_by_key(|quad| quad.layer);
        self.quads
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;
    use crate::gfx::atlas::tests::bundle;

    fn table() -> SpriteTable {
        let mut table = SpriteTable::default();
        table.install(&bundle(&["white", "tile"]));
        table
    }

    #[test]
    fn rotates_and_scales_around_the_origin() {
        let mut table = table();
        let mut sprite = Sprite::new(table.resolve("tile"), vec2(100.0, 100.0));
        sprite.origin = Vec2::splat(0.5);
        sprite.scale = Vec2::splat(2.0);
        sprite.rotation = FRAC_PI_2;
        let transform = sprite.transform(Vec2::splat(16.0));
        let center = transform.transform_point2(Vec2::splat(0.5));
        let top_left = transform.transform_point2(Vec2::ZERO);
        assert!(center.abs_diff_eq(vec2(100.0, 100.0), 1e-4), "{center}");
        // A quarter turn clockwise takes the top left to the top right.
        assert!(top_left.abs_diff_eq(vec2(116.0, 84.0), 1e-4), "{top_left}");
    }

    #[test]
    fn sprites_keep_their_paint() {
        let mut table = table();
        let id = table.resolve("tile");
        let mut list = DrawList::new(&table);
        let mut sprite = Sprite::new(id, Vec2::ZERO);
        sprite.paint = Paint::Silhouette;
        list.sprite(sprite);
        list.rect(Vec2::ZERO, Vec2::ONE, WHITE, 0);
        let paints: Vec<Paint> = list.finish().iter().map(|quad| quad.paint).collect();
        assert_eq!(paints, [Paint::Silhouette, Paint::Image]);
    }

    #[test]
    fn lays_out_text() {
        let mut table = table();
        let font = table.resolve_font("font");
        let mut list = DrawList::new(&table);
        list.text(font, "a a?\na", vec2(10.0, 20.0), 2.0, WHITE, 0);
        let positions: Vec<Vec2> = list
            .finish()
            .iter()
            .map(|quad| quad.transform.translation)
            .collect();
        assert_eq!(
            positions,
            [vec2(10.0, 20.0), vec2(42.0, 20.0), vec2(10.0, 40.0)]
        );
    }

    #[test]
    fn sorts_by_layer_keeping_order() {
        let table = table();
        let mut list = DrawList::new(&table);
        for (x, layer) in [(0.0, 1), (1.0, 0), (2.0, 1)] {
            list.rect(vec2(x, 0.0), Vec2::ONE, WHITE, layer);
        }
        let xs: Vec<f32> = list
            .finish()
            .iter()
            .map(|quad| quad.transform.translation.x)
            .collect();
        assert_eq!(xs, [1.0, 0.0, 2.0]);
    }
}
