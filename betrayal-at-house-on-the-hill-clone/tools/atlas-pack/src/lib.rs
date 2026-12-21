//! The packer: load a bundle's images, place them on pages, write pages and manifest.

mod config;
mod font;
mod pack;

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use atlas::BundleManifest;
use image::{Rgba, RgbaImage};

use config::{AtlasConfig, Builtin, Bundle};

#[derive(Debug, thiserror::Error)]
pub enum PackError {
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
    #[error("bad config {}: {source}", path.display())]
    Config {
        path: PathBuf,
        source: Box<toml::de::Error>,
    },
    #[error("font {}: {message}", path.display())]
    Font {
        path: PathBuf,
        message: &'static str,
    },
    #[error("bad character set {0:?}: a range is backwards")]
    Chars(String),
    #[error("{name} is {width}x{height}, too large for a {page_size} px page")]
    TooLarge {
        name: String,
        width: u32,
        height: u32,
        page_size: u32,
    },
    #[error("two sprites are called {0}")]
    Duplicate(String),
    #[error("failed to write the manifest: {0}")]
    Json(#[from] serde_json::Error),
}

fn io_error(path: &Path) -> impl FnOnce(std::io::Error) -> PackError {
    let path = path.to_owned();
    move |source| PackError::Io { path, source }
}

/// Packs every bundle of `config_path` into `out`, unless `out` is already newer than
/// all the inputs.
pub fn run(config_path: &Path, out: &Path, force: bool) -> Result<(), PackError> {
    let text = std::fs::read_to_string(config_path).map_err(io_error(config_path))?;
    let config: AtlasConfig = toml::from_str(&text).map_err(|source| PackError::Config {
        path: config_path.to_owned(),
        source: Box::new(source),
    })?;

    std::fs::create_dir_all(out).map_err(io_error(out))?;
    if !force && up_to_date(&config, config_path, out)? {
        tracing::debug!("atlases are up to date");
        return Ok(());
    }
    for bundle in &config.bundle {
        write_bundle(&config, bundle, out)?;
    }
    Ok(())
}

fn modified(path: &Path) -> Result<SystemTime, PackError> {
    path.metadata()
        .and_then(|metadata| metadata.modified())
        .map_err(io_error(path))
}

/// PNG files directly inside `dir`, sorted by name.
fn pngs(dir: &Path) -> Result<Vec<PathBuf>, PackError> {
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(io_error(dir))? {
        let path = entry.map_err(io_error(dir))?.path();
        if path.extension().is_some_and(|extension| extension == "png") {
            paths.push(path);
        }
    }
    paths.sort();
    Ok(paths)
}

/// Every file that the atlases are made from.
fn inputs(config: &AtlasConfig, config_path: &Path) -> Result<Vec<PathBuf>, PackError> {
    let mut inputs = vec![config_path.to_owned()];
    // A rebuilt packer may pack differently.
    if let Ok(packer) = std::env::current_exe() {
        inputs.push(packer);
    }
    for bundle in &config.bundle {
        for source in &bundle.sprites {
            // The directory's own time changes when a file is removed.
            inputs.push(PathBuf::from(&source.dir));
            inputs.extend(pngs(Path::new(&source.dir))?);
        }
        for font in &bundle.fonts {
            inputs.push(PathBuf::from(&font.file));
            inputs.extend(font.fallback.iter().map(|f| PathBuf::from(&f.file)));
        }
    }
    Ok(inputs)
}

fn up_to_date(config: &AtlasConfig, config_path: &Path, out: &Path) -> Result<bool, PackError> {
    let mut newest = SystemTime::UNIX_EPOCH;
    for input in &inputs(config, config_path)? {
        newest = newest.max(modified(input)?);
    }
    Ok(config.bundle.iter().all(|bundle| {
        let manifest = out.join(format!("{}.json", bundle.name));
        modified(&manifest).is_ok_and(|time| time > newest)
    }))
}

fn builtin_image(builtin: Builtin) -> RgbaImage {
    match builtin {
        Builtin::White => RgbaImage::from_pixel(4, 4, Rgba([255; 4])),
        Builtin::Missing => RgbaImage::from_fn(64, 64, |x, y| {
            if (x / 16 + y / 16) % 2 == 0 {
                Rgba([255, 0, 255, 255])
            } else {
                Rgba([0, 0, 0, 255])
            }
        }),
    }
}

fn write_bundle(config: &AtlasConfig, bundle: &Bundle, out: &Path) -> Result<(), PackError> {
    let mut items = Vec::new();
    for &builtin in &bundle.builtin {
        items.push(pack::Item {
            name: builtin.name().to_owned(),
            image: builtin_image(builtin),
        });
    }
    for source in &bundle.sprites {
        for path in pngs(Path::new(&source.dir))? {
            let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
                tracing::warn!(path = %path.display(), "skipping a file with a non UTF-8 name");
                continue;
            };
            let name = format!("{}{stem}", source.prefix);
            let image = image::open(&path)
                .map_err(|source| PackError::Image {
                    path: path.clone(),
                    source,
                })?
                .into_rgba8();
            items.push(pack::Item { name, image });
        }
    }

    let mut manifest = BundleManifest {
        name: bundle.name.clone(),
        ..Default::default()
    };
    let mut fonts = Vec::new();
    for source in &bundle.fonts {
        let baked = font::bake(source)?;
        items.extend(baked.items);
        fonts.push((source.name.clone(), baked.font, baked.glyph_items));
    }

    let packed = pack::pack(items, config.page_size, config.padding)?;

    // Glyphs were packed like any other image; move their regions into their fonts.
    let mut sprites = packed.regions;
    for (name, mut font, glyph_items) in fonts {
        for (character, item) in glyph_items {
            if let Some(glyph) = font.glyphs.get_mut(&character) {
                glyph.region = sprites.remove(&item);
            }
        }
        manifest.fonts.insert(name, font);
    }
    manifest.sprites = sprites;

    remove_old_pages(out, &bundle.name)?;
    for (index, page) in packed.pages.iter().enumerate() {
        let file = format!("{}-{index}.png", bundle.name);
        let path = out.join(&file);
        page.save(&path)
            .map_err(|source| PackError::Image { path, source })?;
        manifest.pages.push(atlas::Page {
            file,
            width: page.width(),
            height: page.height(),
        });
    }
    // Written last: it marks the bundle as complete.
    let path = out.join(format!("{}.json", bundle.name));
    std::fs::write(&path, serde_json::to_vec(&manifest)?).map_err(io_error(&path))?;
    tracing::info!(
        bundle = bundle.name,
        pages = manifest.pages.len(),
        sprites = manifest.sprites.len(),
        fonts = manifest.fonts.len(),
        "packed"
    );
    Ok(())
}

fn remove_old_pages(out: &Path, bundle: &str) -> Result<(), PackError> {
    for path in pngs(out)? {
        let is_page = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(|stem| stem.strip_prefix(bundle)?.strip_prefix('-'))
            .is_some_and(|index| index.parse::<u32>().is_ok());
        if is_page {
            std::fs::remove_file(&path).map_err(io_error(&path))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fallback_font_is_an_input() -> Result<(), Box<dyn std::error::Error>> {
        let config: AtlasConfig = toml::from_str(
            r#"
                page_size = 64
                padding = 0
                [[bundle]]
                name = "boot"
                fonts = [{ name = "a", file = "a.ttf", px = 8, chars = "a", fallback = { file = "b.ttf" } }]
            "#,
        )?;
        let inputs = inputs(&config, Path::new("atlas.toml"))?;
        assert!(inputs.contains(&PathBuf::from("b.ttf")));
        Ok(())
    }
}
