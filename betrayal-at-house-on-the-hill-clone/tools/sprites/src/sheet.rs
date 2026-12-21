//! Generating one grid sheet of things, and the manifest written beside it.

use std::path::{Path, PathBuf};

use data::{GameData, Icon, Thing};
use serde::{Deserialize, Serialize};

use crate::config::ArtNotes;
use crate::palette::Style;
use crate::{Paths, SpriteError, imagegen, io_error, prompt, read_toml};

/// What `<sheet>.json` records about `<sheet>.png`.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Manifest {
    pub style: Style,
    pub cols: u32,
    pub rows: u32,
    pub size: [u32; 2],
    /// In reading order.
    pub ids: Vec<String>,
    /// Scale every item alike, as the frames of one animation need, instead of each to
    /// fill its canvas.
    #[serde(default)]
    pub uniform: bool,
    #[serde(rename = "ref")]
    pub reference: Option<String>,
    pub prompt: String,
}

impl Manifest {
    pub fn load(path: &Path) -> Result<Self, SpriteError> {
        let text = std::fs::read_to_string(path).map_err(io_error(path))?;
        serde_json::from_str(&text).map_err(|source| SpriteError::Json {
            path: path.to_owned(),
            source,
        })
    }

    pub fn save(&self, path: &Path) -> Result<(), SpriteError> {
        let text = serde_json::to_string_pretty(self).map_err(|source| SpriteError::Json {
            path: path.to_owned(),
            source,
        })?;
        std::fs::write(path, text).map_err(io_error(path))
    }
}

/// The style reference image to send along.
#[derive(Debug)]
pub enum Reference {
    /// `style_ref.png`, on NES grids only.
    Default,
    Image(PathBuf),
    None,
}

/// A sheet that is ready to be generated.
#[derive(Debug)]
pub struct Request {
    pub prompt: String,
    style: Style,
    cols: u32,
    rows: u32,
    size: [u32; 2],
    ids: Vec<String>,
    reference: Option<PathBuf>,
}

impl Request {
    pub fn new(
        paths: &Paths,
        data: &GameData,
        ids: &[String],
        style: Style,
        cols: u32,
        reference: Reference,
    ) -> Result<Self, SpriteError> {
        let find = |id: &String| data.things.iter().find(|t| &t.id == id);
        let unknown: Vec<_> = ids
            .iter()
            .filter(|id| find(id).is_none())
            .cloned()
            .collect();
        if !unknown.is_empty() {
            return Err(SpriteError::UnknownIds(unknown));
        }
        let things: Vec<&Thing> = ids.iter().filter_map(find).collect();
        let Some(size) = things.first().map(|t| t.size) else {
            return Err(SpriteError::UnfilledGrid);
        };
        if things.iter().any(|t| t.size != size) {
            return Err(SpriteError::MixedSizes);
        }
        let count = things.len() as u32;
        let cols = cols.clamp(1, count);
        if !count.is_multiple_of(cols) {
            return Err(SpriteError::UnfilledGrid);
        }
        let rows = count / cols;
        let reference = match reference {
            // A single item with a sheet as reference makes the model redraw the whole
            // sheet.
            Reference::Default => (count > 1 && style == Style::Nes && paths.style_ref.exists())
                .then(|| paths.style_ref.clone()),
            Reference::Image(path) => Some(path),
            Reference::None => None,
        };
        let notes: ArtNotes = read_toml(&paths.notes)?;
        Ok(Self {
            prompt: prompt::thing_prompt(&things, cols, rows, style, reference.is_some(), &notes),
            style,
            cols,
            rows,
            size,
            ids: ids.to_vec(),
            reference,
        })
    }

    /// A sheet of the interface's icons. No style reference, which is of furniture.
    pub(crate) fn icons(
        paths: &Paths,
        data: &GameData,
        ids: &[String],
        cols: u32,
    ) -> Result<Self, SpriteError> {
        let all = data.all_icons();
        let find = |id: &String| all.iter().find(|icon| &icon.id == id);
        let unknown: Vec<_> = ids
            .iter()
            .filter(|id| find(id).is_none())
            .cloned()
            .collect();
        if !unknown.is_empty() {
            return Err(SpriteError::UnknownIds(unknown));
        }
        let icons: Vec<&Icon> = ids.iter().filter_map(find).collect();
        let count = icons.len() as u32;
        let cols = cols.clamp(1, count.max(1));
        if count == 0 || !count.is_multiple_of(cols) {
            return Err(SpriteError::UnfilledGrid);
        }
        let rows = count / cols;
        let notes: ArtNotes = read_toml(&paths.notes)?;
        Ok(Self {
            prompt: prompt::icon_prompt(&icons, cols, rows, &notes),
            style: Style::Nes,
            cols,
            rows,
            size: [1, 1],
            ids: ids.to_vec(),
            reference: None,
        })
    }

    /// Writes `<out>.png` and `<out>.json`, and returns the former's path.
    pub fn generate(&self, out: &Path, attempts: u32) -> Result<PathBuf, SpriteError> {
        let [w, h] = self.size;
        let aspect = f64::from(self.cols * w) / f64::from(self.rows * h);
        let png = out.with_extension("png");
        imagegen::generate(
            &self.prompt,
            imagegen::size_for(aspect),
            self.reference.as_deref(),
            &png,
            attempts,
        )?;
        Manifest {
            style: self.style,
            cols: self.cols,
            rows: self.rows,
            size: self.size,
            ids: self.ids.clone(),
            uniform: false,
            reference: self.reference.as_ref().map(|p| p.display().to_string()),
            prompt: self.prompt.clone(),
        }
        .save(&out.with_extension("json"))?;
        Ok(png)
    }
}
