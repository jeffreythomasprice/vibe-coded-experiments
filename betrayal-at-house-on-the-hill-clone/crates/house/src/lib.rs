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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EndReason {
    DeckEmpty,
    NoPlacements,
}

impl EndReason {
    pub fn message(self) -> &'static str {
        match self {
            Self::DeckEmpty => "The deck is empty",
            Self::NoPlacements => "All remaining rooms have no valid placement options",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum HouseError {
    #[error("no room is waiting to be placed")]
    Finished,
    #[error("the room cannot go there")]
    Illegal(Placement),
    #[error("there is no room to start the {} with", .0.title())]
    NoStart(Area),
    #[error(transparent)]
    Generate(#[from] GenError),
}

#[derive(Debug, Clone)]
pub struct House {
    boards: [Board; 4],
    /// Drawn from the end.
    deck: Vec<Tile>,
    /// Tiles that had nowhere to go when drawn.
    discard: Vec<Tile>,
    current: Option<Tile>,
    ended: Option<EndReason>,
}

impl House {
    /// Starts each board with a random room and draws the first tile from the rest.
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

        let mut house = Self {
            boards,
            deck,
            discard: Vec::new(),
            current: None,
            ended: None,
        };
        house.draw(rng);
        Ok(house)
    }

    pub fn boards(&self) -> &[Board] {
        &self.boards
    }

    pub fn board(&self, area: Area) -> Option<&Board> {
        self.boards.iter().find(|board| board.area() == area)
    }

    /// The tile waiting to be placed, not turned.
    pub fn current(&self) -> Option<&Tile> {
        self.current.as_ref()
    }

    pub fn ended(&self) -> Option<EndReason> {
        self.ended
    }

    pub fn deck_len(&self) -> usize {
        self.deck.len()
    }

    pub fn discard_len(&self) -> usize {
        self.discard.len()
    }

    /// Every legal way to place `tile`.
    pub fn placements<'a>(&'a self, tile: &'a Tile) -> impl Iterator<Item = Placement> + 'a {
        self.boards
            .iter()
            .filter(|board| tile.areas.contains(&board.area()))
            .flat_map(move |board| {
                board.openings().into_iter().flat_map(move |pos| {
                    (0..4)
                        .filter(move |&turns| board.accepts(pos, &tile.turned(turns)))
                        .map(move |turns| Placement {
                            area: board.area(),
                            pos,
                            turns,
                        })
                })
            })
    }

    /// Whether the current tile can be placed like this.
    pub fn is_legal(&self, placement: Placement) -> bool {
        let Some(tile) = &self.current else {
            return false;
        };
        tile.areas.contains(&placement.area)
            && self
                .board(placement.area)
                .is_some_and(|board| board.accepts(placement.pos, &tile.turned(placement.turns)))
    }

    /// Places the current tile, generating the room's inside, and draws the next one.
    pub fn place(
        &mut self,
        data: &GameData,
        placement: Placement,
        rng: &mut fastrand::Rng,
    ) -> Result<(), HouseError> {
        let tile = self.current.as_ref().ok_or(HouseError::Finished)?;
        if !self.is_legal(placement) {
            return Err(HouseError::Illegal(placement));
        }
        let tile = tile.turned(placement.turns);
        let board = self
            .boards
            .iter_mut()
            .find(|board| board.area() == placement.area)
            .ok_or(HouseError::Illegal(placement))?;
        board.insert(data, placement.pos, tile, &[], rng)?;
        self.current = None;
        self.draw(rng);
        Ok(())
    }

    fn can_place(&self, tile: &Tile) -> bool {
        self.placements(tile).next().is_some()
    }

    /// Draws until a tile that fits somewhere turns up, or ends the game.
    fn draw(&mut self, rng: &mut fastrand::Rng) {
        loop {
            if let Some(tile) = self.deck.pop() {
                if self.can_place(&tile) {
                    self.current = Some(tile);
                    return;
                }
                tracing::debug!(room = %tile.room, "nowhere to go; discarded");
                self.discard.push(tile);
            } else if self.discard.is_empty() {
                self.ended = Some(EndReason::DeckEmpty);
                return;
            } else if self.discard.iter().any(|tile| self.can_place(tile)) {
                tracing::debug!(tiles = self.discard.len(), "reshuffling the discard pile");
                self.deck.append(&mut self.discard);
                rng.shuffle(&mut self.deck);
            } else {
                self.ended = Some(EndReason::NoPlacements);
                return;
            }
        }
    }
}

/// Puts the first room of the deck that will do on `board`.
fn start(
    board: &mut Board,
    deck: &mut Vec<Tile>,
    data: &GameData,
    rng: &mut fastrand::Rng,
) -> Result<(), HouseError> {
    let area = board.area();
    let stairs: Vec<&str> = STAIR_LINKS
        .iter()
        .filter(|&&(a, b, _)| a == area || b == area)
        .map(|&(_, _, id)| id)
        .collect();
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
