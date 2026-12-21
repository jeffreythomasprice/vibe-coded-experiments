//! One area's grid of placed rooms.

use std::collections::{BTreeMap, BTreeSet};

use data::{Area, GameData};
use rooms::{GenError, RoomPlan, Side};

use crate::Tile;

/// A room's place on a board, with y pointing down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Pos {
    pub x: i32,
    pub y: i32,
}

impl Pos {
    pub const ORIGIN: Self = Self { x: 0, y: 0 };

    pub fn neighbor(self, side: Side) -> Self {
        let (x, y) = side.offset();
        Self {
            x: self.x + x,
            y: self.y + y,
        }
    }
}

/// What a door would lead to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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

#[derive(Debug, Clone)]
pub struct PlacedRoom {
    /// Already turned.
    pub tile: Tile,
    pub plan: RoomPlan,
}

#[derive(Debug, Clone)]
pub struct Board {
    area: Area,
    rooms: BTreeMap<Pos, PlacedRoom>,
    /// The side of the room at the origin that the front door is on.
    exit: Option<Side>,
}

impl Board {
    pub(crate) fn new(area: Area) -> Self {
        Self {
            area,
            rooms: BTreeMap::new(),
            exit: None,
        }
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
        !self.rooms.contains_key(&pos) && self.reserved() != Some(pos)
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
        if self.reserved() == Some(pos.neighbor(side)) {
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

    /// Whether `tile`, as turned, can go at `pos`: it must be empty, and one of the
    /// tile's doors must meet a neighbour's.
    pub fn accepts(&self, pos: Pos, tile: &Tile) -> bool {
        self.is_empty_at(pos)
            && tile
                .doors
                .iter()
                .any(|&side| self.link(pos, side) == Link::Connects)
    }

    /// The empty positions that a placed room's door leads to.
    pub fn openings(&self) -> BTreeSet<Pos> {
        self.rooms
            .iter()
            .flat_map(|(&pos, room)| room.tile.doors.iter().map(move |&s| pos.neighbor(s)))
            .filter(|&pos| self.is_empty_at(pos))
            .collect()
    }

    /// Generates the inside of `tile` and puts it at `pos`.
    pub(crate) fn insert(
        &mut self,
        data: &GameData,
        pos: Pos,
        tile: Tile,
        stairs: &[&str],
        rng: &mut fastrand::Rng,
    ) -> Result<(), GenError> {
        let plan = rooms::generate_with_stairs(data, &tile.room, &tile.doors, stairs, rng)?;
        self.rooms.insert(pos, PlacedRoom { tile, plan });
        Ok(())
    }
}
