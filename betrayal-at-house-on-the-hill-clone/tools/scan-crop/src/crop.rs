//! Cuts each piece listed in the transcriptions out of its scan.

use std::collections::btree_map::Entry as MapEntry;
use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::{Error, Result};
use crate::pdf::Scan;

#[derive(Deserialize)]
struct Crop {
    page: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    /// Entries that share one physical piece name it here, and share its crop.
    piece: Option<String>,
    crop: Option<Crop>,
}

#[derive(Deserialize, Default)]
struct Transcription {
    #[serde(default)]
    room: Vec<Entry>,
    #[serde(default)]
    character: Vec<Entry>,
    #[serde(default)]
    card: Vec<Entry>,
}

/// Crops every `*.toml` (or just those in `only`) in `ocr_dir` from the PDF of the same name in `raw_dir`.
pub fn run(raw_dir: &Path, ocr_dir: &Path, only: &[String]) -> Result<()> {
    let mut files: Vec<PathBuf> = read_dir(ocr_dir)?
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == "toml"))
        .collect();
    files.sort();
    for toml_path in files {
        let Some(stem) = toml_path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if !only.is_empty() && !only.iter().any(|o| o == stem) {
            continue;
        }
        let text = std::fs::read_to_string(&toml_path).map_err(|source| Error::Io {
            path: toml_path.clone(),
            source,
        })?;
        let parsed: Transcription = toml::from_str(&text).map_err(|source| Error::Toml {
            path: toml_path.clone(),
            source,
        })?;
        let scan = Scan::open(&raw_dir.join(format!("{stem}.pdf")))?;
        let out_dir = ocr_dir.join("images").join(stem);
        std::fs::create_dir_all(&out_dir).map_err(|source| Error::Io {
            path: out_dir.clone(),
            source,
        })?;

        // Decode each page once.
        let mut pages = BTreeMap::new();
        let mut written = HashSet::new();
        let entries = parsed
            .room
            .iter()
            .chain(&parsed.character)
            .chain(&parsed.card);
        for entry in entries {
            let Some(crop) = &entry.crop else {
                tracing::warn!(id = entry.id, file = stem, "no crop");
                continue;
            };
            let name = entry.piece.as_ref().unwrap_or(&entry.id).clone();
            if !written.insert(name.clone()) {
                continue;
            }
            if crop.page == 0 || crop.page > scan.page_count() {
                return Err(Error::NoPage {
                    path: toml_path,
                    id: entry.id.clone(),
                    page: crop.page,
                    pages: scan.page_count(),
                });
            }
            if let MapEntry::Vacant(slot) = pages.entry(crop.page) {
                slot.insert(scan.page_image(crop.page)?);
            }
            let page = &pages[&crop.page];
            if crop.w == 0
                || crop.h == 0
                || crop.x + crop.w > page.width()
                || crop.y + crop.h > page.height()
            {
                return Err(Error::OutOfBounds {
                    path: toml_path,
                    id: entry.id.clone(),
                    crop: format!("{},{} {}x{}", crop.x, crop.y, crop.w, crop.h),
                    width: page.width(),
                    height: page.height(),
                });
            }
            let out = out_dir.join(format!("{name}.png"));
            page.crop_imm(crop.x, crop.y, crop.w, crop.h)
                .save(&out)
                .map_err(|source| Error::Write { path: out, source })?;
        }
        tracing::info!(file = stem, images = written.len(), "cropped");
    }
    Ok(())
}

fn read_dir(dir: &Path) -> Result<Vec<PathBuf>> {
    let io = |source| Error::Io {
        path: dir.to_path_buf(),
        source,
    };
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(dir).map_err(io)? {
        paths.push(entry.map_err(io)?.path());
    }
    Ok(paths)
}
