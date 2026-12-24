//! Portraits and board sprites of the characters and monsters: for a character a portrait
//! is generated first, and then a sheet of animation frames with the portrait as its
//! reference. A monster has only the sheet.

use std::path::PathBuf;

use data::{Character, Facing, GameData, MonsterArt, Pose};
use image::{DynamicImage, RgbImage, Rgba, RgbaImage, imageops};

use crate::palette::{Plane, Style, quantize, shrink};
use crate::sheet::Manifest;
use crate::{Paths, SpriteError, files, image_error, imagegen, prompt, review, save_png, slice};

/// The width and height of a portrait, in pixels.
const PORTRAIT: u32 = 96;
/// The grid of a sprite sheet.
const COLS: u32 = 4;
/// Its rows. Facing left is facing right, mirrored.
const DRAWN: [Facing; 3] = [Facing::Down, Facing::Up, Facing::Right];

/// The two images generated for each character.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Portrait,
    Sheet,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Portrait => "portrait",
            Self::Sheet => "sheet",
        }
    }
}

/// Who a sheet of frames is of.
#[derive(Debug, Clone)]
pub(crate) enum Subject<'a> {
    Person(&'a Character),
    Monster(MonsterArt),
}

impl Subject<'_> {
    pub fn id(&self) -> &str {
        match self {
            Self::Person(character) => &character.id,
            Self::Monster(monster) => &monster.id,
        }
    }
}

/// Everyone and everything that gets frames: the cast, then the monsters.
pub(crate) fn subjects(data: &GameData) -> Vec<Subject<'_>> {
    let cast = data.characters.iter().map(Subject::Person);
    let monsters = data.monster_art().into_iter().map(Subject::Monster);
    cast.chain(monsters).collect()
}

/// The images to generate for one subject.
#[derive(Debug, Clone)]
pub(crate) struct Work<'a> {
    pub subject: Subject<'a>,
    /// Only a character has one.
    pub portrait: bool,
    pub sheet: bool,
}

/// Those with these ids.
pub(crate) fn find<'a>(
    data: &'a GameData,
    ids: &[String],
) -> Result<Vec<Subject<'a>>, SpriteError> {
    let all = subjects(data);
    let get = |id: &String| all.iter().find(|subject| subject.id() == id);
    let unknown: Vec<_> = ids.iter().filter(|id| get(id).is_none()).cloned().collect();
    if !unknown.is_empty() {
        return Err(SpriteError::UnknownIds(unknown));
    }
    Ok(ids.iter().filter_map(get).cloned().collect())
}

/// The newest complete image of this kind. Raw images are numbered
/// `NNNN-<id>-<kind>.png`, so the last by name is the newest.
fn latest(paths: &Paths, id: &str, kind: Kind) -> Result<Option<PathBuf>, SpriteError> {
    let suffix = format!("-{id}-{}", kind.name());
    Ok(files(&paths.character_raw, "png")?
        .into_iter()
        .rfind(|png| {
            let named = png
                .file_stem()
                .is_some_and(|stem| stem.to_string_lossy().ends_with(&suffix));
            named && png.with_extension("json").exists()
        }))
}

/// What has yet to be generated for these.
pub(crate) fn missing<'a>(
    paths: &Paths,
    subjects: impl IntoIterator<Item = Subject<'a>>,
) -> Result<Vec<Work<'a>>, SpriteError> {
    let mut work = Vec::new();
    for subject in subjects {
        let portrait = matches!(subject, Subject::Person(_))
            && latest(paths, subject.id(), Kind::Portrait)?.is_none();
        let sheet = latest(paths, subject.id(), Kind::Sheet)?.is_none();
        if portrait || sheet {
            work.push(Work {
                subject,
                portrait,
                sheet,
            });
        }
    }
    Ok(work)
}

/// The rows of a monster's sheet: the model insists on a square grid. The row facing left is
/// replaced by the mirrored right, like a character's.
const MONSTER_DRAWN: [Facing; 4] = [Facing::Down, Facing::Up, Facing::Left, Facing::Right];

/// The names of the frames on a sheet with these rows, in reading order.
fn frame_ids(id: &str, rows: &[Facing]) -> Vec<String> {
    rows.iter()
        .copied()
        .flat_map(Pose::facing)
        .map(|pose| pose.sprite_name(id))
        .collect()
}

/// The prompts for a subject, for a dry run.
pub(crate) fn prompts(subject: &Subject) -> String {
    match subject {
        Subject::Person(character) => format!(
            "--- {id} portrait\n{}\n--- {id} sheet\n{}\n",
            prompt::portrait_prompt(character),
            prompt::character_prompt(character),
            id = character.id,
        ),
        Subject::Monster(monster) => format!(
            "--- {id} sheet\n{}\n",
            prompt::monster_prompt(&monster.appearance, monster.sways),
            id = monster.id,
        ),
    }
}

impl Work<'_> {
    /// Makes the model calls. The images are numbered from `number`, and at most two
    /// numbers are used.
    pub fn generate(&self, paths: &Paths, number: u32, attempts: u32) -> Result<(), SpriteError> {
        let id = self.subject.id();
        let out = |n: u32, kind: Kind| {
            paths
                .character_raw
                .join(format!("{n:04}-{id}-{}.png", kind.name()))
        };
        if let Subject::Person(character) = &self.subject
            && self.portrait
        {
            let png = out(number, Kind::Portrait);
            let prompt = prompt::portrait_prompt(character);
            imagegen::generate(&prompt, (1024, 1024), None, &png, attempts)?;
            Manifest {
                style: Style::Nes,
                cols: 1,
                rows: 1,
                size: [1, 1],
                ids: vec![id.to_owned()],
                uniform: false,
                reference: None,
                prompt,
            }
            .save(&png.with_extension("json"))?;
        }
        if self.sheet {
            let (reference, prompt) = match &self.subject {
                Subject::Person(character) => {
                    let portrait = latest(paths, id, Kind::Portrait)?
                        .ok_or_else(|| SpriteError::NoPortrait(id.to_owned()))?;
                    (Some(portrait), prompt::character_prompt(character))
                }
                Subject::Monster(monster) => (
                    None,
                    prompt::monster_prompt(&monster.appearance, monster.sways),
                ),
            };
            let png = out(number + 1, Kind::Sheet);
            let facings: &[Facing] = match self.subject {
                Subject::Person(_) => &DRAWN,
                Subject::Monster(_) => &MONSTER_DRAWN,
            };
            // A square image makes the cells taller than wide. With square cells the
            // model tends to squeeze extra figures into a row.
            let size = imagegen::size_for(1.0);
            imagegen::generate(&prompt, size, reference.as_deref(), &png, attempts)?;
            Manifest {
                style: Style::Nes,
                cols: COLS,
                rows: facings.len() as u32,
                size: [1, 1],
                ids: frame_ids(id, facings),
                uniform: true,
                reference: reference.map(|path| path.display().to_string()),
                prompt,
            }
            .save(&png.with_extension("json"))?;
        }
        Ok(())
    }
}

/// Cuts off the pale frame that the model sometimes draws despite being told not to.
fn trim_frame(img: &RgbImage) -> RgbImage {
    let (width, height) = img.dimensions();
    let pale = |x: u32, y: u32| img.get_pixel(x, y).0.iter().all(|&c| c > 200);
    // A line belongs to the frame if it is mostly pale.
    let mostly = |count: usize, length: u32| count * 5 > length as usize * 4;
    let row = |y: u32| mostly((0..width).filter(|&x| pale(x, y)).count(), width);
    let column = |x: u32| mostly((0..height).filter(|&y| pale(x, y)).count(), height);
    // Look no further in than an eighth, so that a pale picture survives.
    let inner = |length: u32, framed: &dyn Fn(u32) -> bool| {
        (0..length / 8).rfind(|&i| framed(i)).map_or(0, |i| i + 1)
    };
    let left = inner(width, &column);
    let right = inner(width, &|i| column(width - 1 - i));
    let top = inner(height, &row);
    let bottom = inner(height, &|i| row(height - 1 - i));
    imageops::crop_imm(img, left, top, width - left - right, height - top - bottom).to_image()
}

/// Crops to a centered square, shrinks and locks to the palette.
fn portrait(img: &RgbImage) -> DynamicImage {
    let img = &trim_frame(img);
    let side = img.width().min(img.height());
    let (x, y) = ((img.width() - side) / 2, (img.height() - side) / 2);
    let square = imageops::crop_imm(img, x, y, side, side).to_image();
    let index = quantize(&square, Style::Cast);
    let mask = Plane::filled(index.width, index.height, true);
    shrink(&index, &mask, PORTRAIT, PORTRAIT, Style::Cast).into()
}

/// How far the upper body dips on a breath: one game pixel of the model's art.
const BREATH: u32 = 2;

/// The second idle frame, made from the first so that the feet cannot move: everything
/// above the legs sinks a little.
fn breathe(standing: &RgbaImage) -> RgbaImage {
    let mut out = standing.clone();
    let mut rows =
        (0..standing.height()).filter(|&y| (0..standing.width()).any(|x| standing[(x, y)][3] > 0));
    let Some(top) = rows.next() else {
        return out;
    };
    let bottom = rows.next_back().unwrap_or(top);
    // The bottom third is legs.
    let waist = top + (bottom - top) * 2 / 3;
    for y in top..waist + BREATH {
        for x in 0..standing.width() {
            let above = y.checked_sub(BREATH).filter(|&from| from >= top);
            let pixel = above.map_or(Rgba([0; 4]), |from| standing[(x, from)]);
            if let Some(target) = out.get_pixel_mut_checked(x, y) {
                *target = pixel;
            }
        }
    }
    out
}

/// The height of a foot and ankle, and how far a step raises it.
const FOOT: u32 = 8;
const LIFT: u32 = 4;

/// Which half of the picture a foot is in.
#[derive(Debug, Clone, Copy)]
enum Side {
    Left,
    Right,
}

/// The first row below the clothes: the legs are the rows at the bottom with a gap
/// between them. `None` if there is no gap, as under a gown that reaches the floor.
fn legs_top(standing: &RgbaImage, bottom: u32) -> Option<u32> {
    let gap = |y: u32| {
        let mut opaque = (0..standing.width()).filter(|&x| standing[(x, y)][3] > 0);
        let first = opaque.next();
        let last = opaque.next_back();
        first
            .zip(last)
            .is_some_and(|(a, b)| (a..b).any(|x| standing[(x, y)][3] == 0))
    };
    (0..=bottom).rev().take_while(|&y| gap(y)).last()
}

/// A step seen from the front or back, made from the standing frame: one foot comes off
/// the ground and the rest stays as it was. Toward the viewer the foot passes in front of
/// the clothes, and away from the viewer (`Facing::Up`) behind them.
fn step(standing: &RgbaImage, side: Side, facing: Facing) -> RgbaImage {
    let mut out = standing.clone();
    let opaque = |x: u32, y: u32| standing[(x, y)][3] > 0;
    let Some(bottom) =
        (0..standing.height()).rfind(|&y| (0..standing.width()).any(|x| opaque(x, y)))
    else {
        return out;
    };
    let ankle = (bottom + 1).saturating_sub(FOOT);
    // Halfway between the outer edges of the feet.
    let feet = || (0..standing.width()).filter(|&x| (ankle..=bottom).any(|y| opaque(x, y)));
    let (Some(first), Some(last)) = (feet().next(), feet().next_back()) else {
        return out;
    };
    let middle = (first + last).div_ceil(2);
    let half = match side {
        Side::Left => 0..middle,
        Side::Right => middle..standing.width(),
    };
    // Nothing above this row changes.
    let hem = match facing {
        Facing::Up => legs_top(standing, bottom).unwrap_or(ankle),
        _ => 0,
    };
    for y in ankle.saturating_sub(LIFT).max(hem)..=bottom {
        for x in half.clone() {
            let below = y + LIFT;
            let pixel = if below <= bottom {
                standing[(x, below)]
            } else {
                Rgba([0; 4])
            };
            // Above the ankle, gaps must not notch a hem or coat that the foot is in
            // front of.
            if facing == Facing::Up || y >= ankle || pixel[3] > 0 {
                out.put_pixel(x, y, pixel);
            }
        }
    }
    out
}

/// How far the top of a legless creature leans as it moves.
const LEAN: u32 = 4;

/// A movement for something without legs: the further up, the further it leans to `side`,
/// while its foot stays where it is.
fn sway(standing: &RgbaImage, side: Side) -> RgbaImage {
    let (width, height) = standing.dimensions();
    let opaque_row = |y: u32| (0..width).any(|x| standing[(x, y)][3] > 0);
    let Some(top) = (0..height).find(|&y| opaque_row(y)) else {
        return standing.clone();
    };
    let bottom = (0..height).rfind(|&y| opaque_row(y)).unwrap_or(top);
    let tall = (bottom - top).max(1);
    RgbaImage::from_fn(width, height, |x, y| {
        let lean = LEAN * bottom.saturating_sub(y).min(tall) / tall;
        let from = match side {
            Side::Left => x.checked_add(lean).filter(|&from| from < width),
            Side::Right => x.checked_sub(lean),
        };
        from.map_or(Rgba([0; 4]), |from| standing[(from, y)])
    })
}

/// Replaces drawn frames that the model gets wrong with ones made from the standing frame:
/// every second idle frame, and the walk seen from the front and back. What `sways` has
/// every walk made that way.
fn derive_frames(cut: &mut slice::Cut, id: &str, sways: bool) {
    for facing in DRAWN {
        let [idle_a, idle_b, walk_a, walk_b] = Pose::facing(facing);
        let Some(standing) = cut.sprites.get(&idle_a.sprite_name(id)).cloned() else {
            continue;
        };
        cut.sprites
            .insert(idle_b.sprite_name(id), breathe(&standing));
        if sways {
            cut.sprites
                .insert(walk_a.sprite_name(id), sway(&standing, Side::Left));
            cut.sprites
                .insert(walk_b.sprite_name(id), sway(&standing, Side::Right));
        } else if matches!(facing, Facing::Down | Facing::Up) {
            cut.sprites
                .insert(walk_a.sprite_name(id), step(&standing, Side::Left, facing));
            cut.sprites
                .insert(walk_b.sprite_name(id), step(&standing, Side::Right, facing));
        }
    }
}

/// Adds the frames facing left, mirrored from those facing right.
fn mirror(cut: &mut slice::Cut, id: &str) {
    for (right, left) in Pose::facing(Facing::Right)
        .into_iter()
        .zip(Pose::facing(Facing::Left))
    {
        if let Some(sprite) = cut.sprites.get(&right.sprite_name(id)) {
            let flipped = imageops::flip_horizontal(sprite);
            cut.sprites.insert(left.sprite_name(id), flipped);
        }
    }
}

/// Cuts every character's and monster's images again and remakes their contact sheets. No model calls.
pub(crate) fn process(paths: &Paths, data: &GameData) -> Result<(), SpriteError> {
    let mut cut = slice::Cut::default();
    let mut missing = Vec::new();
    let mut built = Vec::new();
    let all = subjects(data);
    for subject in &all {
        let id = subject.id().to_owned();
        let id = id.as_str();
        if let Some(raw) = latest(paths, id, Kind::Portrait)? {
            let img = image::open(&raw).map_err(image_error(&raw))?.to_rgb8();
            save_png(portrait(&img), &paths.portraits.join(format!("{id}.png")))?;
        }
        // Only the newest sheet: frames of different sheets would not match in size.
        if let Some(sheet) = latest(paths, id, Kind::Sheet)? {
            let style = Some(Style::Cast);
            slice::slice_sheet_in(&sheet, style, slice::TOLERANCE, slice::TILE, &mut cut)?;
            let sways = matches!(subject, Subject::Monster(monster) if monster.sways);
            derive_frames(&mut cut, id, sways);
            mirror(&mut cut, id);
        }
        let mut wanted: Vec<_> = Facing::ALL
            .into_iter()
            .flat_map(Pose::facing)
            .map(|pose| paths.mobs.join(format!("{}.png", pose.sprite_name(id))))
            .collect();
        if matches!(subject, Subject::Person(_)) {
            wanted.push(paths.portraits.join(format!("{id}.png")));
        }
        built.push((id.to_owned(), wanted));
    }
    cut.save(&paths.mobs)?;

    for (id, wanted) in built {
        let found: Vec<_> = wanted.iter().filter(|f| f.exists()).cloned().collect();
        if found.len() < wanted.len() {
            missing.push(id.clone());
        }
        // Four to a row: each facing on its own row, and the portrait below them.
        let out = paths.review.join(format!("characters-{id}.png"));
        review::contact_sheet(&found, &out, 2, COLS)?;
    }
    let count = format!("{}/{}", all.len() - missing.len(), all.len());
    if missing.is_empty() {
        tracing::info!(kind = "characters", built = %count, "built");
    } else {
        tracing::warn!(kind = "characters", built = %count, ?missing, "built");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_has_a_row_per_drawn_facing() {
        let ids = frame_ids("x", &DRAWN);
        assert_eq!(ids.len(), DRAWN.len() * COLS as usize);
        assert_eq!(ids.get(4).map(String::as_str), Some("x_up_idle_a"));
    }

    #[test]
    fn breathing_keeps_the_feet_still() {
        let mut standing = RgbaImage::new(1, 12);
        for y in 2..12 {
            standing.put_pixel(0, y, Rgba([y as u8, 0, 0, 255]));
        }
        let breath = breathe(&standing);
        // Rows 2 to 7 sink by two, over the top of the legs, and the feet stay put.
        let reds: Vec<u8> = breath.pixels().map(|p| p[0]).collect();
        assert_eq!(reds, [0, 0, 0, 0, 2, 3, 4, 5, 6, 7, 10, 11]);
        assert_eq!(breath[(0, 3)][3], 0);
    }

    #[test]
    fn a_step_lifts_one_foot() {
        // Two legs, one pixel wide each.
        let mut standing = RgbaImage::new(3, 20);
        for y in 0..20 {
            for x in [0, 2] {
                standing.put_pixel(x, y, Rgba([y as u8, 0, 0, 255]));
            }
        }
        let stepping = step(&standing, Side::Left, Facing::Down);
        let bottom = |x: u32| (0..20).rfind(|&y| stepping[(x, y)][3] > 0);
        assert_eq!(bottom(0), Some(19 - LIFT));
        assert_eq!(bottom(2), Some(19));
        assert_eq!(stepping[(0, 19 - LIFT)], standing[(0, 19)]);
        assert_eq!(
            step(&standing, Side::Right, Facing::Down)[(0, 19)],
            standing[(0, 19)]
        );
    }

    #[test]
    fn a_step_away_goes_behind_the_clothes() {
        // A coat down to row 13, and two legs under it.
        let mut standing = RgbaImage::new(3, 20);
        for y in 0..20 {
            for x in 0..3 {
                if y < 14 || x != 1 {
                    standing.put_pixel(x, y, Rgba([y as u8, 0, 0, 255]));
                }
            }
        }
        assert_eq!(legs_top(&standing, 19), Some(14));
        let away = step(&standing, Side::Left, Facing::Up);
        for y in 0..14 {
            assert_eq!(away[(0, y)], standing[(0, y)], "the coat changed at {y}");
        }
        assert_eq!(away[(0, 14)], standing[(0, 14 + LIFT)]);
        assert_eq!(away[(0, 19)][3], 0);
        let toward = step(&standing, Side::Left, Facing::Down);
        assert_ne!(toward[(0, 13)], standing[(0, 13)]);
    }

    #[test]
    fn left_is_right_mirrored() {
        let mut cut = slice::Cut::default();
        let mut sprite = RgbaImage::new(2, 1);
        sprite.put_pixel(0, 0, Rgba([255; 4]));
        cut.sprites.insert("x_right_walk_a".to_owned(), sprite);
        mirror(&mut cut, "x");
        let left = cut.sprites.get("x_left_walk_a");
        assert_eq!(left.map(|s| *s.get_pixel(1, 0)), Some(Rgba([255; 4])));
        assert_eq!(cut.sprites.len(), 2);
    }

    #[test]
    fn a_pale_frame_is_trimmed() {
        let framed = RgbImage::from_fn(100, 80, |x, y| {
            let inside = (5..95).contains(&x) && (4..76).contains(&y);
            image::Rgb([if inside { 20 } else { 250 }; 3])
        });
        assert_eq!(trim_frame(&framed).dimensions(), (90, 72));
        let plain = RgbImage::new(10, 10);
        assert_eq!(trim_frame(&plain), plain);
    }

    #[test]
    fn portraits_are_square_and_opaque() {
        let out = portrait(&RgbImage::new(300, 200)).to_rgba8();
        assert_eq!(out.dimensions(), (PORTRAIT, PORTRAIT));
        assert!(out.pixels().all(|p| p[3] == 255));
    }
}
