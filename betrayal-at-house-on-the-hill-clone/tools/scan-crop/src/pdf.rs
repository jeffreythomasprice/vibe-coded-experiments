//! Pulls the embedded page images out of a scanned PDF.

use std::path::Path;

use image::DynamicImage;
use lopdf::Document;

use crate::error::{Error, Result};

/// A PDF whose pages are each one embedded JPEG.
pub struct Scan {
    path: std::path::PathBuf,
    doc: Document,
}

impl Scan {
    pub fn open(path: &Path) -> Result<Self> {
        let doc = Document::load(path).map_err(|source| Error::Pdf {
            path: path.to_path_buf(),
            source,
        })?;
        Ok(Self {
            path: path.to_path_buf(),
            doc,
        })
    }

    pub fn page_count(&self) -> u32 {
        self.doc.get_pages().len() as u32
    }

    /// The image on a page, counted from 1.
    pub fn page_image(&self, page: u32) -> Result<DynamicImage> {
        let pages = self.doc.get_pages();
        let id = pages.get(&page).ok_or_else(|| Error::NoImage {
            path: self.path.clone(),
            page,
        })?;
        let images = self.doc.get_page_images(*id).map_err(|source| Error::Pdf {
            path: self.path.clone(),
            source,
        })?;
        let image = images.first().ok_or_else(|| Error::NoImage {
            path: self.path.clone(),
            page,
        })?;
        image::load_from_memory_with_format(image.content, image::ImageFormat::Jpeg).map_err(
            |source| Error::Image {
                path: self.path.clone(),
                page,
                source,
            },
        )
    }
}
