//! `assets/atlas.toml`.

use std::path::PathBuf;

use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub page_size: u32,
    pub padding: u32,
    #[serde(rename = "bundle")]
    pub bundles: Vec<Bundle>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bundle {
    pub name: String,
    #[serde(default)]
    pub builtin: Vec<Builtin>,
    #[serde(default)]
    pub sprites: Vec<SpriteDir>,
    #[serde(default)]
    pub fonts: Vec<FontSource>,
}

/// An image the packer generates itself.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Builtin {
    /// Plain white, tinted to draw rectangles and lines.
    White,
    /// Stands in for sprites that are not loaded.
    Missing,
}

impl Builtin {
    pub fn name(self) -> &'static str {
        match self {
            Self::White => "white",
            Self::Missing => "missing",
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpriteDir {
    pub dir: PathBuf,
    pub prefix: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FontSource {
    pub name: String,
    pub file: PathBuf,
    pub px: u32,
    /// Characters to bake; `a-z` style ranges are expanded.
    pub chars: String,
    /// Threshold coverage to fully opaque or transparent.
    #[serde(default)]
    pub pixel: bool,
}
