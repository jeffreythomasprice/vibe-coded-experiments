//! One area's grid of placed rooms.

use std::collections::{BTreeMap, BTreeSet};

use data::{Area, GameData};
use rooms::{GenError, RoomPlan, Side};

use crate::Tile;

/// A room's place on a board, with y pointing down.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct Pos {
    pub x: i32,
    pub y: i32,
}

impl Pos {
    pub const ORIGIN: Self = Self { x: 0, y: 0 };

    /// How many rooms apart two places are, going along the grid and not through doors.
    pub fn distance(self, other: Self) -> u32 {
        self.x.abs_diff(other.x) + self.y.abs_diff(other.y)
    }

    pub fn neighbor(self, side: Side) -> Self {
        let (x, y) = side.offset();
        Self {
            x: self.x + x,
            y: self.y + y,
        }
    }
}

/// What a door would lead to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Link {
    /// A neighbour's door.
    Connects,
    /// A neighbour's wall.
    Blocked,
    /// An empty position.
    Open,
    /// The front door, which leads to another board.
    Exit,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct PlacedRoom {
    /// Already turned.
    pub tile: Tile,
    pub plan: RoomPlan,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct Board {
    area: Area,
    #[serde(with = "data::pairs")]
    rooms: BTreeMap<Pos, PlacedRoom>,
    /// The side of the room at the origin that the front door is on.
    exit: Option<Side>,
    /// Empty positions that no room will ever fit, boarded up for good.
    dead: BTreeSet<Pos>,
}

impl Board {
    pub(crate) fn new(area: Area) -> Self {
        Self {
            area,
            rooms: BTreeMap::new(),
            exit: None,
            dead: BTreeSet::new(),
        }
    }

    /// Boards up an empty position: nothing will be placed there, and doors facing it
    /// are blocked.
    pub(crate) fn kill(&mut self, pos: Pos) {
        if !self.rooms.contains_key(&pos) {
            self.dead.insert(pos);
        }
    }

    /// Whether the position has been boarded up.
    pub fn is_dead(&self, pos: Pos) -> bool {
        self.dead.contains(&pos)
    }

    /// The placed rooms next to an empty position that have a door onto it, each with
    /// the side of that room the door is on.
    pub fn entrances(&self, pos: Pos) -> Vec<(Pos, Side)> {
        if !self.is_empty_at(pos) {
            return Vec::new();
        }
        Side::ALL
            .into_iter()
            .filter_map(|side| {
                let from = pos.neighbor(side);
                let facing = side.opposite();
                let room = self.rooms.get(&from)?;
                (room.tile.doors.contains(&facing) && self.link(from, facing) == Link::Open)
                    .then_some((from, facing))
            })
            .collect()
    }

    pub fn area(&self) -> Area {
        self.area
    }

    pub fn rooms(&self) -> impl Iterator<Item = (Pos, &PlacedRoom)> {
        self.rooms.iter().map(|(&pos, room)| (pos, room))
    }

    pub fn room(&self, pos: Pos) -> Option<&PlacedRoom> {
        self.rooms.get(&pos)
    }

    /// The side of the room at the origin that the front door is on.
    pub fn exit(&self) -> Option<Side> {
        self.exit
    }

    pub(crate) fn set_exit(&mut self, exit: Option<Side>) {
        self.exit = exit;
    }

    /// Where the front door opens to, which is kept free.
    fn reserved(&self) -> Option<Pos> {
        self.exit.map(|side| Pos::ORIGIN.neighbor(side))
    }

    /// Whether a room could be put here, doors aside.
    pub fn is_empty_at(&self, pos: Pos) -> bool {
        !self.rooms.contains_key(&pos) && self.reserved() != Some(pos) && !self.dead.contains(&pos)
    }

    /// The least and greatest positions in use.
    pub fn bounds(&self) -> (Pos, Pos) {
        let mut positions = self.rooms.keys();
        let first = positions.next().copied().unwrap_or(Pos::ORIGIN);
        positions.fold((first, first), |(min, max), pos| {
            let min = Pos {
                x: min.x.min(pos.x),
                y: min.y.min(pos.y),
            };
            let max = Pos {
                x: max.x.max(pos.x),
                y: max.y.max(pos.y),
            };
            (min, max)
        })
    }

    /// What a door on this side of a room at `pos` would lead to.
    pub fn link(&self, pos: Pos, side: Side) -> Link {
        if pos == Pos::ORIGIN && self.exit == Some(side) {
            return Link::Exit;
        }
        if self.reserved() == Some(pos.neighbor(side)) || self.dead.contains(&pos.neighbor(side)) {
            return Link::Blocked;
        }
        match self.rooms.get(&pos.neighbor(side)) {
            None => Link::Open,
            Some(room) if room.tile.doors.contains(&side.opposite()) => Link::Connects,
            Some(_) => Link::Blocked,
        }
    }

    /// The sides of the room at `pos` whose doors lead into a wall.
    pub fn blocked_doors(&self, pos: Pos) -> Vec<Side> {
        self.rooms.get(&pos).map_or_else(Vec::new, |room| {
            let doors = room.tile.doors.iter().copied();
            doors
                .filter(|&side| self.link(pos, side) == Link::Blocked)
                .collect()
        })
    }

    /// Whether `tile`, as turned, can go at `pos`: it must be empty, one of the tile's
    /// doors must meet a neighbour's, and it must not seal the board off.
    pub fn accepts(&self, pos: Pos, tile: &Tile) -> bool {
        self.is_empty_at(pos)
            && tile
                .doors
                .iter()
                .any(|&side| self.link(pos, side) == Link::Connects)
            && !self.seals(pos, tile)
    }

    /// Whether putting `tile` at `pos` would leave nowhere on this board for a room to be
    /// added: "You can't place a tile in such a way that it seals off a floor (that is,
    /// leaves no way to connect other rooms to that floor)". It seals when no placed room
    /// has a door onto an empty position, other than this one, and the tile has no door
    /// onto an empty position of its own.
    pub fn seals(&self, pos: Pos, tile: &Tile) -> bool {
        let others = self.openings().into_iter().any(|open| open != pos);
        let opens = tile
            .doors
            .iter()
            .any(|&side| self.is_empty_at(pos.neighbor(side)));
        !others && !opens
    }

    /// The placed rooms next to the room at `pos`: those it has a door into, with a door
    /// back (most rules), or else every one that shares a side with it ("adjacent" in
    /// some haunts, which do not need a door).
    pub fn adjacent(&self, pos: Pos, door_required: bool) -> Vec<Pos> {
        Side::ALL
            .into_iter()
            .filter(|&side| {
                if door_required {
                    self.link(pos, side) == Link::Connects
                } else {
                    self.rooms.contains_key(&pos.neighbor(side))
                }
            })
            .map(|side| pos.neighbor(side))
            .collect()
    }

    /// Whether the room at `pos` has a window that looks outside: on a side with no room
    /// next to it. A window facing another room, or a boarded-up place, is false and does
    /// not count.
    pub fn has_outside_window(&self, pos: Pos) -> bool {
        let Some(room) = self.rooms.get(&pos) else {
            return false;
        };
        room.tile.windows.iter().any(|&side| {
            let beyond = pos.neighbor(side);
            !self.rooms.contains_key(&beyond) && !self.dead.contains(&beyond)
        })
    }

    /// Whether the room at `pos` is open to the outside, or has a window that looks out.
    pub fn is_exposed(&self, pos: Pos) -> bool {
        self.rooms.get(&pos).is_some_and(|room| room.tile.outside) || self.has_outside_window(pos)
    }

    /// The rooms in line of sight of the one at `pos`: along each straight line, through
    /// an uninterrupted run of doors. A room for which `blocks` is true cannot be seen and
    /// stops the line (the Smoke token).
    pub fn line_of_sight(&self, pos: Pos, blocks: impl Fn(Pos) -> bool) -> Vec<Pos> {
        let mut seen = Vec::new();
        for side in Side::ALL {
            let mut here = pos;
            while self.link(here, side) == Link::Connects {
                here = here.neighbor(side);
                if blocks(here) {
                    break;
                }
                seen.push(here);
            }
        }
        seen
    }

    /// The empty positions that a placed room's door leads to.
    pub fn openings(&self) -> BTreeSet<Pos> {
        self.rooms
            .iter()
            .flat_map(|(&pos, room)| room.tile.doors.iter().map(move |&s| pos.neighbor(s)))
            .filter(|&pos| self.is_empty_at(pos))
            .collect()
    }

    /// Takes the room at `pos` off the board, leaving the position empty again.
    pub(crate) fn take(&mut self, pos: Pos) -> Option<PlacedRoom> {
        self.rooms.remove(&pos)
    }

    /// Makes the inside of the room at `pos` again, with these stairs.
    pub(crate) fn regenerate(
        &mut self,
        data: &GameData,
        pos: Pos,
        stairs: &[String],
        rng: &mut fastrand::Rng,
    ) -> Result<(), GenError> {
        let Some(room) = self.rooms.get(&pos) else {
            return Ok(());
        };
        let tile = room.tile.clone();
        self.insert(data, pos, tile, stairs, rng)
    }

    /// Puts a door on `side` of the room at `pos` and makes its inside again.
    pub(crate) fn add_door(
        &mut self,
        data: &GameData,
        pos: Pos,
        side: Side,
        stairs: &[String],
        rng: &mut fastrand::Rng,
    ) -> Result<(), GenError> {
        let Some(room) = self.rooms.get(&pos) else {
            return Ok(());
        };
        let mut tile = room.tile.clone();
        if !tile.doors.contains(&side) {
            tile.doors.push(side);
            tile.doors.sort_by_key(|&side| side as u8);
        }
        self.insert(data, pos, tile, stairs, rng)
    }

    /// Generates the inside of `tile` and puts it at `pos`.
    pub(crate) fn insert(
        &mut self,
        data: &GameData,
        pos: Pos,
        tile: Tile,
        stairs: &[String],
        rng: &mut fastrand::Rng,
    ) -> Result<(), GenError> {
        let stairs: Vec<&str> = stairs.iter().map(String::as_str).collect();
        let plan = rooms::generate_with_stairs(data, &tile.room, &tile.doors, &stairs, rng)?;
        self.rooms.insert(pos, PlacedRoom { tile, plan });
        Ok(())
    }
}
