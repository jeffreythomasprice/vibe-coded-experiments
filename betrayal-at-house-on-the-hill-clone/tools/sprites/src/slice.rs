//! Cutting a generated sheet into one transparent, palette-locked PNG per thing.

use std::collections::BTreeMap;
use std::path::Path;

use image::{RgbImage, RgbaImage, imageops};

use crate::palette::{Plane, Style, quantize, shrink};
use crate::sheet::Manifest;
use crate::{SpriteError, image_error, save_png};

/// The color distance from the background that is still treated as background.
pub const TOLERANCE: f64 = 80.0;
/// Pixels per tile.
pub const TILE: u32 = 64;

/// The `q`th quantile of sorted values, interpolating between neighbours.
fn quantile(sorted: &[f64], q: f64) -> f64 {
    let position = q * sorted.len().saturating_sub(1) as f64;
    let low = position.floor() as usize;
    let high = position.ceil() as usize;
    let [a, b] = [low, high].map(|i| sorted.get(i).copied().unwrap_or_default());
    a + (b - a) * (position - low as f64)
}

fn distance(color: [u8; 3], other: [f64; 3]) -> f64 {
    (0..3)
        .map(|i| (f64::from(color[i]) - other[i]).powi(2))
        .sum::<f64>()
        .sqrt()
}

/// Whether a color leans as far to magenta as the background and its blends do.
fn magenta(color: [u8; 3]) -> bool {
    let [r, g, b] = color.map(i32::from);
    r - g > 50 && b - g > 50
}

/// The middle value of each channel.
fn median(colors: &[[u8; 3]]) -> [f64; 3] {
    std::array::from_fn(|i| {
        let mut channel: Vec<_> = colors.iter().map(|p| f64::from(p[i])).collect();
        channel.sort_by(f64::total_cmp);
        quantile(&channel, 0.5)
    })
}

/// Masks out the background, whose color is read from the sheet's border, or, if the model
/// drew a frame around the sheet, from the magenta inside it.
fn foreground(img: &RgbImage, tolerance: f64) -> Plane<bool> {
    let (width, height) = img.dimensions();
    let edge = |length: u32| (0..length.min(4)).chain(length.saturating_sub(4)..length);
    let border: Vec<[u8; 3]> = edge(height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .chain((0..height).flat_map(|y| edge(width).map(move |x| (x, y))))
        .map(|(x, y)| img.get_pixel(x, y).0)
        .collect();
    let mut background = median(&border);
    if !magenta(background.map(|c| c as u8)) {
        let inside: Vec<[u8; 3]> = img.pixels().map(|p| p.0).filter(|&p| magenta(p)).collect();
        // Only a sheet that is mostly background has one to speak of.
        if inside.len() * 5 > (width * height) as usize {
            background = median(&inside);
        }
    }
    let mut distances: Vec<_> = border.iter().map(|&p| distance(p, background)).collect();
    distances.sort_by(f64::total_cmp);
    let spread = quantile(&distances, 0.95);
    if spread > tolerance {
        tracing::warn!(
            spread = spread.round(),
            "background is uneven; inspect the output"
        );
    }
    let data = img
        .pixels()
        .map(|p| {
            // Edge pixels blended with the background keep a magenta tint; drop those
            // too. This also means sprites cannot contain magenta or purple.
            distance(p.0, background) > tolerance && !magenta(p.0)
        })
        .collect();
    Plane {
        width: width as usize,
        height: height as usize,
        data,
    }
}

/// Removes divider lines the model drew between cells despite being told not to.
fn erase_grid(mask: &mut Plane<bool>, rows: u32, cols: u32) -> bool {
    let mut erased = false;
    // First the horizontal lines, then the vertical ones.
    for (horizontal, cells) in [(true, rows), (false, cols)] {
        let (length, across) = if horizontal {
            (mask.height, mask.width)
        } else {
            (mask.width, mask.height)
        };
        let at = |i: usize, j: usize| if horizontal { (j, i) } else { (i, j) };
        let full: Vec<bool> = (0..length)
            .map(|i| {
                let set = (0..across)
                    .filter(|&j| {
                        let (x, y) = at(i, j);
                        mask.get(x, y)
                    })
                    .count();
                set as f64 / across as f64 > 0.7
            })
            .collect();
        let cell = length as f64 / f64::from(cells);
        let reach = (0.06 * cell).round_ties_even() as usize;
        for k in 0..=cells {
            let centre =
                (f64::from(k) * length as f64 / f64::from(cells)).round_ties_even() as usize;
            let near = centre.saturating_sub(reach)..length.min(centre + reach + 1);
            for i in near {
                if full.get(i) != Some(&true) {
                    continue;
                }
                for line in i.saturating_sub(2)..length.min(i + 3) {
                    for j in 0..across {
                        let (x, y) = at(line, j);
                        mask.set(x, y, false);
                    }
                }
                erased = true;
            }
        }
    }
    erased
}

/// A connected shape of the mask.
#[derive(Debug)]
struct Blob {
    /// Bounding box, excluding `right` and `bottom`.
    left: usize,
    top: usize,
    right: usize,
    bottom: usize,
    pixels: usize,
}

/// Finds the 8-connected shapes, numbered from 1 in the order a row by row scan meets
/// them. 0 in the returned plane is background.
fn label(mask: &Plane<bool>) -> (Plane<u32>, Vec<Blob>) {
    let mut labels = Plane::filled(mask.width, mask.height, 0u32);
    let mut blobs = Vec::new();
    let mut stack = Vec::new();
    for y in 0..mask.height {
        for x in 0..mask.width {
            if !mask.get(x, y) || labels.get(x, y) != 0 {
                continue;
            }
            let n = blobs.len() as u32 + 1;
            let mut blob = Blob {
                left: x,
                top: y,
                right: x + 1,
                bottom: y + 1,
                pixels: 0,
            };
            labels.set(x, y, n);
            stack.push((x, y));
            while let Some((x, y)) = stack.pop() {
                blob.left = blob.left.min(x);
                blob.right = blob.right.max(x + 1);
                blob.bottom = blob.bottom.max(y + 1);
                blob.pixels += 1;
                for ny in y.saturating_sub(1)..mask.height.min(y + 2) {
                    for nx in x.saturating_sub(1)..mask.width.min(x + 2) {
                        if mask.get(nx, ny) && labels.get(nx, ny) == 0 {
                            labels.set(nx, ny, n);
                            stack.push((nx, ny));
                        }
                    }
                }
            }
            blobs.push(blob);
        }
    }
    (labels, blobs)
}

/// The sprites cut from any number of sheets.
#[derive(Debug, Default)]
pub struct Cut {
    /// By thing id.
    pub sprites: BTreeMap<String, RgbaImage>,
    /// Set if an item was missing or items could not be told apart.
    pub incomplete: bool,
}

impl Cut {
    /// Removes the sprites with these ids, to be saved somewhere else.
    pub fn take<'a>(&mut self, ids: impl IntoIterator<Item = &'a str>) -> Self {
        let sprites = ids
            .into_iter()
            .filter_map(|id| self.sprites.remove_entry(id))
            .collect();
        Self {
            sprites,
            incomplete: self.incomplete,
        }
    }

    /// Writes each sprite to `<out>/<id>.png`.
    pub fn save(self, out: &Path) -> Result<(), SpriteError> {
        for (thing, sprite) in self.sprites {
            save_png(sprite, &out.join(format!("{thing}.png")))?;
        }
        Ok(())
    }
}

/// Cuts `sheet`, described by the `.json` beside it, into `cut`, replacing any sprite
/// that an earlier sheet gave for the same thing.
pub fn slice_sheet(
    sheet: &Path,
    tolerance: f64,
    tile: u32,
    cut: &mut Cut,
) -> Result<(), SpriteError> {
    slice_sheet_in(sheet, None, tolerance, tile, cut)
}

/// Like `slice_sheet`, but locked to `style`'s palette, if given, rather than the one the
/// sheet was generated for.
pub(crate) fn slice_sheet_in(
    sheet: &Path,
    style: Option<Style>,
    tolerance: f64,
    tile: u32,
    cut: &mut Cut,
) -> Result<(), SpriteError> {
    let mut meta = Manifest::load(&sheet.with_extension("json"))?;
    meta.style = style.unwrap_or(meta.style);
    let _span = tracing::info_span!("sheet", path = %sheet.display()).entered();
    let img = image::open(sheet).map_err(image_error(sheet))?.to_rgb8();
    slice_image(&img, &meta, tolerance, tile, cut);
    Ok(())
}

fn slice_image(img: &RgbImage, meta: &Manifest, tolerance: f64, tile: u32, cut: &mut Cut) {
    let mut mask = foreground(img, tolerance);
    if erase_grid(&mut mask, meta.rows, meta.cols) {
        tracing::info!("erased grid lines");
    }
    let (labels, blobs) = label(&mask);
    let cell_w = mask.width as f64 / f64::from(meta.cols);
    let cell_h = mask.height as f64 / f64::from(meta.rows);

    // Give each blob to the cell holding its center, so multi-part items (a flock of
    // crows) stay together and small drift does not matter.
    let mut cells: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for (i, blob) in blobs.iter().enumerate() {
        if blob.pixels < 20 {
            continue; // speckle
        }
        if (blob.bottom - blob.top) as f64 > cell_h * 1.15
            || (blob.right - blob.left) as f64 > cell_w * 1.15
        {
            tracing::warn!("a blob spans several cells (items touching or grid lines drawn)");
            cut.incomplete = true;
        }
        let cx = (blob.left + blob.right) as f64 / 2.0;
        let cy = (blob.top + blob.bottom) as f64 / 2.0;
        let cell = (cy / cell_h) as usize * meta.cols as usize + (cx / cell_w) as usize;
        cells.entry(cell).or_default().push(i);
    }

    let index = quantize(img, meta.style);
    let [tw, th] = meta.size.map(|v| v * tile);
    // The bounds of a cell's shapes, and the scale at which they fill the canvas.
    let bounds = |own: &[usize]| {
        let left = own.iter().map(|&b| blobs[b].left).min().unwrap_or(0);
        let top = own.iter().map(|&b| blobs[b].top).min().unwrap_or(0);
        let right = own.iter().map(|&b| blobs[b].right).max().unwrap_or(0);
        let bottom = own.iter().map(|&b| blobs[b].bottom).max().unwrap_or(0);
        let scale =
            (f64::from(tw) / (right - left) as f64).min(f64::from(th) / (bottom - top) as f64);
        (left, top, right, bottom, scale)
    };
    let shared = meta.uniform.then(|| {
        cells
            .iter()
            .filter(|&(&cell, _)| cell < meta.ids.len())
            .map(|(_, own)| bounds(own).4)
            .fold(f64::INFINITY, f64::min)
    });
    for (i, thing) in meta.ids.iter().enumerate() {
        let Some(own) = cells.get(&i) else {
            tracing::warn!(%thing, "missing");
            cut.incomplete = true;
            continue;
        };
        let (left, top, right, bottom, own_scale) = bounds(own);
        let (cw, ch) = (right - left, bottom - top);
        let mut crop_index = Plane::filled(cw, ch, 0u8);
        let mut crop_mask = Plane::filled(cw, ch, false);
        for y in 0..ch {
            for x in 0..cw {
                let label = labels.get(left + x, top + y) as usize;
                crop_index.set(x, y, index.get(left + x, top + y));
                crop_mask.set(x, y, label != 0 && own.contains(&(label - 1)));
            }
        }
        // Fit inside the sprite canvas, keeping the aspect ratio.
        let scale = shared.unwrap_or(own_scale);
        let fit = |v: usize| (v as f64 * scale).round_ties_even().max(1.0) as u32;
        let (w, h) = (fit(cw), fit(ch));
        let small = shrink(&crop_index, &crop_mask, w, h, meta.style);
        let mut canvas = RgbaImage::new(tw, th);
        // Centered left to right and resting on the bottom edge.
        imageops::replace(
            &mut canvas,
            &small,
            (i64::from(tw) - i64::from(w)) / 2,
            i64::from(th) - i64::from(h),
        );
        cut.sprites.insert(thing.clone(), canvas);
    }
    let extra: Vec<_> = cells.keys().filter(|&&c| c >= meta.ids.len()).collect();
    if !extra.is_empty() {
        tracing::warn!(?extra, "something was drawn in unused cells");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_around_the_sheet_is_not_taken_for_its_background() {
        let img = RgbImage::from_fn(40, 40, |x, y| {
            let framed = x < 4 || y < 4 || x >= 36 || y >= 36;
            let figure = (18..22).contains(&x) && (18..22).contains(&y);
            image::Rgb(if framed {
                [0, 0, 0]
            } else if figure {
                [20, 20, 20]
            } else {
                [255, 0, 255]
            })
        });
        let mask = foreground(&img, TOLERANCE);
        // The dark figure stays, and the magenta around it goes.
        assert!(mask.get(20, 20));
        assert!(!mask.get(10, 10));
    }

    #[test]
    fn a_cut_can_be_split_between_folders() -> Result<(), SpriteError> {
        let out = std::env::temp_dir().join(format!("sprites-cut-{}", std::process::id()));
        let mut cut = Cut::default();
        for id in ["chair", "skull"] {
            cut.sprites.insert(id.to_owned(), RgbaImage::new(2, 2));
        }
        let icons = cut.take(["skull", "never_cut"]);
        icons.save(&out.join("icons"))?;
        cut.save(&out.join("things"))?;
        assert!(out.join("icons/skull.png").exists() && !out.join("icons/chair.png").exists());
        assert!(out.join("things/chair.png").exists() && !out.join("things/skull.png").exists());
        std::fs::remove_dir_all(&out).map_err(crate::io_error(&out))
    }

    fn mask(rows: &[&str]) -> Plane<bool> {
        Plane {
            width: rows.first().map_or(0, |r| r.len()),
            height: rows.len(),
            data: rows
                .iter()
                .flat_map(|r| r.bytes().map(|b| b == b'#'))
                .collect(),
        }
    }

    #[test]
    fn labels_join_diagonals_and_follow_scan_order() {
        let (labels, blobs) = label(&mask(&["...#", "#...", ".#..", "...."]));
        assert_eq!(blobs.len(), 2);
        assert_eq!(labels.get(3, 0), 1);
        assert_eq!(labels.get(0, 1), 2);
        assert_eq!(labels.get(1, 2), 2);
        assert_eq!((blobs[1].left, blobs[1].right, blobs[1].pixels), (0, 2, 2));
    }

    #[test]
    fn quantiles_interpolate() {
        assert_eq!(quantile(&[1.0, 2.0, 3.0, 4.0], 0.5), 2.5);
        assert_eq!(quantile(&[0.0, 10.0], 0.95), 9.5);
    }

    /// The height of each sprite cut from a tall and a short box side by side.
    fn heights(uniform: bool) -> Vec<usize> {
        let magenta = image::Rgb([255, 0, 255]);
        let img = RgbImage::from_fn(200, 100, |x, y| {
            let tall = (30..70).contains(&x) && (10..90).contains(&y);
            let short = (130..170).contains(&x) && (50..90).contains(&y);
            if tall || short {
                image::Rgb([0, 0, 0])
            } else {
                magenta
            }
        });
        let meta = Manifest {
            style: Style::Nes,
            cols: 2,
            rows: 1,
            size: [1, 1],
            ids: vec!["tall".to_owned(), "short".to_owned()],
            uniform,
            reference: None,
            prompt: String::new(),
        };
        let mut cut = Cut::default();
        slice_image(&img, &meta, TOLERANCE, 64, &mut cut);
        ["tall", "short"]
            .iter()
            .filter_map(|id| cut.sprites.get(*id))
            .map(|sprite| {
                sprite
                    .rows()
                    .filter(|r| r.clone().any(|p| p[3] > 0))
                    .count()
            })
            .collect()
    }

    #[test]
    fn a_uniform_sheet_keeps_relative_sizes() {
        assert_eq!(heights(false), [64, 64]);
        assert_eq!(heights(true), [64, 32]);
    }

    #[test]
    fn grid_lines_are_erased() {
        let mut grid = mask(&[
            "..........",
            "..........",
            "..........",
            "..........",
            "..........",
            "##########",
            "..........",
            "..........",
            "..........",
            "..........",
        ]);
        assert!(erase_grid(&mut grid, 2, 1));
        assert!(grid.data.iter().all(|&set| !set));
    }
}
