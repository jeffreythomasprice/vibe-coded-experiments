//! Finds the pieces on a page: connected regions that are not white paper.

use image::{DynamicImage, Rgb, RgbImage};

/// A box in full-resolution page pixels.
#[derive(Debug, Clone, Copy)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// Work on a grid this many pixels to a cell.
const CELL: u32 = 8;
/// A cell is ink if its average brightness is below this.
const INK: u32 = 225;
/// Regions smaller than this many cells are specks and dust.
const MIN_CELLS: usize = 400;

pub fn regions(image: &DynamicImage) -> Vec<Region> {
    let rgb = image.to_rgb8();
    let (cw, ch) = (rgb.width().div_ceil(CELL), rgb.height().div_ceil(CELL));
    let mut ink = vec![false; (cw * ch) as usize];
    for cy in 0..ch {
        for cx in 0..cw {
            let (mut sum, mut n) = (0u32, 0u32);
            for y in (cy * CELL..((cy + 1) * CELL).min(rgb.height())).step_by(2) {
                for x in (cx * CELL..((cx + 1) * CELL).min(rgb.width())).step_by(2) {
                    let p = rgb.get_pixel(x, y).0;
                    sum += (p[0] as u32 + p[1] as u32 + p[2] as u32) / 3;
                    n += 1;
                }
            }
            ink[(cy * cw + cx) as usize] = n > 0 && sum / n < INK;
        }
    }

    let mut seen = vec![false; ink.len()];
    let mut found = Vec::new();
    for start in 0..ink.len() {
        if !ink[start] || seen[start] {
            continue;
        }
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (u32::MAX, u32::MAX, 0, 0);
        let mut count = 0;
        let mut stack = vec![start as u32];
        seen[start] = true;
        while let Some(i) = stack.pop() {
            count += 1;
            let (x, y) = (i % cw, i / cw);
            (min_x, max_x) = (min_x.min(x), max_x.max(x));
            (min_y, max_y) = (min_y.min(y), max_y.max(y));
            for (dx, dy) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx < 0 || ny < 0 || nx >= cw as i32 || ny >= ch as i32 {
                    continue;
                }
                let n = (ny as u32 * cw + nx as u32) as usize;
                if ink[n] && !seen[n] {
                    seen[n] = true;
                    stack.push(n as u32);
                }
            }
        }
        if count >= MIN_CELLS {
            found.push(Region {
                x: min_x * CELL,
                y: min_y * CELL,
                w: (max_x + 1 - min_x) * CELL,
                h: (max_y + 1 - min_y) * CELL,
            });
        }
    }
    // Reading order: rows of roughly one piece height, then left to right.
    found.sort_by_key(|r| (r.y / 400, r.x));
    found
}

/// The page, shrunk to a quarter, with each region boxed and numbered by position.
pub fn overlay(image: &DynamicImage, regions: &[Region]) -> RgbImage {
    let small = image
        .resize(
            image.width() / 4,
            image.height() / 4,
            image::imageops::FilterType::Triangle,
        )
        .to_rgb8();
    let mut out = small;
    for r in regions {
        let (x0, y0) = (r.x / 4, r.y / 4);
        let (x1, y1) = (
            ((r.x + r.w) / 4).min(out.width() - 1),
            ((r.y + r.h) / 4).min(out.height() - 1),
        );
        for x in x0..=x1 {
            for t in 0..2 {
                out.put_pixel(x, (y0 + t).min(y1), Rgb([255, 0, 0]));
                out.put_pixel(x, y1.saturating_sub(t).max(y0), Rgb([255, 0, 0]));
            }
        }
        for y in y0..=y1 {
            for t in 0..2 {
                out.put_pixel((x0 + t).min(x1), y, Rgb([255, 0, 0]));
                out.put_pixel(x1.saturating_sub(t).max(x0), y, Rgb([255, 0, 0]));
            }
        }
    }
    out
}
