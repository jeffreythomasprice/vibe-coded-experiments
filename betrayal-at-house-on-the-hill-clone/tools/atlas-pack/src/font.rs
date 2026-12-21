//! Rasterizes a font's glyphs into images to be packed.

use std::path::Path;

use atlas::{Font, Glyph};
use image::{Rgba, RgbaImage};

use crate::config::FontSource;
use crate::pack::Item;
use crate::{PackError, io_error};

pub struct Baked {
    /// Glyph regions are filled in after packing.
    pub font: Font,
    pub items: Vec<Item>,
    /// Which item holds each character's image.
    pub glyph_items: Vec<(char, String)>,
}

/// Expands `a-z` style ranges. A `-` at either end stands for itself.
fn expand(chars: &str) -> Result<Vec<char>, PackError> {
    let source: Vec<char> = chars.chars().collect();
    let mut expanded = Vec::new();
    let mut i = 0;
    while i < source.len() {
        if i + 2 < source.len() && source[i + 1] == '-' {
            let (first, last) = (source[i], source[i + 2]);
            if first > last {
                return Err(PackError::Chars(chars.to_owned()));
            }
            expanded.extend(first..=last);
            i += 3;
        } else {
            expanded.push(source[i]);
            i += 1;
        }
    }
    expanded.sort_unstable();
    expanded.dedup();
    Ok(expanded)
}

pub fn bake(source: &FontSource) -> Result<Baked, PackError> {
    let path = Path::new(&source.file);
    let bytes = std::fs::read(path).map_err(io_error(path))?;
    let font_error = |message| PackError::Font {
        path: path.to_owned(),
        message,
    };
    let px = source.px as f32;
    let settings = fontdue::FontSettings {
        scale: px,
        ..Default::default()
    };
    let rasterizer = fontdue::Font::from_bytes(bytes, settings).map_err(font_error)?;
    let lines = rasterizer
        .horizontal_line_metrics(px)
        .ok_or_else(|| font_error("no horizontal metrics"))?;
    let ascent = lines.ascent.round() as i32;

    let mut glyphs = std::collections::BTreeMap::new();
    let mut items = Vec::new();
    let mut glyph_items = Vec::new();
    let mut absent = String::new();
    let mut blurry = 0;
    for character in expand(&source.chars)? {
        if rasterizer.lookup_glyph_index(character) == 0 {
            absent.push(character);
            continue;
        }
        let (metrics, coverage) = rasterizer.rasterize(character, px);
        let glyph = Glyph {
            region: None,
            offset: [metrics.xmin, ascent - metrics.ymin - metrics.height as i32],
            advance: metrics.advance_width.round() as u32,
        };
        glyphs.insert(character, glyph);
        if coverage.iter().all(|&alpha| alpha == 0) {
            continue;
        }
        blurry += coverage.iter().filter(|&&a| (32..224).contains(&a)).count();
        let image = RgbaImage::from_fn(metrics.width as u32, metrics.height as u32, |x, y| {
            let alpha = coverage[y as usize * metrics.width + x as usize];
            let alpha = match source.pixel {
                true if alpha >= 128 => 255,
                true => 0,
                false => alpha,
            };
            Rgba([255, 255, 255, alpha])
        });
        // Cannot clash with sprite names, which come from file names.
        let name = format!("\0{}/{character}", source.name);
        glyph_items.push((character, name.clone()));
        items.push(Item { name, image });
    }
    if !absent.is_empty() {
        tracing::warn!(font = source.name, %absent, "characters missing from the font");
    }
    if source.pixel && blurry > 0 {
        tracing::warn!(
            font = source.name,
            pixels = blurry,
            "partly covered pixels: `px` probably does not match the font's pixel grid"
        );
    }
    Ok(Baked {
        font: Font {
            px: source.px,
            ascent,
            line_height: lines.new_line_size.round() as u32,
            glyphs,
        },
        items,
        glyph_items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_ranges() -> Result<(), PackError> {
        assert_eq!(expand("a-c-")?, ['-', 'a', 'b', 'c']);
        assert!(expand("c-a").is_err());
        Ok(())
    }

    #[test]
    fn bakes_every_visible_character() -> Result<(), PackError> {
        let file = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/Early GameBoy/Early GameBoy.ttf"
        )
        .to_owned();
        let baked = bake(&FontSource {
            name: "gameboy".into(),
            file,
            px: 8,
            chars: " A-Z0-9".into(),
            pixel: true,
        })?;
        assert_eq!(baked.items.len(), 36);
        assert!(baked.font.glyphs[&' '].advance > 0);
        assert!(!baked.glyph_items.iter().any(|(c, _)| *c == ' '));
        Ok(())
    }
}
