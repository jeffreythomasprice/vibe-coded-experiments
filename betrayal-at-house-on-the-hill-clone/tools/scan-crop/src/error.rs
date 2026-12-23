use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("reading {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("reading PDF {path}: {source}")]
    Pdf { path: PathBuf, source: lopdf::Error },
    #[error("{path} page {page}: no image found")]
    NoImage { path: PathBuf, page: u32 },
    #[error("{path} page {page}: {source}")]
    Image {
        path: PathBuf,
        page: u32,
        source: image::ImageError,
    },
    #[error("writing {path}: {source}")]
    Write {
        path: PathBuf,
        source: image::ImageError,
    },
    #[error("parsing {path}: {source}")]
    Toml {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("{id} in {path}: crop {crop} is outside the {width}x{height} page")]
    OutOfBounds {
        path: PathBuf,
        id: String,
        crop: String,
        width: u32,
        height: u32,
    },
    #[error("{path}: {reason}")]
    Book { path: PathBuf, reason: String },
    #[error("running tesseract ({what}): {source}")]
    Tesseract {
        what: String,
        source: std::io::Error,
    },
    #[error("tesseract failed on {path}: {stderr}")]
    TesseractFailed { path: PathBuf, stderr: String },
    #[error("{id} in {path}: crop names page {page}, but the PDF has {pages}")]
    NoPage {
        path: PathBuf,
        id: String,
        page: u32,
        pages: u32,
    },
}

pub type Result<T> = std::result::Result<T, Error>;
