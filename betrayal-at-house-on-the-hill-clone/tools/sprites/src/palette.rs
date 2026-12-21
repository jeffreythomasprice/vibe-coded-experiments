//! Locking images to a palette and shrinking them.

use std::collections::HashMap;

use clap::ValueEnum;
use image::{RgbImage, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    Nes,
    Gb,
    /// NES with the skin, hair and cloth tones that faces need, for the characters.
    Cast,
}

/// Darkest to lightest. Generated greys map onto these by brightness.
const GB: [u32; 4] = [0x0f380f, 0x306230, 0x8bac0f, 0x9bbc0f];

/// The standard NES colors, then dark muted ones it lacks, without which greys and olives
/// snap to teal or brown.
#[rustfmt::skip]
const NES: [u32; 64] = [
    0x7c7c7c, 0x0000fc, 0x0000bc, 0x4428bc, 0x940084, 0xa80020, 0xa81000, 0x881400, 0x503000,
    0x007800, 0x006800, 0x005800, 0x004058, 0x000000, 0xbcbcbc, 0x0078f8, 0x0058f8, 0x6844fc,
    0xd800cc, 0xe40058, 0xf83800, 0xe45c10, 0xac7c00, 0x00b800, 0x00a800, 0x00a844, 0x008888,
    0xf8f8f8, 0x3cbcfc, 0x6888fc, 0x9878f8, 0xf878f8, 0xf85898, 0xf87858, 0xfca044, 0xf8b800,
    0xb8f818, 0x58d854, 0x58f898, 0x00e8d8, 0x787878, 0xfcfcfc, 0xa4e4fc, 0xb8b8f8, 0xd8b8f8,
    0xf8b8f8, 0xf8a4c0, 0xf0d0b0, 0xfce0a8, 0xf8d878, 0xd8f878, 0xb8f8b8, 0xb8f8d8, 0x00fcfc,
    0x282828, 0x484848, 0x686868, 0x383828, 0x585838, 0x483830, 0x685048, 0x284028, 0x303048,
    0x601820,
];

/// Without these, skin snaps to grey and pale hair to bright yellow. The second half are
/// dim tones, which candlelight needs.
#[rustfmt::skip]
const FLESH: [u32; 24] = [
    0xe0b894, 0xc89878, 0xb08468, 0x946c50, 0x7c5438, 0x603c28, 0x442818,
    0xd8c488, 0xb09c68, 0xe0d8c4, 0x283454, 0x586038, 0x802830, 0x6c2c20,
    0x8c7c54, 0x706444, 0x544830, 0x382c20, 0x201810, 0x141c28, 0x202c40,
    0x202418, 0x101010, 0x381418,
];

const CAST: [u32; NES.len() + FLESH.len()] = {
    let mut colors = [0; NES.len() + FLESH.len()];
    let mut i = 0;
    while i < colors.len() {
        colors[i] = if i < NES.len() {
            NES[i]
        } else {
            FLESH[i - NES.len()]
        };
        i += 1;
    }
    colors
};

pub(crate) fn rgb(color: u32) -> [u8; 3] {
    let [_, r, g, b] = color.to_be_bytes();
    [r, g, b]
}

impl Style {
    fn colors(self) -> &'static [u32] {
        match self {
            Self::Nes => &NES,
            Self::Gb => &GB,
            Self::Cast => &CAST,
        }
    }
}

/// A row-major grid of values, such as a mask or palette indices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Plane<T> {
    pub width: usize,
    pub height: usize,
    pub data: Vec<T>,
}

impl<T: Copy> Plane<T> {
    pub fn filled(width: usize, height: usize, value: T) -> Self {
        Self {
            width,
            height,
            data: vec![value; width * height],
        }
    }

    pub fn get(&self, x: usize, y: usize) -> T {
        self.data[y * self.width + x]
    }

    pub fn set(&mut self, x: usize, y: usize, value: T) {
        self.data[y * self.width + x] = value;
    }
}

/// Converts sRGB to Oklab, where distance tracks how different colors look.
fn oklab(color: [u8; 3]) -> [f64; 3] {
    const TO_LMS: [[f64; 3]; 3] = [
        [0.4122214708, 0.2119034982, 0.0883024619],
        [0.5363325363, 0.6806995451, 0.2817188376],
        [0.0514459929, 0.1073969566, 0.6299787005],
    ];
    const TO_LAB: [[f64; 3]; 3] = [
        [0.2104542553, 1.9779984951, 0.0259040371],
        [0.7936177850, -2.4285922050, 0.7827717662],
        [-0.0040720468, 0.4505937099, -0.8086757660],
    ];
    let apply = |v: [f64; 3], m: &[[f64; 3]; 3]| -> [f64; 3] {
        std::array::from_fn(|j| v[0] * m[0][j] + v[1] * m[1][j] + v[2] * m[2][j])
    };
    let linear = color.map(|c| {
        let c = f64::from(c) / 255.0;
        if c > 0.04045 {
            ((c + 0.055) / 1.055).powf(2.4)
        } else {
            c / 12.92
        }
    });
    apply(apply(linear, &TO_LMS).map(f64::cbrt), &TO_LAB)
}

/// Returns a palette index for every pixel.
pub(crate) fn quantize(img: &RgbImage, style: Style) -> Plane<u8> {
    let data = match style {
        Style::Gb => img
            .pixels()
            .map(|p| {
                let [r, g, b] = p.0.map(f64::from);
                let luma = r * 0.299 + g * 0.587 + b * 0.114;
                ((luma / 256.0 * 4.0) as i64).clamp(0, 3) as u8
            })
            .collect(),
        Style::Nes | Style::Cast => {
            let palette: Vec<_> = style.colors().iter().map(|&c| oklab(rgb(c))).collect();
            let mut nearest = HashMap::new();
            img.pixels()
                .map(|p| {
                    *nearest.entry(p.0).or_insert_with(|| {
                        let lab = oklab(p.0);
                        let mut best = (f64::INFINITY, 0);
                        for (i, other) in palette.iter().enumerate() {
                            let distance: f64 = (0..3).map(|k| (lab[k] - other[k]).powi(2)).sum();
                            if distance < best.0 {
                                best = (distance, i as u8);
                            }
                        }
                        best.1
                    })
                })
                .collect()
        }
    };
    Plane {
        width: img.width() as usize,
        height: img.height() as usize,
        data,
    }
}

/// `count + 1` evenly spaced block edges from 0 to `length`, rounded down.
fn edges(length: usize, count: usize) -> Vec<usize> {
    let step = length as f64 / count as f64;
    (0..count)
        .map(|i| (i as f64 * step) as usize)
        .chain([length])
        .collect()
}

/// Downscales by taking each block's most common color, which keeps edges hard. Blocks
/// that are mostly outside `mask` come out transparent.
pub(crate) fn shrink(
    index: &Plane<u8>,
    mask: &Plane<bool>,
    width: u32,
    height: u32,
    style: Style,
) -> RgbaImage {
    let palette = style.colors();
    let xs = edges(mask.width, width as usize);
    let ys = edges(mask.height, height as usize);
    RgbaImage::from_fn(width, height, |x, y| {
        let (x, y) = (x as usize, y as usize);
        let columns = xs[x]..xs[x + 1].max(xs[x] + 1);
        let rows = ys[y]..ys[y + 1].max(ys[y] + 1);
        let area = columns.len() * rows.len();
        let mut counts = [0usize; CAST.len()];
        let mut inside = 0;
        for row in rows {
            for column in columns.clone() {
                if mask.get(column, row) {
                    counts[usize::from(index.get(column, row))] += 1;
                    inside += 1;
                }
            }
        }
        if (inside as f64 / area as f64) < 0.4 {
            return Rgba([0; 4]);
        }
        // The lowest index wins a tie.
        let mut best = 0;
        for i in 1..palette.len() {
            if counts[i] > counts[best] {
                best = i;
            }
        }
        let [r, g, b] = rgb(palette[best]);
        Rgba([r, g, b, 255])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oklab_of_black_and_white() {
        assert!(oklab([0; 3]).iter().all(|v| v.abs() < 1e-6));
        let white = oklab([255; 3]);
        assert!((white[0] - 1.0).abs() < 1e-6);
        assert!(white[1].abs() < 1e-6 && white[2].abs() < 1e-6);
    }

    #[test]
    fn edges_cover_the_whole_length() {
        assert_eq!(edges(10, 4), [0, 2, 5, 7, 10]);
        assert_eq!(edges(2, 4), [0, 0, 1, 1, 2]);
    }

    #[test]
    fn palette_colors_map_to_themselves() {
        let img = RgbImage::from_fn(NES.len() as u32, 1, |x, _| image::Rgb(rgb(NES[x as usize])));
        let index = quantize(&img, Style::Nes);
        for (x, &i) in index.data.iter().enumerate() {
            assert_eq!(NES[usize::from(i)], NES[x]);
        }
    }
}
