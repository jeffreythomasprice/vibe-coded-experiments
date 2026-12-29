//! The map of the house: a board per area, and the deck that rooms are drawn from.
//!
//! Rooms are placed edge to edge, one per grid position. A door that faces a neighbour
//! with no door there is blocked; this follows from the map and is not stored.

mod board;
mod nav;

use data::{Area, GameData};
use rooms::{GenError, Side};

pub use board::{Board, Link, PlacedRoom, Pos};
pub use nav::{Location, Portal, Step};

/// The boards, in the order they are shown.
pub const AREAS: [Area; 3] = [Area::Basement, Area::GroundFloor, Area::SecondFloor];

/// A staircase from one room to another, read from the data.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct StairLink {
    /// The id of the room with the stairs.
    pub from: String,
    /// The id of the room they lead to.
    pub to: String,
    /// The id of the thing that is the stairs.
    pub thing: String,
    /// Whether the room they lead to has no way back.
    pub one_way: bool,
}

/// A room card: its doors are fixed, but it may be turned before it is placed.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Tile {
    /// The room's id.
    pub room: String,
    pub name: String,
    /// Where it may be placed.
    pub areas: Vec<Area>,
    /// Sorted clockwise from north.
    pub doors: Vec<Side>,
    /// The sides with a window, turned with the tile.
    pub windows: Vec<Side>,
    /// Whether the room is open to the outside (the Patio, Gardens, ...).
    pub outside: bool,
}

impl Tile {
    /// This tile turned clockwise by quarter turns.
    pub fn turned(&self, quarter_turns: u8) -> Self {
        let mut doors: Vec<Side> = self
            .doors
            .iter()
            .map(|side| side.turned(quarter_turns))
            .collect();
        doors.sort_by_key(|&side| side as u8);
        let mut windows: Vec<Side> = self
            .windows
            .iter()
            .map(|side| side.turned(quarter_turns))
            .collect();
        windows.sort_by_key(|&side| side as u8);
        Self {
            doors,
            windows,
            ..self.clone()
        }
    }
}

/// Where and which way round to put the current tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub area: Area,
    pub pos: Pos,
    /// Clockwise quarter turns.
    pub turns: u8,
}

#[derive(Debug, thiserror::Error)]
pub enum HouseError {
    #[error("no room will ever fit there")]
    NeverFits,
    #[error("the room cannot go there")]
    Illegal(Placement),
    #[error("there is no room `{0}`")]
    UnknownRoom(String),
    #[error("there is no blocked door to open there")]
    NotBlocked,
    #[error(transparent)]
    Generate(#[from] GenError),
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct House {
    boards: [Board; 3],
    links: Vec<StairLink>,
    /// Drawn from the end.
    deck: Vec<Tile>,
    /// Tiles that did not fit the place they were drawn for.
    discard: Vec<Tile>,
}

impl House {
    /// Puts down the starting rooms where the data says, and shuffles the rest.
    pub fn new(data: &GameData, rng: &mut fastrand::Rng) -> Result<Self, HouseError> {
        let links: Vec<StairLink> = data
            .rooms
            .iter()
            .filter_map(|room| {
                let stairs = room.stairs.as_ref()?;
                Some(StairLink {
                    from: room.id.clone(),
                    to: stairs.to.clone(),
                    thing: stairs.thing.clone(),
                    one_way: stairs.one_way,
                })
            })
            .collect();
        let mut deck = Vec::with_capacity(data.rooms.len());
        let mut starts = Vec::new();
        for room in &data.rooms {
            let tile = Tile {
                room: room.id.clone(),
                name: room.name.clone(),
                areas: room.areas.clone(),
                doors: rooms::room_doors(data, &room.id)?,
                windows: room.windows.iter().map(|&side| side.into()).collect(),
                outside: room.outside,
            };
            match room.start {
                Some([x, y]) => starts.push((tile, Pos { x, y }, room.front_door)),
                None => deck.push(tile),
            }
        }
        rng.shuffle(&mut deck);

        let mut house = Self {
            boards: AREAS.map(Board::new),
            links,
            deck,
            discard: Vec::new(),
        };
        let at_start: Vec<String> = starts.iter().map(|(tile, ..)| tile.room.clone()).collect();
        for (tile, pos, front_door) in starts {
            let Some(&area) = tile.areas.first() else {
                continue;
            };
            let stairs = house.stairs_for(&tile.room, &|id| at_start.iter().any(|r| r == id));
            let board = house
                .board_mut(area)
                .ok_or(HouseError::UnknownRoom(tile.room.clone()))?;
            if let Some(side) = front_door {
                board.set_exit(Some(side.into()));
            }
            board.insert(data, pos, tile, &stairs, rng)?;
        }
        Ok(house)
    }

    fn board_mut(&mut self, area: Area) -> Option<&mut Board> {
        self.boards.iter_mut().find(|board| board.area() == area)
    }

    /// The staircases between rooms.
    pub fn links(&self) -> &[StairLink] {
        &self.links
    }

    /// Where the room with this id is in the house, if it has been put down.
    pub fn find(&self, room: &str) -> Option<(Area, Pos)> {
        self.boards.iter().find_map(|board| {
            board
                .rooms()
                .find(|(_, placed)| placed.tile.room == room)
                .map(|(pos, _)| (board.area(), pos))
        })
    }

    /// The things that are stairs in a room: its own, and those of rooms already placed
    /// (as `placed` says) whose stairs lead to it and can be gone back up.
    fn stairs_for(&self, room: &str, placed: &dyn Fn(&str) -> bool) -> Vec<String> {
        let mut things: Vec<String> = Vec::new();
        for link in &self.links {
            let own = link.from == room;
            let arrives = link.to == room && !link.one_way && placed(&link.from);
            if (own || arrives) && !things.contains(&link.thing) {
                things.push(link.thing.clone());
            }
        }
        things
    }

    /// Makes the inside of any placed room again that lacks stairs it should have, now
    /// that others have been put down. Returns the rooms that were changed.
    fn link_stairs(&mut self, data: &GameData, rng: &mut fastrand::Rng) -> Vec<(Area, Pos)> {
        let placed = |id: &str| self.find(id).is_some();
        let mut wanted: Vec<(Area, Pos, Vec<String>)> = Vec::new();
        for board in &self.boards {
            for (pos, room) in board.rooms() {
                let stairs = self.stairs_for(&room.tile.room, &placed);
                let has = |id: &String| {
                    room.plan
                        .things
                        .iter()
                        .any(|thing| thing.walkable && &thing.id == id)
                };
                if !stairs.iter().all(has) {
                    wanted.push((board.area(), pos, stairs));
                }
            }
        }
        let mut changed = Vec::new();
        for (area, pos, stairs) in wanted {
            let Some(board) = self.board_mut(area) else {
                continue;
            };
            match board.regenerate(data, pos, &stairs, rng) {
                Ok(()) => changed.push((area, pos)),
                Err(error) => tracing::warn!(%error, ?area, ?pos, "cannot add the stairs"),
            }
        }
        changed
    }

    pub fn boards(&self) -> &[Board] {
        &self.boards
    }

    pub fn board(&self, area: Area) -> Option<&Board> {
        self.boards.iter().find(|board| board.area() == area)
    }

    /// Whether every room has been placed.
    pub fn ended(&self) -> bool {
        self.deck.is_empty() && self.discard.is_empty()
    }

    pub fn deck_len(&self) -> usize {
        self.deck.len()
    }

    pub fn discard_len(&self) -> usize {
        self.discard.len()
    }

    /// The quarter turns of `tile` that let it be placed at `pos`, entered through the
    /// door on its side `entry`.
    pub fn turns_for(&self, tile: &Tile, area: Area, pos: Pos, entry: Side) -> Vec<u8> {
        let Some(board) = self.board(area) else {
            return Vec::new();
        };
        if !tile.areas.contains(&area) {
            return Vec::new();
        }
        (0..4)
            .filter(|&turns| {
                let turned = tile.turned(turns);
                turned.doors.contains(&entry) && board.accepts(pos, &turned)
            })
            .collect()
    }

    /// Draws rooms until one fits at `pos`, to be entered through its side `entry`. The
    /// ones that do not go to the discard pile, which is shuffled back in when the deck
    /// runs out. If no room left will ever fit, that is [`HouseError::NeverFits`], and
    /// the caller should board the position up.
    pub fn draw_for(
        &mut self,
        area: Area,
        pos: Pos,
        entry: Side,
        rng: &mut fastrand::Rng,
    ) -> Result<Tile, HouseError> {
        loop {
            if let Some(tile) = self.deck.pop() {
                if !self.turns_for(&tile, area, pos, entry).is_empty() {
                    return Ok(tile);
                }
                tracing::debug!(room = %tile.room, "does not fit; discarded");
                self.discard.push(tile);
            } else if self
                .discard
                .iter()
                .any(|tile| !self.turns_for(tile, area, pos, entry).is_empty())
            {
                tracing::debug!(tiles = self.discard.len(), "reshuffling the discard pile");
                self.deck.append(&mut self.discard);
                rng.shuffle(&mut self.deck);
            } else {
                return Err(HouseError::NeverFits);
            }
        }
    }

    /// Boards up an empty position that no room will ever fit.
    pub fn board_up(&mut self, area: Area, pos: Pos) {
        if let Some(board) = self.boards.iter_mut().find(|board| board.area() == area) {
            board.kill(pos);
        }
    }

    /// Puts a drawn `tile` down, turned, generating the room's inside. `entry` is the
    /// side it is to be entered through. Returns the other rooms that had to be made
    /// again, for stairs to this one.
    pub fn place(
        &mut self,
        data: &GameData,
        tile: &Tile,
        placement: Placement,
        entry: Side,
        rng: &mut fastrand::Rng,
    ) -> Result<Vec<(Area, Pos)>, HouseError> {
        let Placement { area, pos, turns } = placement;
        if !self
            .turns_for(tile, area, pos, entry)
            .contains(&(turns % 4))
        {
            return Err(HouseError::Illegal(placement));
        }
        self.put(data, tile.turned(turns), area, pos, rng)
    }

    /// Generates the inside of a turned tile and puts it at `pos`, then the stairs.
    fn put(
        &mut self,
        data: &GameData,
        tile: Tile,
        area: Area,
        pos: Pos,
        rng: &mut fastrand::Rng,
    ) -> Result<Vec<(Area, Pos)>, HouseError> {
        let id = tile.room.clone();
        let stairs = self.stairs_for(&id, &|other| other == id || self.find(other).is_some());
        let board = self.board_mut(area).ok_or(HouseError::NeverFits)?;
        board.insert(data, pos, tile, &stairs, rng)?;
        tracing::info!(room = %id, ?area, ?pos, "room placed");
        let mut changed = self.link_stairs(data, rng);
        changed.retain(|&at| at != (area, pos));
        Ok(changed)
    }

    /// The places in `area` where `tile` could go, each with a way of turning it: next to
    /// a placed room, with a door meeting that room's.
    pub fn spots_in(&self, tile: &Tile, area: Area) -> Vec<(Pos, u8)> {
        let Some(board) = self.board(area) else {
            return Vec::new();
        };
        if !tile.areas.contains(&area) {
            return Vec::new();
        }
        board
            .openings()
            .into_iter()
            .filter_map(|pos| {
                let turns = (0..4).find(|&turns| board.accepts(pos, &tile.turned(turns)))?;
                Some((pos, turns))
            })
            .collect()
    }

    /// The ways of turning `tile` that fit at `pos` on the board of `area`, if it is a
    /// place next to a placed room. Clockwise quarter turns, in order.
    pub fn fitting_turns(&self, tile: &Tile, area: Area, pos: Pos) -> Vec<u8> {
        let Some(board) = self.board(area) else {
            return Vec::new();
        };
        if !tile.areas.contains(&area) || !board.openings().contains(&pos) {
            return Vec::new();
        }
        (0..4)
            .filter(|&turns| board.accepts(pos, &tile.turned(turns)))
            .collect()
    }

    /// Draws rooms until one fits somewhere on the board of `area`, discarding the rest.
    /// The room is not put down: that is for [`Self::place_in`], at a place from
    /// [`Self::spots_in`]. `None` if no room left fits anywhere.
    pub fn draw_anywhere(&mut self, area: Area, rng: &mut fastrand::Rng) -> Option<Tile> {
        loop {
            let tile = if let Some(tile) = self.deck.pop() {
                tile
            } else if self
                .discard
                .iter()
                .any(|tile| !self.spots_in(tile, area).is_empty())
            {
                self.deck.append(&mut self.discard);
                rng.shuffle(&mut self.deck);
                continue;
            } else {
                return None;
            };
            if self.spots_in(&tile, area).is_empty() {
                self.discard.push(tile);
                continue;
            }
            return Some(tile);
        }
    }

    /// Puts a tile that was drawn by [`Self::draw_anywhere`] down at `pos` on the board of
    /// `area`, turned, wherever it fits. Returns the other rooms that were made again.
    pub fn place_in(
        &mut self,
        data: &GameData,
        tile: &Tile,
        placement: Placement,
        rng: &mut fastrand::Rng,
    ) -> Result<Vec<(Area, Pos)>, HouseError> {
        let Placement { area, pos, turns } = placement;
        if !self.fitting_turns(tile, area, pos).contains(&(turns % 4)) {
            return Err(HouseError::Illegal(placement));
        }
        self.put(data, tile.turned(turns), area, pos, rng)
    }

    /// The floors the room with this id may go on, if it is still in the stack or the
    /// discard pile.
    pub fn stacked_areas(&self, room: &str) -> Option<&[Area]> {
        self.deck
            .iter()
            .chain(&self.discard)
            .find(|tile| tile.room == room)
            .map(|tile| tile.areas.as_slice())
    }

    /// Whether any tile that is left is for this floor, wherever it would go.
    pub fn can_draw_for_any(&self, area: Area) -> bool {
        self.deck
            .iter()
            .chain(&self.discard)
            .any(|tile| tile.areas.contains(&area))
    }

    /// Whether some tile that is left could be put on this floor.
    pub fn can_draw_for(&self, area: Area) -> bool {
        self.deck
            .iter()
            .chain(&self.discard)
            .any(|tile| !self.spots_in(tile, area).is_empty())
    }

    /// Searches the stack (and the set-aside tiles) for the room with this id, takes it out
    /// and shuffles the rest. `None` if it is not there, because it is in the house already.
    pub fn take_tile(&mut self, room: &str, rng: &mut fastrand::Rng) -> Option<Tile> {
        let from_deck = self.deck.iter().position(|tile| tile.room == room);
        let tile = match from_deck {
            Some(place) => self.deck.remove(place),
            None => {
                let place = self.discard.iter().position(|tile| tile.room == room)?;
                self.discard.remove(place)
            }
        };
        rng.shuffle(&mut self.deck);
        Some(tile)
    }

    /// The room with this id, if it is still in the stack or the pile, without taking it.
    pub fn find_tile(&self, room: &str) -> Option<&Tile> {
        self.deck
            .iter()
            .chain(self.discard.iter())
            .find(|tile| tile.room == room)
    }

    /// Puts the top tiles of the stack in a new order. `order` names them by their place
    /// from the top (0 is the next to be drawn); the first of them becomes the top.
    pub fn arrange_top(&mut self, order: &[usize]) {
        let count = order.len().min(self.deck.len());
        if count == 0 || order.iter().any(|&place| place >= count) {
            return;
        }
        let split = self.deck.len() - count;
        let old: Vec<Tile> = self.deck.split_off(split).into_iter().rev().collect();
        for &place in order.iter().rev() {
            self.deck.push(old[place].clone());
        }
    }

    /// The names of the top `count` tiles of the stack, the next to be drawn first.
    pub fn peek_deck(&self, count: usize) -> Vec<&str> {
        self.peek_tiles(count)
            .map(|tile| tile.name.as_str())
            .collect()
    }

    /// The top `count` tiles of the deck, the top one first.
    pub fn peek_tiles(&self, count: usize) -> impl Iterator<Item = &Tile> {
        self.deck.iter().rev().take(count)
    }

    /// Gives back a drawn tile that was not used, to be drawn again some time.
    pub fn return_tile(&mut self, tile: Tile) {
        self.discard.push(tile);
    }

    /// Takes the room at `pos` out of the house, giving its tile as it lay.
    pub fn lift(&mut self, area: Area, pos: Pos) -> Option<Tile> {
        Some(self.board_mut(area)?.take(pos)?.tile)
    }

    /// Where the room at `from` could be moved to on these boards: each place with a way
    /// of turning it. It would be taken out of where it is first.
    pub fn spots_for(&self, from: (Area, Pos), areas: &[Area]) -> Vec<(Area, Pos, u8)> {
        let Some(tile) = self
            .board(from.0)
            .and_then(|board| board.room(from.1))
            .map(|room| room.tile.clone())
        else {
            return Vec::new();
        };
        let mut without = self.clone();
        if let Some(board) = without.board_mut(from.0) {
            board.take(from.1);
        }
        // A room cannot leave a floor that it would leave with nowhere to add rooms.
        let seals_floor = without
            .board(from.0)
            .is_some_and(|board| board.openings().is_empty());
        let mut spots = Vec::new();
        for &area in areas {
            if seals_floor && area != from.0 {
                continue;
            }
            let here = without.spots_in(
                &Tile {
                    areas: vec![area],
                    ..tile.clone()
                },
                area,
            );
            spots.extend(
                here.into_iter()
                    .filter(|&(pos, _)| (area, pos) != from)
                    .map(|(pos, turns)| (area, pos, turns)),
            );
        }
        spots
    }

    /// Moves the room at `from` to `to`, turned, making its inside again. Returns the
    /// other rooms that were made again.
    pub fn move_room(
        &mut self,
        data: &GameData,
        from: (Area, Pos),
        to: (Area, Pos, u8),
        rng: &mut fastrand::Rng,
    ) -> Result<Vec<(Area, Pos)>, HouseError> {
        if !self.spots_for(from, &[to.0]).contains(&to) {
            return Err(HouseError::Illegal(Placement {
                area: to.0,
                pos: to.1,
                turns: to.2,
            }));
        }
        let board = self.board_mut(from.0).ok_or(HouseError::NeverFits)?;
        let room = board.take(from.1).ok_or(HouseError::NeverFits)?;
        self.put(data, room.tile.turned(to.2), to.0, to.1, rng)
    }

    /// The sides of the room at `pos` whose doors face a neighbour's wall, which
    /// [`Self::open_door`] can open.
    pub fn openable_doors(&self, area: Area, pos: Pos) -> Vec<Side> {
        let Some(board) = self.board(area) else {
            return Vec::new();
        };
        let mut sides = board.blocked_doors(pos);
        sides.retain(|&side| board.room(pos.neighbor(side)).is_some());
        sides
    }

    /// Makes a door in the neighbour that the door on `side` of the room at `pos` faces.
    /// The neighbour's inside is made again; returns where it is.
    pub fn open_door(
        &mut self,
        data: &GameData,
        area: Area,
        pos: Pos,
        side: Side,
        rng: &mut fastrand::Rng,
    ) -> Result<Pos, HouseError> {
        if !self.openable_doors(area, pos).contains(&side) {
            return Err(HouseError::NotBlocked);
        }
        let neighbor = pos.neighbor(side);
        let stairs = match self.board(area).and_then(|board| board.room(neighbor)) {
            Some(room) => self.stairs_for(&room.tile.room, &|id| self.find(id).is_some()),
            None => Vec::new(),
        };
        let board = self.board_mut(area).ok_or(HouseError::NotBlocked)?;
        board.add_door(data, neighbor, side.opposite(), &stairs, rng)?;
        Ok(neighbor)
    }
}

#[cfg(test)]
mod tests;
