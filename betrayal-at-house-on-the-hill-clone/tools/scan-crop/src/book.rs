//! Cuts a scanned book into one clean, upright page per PDF page.
//!
//! The scans were made one spread at a time on a flatbed scanner with the book's spine
//! toward the right. Each scan therefore shows one page flush against the top left corner
//! of the glass, with a strip of the facing page beyond the fold, and the rest of the glass
//! white. Every second scan has the book turned upside down, so its page is read from the
//! other side. The front and back covers are a single piece in the same corner.
//!
//! So a page is the box from the corner to the fold and to where the paper ends, found per
//! scan and then settled on as the median over the whole book, so every page comes out the
//! same size. The turn is read off the text by tesseract's orientation detection.

use std::path::{Path, PathBuf};
use std::process::Command;

use image::codecs::jpeg::JpegEncoder;
use image::imageops::{self, FilterType};
use image::{DynamicImage, Rgb, RgbImage};
use lopdf::content::{Content, Operation};
use lopdf::{Document, Object, Stream, dictionary};

use crate::detect::{self, Region};
use crate::error::{Error, Result};
use crate::pdf::Scan;

/// Scans are made at this resolution, which fixes the size of a page in the PDF.
const DPI: f32 = 300.0;
/// The scanner's lid is white, or a cool grey in its shadow; paper is warm and print is dark.
/// A pixel is paper if it is darker than this in any channel...
const INK: u8 = 200;
/// ...or if its red channel is this much above its blue.
const WARMTH: i32 = 6;
/// How far (in pixels) a scan's own fold or bottom edge may stray from the book's before it is reported.
const STRAY: u32 = 24;
/// The fold is looked for between these fractions of the scan's width.
const FOLD_RANGE: (f32, f32) = (0.55, 0.85);
/// The fold is compared with the columns this many pixels (nearest, farthest) either side.
const FOLD_SHOULDER: (u32, u32) = (12, 40);
/// Orientation detection is less sure than this: believe nothing and keep the scan as it is.
const MIN_CONFIDENCE: f32 = 2.0;

pub struct Options {
    pub clean: PathBuf,
    pub work: PathBuf,
    /// Scans (counted from 1) whose detected turn is wrong: turn them the other way.
    pub flip: Vec<u32>,
    /// Scans (counted from 1) to leave out of the clean book.
    pub skip: Vec<u32>,
    pub quality: u8,
}

/// What was measured on one scan, in pixels of the scan as it lies on the glass.
#[derive(Debug, Clone, Copy)]
struct Measure {
    width: u32,
    height: u32,
}

pub fn run(pdf: &Path, options: &Options) -> Result<()> {
    let scan = Scan::open(pdf)?;
    let count = scan.page_count();
    if count < 3 {
        return Err(Error::Book {
            path: pdf.to_path_buf(),
            reason: format!("expected a front cover, pages and a back cover, found {count} pages"),
        });
    }
    if options.skip.iter().any(|&s| s <= 1 || s >= count) {
        return Err(Error::Book {
            path: pdf.to_path_buf(),
            reason: format!("cannot skip a cover (scans 1 and {count}) or a scan beyond them"),
        });
    }
    let kept: Vec<u32> = (1..=count).filter(|s| !options.skip.contains(s)).collect();
    let stem = pdf.file_stem().and_then(|s| s.to_str()).unwrap_or("book");
    let work = options.work.join(stem);
    create_dir(&work)?;
    create_dir(&options.clean)?;

    // Pass one: measure every scan.
    let mut measures = Vec::new();
    for &page in &kept {
        let img = scan.page_image(page)?.to_rgb8();
        let m = if page == 1 || page == count {
            measure_cover(&img)
        } else {
            measure_inner(&img)
        };
        tracing::debug!(page, width = m.width, height = m.height, "measured");
        measures.push(Some(m));
    }
    let width = median(measures.iter().flatten().map(|m| m.width).collect());
    let height = median(measures.iter().flatten().map(|m| m.height).collect());
    tracing::info!(width, height, "page size in pixels");
    for (i, m) in measures.iter().flatten().enumerate() {
        if m.width.abs_diff(width) > STRAY || m.height.abs_diff(height) > STRAY {
            tracing::warn!(
                scan = kept[i],
                measured = format!("{}x{}", m.width, m.height),
                "differs from the page size; check its overlay"
            );
        }
    }

    // Pass two: cut, turn, write.
    let crop = Region {
        x: 0,
        y: 0,
        w: width,
        h: height,
    };
    let mut pages = Vec::new();
    for &page in &kept {
        let raw = scan.page_image(page)?.to_rgb8();
        let cut = cut(&raw, width, height);
        let detected = detect_turn(&cut, &work, page);
        let flipped = options.flip.contains(&page);
        let upside_down = detected ^ flipped;
        let number = pages.len() + 1;
        tracing::info!(page, number, upside_down, detected, flipped, "scan");
        let upright = if upside_down {
            imageops::rotate180(&cut)
        } else {
            cut
        };
        save(&upright, &work.join(format!("page-{number:02}.png")))?;
        save(
            &detect::overlay(&DynamicImage::ImageRgb8(raw), &[crop]),
            &work.join(format!("overlay-{page:02}.png")),
        )?;
        pages.push(upright);
    }
    save(&contact_sheet(&pages), &work.join("contact.png"))?;

    let jpegs = pages
        .iter()
        .map(|p| encode_jpeg(p, options.quality, &work))
        .collect::<Result<Vec<_>>>()?;
    let out = options.clean.join(format!("{stem}.pdf"));
    write_pdf(&out, &jpegs, (width, height))?;
    tracing::info!(path = %out.display(), pages = kept.len(), "wrote clean PDF");
    Ok(())
}

fn is_paper(p: &Rgb<u8>) -> bool {
    p.0[0].min(p.0[1]).min(p.0[2]) < INK || p.0[0] as i32 - p.0[2] as i32 > WARMTH
}

fn luminance(p: &Rgb<u8>) -> u32 {
    (p.0[0] as u32 + p.0[1] as u32 + p.0[2] as u32) / 3
}

/// The paper's extent from the top left corner: its last row and column that are mostly paper.
fn measure_cover(img: &RgbImage) -> Measure {
    let height = paper_height(img, img.width() / 3);
    let width = (0..img.width())
        .rev()
        .find(|&x| {
            let rows = (0..height).step_by(8);
            majority(rows.map(|y| is_paper(img.get_pixel(x, y))))
        })
        .map_or(0, |x| x + 1);
    Measure { width, height }
}

/// Where a page ends (at the fold) and where its paper ends at the bottom.
///
/// The fold is a thin dark line running the height of the page, so it is the column that is
/// darker than the columns a little way to both sides. The edge of a dark picture is darker on
/// one side only, and text only darkens some of the rows, so neither is mistaken for it.
fn measure_inner(img: &RgbImage) -> Measure {
    let height = paper_height(img, img.width() / 3);
    let columns: Vec<f32> = (0..img.width())
        .map(|x| {
            let rows = (0..height).step_by(4);
            let n = rows.clone().count().max(1) as f32;
            rows.map(|y| luminance(img.get_pixel(x, y)) as f32)
                .sum::<f32>()
                / n
        })
        .collect();
    let mean = |from: u32, to: u32| {
        let slice = &columns[from as usize..to as usize];
        slice.iter().sum::<f32>() / slice.len() as f32
    };
    let width = img.width();
    let from = ((width as f32 * FOLD_RANGE.0) as u32).max(FOLD_SHOULDER.1);
    let to = ((width as f32 * FOLD_RANGE.1) as u32).min(width - FOLD_SHOULDER.1);
    let fold = (from..to)
        .map(|x| {
            let left = mean(x - FOLD_SHOULDER.1, x - FOLD_SHOULDER.0);
            let right = mean(x + FOLD_SHOULDER.0, x + FOLD_SHOULDER.1);
            (x, left.min(right) - columns[x as usize])
        })
        .max_by(|a, b| a.1.total_cmp(&b.1));
    Measure {
        width: fold.map_or(from, |(x, _)| x),
        height,
    }
}

/// The row just below the last one that is mostly paper across the first `span` columns.
fn paper_height(img: &RgbImage, span: u32) -> u32 {
    (0..img.height())
        .rev()
        .find(|&y| majority((0..span).step_by(8).map(|x| is_paper(img.get_pixel(x, y)))))
        .map_or(0, |y| y + 1)
}

fn majority(flags: impl Iterator<Item = bool>) -> bool {
    let (yes, all) = flags.fold((0u32, 0u32), |(y, n), f| (y + f as u32, n + 1));
    all > 0 && yes * 2 > all
}

fn median(mut values: Vec<u32>) -> u32 {
    values.sort_unstable();
    values.get(values.len() / 2).copied().unwrap_or(0)
}

/// The box from the corner of the glass, padded with white where the scan is too small.
fn cut(img: &RgbImage, width: u32, height: u32) -> RgbImage {
    let mut out = RgbImage::from_pixel(width, height, Rgb([255, 255, 255]));
    let (w, h) = (width.min(img.width()), height.min(img.height()));
    let corner = imageops::crop_imm(img, 0, 0, w, h).to_image();
    imageops::replace(&mut out, &corner, 0, 0);
    out
}

/// Whether tesseract finds the page's text upside down. Anything it is unsure of (a cover,
/// a page of pictures) is taken as upright.
fn detect_turn(page: &RgbImage, work: &Path, scan: u32) -> bool {
    let small = imageops::resize(
        page,
        page.width() / 2,
        page.height() / 2,
        FilterType::Triangle,
    );
    let path = work.join(format!("osd-{scan:02}.png"));
    if let Err(error) = save(&small, &path) {
        tracing::warn!(scan, %error, "could not write image for orientation detection");
        return false;
    }
    let output = Command::new("tesseract")
        .arg(&path)
        .arg("stdout")
        .args(["--psm", "0"])
        .output();
    let _ = std::fs::remove_file(&path);
    let output = match output {
        Ok(o) => o,
        Err(error) => {
            tracing::warn!(scan, %error, "tesseract not run; assuming upright");
            return false;
        }
    };
    match parse_osd(&String::from_utf8_lossy(&output.stdout)) {
        Some((degrees, confidence)) if confidence >= MIN_CONFIDENCE => match degrees {
            0 => false,
            180 => true,
            other => {
                tracing::warn!(
                    scan,
                    degrees = other,
                    "turned by a quarter; assuming upright"
                );
                false
            }
        },
        found => {
            tracing::warn!(scan, ?found, "orientation unclear; assuming upright");
            false
        }
    }
}

/// The `Rotate:` and `Orientation confidence:` lines of tesseract's `--psm 0` output.
fn parse_osd(text: &str) -> Option<(u32, f32)> {
    let value = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key))
            .map(|v| v.trim().to_string())
    };
    Some((
        value("Rotate:")?.parse().ok()?,
        value("Orientation confidence:")?.parse().ok()?,
    ))
}

/// All pages shrunk into a grid, for checking them at a glance.
fn contact_sheet(pages: &[RgbImage]) -> RgbImage {
    const THUMB_W: u32 = 300;
    const GAP: u32 = 8;
    const COLUMNS: u32 = 6;
    let thumbs: Vec<RgbImage> = pages
        .iter()
        .map(|p| {
            let h = p.height() * THUMB_W / p.width().max(1);
            imageops::resize(p, THUMB_W, h.max(1), FilterType::Triangle)
        })
        .collect();
    let cell_h = thumbs.iter().map(|t| t.height()).max().unwrap_or(1);
    let rows = (thumbs.len() as u32).div_ceil(COLUMNS);
    let mut sheet = RgbImage::from_pixel(
        COLUMNS * (THUMB_W + GAP) + GAP,
        rows * (cell_h + GAP) + GAP,
        Rgb([90, 90, 90]),
    );
    for (i, t) in thumbs.iter().enumerate() {
        let (col, row) = (i as u32 % COLUMNS, i as u32 / COLUMNS);
        imageops::replace(
            &mut sheet,
            t,
            (GAP + col * (THUMB_W + GAP)) as i64,
            (GAP + row * (cell_h + GAP)) as i64,
        );
    }
    sheet
}

fn encode_jpeg(page: &RgbImage, quality: u8, work: &Path) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    JpegEncoder::new_with_quality(&mut bytes, quality)
        .encode_image(page)
        .map_err(|source| Error::Write {
            path: work.to_path_buf(),
            source,
        })?;
    Ok(bytes)
}

/// One page per JPEG, each drawn to fill a page of the size its pixels make at `DPI`.
fn write_pdf(path: &Path, jpegs: &[Vec<u8>], (width, height): (u32, u32)) -> Result<()> {
    let pdf_err = |source| Error::Pdf {
        path: path.to_path_buf(),
        source,
    };
    let (pw, ph) = (width as f32 * 72.0 / DPI, height as f32 * 72.0 / DPI);
    let mut doc = Document::with_version("1.5");
    let pages_id = doc.new_object_id();
    let mut kids = Vec::new();
    for jpeg in jpegs {
        let image = Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => width as i64,
                "Height" => height as i64,
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
                "Filter" => "DCTDecode",
            },
            jpeg.clone(),
        );
        let image_id = doc.add_object(image);
        let content = Content {
            operations: vec![
                Operation::new("q", vec![]),
                Operation::new(
                    "cm",
                    vec![pw.into(), 0.into(), 0.into(), ph.into(), 0.into(), 0.into()],
                ),
                Operation::new("Do", vec!["Im0".into()]),
                Operation::new("Q", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(
            dictionary! {},
            content.encode().map_err(pdf_err)?,
        ));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), pw.into(), ph.into()],
            "Contents" => content_id,
            "Resources" => dictionary! { "XObject" => dictionary! { "Im0" => image_id } },
        });
        kids.push(Object::Reference(page_id));
    }
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Count" => kids.len() as i64,
            "Kids" => kids,
        }),
    );
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    doc.save(path).map_err(|source| Error::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Ok(())
}

fn create_dir(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path).map_err(|source| Error::Io {
        path: path.to_path_buf(),
        source,
    })
}

fn save(image: &RgbImage, path: &Path) -> Result<()> {
    image.save(path).map_err(|source| Error::Write {
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glass(w: u32, h: u32) -> RgbImage {
        RgbImage::from_pixel(w, h, Rgb([254, 254, 254]))
    }

    fn paint(img: &mut RgbImage, x: u32, y: u32, w: u32, h: u32, c: [u8; 3]) {
        for yy in y..y + h {
            for xx in x..x + w {
                img.put_pixel(xx, yy, Rgb(c));
            }
        }
    }

    #[test]
    fn cover_extent_is_the_paper() {
        let mut img = glass(400, 600);
        paint(&mut img, 0, 0, 250, 380, [200, 180, 150]);
        let m = measure_cover(&img);
        assert_eq!((m.width, m.height), (250, 380));
    }

    #[test]
    fn fold_is_the_thin_dark_line() {
        let mut img = glass(900, 600);
        paint(&mut img, 0, 0, 900, 380, [235, 225, 210]);
        paint(&mut img, 512, 0, 1, 380, [150, 140, 120]);
        // A dark column outside the range must not win.
        paint(&mut img, 40, 0, 3, 380, [20, 20, 20]);
        let m = measure_inner(&img);
        assert_eq!((m.width, m.height), (512, 380));
    }

    #[test]
    fn dust_on_the_glass_is_not_paper() {
        let mut img = glass(400, 600);
        paint(&mut img, 0, 0, 250, 300, [200, 180, 150]);
        paint(&mut img, 10, 500, 20, 20, [0, 0, 0]);
        assert_eq!(measure_cover(&img).height, 300);
    }

    #[test]
    fn cut_pads_what_the_scan_lacks() {
        let img = RgbImage::from_pixel(10, 10, Rgb([0, 0, 0]));
        let out = cut(&img, 12, 8);
        assert_eq!(out.dimensions(), (12, 8));
        assert_eq!(out.get_pixel(0, 0).0, [0, 0, 0]);
        assert_eq!(out.get_pixel(11, 0).0, [255, 255, 255]);
    }

    #[test]
    fn reads_tesseract_orientation() {
        let text = "Page number: 0\nOrientation in degrees: 180\nRotate: 180\nOrientation confidence: 13.66\nScript: Latin\n";
        assert_eq!(parse_osd(text), Some((180, 13.66)));
        assert_eq!(parse_osd("Too few characters. Skipping this page\n"), None);
    }
}
