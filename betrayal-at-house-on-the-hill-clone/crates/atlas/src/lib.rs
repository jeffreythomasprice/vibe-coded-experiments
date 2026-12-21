//! The atlas manifest format, shared by the packer (`tools/atlas-pack`) and the game.
//!
//! A bundle is a set of atlas pages downloaded together, described by `<name>.json`.
//! All coordinates are in pixels, with y pointing down.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BundleManifest {
    pub name: String,
    pub pages: Vec<Page>,
    pub sprites: BTreeMap<String, Region>,
    pub fonts: BTreeMap<String, Font>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    /// File name, next to the manifest.
    pub file: String,
    pub width: u32,
    pub height: u32,
}

/// A rectangle of a page, excluding its padding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Region {
    /// Index into [`BundleManifest::pages`].
    pub page: u32,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Font {
    /// The size the glyphs were rasterized at.
    pub px: u32,
    /// Distance from the top of a line to its baseline.
    pub ascent: i32,
    pub line_height: u32,
    pub glyphs: BTreeMap<char, Glyph>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Glyph {
    /// `None` for blank glyphs such as the space.
    pub region: Option<Region>,
    /// From the pen position at the top of the line to the region's top left.
    pub offset: [i32; 2],
    pub advance: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_survives_json() -> Result<(), serde_json::Error> {
        let region = Region {
            page: 0,
            x: 1,
            y: 2,
            w: 3,
            h: 4,
        };
        let glyph = Glyph {
            region: Some(region),
            offset: [0, -1],
            advance: 8,
        };
        let font = Font {
            px: 8,
            ascent: 8,
            line_height: 10,
            glyphs: [('"', glyph)].into(),
        };
        let manifest = BundleManifest {
            name: "boot".into(),
            pages: vec![Page {
                file: "boot-0.png".into(),
                width: 64,
                height: 64,
            }],
            sprites: [("white".into(), region)].into(),
            fonts: [("gameboy".into(), font)].into(),
        };
        let json = serde_json::to_string(&manifest)?;
        assert_eq!(serde_json::from_str::<BundleManifest>(&json)?, manifest);
        Ok(())
    }
}
