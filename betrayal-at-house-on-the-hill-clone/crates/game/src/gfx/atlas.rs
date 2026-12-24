//! Names to atlas regions.

use std::collections::HashMap;

use atlas::{BundleManifest, Region};
use glam::{Vec2, vec2};

/// A stable handle to a sprite name. It can be resolved before the sprite is loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SpriteId(usize);

/// A stable handle to a font name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FontId(usize);

/// Where a loaded sprite is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpriteInfo {
    /// Index over the pages of all installed bundles.
    pub page: usize,
    pub uv_min: Vec2,
    pub uv_size: Vec2,
    /// In pixels.
    pub size: Vec2,
}

/// A font whose glyph pages have global indices.
#[derive(Debug)]
pub(super) struct LoadedFont {
    pub line_height: f32,
    pub glyphs: HashMap<char, LoadedGlyph>,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct LoadedGlyph {
    pub sprite: Option<SpriteInfo>,
    pub offset: Vec2,
    pub advance: f32,
}

const MISSING: &str = "missing";
const WHITE: &str = "white";

/// Every sprite and font name seen so far, and where it is if loaded.
///
/// Until a sprite's bundle is installed, it draws as the `missing` placeholder.
#[derive(Debug, Default)]
pub struct SpriteTable {
    sprite_ids: HashMap<String, SpriteId>,
    sprites: Vec<Option<SpriteInfo>>,
    font_ids: HashMap<String, FontId>,
    fonts: Vec<Option<LoadedFont>>,
    pages: usize,
}

impl SpriteTable {
    /// How wide `text` is when drawn. Zero until the font is loaded.
    pub fn text_width(&self, font: FontId, text: &str, scale: f32) -> f32 {
        let Some(font) = self.font(font) else {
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

    pub fn resolve(&mut self, name: &str) -> SpriteId {
        if let Some(&id) = self.sprite_ids.get(name) {
            return id;
        }
        let id = SpriteId(self.sprites.len());
        self.sprites.push(None);
        self.sprite_ids.insert(name.to_owned(), id);
        id
    }

    pub fn resolve_font(&mut self, name: &str) -> FontId {
        if let Some(&id) = self.font_ids.get(name) {
            return id;
        }
        let id = FontId(self.fonts.len());
        self.fonts.push(None);
        self.font_ids.insert(name.to_owned(), id);
        id
    }

    /// Adds a bundle whose pages follow all those installed so far.
    pub fn install(&mut self, manifest: &BundleManifest) {
        let first_page = self.pages;
        self.pages += manifest.pages.len();
        let info = |region: &Region| {
            let page = manifest.pages.get(region.page as usize)?;
            let page_size = vec2(page.width as f32, page.height as f32);
            let size = vec2(region.w as f32, region.h as f32);
            Some(SpriteInfo {
                page: first_page + region.page as usize,
                uv_min: vec2(region.x as f32, region.y as f32) / page_size,
                uv_size: size / page_size,
                size,
            })
        };
        for (name, region) in &manifest.sprites {
            let id = self.resolve(name);
            self.sprites[id.0] = info(region);
        }
        for (name, font) in &manifest.fonts {
            let glyphs = font.glyphs.iter().map(|(&character, glyph)| {
                let loaded = LoadedGlyph {
                    sprite: glyph.region.as_ref().and_then(info),
                    offset: vec2(glyph.offset[0] as f32, glyph.offset[1] as f32),
                    advance: glyph.advance as f32,
                };
                (character, loaded)
            });
            let id = self.resolve_font(name);
            self.fonts[id.0] = Some(LoadedFont {
                line_height: font.line_height as f32,
                glyphs: glyphs.collect(),
            });
        }
    }

    fn named(&self, name: &str) -> Option<SpriteInfo> {
        self.sprite_ids.get(name).and_then(|id| self.sprites[id.0])
    }

    /// The sprite, or the placeholder; `None` before even that is loaded.
    pub fn get(&self, id: SpriteId) -> Option<SpriteInfo> {
        self.sprites[id.0].or_else(|| self.named(MISSING))
    }

    /// Whether the sprite itself is here, not the placeholder.
    pub fn is_loaded(&self, id: SpriteId) -> bool {
        self.sprites[id.0].is_some()
    }

    /// A plain white area, to tint into shapes.
    pub(super) fn white(&self) -> Option<SpriteInfo> {
        self.named(WHITE)
    }

    pub(super) fn font(&self, id: FontId) -> Option<&LoadedFont> {
        self.fonts[id.0].as_ref()
    }

    /// The names starting with `prefix`, sorted.
    pub fn names_with_prefix(&self, prefix: &str) -> Vec<String> {
        let mut names: Vec<String> = self
            .sprite_ids
            .keys()
            .filter(|name| name.starts_with(prefix))
            .cloned()
            .collect();
        names.sort_unstable();
        names
    }
}

#[cfg(test)]
pub(super) mod tests {
    use atlas::{Font, Glyph, Page};

    use super::*;

    /// A bundle with one page holding the given 16 px sprites side by side.
    pub fn bundle(names: &[&str]) -> BundleManifest {
        let region = |x| Region {
            page: 0,
            x,
            y: 0,
            w: 16,
            h: 16,
        };
        let glyph = |region| Glyph {
            region,
            offset: [0, 0],
            advance: 8,
        };
        BundleManifest {
            name: "test".into(),
            pages: vec![Page {
                file: "test-0.png".into(),
                width: 256,
                height: 16,
            }],
            sprites: names
                .iter()
                .zip(0..)
                .map(|(&name, i)| (name.to_owned(), region(i * 16)))
                .collect(),
            fonts: [(
                "font".to_owned(),
                Font {
                    px: 8,
                    ascent: 8,
                    line_height: 10,
                    glyphs: [('a', glyph(Some(region(0)))), (' ', glyph(None))].into(),
                },
            )]
            .into(),
        }
    }

    #[test]
    fn ids_upgrade_from_the_placeholder() {
        let mut table = SpriteTable::default();
        let altar = table.resolve("things/altar");
        assert_eq!(table.get(altar), None);

        table.install(&bundle(&["missing"]));
        let missing = table.resolve("missing");
        assert_eq!(table.get(altar), table.get(missing));

        table.install(&bundle(&["pad", "things/altar"]));
        assert_eq!(table.resolve("things/altar"), altar);
        let info = table.get(altar);
        assert_eq!(info.map(|info| info.page), Some(1));
        assert_eq!(info.map(|info| info.uv_min.x), Some(16.0 / 256.0));
    }
}
