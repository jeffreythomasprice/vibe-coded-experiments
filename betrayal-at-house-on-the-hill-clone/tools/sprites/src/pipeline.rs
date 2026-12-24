//! The whole build: plan, generate what is missing, process and review.

use std::collections::HashSet;
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use data::{GameData, Icon, Texture, Thing};

use crate::palette::Style;
use crate::plan::{Sheet, plan, plan_icons};
use crate::sheet::{Manifest, Reference, Request};
use crate::{
    Paths, SpriteError, character, create_dir, files, io_error, pngs, review, slice, texture,
};

/// Every model call of a build is tried this often.
const ATTEMPTS: u32 = 2;

/// Ids that already have a generated sheet.
fn covered(paths: &Paths) -> Result<HashSet<String>, SpriteError> {
    let mut ids = HashSet::new();
    for manifest in files(&paths.raw, "json")? {
        ids.extend(Manifest::load(&manifest)?.ids);
    }
    Ok(ids)
}

fn missing_things<'a>(paths: &Paths, data: &'a GameData) -> Result<Vec<&'a Thing>, SpriteError> {
    let covered = covered(paths)?;
    Ok(data
        .things
        .iter()
        .filter(|t| !covered.contains(&t.id))
        .collect())
}

fn missing_icons<'a>(paths: &Paths, icons: &'a [Icon]) -> Result<Vec<&'a Icon>, SpriteError> {
    let covered = covered(paths)?;
    Ok(icons
        .iter()
        .filter(|icon| !covered.contains(&icon.id))
        .collect())
}

fn icon_sheets(icons: &[&Icon], single: bool) -> Result<Vec<Sheet>, SpriteError> {
    let ids: Vec<String> = icons.iter().map(|icon| icon.id.clone()).collect();
    if single {
        return Ok(ids
            .into_iter()
            .map(|id| Sheet {
                size: [1, 1],
                cols: 1,
                ids: vec![id],
            })
            .collect());
    }
    plan_icons(&ids)
}

fn missing_textures<'a>(paths: &Paths, data: &'a GameData) -> Vec<&'a Texture> {
    data.textures
        .iter()
        .filter(|t| !texture::raw_path(paths, t).exists())
        .collect()
}

/// A description of the calls a run would make.
pub fn plan_text(paths: &Paths) -> Result<String, SpriteError> {
    let data = paths.data()?;
    let mut text = String::new();
    for sheet in plan(&missing_things(paths, &data)?)? {
        let [w, h] = sheet.size;
        // Writing to a String cannot fail.
        let _ = writeln!(text, "{w}x{h} cols={}: {}", sheet.cols, sheet.ids.join(" "));
    }
    for sheet in icon_sheets(&missing_icons(paths, &data.all_icons())?, false)? {
        let _ = writeln!(text, "icons cols={}: {}", sheet.cols, sheet.ids.join(" "));
    }
    let _ = writeln!(text, "textures: {}", missing_textures(paths, &data).len());
    for work in character::missing(paths, character::subjects(&data))? {
        let images = match (work.portrait, work.sheet) {
            (true, true) => "portrait and sheet",
            (true, false) => "portrait",
            _ => "sheet",
        };
        let _ = writeln!(text, "character {}: {images}", work.subject.id());
    }
    Ok(text)
}

/// The model calls for one item.
enum Job<'a> {
    Character {
        work: character::Work<'a>,
        number: u32,
    },
    Sheet {
        sheet: Sheet,
        out: PathBuf,
    },
    IconSheet {
        sheet: Sheet,
        out: PathBuf,
    },
    Texture(&'a Texture),
}

impl Job<'_> {
    fn label(&self) -> String {
        match self {
            Self::Character { work, .. } => work.subject.id().to_owned(),
            Self::Sheet { sheet, .. } | Self::IconSheet { sheet, .. } => sheet.ids.join(" "),
            Self::Texture(t) => t.id.clone(),
        }
    }

    fn run(&self, paths: &Paths, data: &GameData) -> Result<(), SpriteError> {
        match self {
            Self::Character { work, number } => work.generate(paths, *number, ATTEMPTS)?,
            Self::Sheet { sheet, out } => {
                Request::new(
                    paths,
                    data,
                    &sheet.ids,
                    Style::Nes,
                    sheet.cols,
                    Reference::Default,
                )?
                .generate(out, ATTEMPTS)?;
            }
            Self::IconSheet { sheet, out } => {
                Request::icons(paths, data, &sheet.ids, sheet.cols)?.generate(out, ATTEMPTS)?;
            }
            Self::Texture(t) => {
                texture::generate(paths, t, ATTEMPTS)?;
            }
        }
        Ok(())
    }
}

/// The number after the highest one used in `folder`, so that newer images sort last.
fn next_number(folder: &Path) -> Result<u32, SpriteError> {
    let used = files(folder, "png")?
        .iter()
        .filter_map(|f| f.file_stem()?.to_str()?.split('-').next()?.parse().ok())
        .max();
    Ok(used.map_or(1, |n: u32| n + 1))
}

/// What a build is to draw.
#[derive(Default)]
struct Wanted<'a> {
    things: Vec<&'a Thing>,
    textures: Vec<&'a Texture>,
    icons: Vec<&'a Icon>,
    characters: Vec<character::Work<'a>>,
}

/// Runs the model calls, `jobs` at a time. A failed call is logged, not fatal, so that
/// the rest of the paid-for work still gets processed.
fn generate_all(
    paths: &Paths,
    data: &GameData,
    wanted: Wanted,
    jobs: usize,
    single: bool,
) -> Result<(), SpriteError> {
    let Wanted {
        things,
        textures,
        icons,
        characters,
    } = wanted;
    let sheets = if single {
        things
            .iter()
            .map(|t| Sheet {
                size: t.size,
                cols: 1,
                ids: vec![t.id.clone()],
            })
            .collect()
    } else {
        plan(&things)?
    };
    let icon_sheets = icon_sheets(&icons, single)?;
    let things_and_icons = (sheets.into_iter().map(|sheet| (sheet, false)))
        .chain(icon_sheets.into_iter().map(|sheet| (sheet, true)));
    let work: Vec<Job> = things_and_icons
        .zip(next_number(&paths.raw)?..)
        .map(|((sheet, icons), n)| {
            let [w, h] = sheet.size;
            let out = paths.raw.join(format!("{n:04}-{w}x{h}"));
            if icons {
                Job::IconSheet { sheet, out }
            } else {
                Job::Sheet { sheet, out }
            }
        })
        .chain(textures.iter().map(|&t| Job::Texture(t)))
        .chain(
            characters
                .into_iter()
                // A portrait and a sheet take a number each.
                .zip((next_number(&paths.character_raw)?..).step_by(2))
                .map(|(work, number)| Job::Character { work, number }),
        )
        .collect();
    tracing::info!(items = work.len(), "calling the model");

    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..jobs.max(1) {
            scope.spawn(|| {
                while let Some(job) = work.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let result = job.run(paths, data);
                    let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                    let progress = format!("{n}/{}", work.len());
                    match result {
                        Ok(()) => tracing::info!(%progress, items = %job.label(), "ok"),
                        Err(error) => {
                            tracing::error!(%progress, items = %job.label(), %error, "failed");
                        }
                    }
                }
            });
        }
    });
    Ok(())
}

/// Writes contact sheets of at most `per_page` sprites, in alphabetical order.
fn review_folder(
    paths: &Paths,
    folder: &Path,
    name: &str,
    per_page: usize,
) -> Result<(), SpriteError> {
    let prefix = format!("{name}-");
    for old in pngs(&paths.review)? {
        let stale = old
            .file_name()
            .is_some_and(|f| f.to_string_lossy().starts_with(&prefix));
        if stale {
            std::fs::remove_file(&old).map_err(io_error(&old))?;
        }
    }
    for (page, files) in (1..).zip(pngs(folder)?.chunks(per_page)) {
        let out = paths.review.join(format!("{name}-{page:02}.png"));
        review::contact_sheet(files, &out, 2, 6)?;
    }
    Ok(())
}

/// Cuts every raw image again and remakes the contact sheets. No model calls.
pub fn process(paths: &Paths, data: &GameData) -> Result<(), SpriteError> {
    // Numbered, so newer redos win. Written once at the end, so that a redone sprite
    // is not rewritten on every run.
    let mut cut = slice::Cut::default();
    for sheet in pngs(&paths.raw)? {
        if sheet.with_extension("json").exists() {
            // What could not be cut is logged and shows up in the summary below.
            slice::slice_sheet(&sheet, slice::TOLERANCE, slice::TILE, &mut cut)?;
        } else {
            tracing::warn!(path = %sheet.display(), "skipping a sheet with no manifest");
        }
    }
    let all_icons = data.all_icons();
    let icons = cut.take(all_icons.iter().map(|icon| icon.id.as_str()));
    icons.save(&paths.icons)?;
    cut.save(&paths.things)?;
    for t in &data.textures {
        if texture::raw_path(paths, t).exists() {
            texture::tile(paths, t, &paths.textures, slice::TILE)?;
        }
    }
    review_folder(paths, &paths.things, "things", 36)?;
    review_folder(paths, &paths.icons, "icons", 36)?;
    review_folder(paths, &paths.textures.join("previews"), "textures", 12)?;

    let summary = |kind: &str, folder: &Path, ids: Vec<&String>| {
        let missing: Vec<_> = ids
            .iter()
            .filter(|id| !folder.join(format!("{id}.png")).exists())
            .collect();
        let built = format!("{}/{}", ids.len() - missing.len(), ids.len());
        if missing.is_empty() {
            tracing::info!(kind, %built, "built");
        } else {
            tracing::warn!(kind, %built, ?missing, "built");
        }
    };
    summary(
        "icons",
        &paths.icons,
        all_icons.iter().map(|icon| &icon.id).collect(),
    );
    summary(
        "things",
        &paths.things,
        data.things.iter().map(|t| &t.id).collect(),
    );
    summary(
        "textures",
        &paths.textures,
        data.textures.iter().map(|t| &t.id).collect(),
    );
    character::process(paths, data)
}

/// Generates whatever is missing, then processes everything.
pub fn run(paths: &Paths, jobs: usize) -> Result<(), SpriteError> {
    let data = paths.data()?;
    create_dir(&paths.texture_raw)?;
    let all_icons = data.all_icons();
    let wanted = Wanted {
        things: missing_things(paths, &data)?,
        textures: missing_textures(paths, &data),
        icons: missing_icons(paths, &all_icons)?,
        characters: character::missing(paths, character::subjects(&data))?,
    };
    generate_all(paths, &data, wanted, jobs, false)?;
    process(paths, &data)
}

/// Generates what these characters are missing, then processes everything.
pub fn characters(paths: &Paths, ids: &[String], jobs: usize) -> Result<(), SpriteError> {
    let data = paths.data()?;
    let characters = character::missing(paths, character::find(&data, ids)?)?;
    let wanted = Wanted {
        characters,
        ..Wanted::default()
    };
    generate_all(paths, &data, wanted, jobs, false)?;
    process(paths, &data)
}

/// The prompts `characters` would send.
pub fn character_prompts(paths: &Paths, ids: &[String]) -> Result<String, SpriteError> {
    let data = paths.data()?;
    let characters = character::find(&data, ids)?;
    Ok(characters.iter().map(character::prompts).collect())
}

/// Which of a character's images `redo` replaces.
#[derive(Debug, Clone, Copy)]
pub struct Images {
    pub portrait: bool,
    pub sheet: bool,
}

/// Moves a rejected texture image out of the way, keeping it.
fn reject(paths: &Paths, t: &Texture) -> Result<(), SpriteError> {
    let old = texture::raw_path(paths, t);
    if !old.exists() {
        return Ok(());
    }
    let rejected = paths.texture_raw.join("rejected");
    create_dir(&rejected)?;
    let mut n = 0;
    let new = loop {
        let candidate = rejected.join(format!("{}-{n}.png", t.id));
        if !candidate.exists() {
            break candidate;
        }
        n += 1;
    };
    std::fs::rename(&old, &new).map_err(io_error(&old))
}

/// Generates fresh images for `ids`, then processes everything.
pub fn redo(
    paths: &Paths,
    ids: &[String],
    single: bool,
    images: Images,
    jobs: usize,
) -> Result<(), SpriteError> {
    let data = paths.data()?;
    let things: Vec<_> = data.things.iter().filter(|t| ids.contains(&t.id)).collect();
    let textures: Vec<_> = data
        .textures
        .iter()
        .filter(|t| ids.contains(&t.id))
        .collect();
    let all_icons = data.all_icons();
    let icons: Vec<_> = all_icons.iter().filter(|i| ids.contains(&i.id)).collect();
    let characters: Vec<_> = character::subjects(&data)
        .into_iter()
        .filter(|subject| ids.iter().any(|id| id == subject.id()))
        .map(|subject| character::Work {
            portrait: images.portrait && matches!(subject, character::Subject::Person(_)),
            sheet: images.sheet,
            subject,
        })
        .collect();
    let unknown: Vec<_> = ids
        .iter()
        .filter(|id| {
            !things.iter().any(|t| &&t.id == id)
                && !textures.iter().any(|t| &&t.id == id)
                && !icons.iter().any(|i| &&i.id == id)
                && !characters.iter().any(|c| c.subject.id() == id.as_str())
        })
        .cloned()
        .collect();
    if !unknown.is_empty() {
        return Err(SpriteError::UnknownIds(unknown));
    }
    create_dir(&paths.texture_raw)?;
    for t in &textures {
        reject(paths, t)?;
    }
    let wanted = Wanted {
        things,
        textures,
        icons,
        characters,
    };
    generate_all(paths, &data, wanted, jobs, single)?;
    process(paths, &data)
}
