//! Generating floor and wall textures and turning them into seamless tiles.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use data::{GameData, Surface, Texture};
use image::{DynamicImage, RgbImage, imageops};

use crate::config::{ArtNotes, Recolor};
use crate::palette::{Plane, Style, quantize, rgb, shrink};
use crate::{Paths, SpriteError, image_error, imagegen, prompt, read_toml, save_png};

/// The textures with these ids.
pub fn find<'a>(data: &'a GameData, ids: &[String]) -> Result<Vec<&'a Texture>, SpriteError> {
    let get = |id: &String| data.textures.iter().find(|t| &t.id == id);
    let unknown: Vec<_> = ids.iter().filter(|id| get(id).is_none()).cloned().collect();
    if !unknown.is_empty() {
        return Err(SpriteError::UnknownIds(unknown));
    }
    Ok(ids.iter().filter_map(get).collect())
}

/// Where the generated image of `t` is kept.
pub(crate) fn raw_path(paths: &Paths, t: &Texture) -> PathBuf {
    paths.texture_raw.join(format!("{}.png", t.id))
}

/// Calls the model for one texture.
pub fn generate(paths: &Paths, t: &Texture, attempts: u32) -> Result<PathBuf, SpriteError> {
    let png = raw_path(paths, t);
    let notes: ArtNotes = read_toml(&paths.notes)?;
    imagegen::generate(
        &prompt::texture_prompt(t, &notes),
        (1024, 1024),
        None,
        &png,
        attempts,
    )?;
    tracing::info!(path = %png.display(), "generated");
    Ok(png)
}

/// Sum of squared differences of two runs of bytes.
fn squared_error(a: &[u8], b: &[u8]) -> u64 {
    a.iter()
        .zip(b)
        .map(|(&a, &b)| {
            let d = u32::from(a.abs_diff(b));
            u64::from(d * d)
        })
        .sum()
}

/// Makes the left and right edges join: finds the stretch of the image that best repeats,
/// crops to one period, then blends the start of the crop with what followed its end
/// along the least visible path.
fn wrap_columns(img: &RgbImage) -> RgbImage {
    let width = img.width() as usize;
    let height = img.height() as usize;
    let overlap = width / 16;
    if overlap == 0 || height == 0 {
        return img.clone();
    }
    let bytes = img.as_raw();
    let run = |x: usize, y: usize| {
        let start = (y * width + x) * 3;
        &bytes[start..start + overlap * 3]
    };

    let mut best = (f64::INFINITY, 0, width);
    for period in (width / 2..=width - overlap).step_by(2) {
        for x in (0..=width - period - overlap).step_by(4) {
            let error: u64 = (0..height)
                .step_by(4)
                .map(|y| squared_error(run(x, y), run(x + period, y)))
                .sum();
            let count = height.div_ceil(4) * overlap * 3;
            // Prefer keeping more of the image.
            let score =
                error as f64 / count as f64 * (1.0 + 0.2 * (1.0 - period as f64 / width as f64));
            if score < best.0 {
                best = (score, x, period);
            }
        }
    }
    let (_, x, period) = best;
    let mut out = imageops::crop_imm(img, x as u32, 0, period as u32, height as u32).to_image();

    // The cheapest path from top to bottom through the overlap.
    let mut total: Vec<Vec<u64>> = (0..height)
        .map(|y| {
            (0..overlap)
                .map(|i| {
                    let pixel = |x: usize| img.get_pixel(x as u32, y as u32).0;
                    squared_error(&pixel(x + i), &pixel(x + period + i))
                })
                .collect()
        })
        .collect();
    let cheapest = |row: &[u64], low: usize, high: usize| {
        (low..high.min(row.len()))
            .min_by_key(|&i| row[i])
            .unwrap_or(low)
    };
    for y in 1..height {
        let (above, below) = total.split_at_mut(y);
        let above = &above[y - 1];
        for (i, cost) in below[0].iter_mut().enumerate() {
            *cost += above[cheapest(above, i.saturating_sub(1), i + 2)];
        }
    }
    let mut seam = cheapest(&total[height - 1], 0, overlap);
    for y in (0..height).rev() {
        for i in 0..seam {
            let after = *img.get_pixel((x + period + i) as u32, y as u32);
            out.put_pixel(i as u32, y as u32, after);
        }
        if y > 0 {
            seam = cheapest(&total[y - 1], seam.saturating_sub(1), seam + 2);
        }
    }
    out
}

fn transpose(img: &RgbImage) -> RgbImage {
    RgbImage::from_fn(img.height(), img.width(), |x, y| *img.get_pixel(y, x))
}

fn color(path: &Path, value: &str) -> Result<[u8; 3], SpriteError> {
    u32::from_str_radix(value, 16)
        .ok()
        .filter(|_| value.len() == 6)
        .map(rgb)
        .ok_or_else(|| SpriteError::Color {
            path: path.to_owned(),
            value: value.to_owned(),
        })
}

/// Cuts the generated image of `t` into a `size` pixel tile in `out`, with a preview of
/// its repeats in `out/previews`.
pub fn tile(paths: &Paths, t: &Texture, out: &Path, size: u32) -> Result<(), SpriteError> {
    let raw = raw_path(paths, t);
    let mut img = wrap_columns(&image::open(&raw).map_err(image_error(&raw))?.to_rgb8());
    if t.surface != Surface::Wall {
        // Walls only repeat sideways; floors and fills repeat both ways.
        img = transpose(&wrap_columns(&transpose(&img)));
    }
    let index = quantize(&img, Style::Nes);
    let mask = Plane::filled(index.width, index.height, true);
    let mut small = DynamicImage::from(shrink(&index, &mask, size, size, Style::Nes)).to_rgb8();

    let recolor: Recolor = read_toml(&paths.recolor)?;
    if let Some(swaps) = recolor.get(&t.id) {
        let swaps = swaps
            .iter()
            .map(|(old, new)| Ok((color(&paths.recolor, old)?, color(&paths.recolor, new)?)))
            .collect::<Result<HashMap<_, _>, SpriteError>>()?;
        // Each pixel is swapped at most once, so swaps do not chain.
        for pixel in small.pixels_mut() {
            if let Some(&new) = swaps.get(&pixel.0) {
                pixel.0 = new;
            }
        }
    }

    let file = format!("{}.png", t.id);
    let path = out.join(&file);
    save_png(small.clone(), &path)?;

    // Preview the repeats: a single row of 3 for walls, else 3x3.
    let rows = if t.surface != Surface::Wall { 3 } else { 1 };
    let repeats = RgbImage::from_fn(size * 3, size * rows, |x, y| {
        *small.get_pixel(x % size, y % size)
    });
    let preview = imageops::resize(
        &repeats,
        repeats.width() * 3,
        repeats.height() * 3,
        imageops::FilterType::Nearest,
    );
    save_png(preview, &out.join("previews").join(file))?;
    tracing::info!(path = %path.display(), "tiled");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_periodic_image_is_cropped_to_whole_periods() {
        // Repeats every 10 columns.
        let img = RgbImage::from_fn(64, 8, |x, _| image::Rgb([(x % 10 * 20) as u8; 3]));
        let out = wrap_columns(&img);
        assert_eq!(out.width() % 10, 0);
        assert_eq!(out.height(), 8);
        for (x, y, pixel) in out.enumerate_pixels() {
            assert_eq!(pixel, img.get_pixel(x % 10, y));
        }
    }

    #[test]
    fn bad_colors_are_errors() {
        assert!(color(Path::new("recolor.toml"), "12345").is_err());
        assert!(color(Path::new("recolor.toml"), "zzzzzz").is_err());
    }
}
