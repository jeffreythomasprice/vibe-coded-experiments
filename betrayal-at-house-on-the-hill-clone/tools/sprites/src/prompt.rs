//! The prompts sent to the image model.

use std::collections::HashMap;

use data::{Placement, Surface, Texture, Thing};

use crate::palette::Style;

/// How chunky the model is asked to draw, per tile. Output resolution is set in `slice`.
const ART_PIXELS: u32 = 32;

const VIEW: &str =
    "View: the flat top-down view of the NES Legend of Zelda. Each object is seen straight on from
the front and slightly from above, so its top and front face show. Its front edge is horizontal,
parallel to the bottom of the image, and upright lines are vertical. Never draw an isometric,
diagonal or three-quarter turned angle, and never show a left or right side face.
Long objects run straight left to right.";

fn style_text(style: Style) -> &'static str {
    match style {
        Style::Gb => {
            "Original Game Boy look: exactly four shades of grey (black, dark grey, \
             light grey, white), no other colors."
        }
        Style::Nes => {
            "NES look: a few flat, saturated 8-bit colors per item. Never use pink, \
             magenta or purple in any item."
        }
    }
}

fn placement_text(placement: Placement) -> &'static str {
    match placement {
        Placement::Floor => {
            "is free-standing: draw only the object, with no floor, ground or shadow under it"
        }
        Placement::FloorDecal => {
            "lies flat on the floor, seen from directly above with no perspective"
        }
        Placement::Wall => {
            "hangs on a wall, seen from the front: draw only the object, with no wall or bricks behind it"
        }
        Placement::WallDecal => "flat mark on a wall, seen from the front",
        Placement::Ceiling => "hangs from above, with its chain or cord",
    }
}

/// Drawing instructions by id, which replace the game's description.
pub(crate) type Notes = HashMap<String, String>;

pub(crate) fn thing_prompt(
    things: &[&Thing],
    cols: u32,
    rows: u32,
    style: Style,
    has_ref: bool,
    notes: &Notes,
) -> String {
    let [w, h] = things.first().map_or([1, 1], |t| t.size);
    let count = things.len();
    let cells: Vec<_> = things
        .iter()
        .zip(0u32..)
        .map(|(t, i)| {
            format!(
                "- row {}, column {}: a {}. {} It {}.",
                i / cols + 1,
                i % cols + 1,
                t.name.to_lowercase(),
                notes.get(&t.id).unwrap_or(&t.description),
                placement_text(t.placement),
            )
        })
        .collect();
    let cells = cells.join("\n");
    let reference = if has_ref {
        "Match the pixel size, outline and palette of the reference image, \
         but draw only the items listed here.\n"
    } else {
        ""
    };
    let (subject, layout) = if count > 1 {
        (
            "A sprite sheet",
            format!(
                "Layout: {cols} columns by {rows} rows of equal cells, one item centered in each cell,\n\
                 with a wide empty margin so that items never touch each other or cross cells."
            ),
        )
    } else {
        (
            "One single game sprite",
            "Layout: exactly one object, large and centered, with a wide empty margin.".to_owned(),
        )
    };
    let (width, height) = (ART_PIXELS * w, ART_PIXELS * h);
    let style = style_text(style);
    format!(
        "{subject} for a retro haunted-house video game, drawn as flat digital pixel art.

{layout}
The whole background is one perfectly flat pure magenta (#FF00FF) digital fill:
no gradient, texture, lighting, floor, wall, cast shadow, grid lines, borders, text or numbers.

Art: each item is a sprite {width} by {height} game pixels, drawn with large square
chunky pixels, a bold dark outline, simple readable shapes, very little detail, no anti-aliasing.
{VIEW}
{style}
{reference}
Draw exactly {count} items, one per cell, never the same item twice.
What to draw in each cell. These lines are instructions, not captions:
the image must contain no writing of any kind and no lines between cells.
{cells}"
    )
}

pub(crate) fn texture_prompt(t: &Texture, notes: &Notes) -> String {
    let surface = match t.surface {
        Surface::Floor => "a floor seen from directly above",
        Surface::Wall => "a wall seen straight on, flat, with no floor, ceiling or corners",
        Surface::Fill => "a surface or drop seen from directly above",
    };
    let name = t.name.to_lowercase();
    let description = notes.get(&t.id).unwrap_or(&t.description);
    format!(
        "A repeating background tile for a retro haunted-house video game, drawn as flat digital
pixel art in an NES look: a few flat, muted 8-bit colors, large square chunky pixels, no anti-aliasing.
It shows {surface}: {name}. {description}
The material fills the whole square image edge to edge, as an evenly repeating pattern at one
consistent scale, about four repeats across. Even lighting, low contrast so that objects drawn on
top stay readable. No border, frame, vignette, objects, characters, text, or pink or purple colors."
    )
}
