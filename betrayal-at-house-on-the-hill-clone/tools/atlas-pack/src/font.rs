//! Rasterizes a font's glyphs into images to be packed.

use std::path::{Path, PathBuf};

use atlas::{Font, Glyph};
use image::{Rgba, RgbaImage};

use crate::config::{FontFallback, FontSource};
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

fn font_error(file: &str) -> impl Fn(&'static str) -> PackError {
    let path = PathBuf::from(file);
    move |message| PackError::Font {
        path: path.clone(),
        message,
    }
}

fn load(file: &str, px: f32) -> Result<fontdue::Font, PackError> {
    let path = Path::new(file);
    let bytes = std::fs::read(path).map_err(io_error(path))?;
    let settings = fontdue::FontSettings {
        scale: px,
        ..Default::default()
    };
    fontdue::Font::from_bytes(bytes, settings).map_err(font_error(file))
}

/// The height of a capital `H` at `px`, if the font has one.
fn cap_height(font: &fontdue::Font, px: f32) -> Option<f32> {
    (font.lookup_glyph_index('H') != 0).then(|| font.metrics('H', px).bounds.height)
}

/// Loads the fallback font and the size to rasterize it at.
fn load_fallback(
    fallback: &FontFallback,
    primary: &fontdue::Font,
    primary_px: f32,
) -> Result<(fontdue::Font, f32), PackError> {
    /// Large enough to measure proportions from.
    const PROBE: f32 = 100.0;
    if let Some(px) = fallback.px {
        let px = px as f32;
        return Ok((load(&fallback.file, px)?, px));
    }
    let font = load(&fallback.file, primary_px)?;
    let ratio = cap_height(primary, primary_px)
        .zip(cap_height(&font, PROBE))
        .filter(|&(_, probe)| probe > 0.0)
        .map(|(cap, probe)| cap / probe)
        .ok_or_else(|| {
            font_error(&fallback.file)("cannot match cap heights without an `H`; set `px`")
        })?;
    Ok((font, ratio * PROBE))
}

pub fn bake(source: &FontSource) -> Result<Baked, PackError> {
    let px = source.px as f32;
    let rasterizer = load(&source.file, px)?;
    let fallback = source
        .fallback
        .as_ref()
        .map(|fallback| load_fallback(fallback, &rasterizer, px))
        .transpose()?;
    let lines = rasterizer
        .horizontal_line_metrics(px)
        .ok_or_else(|| font_error(&source.file)("no horizontal metrics"))?;
    let ascent = lines.ascent.round() as i32;

    let mut glyphs = std::collections::BTreeMap::new();
    let mut items = Vec::new();
    let mut glyph_items = Vec::new();
    let mut absent = String::new();
    let mut blurry = 0;
    let mut substituted = String::new();
    for character in expand(&source.chars)? {
        let replaced = source
            .fallback
            .as_ref()
            .is_some_and(|fallback| fallback.replace.contains(character));
        let primary = !replaced && rasterizer.lookup_glyph_index(character) != 0;
        let (font, size) = match &fallback {
            _ if primary => (&rasterizer, px),
            Some((font, size)) if font.lookup_glyph_index(character) != 0 => (font, *size),
            _ => {
                absent.push(character);
                continue;
            }
        };
        if !primary {
            substituted.push(character);
        }
        let (metrics, coverage) = font.rasterize(character, size);
        let glyph = Glyph {
            region: None,
            offset: [metrics.xmin, ascent - metrics.ymin - metrics.height as i32],
            advance: metrics.advance_width.round() as u32,
        };
        glyphs.insert(character, glyph);
        if coverage.iter().all(|&alpha| alpha == 0) {
            continue;
        }
        // The fallback is not on the primary's pixel grid, so it is expected to be partial.
        if primary {
            blurry += coverage.iter().filter(|&&a| (32..224).contains(&a)).count();
        }
        // The fallback's strokes are thin at these sizes, and break up at the halfway point.
        let opaque_from = if primary { 128 } else { 100 };
        let image = RgbaImage::from_fn(metrics.width as u32, metrics.height as u32, |x, y| {
            let alpha = coverage[y as usize * metrics.width + x as usize];
            let alpha = match source.pixel {
                true if alpha >= opaque_from => 255,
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
    if !substituted.is_empty() {
        tracing::debug!(font = source.name, %substituted, "characters taken from the fallback");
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

    fn gameboy(chars: &str, fallback: bool) -> FontSource {
        let fonts = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/fonts");
        FontSource {
            name: "gameboy".into(),
            file: format!("{fonts}/Early GameBoy/Early GameBoy.ttf"),
            px: 8,
            chars: chars.into(),
            pixel: true,
            fallback: fallback.then(|| FontFallback {
                file: format!("{fonts}/Intel One Mono/IntelOneMono-Regular.ttf"),
                px: None,
                replace: "(".into(),
            }),
        }
    }

    #[test]
    fn fallback_supplies_missing_characters() -> Result<(), PackError> {
        let without = bake(&gameboy("H#/", false))?;
        assert!(!without.font.glyphs.contains_key(&'#'));
        assert!(!without.font.glyphs.contains_key(&'/'));
        let with = bake(&gameboy("H#/", true))?;
        assert!(with.font.glyphs.contains_key(&'#'));
        assert!(with.font.glyphs.contains_key(&'/'));
        Ok(())
    }

    #[test]
    fn fallback_can_replace_characters() -> Result<(), PackError> {
        let image = |fallback| -> Result<_, PackError> {
            let baked = bake(&gameboy("(", fallback))?;
            Ok(baked.items.into_iter().next().map(|item| item.image))
        };
        assert_ne!(image(false)?, image(true)?);
        Ok(())
    }

    #[test]
    fn fallback_capitals_line_up() -> Result<(), PackError> {
        let primary = bake(&gameboy("E", false))?;
        // The first and one past the last row with anything to see, from the top of the line.
        let extent = |baked: &Baked| {
            let glyph = baked.font.glyphs.values().next()?;
            let image = &baked.items.first()?.image;
            let mut rows = image
                .enumerate_pixels()
                .filter(|(_, _, pixel)| pixel.0[3] > 0)
                .map(|(_, y, _)| glyph.offset[1] + y as i32);
            let first = rows.next()?;
            let last = rows.last().unwrap_or(first);
            Some((last + 1 - first, last + 1))
        };
        // `#` is only in the fallback, and like a capital sits on the baseline.
        let substitute = bake(&gameboy("#", true))?;
        let (cap, baseline) = extent(&primary).unwrap_or_default();
        let (height, bottom) = extent(&substitute).unwrap_or_default();
        assert!((cap - height).abs() <= 1, "{cap} {height}");
        assert!((baseline - bottom).abs() <= 1, "{baseline} {bottom}");
        Ok(())
    }

    #[test]
    fn bakes_every_visible_character() -> Result<(), PackError> {
        let baked = bake(&gameboy(" A-Z0-9", false))?;
        assert_eq!(baked.items.len(), 36);
        assert!(baked.font.glyphs[&' '].advance > 0);
        assert!(!baked.glyph_items.iter().any(|(c, _)| *c == ' '));
        Ok(())
    }
}
