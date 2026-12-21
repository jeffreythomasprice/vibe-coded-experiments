//! Calling the `image-gen` command, which costs money.

use std::path::Path;
use std::process::Command;

use crate::{SpriteError, create_dir, io_error};

const RATIOS: [(u32, u32); 9] = [
    (1, 1),
    (2, 3),
    (3, 2),
    (3, 4),
    (4, 3),
    (4, 5),
    (5, 4),
    (9, 16),
    (16, 9),
];

/// The size to ask for. Gemini rejects sizes that do not reduce exactly to one of its
/// ratios.
pub(crate) fn size_for(aspect: f64) -> (u32, u32) {
    let off = |(w, h): &(u32, u32)| (f64::from(*w) / f64::from(*h) / aspect).ln().abs();
    let (w, h) = RATIOS
        .into_iter()
        .min_by(|a, b| off(a).total_cmp(&off(b)))
        .unwrap_or((1, 1));
    let k = 1024 / w.max(h);
    (w * k, h * k)
}

/// Generates one image into `png`, which must not exist yet.
pub(crate) fn generate(
    prompt: &str,
    (width, height): (u32, u32),
    reference: Option<&Path>,
    png: &Path,
    attempts: u32,
) -> Result<(), SpriteError> {
    // Checked once, so that a retry may replace what a failed attempt left behind.
    if png.exists() {
        return Err(SpriteError::RawExists(png.to_owned()));
    }
    if let Some(parent) = png.parent() {
        create_dir(parent)?;
    }
    let mut command = Command::new("image-gen");
    command
        .args([
            "generate",
            prompt,
            "--provider",
            "gemini",
            "--rewrite",
            "never",
        ])
        .args([
            "--copies",
            "1",
            "-W",
            &width.to_string(),
            "-H",
            &height.to_string(),
        ])
        .arg("-o")
        .arg(png)
        .arg("--json");
    if let Some(reference) = reference {
        command.arg("--ref-image").arg(reference);
    }
    let mut attempt = 1;
    loop {
        let output = command.output().map_err(io_error(Path::new("image-gen")))?;
        if output.status.success() && png.exists() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        let skip = stderr.chars().count().saturating_sub(2000);
        let message = format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            stderr.chars().skip(skip).collect::<String>()
        );
        if attempt >= attempts {
            return Err(SpriteError::ImageGen(message));
        }
        tracing::debug!(path = %png.display(), %message, "image-gen failed, retrying");
        attempt += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_snap_to_supported_ratios() {
        assert_eq!(size_for(1.0), (1024, 1024));
        assert_eq!(size_for(1.5), (1023, 682));
        assert_eq!(size_for(3.0), (1024, 576));
    }
}
