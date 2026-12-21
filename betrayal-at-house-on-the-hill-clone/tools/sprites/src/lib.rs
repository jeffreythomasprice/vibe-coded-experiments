//! The sprite pipeline: generate art for `data.toml` with `image-gen`, then cut it into
//! sprites and tiles.

mod character;
mod config;
mod imagegen;
pub mod palette;
pub mod pipeline;
mod plan;
mod prompt;
pub mod review;
pub mod sheet;
pub mod slice;
pub mod texture;

use std::path::{Path, PathBuf};

use data::{DataError, GameData};
use image::{DynamicImage, ImageFormat};

#[derive(Debug, thiserror::Error)]
pub enum SpriteError {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{}: {source}", path.display())]
    Image {
        path: PathBuf,
        source: image::ImageError,
    },
    #[error("{}: {source}", path.display())]
    Toml {
        path: PathBuf,
        source: Box<toml::de::Error>,
    },
    #[error("{}: {source}", path.display())]
    Json {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error(transparent)]
    Data(#[from] DataError),
    #[error("{0} has no portrait to draw its frames from")]
    NoPortrait(String),
    #[error("unknown ids: {0:?}")]
    UnknownIds(Vec<String>),
    #[error("all items on a sheet must have the same size")]
    MixedSizes,
    #[error("fill every cell: the model tends to invent items for empty ones")]
    UnfilledGrid,
    #[error("no grid is known for {0}x{1} things")]
    UnsupportedSize(u32, u32),
    #[error("{} already exists, and raw images are never overwritten", .0.display())]
    RawExists(PathBuf),
    #[error("image-gen failed:\n{0}")]
    ImageGen(String),
    #[error("{}: bad color {value:?}, expected six hex digits", path.display())]
    Color { path: PathBuf, value: String },
    #[error("review font: {0}")]
    Font(&'static str),
}

/// Where everything lives, relative to the project directory.
#[derive(Debug, Clone)]
pub struct Paths {
    pub root: PathBuf,
    pub raw: PathBuf,
    pub texture_raw: PathBuf,
    pub things: PathBuf,
    pub textures: PathBuf,
    pub character_raw: PathBuf,
    pub icons: PathBuf,
    pub portraits: PathBuf,
    pub mobs: PathBuf,
    pub review: PathBuf,
    pub notes: PathBuf,
    pub recolor: PathBuf,
    pub style_ref: PathBuf,
}

impl Paths {
    pub fn new(root: PathBuf) -> Self {
        // A tidy absolute path, since the style reference is recorded in manifests.
        let root = root.canonicalize().unwrap_or(root);
        let sprites = root.join("assets/sprites");
        let tool = root.join("tools/sprites");
        Self {
            raw: sprites.join("raw"),
            texture_raw: sprites.join("raw/textures"),
            things: sprites.join("things"),
            textures: sprites.join("textures"),
            character_raw: sprites.join("raw/characters"),
            icons: sprites.join("icons"),
            portraits: sprites.join("portraits"),
            mobs: sprites.join("mobs"),
            review: sprites.join("review"),
            notes: tool.join("art_notes.toml"),
            recolor: tool.join("recolor.toml"),
            style_ref: tool.join("style_ref.png"),
            root,
        }
    }

    pub fn data(&self) -> Result<GameData, SpriteError> {
        Ok(GameData::load(&self.root.join("data.toml"))?)
    }
}

fn io_error(path: &Path) -> impl FnOnce(std::io::Error) -> SpriteError {
    let path = path.to_owned();
    move |source| SpriteError::Io { path, source }
}

fn image_error(path: &Path) -> impl FnOnce(image::ImageError) -> SpriteError {
    let path = path.to_owned();
    move |source| SpriteError::Image { path, source }
}

fn read_toml<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T, SpriteError> {
    let text = std::fs::read_to_string(path).map_err(io_error(path))?;
    toml::from_str(&text).map_err(|source| SpriteError::Toml {
        path: path.to_owned(),
        source: Box::new(source),
    })
}

/// The files of `folder` with this extension, sorted by name. A missing folder is empty.
fn files(folder: &Path, extension: &str) -> Result<Vec<PathBuf>, SpriteError> {
    let entries = match std::fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(io_error(folder)(error)),
    };
    let mut found = Vec::new();
    for entry in entries {
        let path = entry.map_err(io_error(folder))?.path();
        if path.extension().is_some_and(|e| e == extension) {
            found.push(path);
        }
    }
    found.sort();
    Ok(found)
}

/// The PNG files of `folder`, sorted by name.
pub fn pngs(folder: &Path) -> Result<Vec<PathBuf>, SpriteError> {
    files(folder, "png")
}

fn create_dir(path: &Path) -> Result<(), SpriteError> {
    std::fs::create_dir_all(path).map_err(io_error(path))
}

/// Writes a PNG, unless `path` already holds the same pixels. Different encoders write
/// different bytes for the same picture, so this keeps unchanged art unchanged on disk.
fn save_png(image: impl Into<DynamicImage>, path: &Path) -> Result<(), SpriteError> {
    let image = image.into();
    let unchanged = image::open(path).is_ok_and(|old| {
        old.color() == image.color()
            && old.as_bytes() == image.as_bytes()
            && old.width() == image.width()
    });
    if unchanged {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        create_dir(parent)?;
    }
    image
        .save_with_format(path, ImageFormat::Png)
        .map_err(image_error(path))
}
