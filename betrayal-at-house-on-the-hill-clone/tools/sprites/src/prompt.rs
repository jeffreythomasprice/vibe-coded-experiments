//! The prompts sent to the image model.

use std::collections::HashMap;

use data::{Character, Icon, Placement, Surface, Texture, Thing};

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
        Style::Nes | Style::Cast => {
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

/// Symbols for the interface, drawn flat rather than as objects in a room.
pub(crate) fn icon_prompt(icons: &[&Icon], cols: u32, rows: u32, notes: &Notes) -> String {
    let count = icons.len();
    let cells: Vec<_> = icons
        .iter()
        .zip(0u32..)
        .map(|(icon, i)| {
            format!(
                // No name: the model writes it under the picture.
                "- row {}, column {}: {}",
                i / cols + 1,
                i % cols + 1,
                notes.get(&icon.id).unwrap_or(&icon.description),
            )
        })
        .collect();
    let cells = cells.join("\n");
    let layout = if count > 1 {
        format!(
            "Layout: {cols} columns by {rows} rows of equal cells, one symbol centered in each cell,\n\
             with a wide empty margin so that symbols never touch each other or cross cells."
        )
    } else {
        "Layout: exactly one symbol, large and centered, with a wide empty margin.".to_owned()
    };
    format!(
        "Interface icons for a retro haunted-house video game, drawn as flat digital pixel art.

{layout}
The whole background is one perfectly flat pure magenta (#FF00FF) digital fill:
no gradient, texture, lighting, cast shadow, grid lines, borders, frames, text or numbers.

Art: each icon is {ART_PIXELS} by {ART_PIXELS} game pixels, drawn with large square chunky pixels, a bold
black outline, a very simple shape that reads at a small size, no anti-aliasing.
View: straight on and completely flat, with no perspective or depth.
Never use pink, magenta or purple in any icon.

Draw exactly {count} icons, one per cell, never the same icon twice.
What to draw in each cell. These lines are instructions, not captions:
{cells}"
    )
}

/// A head and shoulders picture for the top of the screen.
pub(crate) fn portrait_prompt(c: &Character) -> String {
    format!(
        "A character portrait for a retro haunted-house video game, drawn as flat digital pixel art.

One person, head and shoulders, turned slightly to one side and looking at the viewer. The head
is large and fills much of the square picture. Anything they hold is raised into view.
Art: about 48 by 48 game pixels, drawn with large square chunky pixels, a bold dark outline,
simple readable shapes, no anti-aliasing. NES look: a few flat 8-bit colors.
Mood: eerie and somber. Dim candlelight from one side, deep shadows, mostly dark muted colors.
Background: a plain, very dark painted backdrop, such as dim wallpaper or shadow, that the figure
stands out from. No border, frame, vignette ring, text, name or numbers.
Never use pink, magenta or purple anywhere.

The person: {name}, age {age} ({height} tall, {weight}). Let the age and build show in the face and
body. {appearance}",
        name = c.name,
        age = c.age,
        height = c.height.as_deref().unwrap_or("average height"),
        weight = c.weight.as_deref().unwrap_or("average weight"),
        appearance = c.appearance,
    )
}

/// The frames of a character's walk, on the grid that `character::frame_ids` names.
pub(crate) fn character_prompt(c: &Character) -> String {
    let style = style_text(Style::Nes);
    format!(
        "A sprite sheet for a retro haunted-house video game, drawn as flat digital pixel art:
12 animation frames of ONE character, the person in the reference image.

The person: age {age} ({height} tall, {weight}). Let the age and build show in the body. {appearance}
The reference image is a portrait of them, for their face, hair, clothes and colors only. Do not
copy its framing or its dark background.

Layout: 4 columns by 3 rows of equal cells, one full-body figure centered in each cell, head to
feet, with a wide empty margin so that figures never touch each other or cross cells.
Exactly four figures in every row, including the side views, and 12 in all: never squeeze in or
repeat a figure.
The whole background is one perfectly flat pure magenta (#FF00FF) digital fill:
no gradient, texture, lighting, floor, cast shadow, grid lines, borders, text or numbers.

Art: each figure is a sprite 32 by 32 game pixels, drawn with large square chunky pixels, a bold
dark outline, a big head on a short body, simple readable shapes, very little detail, no
anti-aliasing. All 12 figures are the same character at exactly the same size, with the same
clothes and colors, and their feet on the same line within each row.
View: the flat view of the NES Legend of Zelda, slightly from above. Never isometric or three
quarters.
{style}

Rows:
- row 1: walking toward the viewer. Front view, face visible.
- row 2: walking away from the viewer. Back view, no face visible.
- row 3: walking to the RIGHT. Pure side view, nose and toes pointing to the right edge.
Columns, the same in every row:
- column 1: standing at rest, not walking. Both feet flat on the ground, side by side and level.
  In the side view the legs are straight and overlap, one foot hiding the other: no stride.
- column 2: the same standing pose as column 1, breathing in. The legs and feet do not move.
- column 3: walking. The body faces exactly the same way as in column 1 of its row.
- column 4: walking, on the other leg from column 3.
How the walking legs look, by row:
- row 1, front view: the body stays square to the viewer, shoulders level, both eyes visible, never
  turned sideways. Column 3 lifts the foot on the LEFT of the picture, so it ends higher than the
  other. Column 4 lifts the foot on the RIGHT of the picture.
- row 2, back view: the same as row 1 seen from behind, square to the viewer. Column 3 lifts the
  LEFT foot of the picture, column 4 the RIGHT.
- row 3, side view: legs spread in a wide stride. In column 3 the near leg is in front, in column 4
  the near leg is behind.",
        age = c.age,
        height = c.height.as_deref().unwrap_or("average height"),
        weight = c.weight.as_deref().unwrap_or("average weight"),
        appearance = c.appearance,
    )
}

/// The frames of a monster, on the same grid as a character's.
pub(crate) fn monster_prompt(appearance: &str, sways: bool) -> String {
    let style = style_text(Style::Nes);
    let (legs, moving) = if sways {
        (
            "It has no legs and no feet: never draw any, in any picture.\n",
            "- column 3: the same as column 1, leaning a little to one side.
- column 4: the same as column 1, leaning a little to the other side.",
        )
    } else {
        (
            "",
            "- column 3: moving, mid step.
- column 4: moving, the other step from column 3.",
        )
    };
    format!(
        "A sprite sheet for a retro haunted-house video game, drawn as flat digital pixel art:
16 animation frames of ONE creature.

The creature: {appearance}
{legs}
Layout: a square picture divided into 4 columns by 4 rows of equal cells, one full figure
centered in each cell, whole body visible, with a wide empty margin so that figures never touch
each other or cross cells. 16 figures in all, four in every row.
The whole background is one perfectly flat pure magenta (#FF00FF) digital fill:
no gradient, texture, lighting, floor, cast shadow, grid lines, borders, text or numbers.

Art: each figure is a sprite 32 by 32 game pixels, drawn with large square chunky pixels, a bold
dark outline, simple readable shapes, very little detail, no anti-aliasing. All 16 figures are
the same creature at exactly the same size and colors, resting on the same line within each row.
View: the flat view of the NES Legend of Zelda, slightly from above. Never isometric or three
quarters.
{style}

Rows:
- row 1: facing the viewer. Front view.
- row 2: facing away from the viewer. Back view, no face visible.
- row 3: facing LEFT. Pure side view, its front pointing to the left edge.
- row 4: facing RIGHT. Pure side view, its front pointing to the right edge.
Columns, the same in every row:
- column 1: at rest.
- column 2: the same pose as column 1, breathing in.
{moving}"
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
