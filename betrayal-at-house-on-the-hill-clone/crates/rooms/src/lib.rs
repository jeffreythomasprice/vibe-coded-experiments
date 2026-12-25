//! Turns a room type from `data.toml` into a square grid of tiles with things on it.
//!
//! Every walkable cell of a generated room, its doors included, can be reached from every
//! other one.

mod furnish;
mod grid;
mod path;
mod select;
mod style;

use data::{Fill, GameData, Placement, Room, Surface};

pub use grid::{Grid, Side};
pub use path::is_connected;

/// The side of every room in tiles, walls included.
pub const ROOM_SIZE: u32 = 10;

// Doors are two cells in the middle of a wall.
const _: () = assert!(ROOM_SIZE.is_multiple_of(2) && ROOM_SIZE >= 6);

/// How often a layout is rolled again when its signature thing does not fit.
const ATTEMPTS: u32 = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Cell {
    /// The outer wall.
    Wall,
    /// Part of a doorway in the outer wall.
    Door,
    Floor,
    /// An inner area that cannot be walked on; see [`RoomPlan::fill`].
    Fill,
}

impl Cell {
    pub fn is_walkable(self) -> bool {
        matches!(self, Self::Door | Self::Floor)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct PlacedThing {
    pub id: String,
    pub placement: Placement,
    /// The top left cell of the footprint.
    pub col: u32,
    pub row: u32,
    /// Tiles reserved from `col` and `row`. Wall things take only the one row.
    pub footprint: [u32; 2],
    /// A staircase that mobs walk onto, rather than around.
    pub walkable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct RoomPlan {
    pub room: String,
    pub name: String,
    pub style: String,
    /// Texture ids.
    pub floor: String,
    pub wall: String,
    /// What the [`Cell::Fill`] cells are, if the layout has any.
    pub fill: Option<Fill>,
    pub doors: Vec<Side>,
    pub cells: Grid<Cell>,
    pub things: Vec<PlacedThing>,
}

#[derive(Debug, thiserror::Error)]
pub enum GenError {
    #[error("there is no room `{0}`")]
    UnknownRoom(String),
    #[error("room `{room}` has no {surface:?} texture")]
    NoTexture { room: String, surface: Surface },
    #[error("room `{room}` names an unknown id `{id}`")]
    UnknownId { room: String, id: String },
    #[error("no space for the signature thing of room `{0}`")]
    NoSpaceForSignature(String),
    #[error("no space for the stairs in room `{0}`")]
    NoSpaceForStairs(String),
}

fn room<'a>(data: &'a GameData, room_id: &str) -> Result<&'a Room, GenError> {
    data.rooms
        .iter()
        .find(|room| room.id == room_id)
        .ok_or_else(|| GenError::UnknownRoom(room_id.to_owned()))
}

/// The sides of a room type that have doors, as it is first drawn, sorted clockwise from
/// north.
pub fn room_doors(data: &GameData, room_id: &str) -> Result<Vec<Side>, GenError> {
    let mut doors: Vec<Side> = room(data, room_id)?
        .doors
        .iter()
        .map(|&side| side.into())
        .collect();
    doors.sort_by_key(|&side| side as u8);
    Ok(doors)
}

/// Makes a new instance of the room with id `room_id`, with its doors as first drawn.
pub fn generate(
    data: &GameData,
    room_id: &str,
    rng: &mut fastrand::Rng,
) -> Result<RoomPlan, GenError> {
    let doors = room_doors(data, room_id)?;
    generate_with_doors(data, room_id, &doors, rng)
}

/// Makes a new instance of a room with doors on exactly these sides.
pub fn generate_with_doors(
    data: &GameData,
    room_id: &str,
    doors: &[Side],
    rng: &mut fastrand::Rng,
) -> Result<RoomPlan, GenError> {
    generate_with_stairs(data, room_id, doors, &[], rng)
}

/// Like [`generate_with_doors`], with a walkable staircase for each id in `stairs`. The
/// row of floor below each one is kept clear.
pub fn generate_with_stairs(
    data: &GameData,
    room_id: &str,
    doors: &[Side],
    stairs: &[&str],
    rng: &mut fastrand::Rng,
) -> Result<RoomPlan, GenError> {
    let room = room(data, room_id)?;
    let mut doors = doors.to_vec();
    doors.sort_by_key(|&side| side as u8);
    doors.dedup();
    for _ in 0..ATTEMPTS {
        if let Some(plan) = style::build(data, room, &doors, stairs, rng)? {
            return Ok(plan);
        }
    }
    let id = room.id.clone();
    Err(if stairs.is_empty() {
        GenError::NoSpaceForSignature(id)
    } else {
        GenError::NoSpaceForStairs(id)
    })
}

#[cfg(test)]
mod tests;
