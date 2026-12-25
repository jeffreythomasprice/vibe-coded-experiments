//! What the game keeps track of besides the house: who is playing, the cards on the
//! table and what they have left behind.

use cards::{Face, Holder, Inventory, Resolution, Table};
use std::collections::HashMap;

use data::{Area, CardKind, Condition};
use house::{House, Location, Pos, Tile};
use mobs::Mob;
use rooms::Side;
use stats::Stats;

/// Something a card left behind, in a room or on a character.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct Lasting<T> {
    /// Told apart from all the others.
    pub id: u32,
    pub name: String,
    pub text: String,
    /// The id of the card that left it, whose picture it goes by.
    pub icon: Option<String>,
    /// Whether it is printed on its room, rather than left by a card. Those have no
    /// picture of their own.
    pub printed: bool,
    /// The id of the token that brought it, if one did.
    pub token: Option<String>,
    /// How many times it has been tried, for a condition that is shaken off by trying.
    pub attempts: u32,
    pub rule: T,
}

/// A room drawn for someone to fall into, which the player is putting down.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct Falling {
    pub tile: Tile,
    /// How far it is turned, in clockwise quarter turns.
    pub turns: u8,
}

/// Where the open card came from, for what ends with it.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub enum Origin {
    /// Drawn from a deck.
    Card(String),
    Fixture {
        at: (Area, Pos),
        id: u32,
    },
    Condition {
        id: u32,
    },
    /// A held item.
    Other,
    /// The haunt roll for this omen.
    HauntRoll(super::RevealedOmen),
}

/// A card waiting its turn to be shown. What it rolls is only settled then.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub enum Source {
    Draw {
        kind: CardKind,
        member: usize,
        /// The id of the room it is for, when that is not where they will be when it is
        /// opened.
        room: Option<String>,
    },
    Face {
        face: Box<Face>,
        member: usize,
        origin: Origin,
    },
}

/// The card on screen.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct OpenCard {
    pub resolution: Resolution,
    pub origin: Origin,
    /// The number of the last throw shown.
    pub(super) thrown: u32,
}

/// One of those playing, as far as the rules go: who they are and where they are.
#[derive(Clone, serde::Deserialize, serde::Serialize)]
pub struct Explorer {
    /// The character's name.
    pub name: String,
    /// The character's id in the data.
    pub id: String,
    pub mob: Mob,
    pub stats: Stats,
    pub inventory: Inventory,
    pub conditions: Vec<Lasting<Condition>>,
    pub dead: bool,
    /// The side of the room they are in that they came in by, if they walked in.
    pub entered_by: Option<Side>,
    /// The side of a barrier room they stand on, when it is not the one the way they came
    /// in says (they landed there and chose).
    pub part: Option<crate::movement::Part>,
    /// The haunt's states they are in.
    pub states: Vec<String>,
    /// What those shield them from.
    pub guard: cards::Guard,
}

/// The explorers as the cards see them.
pub(super) struct Party<'a> {
    pub members: &'a mut Vec<Explorer>,
    /// The haunt has begun, so that a stat running out kills.
    pub lethal: bool,
    pub house: &'a House,
    pub room_cards: &'a HashMap<String, Option<CardKind>>,
    /// How many omens have been revealed.
    pub omens: u32,
    /// What the tokens in each member's room do to their dice.
    pub mods: &'a [Vec<cards::DiceMod>],
}

impl Party<'_> {
    fn place(&self, member: usize) -> Option<(Area, Pos)> {
        let at = self.members.get(member)?.mob.destination();
        Some((at.area, at.pos))
    }

    fn alive(&self, member: usize) -> bool {
        self.members.get(member).is_some_and(|member| !member.dead)
    }

    /// The living members after `member` going round the table one way or the other.
    fn around(&self, member: usize, step: isize) -> impl Iterator<Item = usize> + '_ {
        let count = self.members.len();
        (1..count).filter_map(move |offset| {
            let place = (member as isize + step * offset as isize).rem_euclid(count as isize);
            let place = place as usize;
            self.alive(place).then_some(place)
        })
    }
}

impl Table for Party<'_> {
    fn holder(&mut self, member: usize) -> Option<Holder<'_>> {
        let lethal = self.lethal;
        self.members.get_mut(member).map(|member| Holder {
            guard: member.guard,
            stats: &mut member.stats,
            inventory: &mut member.inventory,
            lethal,
        })
    }

    fn len(&self) -> usize {
        self.members.len()
    }

    fn placing_area(&self, member: usize, placing: &cards::Placing) -> Option<Area> {
        match placing {
            cards::Placing::Named(room) => {
                if self.house.find(room).is_some() {
                    return None;
                }
                self.house.stacked_areas(room)?.first().copied()
            }
            cards::Placing::Until(area) => {
                let area = area.or_else(|| self.place(member).map(|at| at.0))?;
                self.house.can_draw_for(area).then_some(area)
            }
        }
    }

    fn label(&self, member: usize) -> String {
        self.members
            .get(member)
            .map_or_else(|| format!("Explorer {}", member + 1), |m| m.name.clone())
    }

    fn here(&self, member: usize) -> Vec<usize> {
        let at = self.place(member);
        (0..self.members.len())
            .filter(|&other| other != member && self.alive(other) && self.place(other) == at)
            .collect()
    }

    fn nearest(&self, member: usize) -> Option<usize> {
        let (area, pos) = self.place(member)?;
        // Another floor is always further than any room on this one.
        let far = |other: usize| match self.place(other) {
            Some((other_area, at)) if other_area == area => (
                0,
                (at.x - pos.x).unsigned_abs() + (at.y - pos.y).unsigned_abs(),
            ),
            _ => (1, 0),
        };
        (0..self.members.len())
            .filter(|&other| other != member && self.alive(other))
            .min_by_key(|&other| far(other))
    }

    fn left_of(&self, member: usize) -> Option<usize> {
        self.around(member, 1).next()
    }

    fn right_of(&self, member: usize) -> Option<usize> {
        self.around(member, -1).next()
    }

    fn next_left_with_item(&self, member: usize) -> Option<usize> {
        self.around(member, 1).find(|&other| {
            self.members
                .get(other)
                .is_some_and(|other| other.inventory.item_cards().next().is_some())
        })
    }

    fn everyone(&self) -> Vec<usize> {
        (0..self.members.len())
            .filter(|&member| self.alive(member))
            .collect()
    }

    fn room_id(&self, member: usize) -> Option<String> {
        let (area, pos) = self.place(member)?;
        let room = self.house.board(area)?.room(pos)?;
        Some(room.tile.room.clone())
    }

    fn room_symbol(&self, member: usize) -> Option<CardKind> {
        let id = self.room_id(member)?;
        self.room_cards.get(&id).copied().flatten()
    }

    fn room_found(&self, room: &str) -> bool {
        self.house.find(room).is_some()
    }

    fn omens_revealed(&self) -> u32 {
        self.omens
    }

    fn area_of(&self, member: usize) -> Option<Area> {
        self.place(member).map(|(area, _)| area)
    }

    fn dice_mods(&self, member: usize) -> Vec<cards::DiceMod> {
        self.mods.get(member).cloned().unwrap_or_default()
    }
}

/// An empty position that the active character can open a door onto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Opening {
    pub area: Area,
    pub pos: Pos,
    /// The room next to it with the door.
    pub from: Pos,
    /// The side of that room the door is on.
    pub side: Side,
    /// The speed it takes to get to the room and into the new one.
    pub cost: u32,
}

impl Opening {
    /// The side of the new room that it is entered through.
    pub fn entry(self) -> Side {
        self.side.opposite()
    }
}

/// How far along discovering a room is.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub enum Reveal {
    /// Walking into the room beside the position. Nothing is drawn yet.
    Approach(Opening),
    /// A room fitting has been drawn, and is being turned. The position is settled.
    Turning(Opening, Tile),
    /// Walking to the doorway, where the room is put down.
    Entering {
        opening: Opening,
        tile: Tile,
        turns: u8,
        doorway: Location,
        /// What the room they are leaving says to those who leave it has been dealt with.
        checked: bool,
    },
    /// The room is down and the character is stepping into it.
    Inside { area: Area, pos: Pos },
}

impl Reveal {
    /// The position being opened onto, and the room drawn for it once there is one.
    pub fn shown(&self) -> Option<(Opening, Option<&Tile>)> {
        match self {
            Self::Approach(opening) => Some((*opening, None)),
            Self::Turning(opening, tile) | Self::Entering { opening, tile, .. } => {
                Some((*opening, Some(tile)))
            }
            Self::Inside { .. } => None,
        }
    }
}
