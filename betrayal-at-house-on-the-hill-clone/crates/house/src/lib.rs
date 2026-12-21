//! The map of the house: a board per area, and the deck that rooms are drawn from.
//!
//! Rooms are placed edge to edge, one per grid position. A door that faces a neighbour
//! with no door there is blocked; this follows from the map and is not stored.

mod board;
mod nav;

use data::{Area, GameData};
use rooms::{GRAND_STAIRCASE, GenError, SPIRAL_STAIR, Side};

pub use board::{Board, Link, PlacedRoom, Pos};
pub use nav::{Location, Portal, Step};

/// The boards, in the order they are shown.
pub const AREAS: [Area; 4] = [
    Area::Basement,
    Area::GroundFloor,
    Area::SecondFloor,
    Area::Grounds,
];

/// The floors joined by each staircase, which is in both of their starting rooms.
const STAIR_LINKS: [(Area, Area, &str); 2] = [
    (Area::GroundFloor, Area::SecondFloor, GRAND_STAIRCASE),
    (Area::GroundFloor, Area::Basement, SPIRAL_STAIR),
];

/// The boards joined by the front door: one door of each starting room.
const FRONT_DOOR: [Area; 2] = [Area::GroundFloor, Area::Grounds];

/// So that a starting room has somewhere to build from besides the front door.
const START_DOORS: usize = 2;

/// A room card: its doors are fixed, but it may be turned before it is placed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tile {
    /// The room's id.
    pub room: String,
    pub name: String,
    /// Where it may be placed.
    pub areas: Vec<Area>,
    /// Sorted clockwise from north.
    pub doors: Vec<Side>,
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
        Self {
            doors,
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
    #[error("there is no room to start the {} with", .0.title())]
    NoStart(Area),
    #[error("there is no blocked door to open there")]
    NotBlocked,
    #[error(transparent)]
    Generate(#[from] GenError),
}

#[derive(Debug, Clone)]
pub struct House {
    boards: [Board; 4],
    /// Drawn from the end.
    deck: Vec<Tile>,
    /// Tiles that did not fit the place they were drawn for.
    discard: Vec<Tile>,
}

impl House {
    /// Starts each board with a random room.
    pub fn new(data: &GameData, rng: &mut fastrand::Rng) -> Result<Self, HouseError> {
        let mut deck = Vec::with_capacity(data.rooms.len());
        for room in &data.rooms {
            deck.push(Tile {
                room: room.id.clone(),
                name: room.name.clone(),
                areas: room.areas.clone(),
                doors: rooms::roll_doors(data, &room.id, rng)?,
            });
        }
        rng.shuffle(&mut deck);

        let mut boards = AREAS.map(Board::new);
        for board in &mut boards {
            start(board, &mut deck, data, rng)?;
        }

        Ok(Self {
            boards,
            deck,
            discard: Vec::new(),
        })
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
    /// side it is to be entered through.
    pub fn place(
        &mut self,
        data: &GameData,
        tile: &Tile,
        placement: Placement,
        entry: Side,
        rng: &mut fastrand::Rng,
    ) -> Result<(), HouseError> {
        let Placement { area, pos, turns } = placement;
        if !self
            .turns_for(tile, area, pos, entry)
            .contains(&(turns % 4))
        {
            return Err(HouseError::Illegal(placement));
        }
        let board = self
            .boards
            .iter_mut()
            .find(|board| board.area() == area)
            .ok_or(HouseError::Illegal(placement))?;
        board.insert(data, pos, tile.turned(turns), &[], rng)?;
        Ok(())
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
        let stairs = if neighbor == Pos::ORIGIN {
            stairs_of(area)
        } else {
            Vec::new()
        };
        let board = self
            .boards
            .iter_mut()
            .find(|board| board.area() == area)
            .ok_or(HouseError::NotBlocked)?;
        board.add_door(data, neighbor, side.opposite(), &stairs, rng)?;
        Ok(neighbor)
    }
}

/// The staircases in the starting room of `area`.
fn stairs_of(area: Area) -> Vec<&'static str> {
    STAIR_LINKS
        .iter()
        .filter(|&&(a, b, _)| a == area || b == area)
        .map(|&(_, _, id)| id)
        .collect()
}

/// Puts the first room of the deck that will do on `board`.
fn start(
    board: &mut Board,
    deck: &mut Vec<Tile>,
    data: &GameData,
    rng: &mut fastrand::Rng,
) -> Result<(), HouseError> {
    let area = board.area();
    let stairs = stairs_of(area);
    for index in 0..deck.len() {
        let tile = &deck[index];
        if !tile.areas.contains(&area) || tile.doors.len() < START_DOORS {
            continue;
        }
        let tile = tile.turned(rng.u8(0..4));
        let exit = if FRONT_DOOR.contains(&area) {
            rng.choice(&tile.doors).copied()
        } else {
            None
        };
        match board.insert(data, Pos::ORIGIN, tile, &stairs, rng) {
            Ok(()) => {
                board.set_exit(exit);
                deck.remove(index);
                return Ok(());
            }
            Err(GenError::NoSpaceForStairs(room)) => {
                tracing::debug!(%room, "no space for the stairs; drawing again");
            }
            Err(error) => return Err(error.into()),
        }
    }
    Err(HouseError::NoStart(area))
}

#[cfg(test)]
mod tests;
