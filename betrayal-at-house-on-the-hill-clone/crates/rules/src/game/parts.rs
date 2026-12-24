//! The two sides of a barrier room (the Chasm, Catacombs, Vault and Tower): explorers on
//! different sides cannot fight, trade, steal or free each other, and one who lands in
//! such a room chooses a side.

use data::Area;
use house::Pos;

use super::Game;
use super::combat::{Attacking, Choice};
use crate::movement::{self, Part};

impl Game {
    /// Whether the room at this place has two sides to cross between.
    pub(super) fn is_barrier(&self, area: Area, pos: Pos) -> bool {
        let name = self.room_name(area, pos);
        self.room_flag(&name, |room| room.barrier.is_some())
    }

    /// The side of a barrier room that the member stands on. One who walked in is on the
    /// side of the door they came through (the first door, as drawn, is the first side).
    pub fn part_of(&self, member: usize) -> Part {
        let Some(each) = self.party.get(member) else {
            return Part::One;
        };
        if let Some(part) = each.part {
            return part;
        }
        let at = each.mob.destination();
        let doors = self
            .house
            .board(at.area)
            .and_then(|board| board.room(at.pos))
            .map(|room| room.tile.doors.clone())
            .unwrap_or_default();
        let first = doors.iter().map(|&side| side as u8).min();
        match (each.entered_by, first) {
            (Some(side), Some(first)) if side as u8 != first => Part::Two,
            _ => Part::One,
        }
    }

    /// Whether two explorers can fight or deal with each other: not if they are in a
    /// barrier room on its different sides.
    pub fn can_interact(&self, one: usize, other: usize) -> bool {
        let (Some(a), Some(b)) = (self.room_of(one), self.room_of(other)) else {
            return true;
        };
        if a != b || !self.is_barrier(a.0, a.1) {
            return true;
        }
        movement::can_interact(self.part_of(one), self.part_of(other), false)
    }

    /// Asks the member that landed in a barrier room which side they take. Others that a
    /// card moved are put on the first.
    pub(super) fn start_part_choice(&mut self, member: usize) {
        if member != self.active {
            return;
        }
        let mut asking = Attacking::blank();
        asking.ask(
            "Which side of the room do you land on?",
            vec![
                (Choice::Part(Part::One), "The first side".to_owned()),
                (Choice::Part(Part::Two), "The other side".to_owned()),
            ],
        );
        self.attacking = Some(asking);
    }

    /// Puts the active character on the side chosen.
    pub(super) fn choose_part(&mut self, part: Part, rng: &mut fastrand::Rng) {
        if let Some(member) = self.party.get_mut(self.active) {
            member.part = Some(part);
        }
        self.attacking = None;
        self.advance(rng);
    }
}
