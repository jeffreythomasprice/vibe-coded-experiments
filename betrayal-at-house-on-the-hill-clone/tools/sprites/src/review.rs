//! Labelled, enlarged contact sheets, for checking the art by eye.

use std::path::{Path, PathBuf};

use fontdue::{Font, FontSettings};
use image::{Rgba, RgbaImage, imageops};

use crate::{SpriteError, image_error, save_png};

const FONT: &[u8] = include_bytes!("../../../assets/fonts/Early GameBoy/Early GameBoy.ttf");
/// The size that matches the font's pixel grid.
const PX: f32 = 8.0;
const BACKGROUND: Rgba<u8> = Rgba([96, 88, 80, 255]);
const WHITE: Rgba<u8> = Rgba([255; 4]);

/// How far the pen moves for `c`.
fn advance(font: &Font, c: char) -> u32 {
    match c {
        '_' => PX as u32,
        _ => font.metrics(c, PX).advance_width.round() as u32,
    }
}

fn draw_text(sheet: &mut RgbaImage, font: &Font, text: &str, mut x: u32, baseline: u32) {
    let mut put = |x: i64, y: i64| {
        if let (Ok(x), Ok(y)) = (u32::try_from(x), u32::try_from(y))
            && x < sheet.width()
            && y < sheet.height()
        {
            sheet.put_pixel(x, y, WHITE);
        }
    };
    for c in text.chars() {
        // The font has no underscore, which every id uses.
        if c == '_' {
            for i in 0..PX as u32 - 1 {
                put(i64::from(x + i), i64::from(baseline));
            }
        } else {
            let (metrics, coverage) = font.rasterize(c, PX);
            let top = i64::from(baseline) - i64::from(metrics.ymin) - metrics.height as i64;
            for (i, _) in coverage.iter().enumerate().filter(|(_, v)| **v >= 128) {
                put(
                    i64::from(x) + i64::from(metrics.xmin) + (i % metrics.width) as i64,
                    top + (i / metrics.width) as i64,
                );
            }
        }
        x += advance(font, c);
    }
}

/// Writes a contact sheet of `files` to `out`. Does nothing if there are none.
pub fn contact_sheet(
    files: &[PathBuf],
    out: &Path,
    zoom: u32,
    cols: u32,
) -> Result<(), SpriteError> {
    let font = Font::from_bytes(FONT, FontSettings::default()).map_err(SpriteError::Font)?;
    let mut items = Vec::new();
    for file in files {
        let image = image::open(file).map_err(image_error(file))?.to_rgba8();
        let image = imageops::resize(
            &image,
            image.width() * zoom,
            image.height() * zoom,
            imageops::FilterType::Nearest,
        );
        let name = file
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        items.push((name, image));
    }
    if items.is_empty() {
        return Ok(());
    }
    let label_width = |name: &str| name.chars().map(|c| advance(&font, c)).sum::<u32>();
    let cell_w = items
        .iter()
        .map(|(name, image)| image.width().max(label_width(name)))
        .fold(140, u32::max)
        + 16;
    let cell_h = items.iter().map(|(_, i)| i.height()).max().unwrap_or(0) + 28;
    let rows = (items.len() as u32).div_ceil(cols);
    let mut sheet = RgbaImage::from_pixel(cell_w * cols, cell_h * rows, BACKGROUND);
    for ((name, image), n) in items.iter().zip(0u32..) {
        let (x, y) = (n % cols * cell_w, n / cols * cell_h);
        imageops::overlay(
            &mut sheet,
            image,
            i64::from(x + (cell_w - image.width()) / 2),
            i64::from(y + cell_h - 24 - image.height()),
        );
        draw_text(&mut sheet, &font, name, x + 8, y + cell_h - 8);
    }
    save_png(sheet, out)?;
    tracing::info!(path = %out.display(), "contact sheet");
    Ok(())
}
