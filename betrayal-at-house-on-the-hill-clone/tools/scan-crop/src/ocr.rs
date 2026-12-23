//! Runs tesseract over each page of a clean PDF, to give a draft to correct by eye.

use std::path::Path;
use std::process::Command;

use crate::error::{Error, Result};
use crate::pdf::Scan;

/// Writes `page-NN.png` and the draft `page-NN.txt` for each page of `pdf` into `work`,
/// then all the drafts in one `draft.txt` with a marker line before each page.
pub fn run(pdf: &Path, work: &Path, only: &[u32]) -> Result<()> {
    let scan = Scan::open(pdf)?;
    let stem = pdf.file_stem().and_then(|s| s.to_str()).unwrap_or("book");
    let dir = work.join(stem);
    let io = |path: &Path| {
        let path = path.to_path_buf();
        move |source| Error::Io { path, source }
    };
    std::fs::create_dir_all(&dir).map_err(io(&dir))?;

    let mut combined = String::new();
    for page in 1..=scan.page_count() {
        if !only.is_empty() && !only.contains(&page) {
            continue;
        }
        let png = dir.join(format!("page-{page:02}.png"));
        let base = dir.join(format!("page-{page:02}"));
        scan.page_image(page)?
            .save(&png)
            .map_err(|source| Error::Write {
                path: png.clone(),
                source,
            })?;
        let output = Command::new("tesseract")
            .arg(&png)
            .arg(&base)
            .args(["-l", "eng", "--psm", "3"])
            .output()
            .map_err(|source| Error::Tesseract {
                what: "page text".into(),
                source,
            })?;
        if !output.status.success() {
            return Err(Error::TesseractFailed {
                path: png,
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            });
        }
        let txt = base.with_extension("txt");
        let text = std::fs::read_to_string(&txt).map_err(io(&txt))?;
        tracing::info!(page, chars = text.len(), "read");
        combined.push_str(&format!("<!-- page {page} -->\n{text}\n"));
    }
    let draft = dir.join("draft.txt");
    std::fs::write(&draft, combined).map_err(io(&draft))?;
    tracing::info!(path = %draft.display(), "wrote draft");
    Ok(())
}
