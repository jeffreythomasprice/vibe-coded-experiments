//! What moving costs (rulebook pages 6–9, 17 and 22).

use data::Stat;

use crate::roll::Attempts;

/// What entering a room costs: one space, and what the room adds.
pub fn entering(extra_cost: u32) -> u32 {
    1 + extra_cost
}

/// Which side of the haunt someone is on, for slowing each other down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Camp {
    Hero,
    /// The traitor, and the monsters.
    Villain,
}

/// Someone who is in a room with the one leaving it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Present {
    pub camp: Camp,
    /// Stunned monsters do not slow anyone.
    pub stunned: bool,
    /// Some monsters never slow heroes, as a haunt says.
    pub slows: bool,
}

/// "For each opponent in a room with it after the haunt starts, an explorer or monster
/// must use 1 extra space of movement to leave that room." Before the haunt there are
/// none.
pub fn slowed_by(mover: Camp, haunt_started: bool, others: &[Present]) -> u32 {
    if !haunt_started {
        return 0;
    }
    others
        .iter()
        .filter(|other| other.camp != mover && !other.stunned && other.slows)
        .count() as u32
}

/// What a step from one room to the next costs: leaving a room with opponents in it, and
/// entering one that costs more.
pub fn step(slowed_by: u32, extra_cost: u32) -> u32 {
    slowed_by + entering(extra_cost)
}

/// Whether a step can be made. "No matter how many penalties you have on a turn, you can
/// always move at least 1 space": the first step of a turn is allowed with any moving
/// left.
pub fn can_step(moves_left: u32, cost: u32, rooms_entered: u32) -> bool {
    moves_left > 0 && (moves_left >= cost || rooms_entered == 0)
}

/// What is left after a step. A step that was only allowed by "at least 1 space" uses up
/// all that remains.
pub fn after_step(moves_left: u32, cost: u32) -> u32 {
    moves_left.saturating_sub(cost)
}

/// A monster's moving, rolled from its Speed at the start of its turn: at least 1, even on
/// a roll of 0.
pub fn monster_moves(rolled: u32) -> u32 {
    rolled.max(1)
}

/// The two parts of a barrier room (the Chasm, Catacombs, Vault and Tower).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum Part {
    One,
    Two,
}

impl Part {
    pub fn other(self) -> Self {
        match self {
            Part::One => Part::Two,
            Part::Two => Part::One,
        }
    }
}

/// The roll to cross a barrier room, printed on the tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Barrier {
    pub check: Stat,
    pub at_least: u32,
}

impl Barrier {
    /// Whether a crossing is made. It is a roll once during a turn; crossing is not a
    /// space of movement, and failing ends the movement.
    pub fn crossed(self, total: u32) -> bool {
        total >= self.at_least
    }
}

/// The key under which the crossing of a room is attempted once a turn.
pub fn crossing_key(room: &str) -> String {
    format!("cross:{room}")
}

/// Tries a crossing. `None` if one was already tried this turn, which is not allowed.
pub fn try_crossing(
    attempts: &mut Attempts,
    room: &str,
    barrier: Barrier,
    total: u32,
) -> Option<bool> {
    attempts
        .attempt(&crossing_key(room))
        .then(|| barrier.crossed(total))
}

/// Explorers can't fight or interact in any way with one in the same room on the other
/// side of a barrier, and monsters ignore barriers.
pub fn can_interact(one: Part, other: Part, monster_involved: bool) -> bool {
    monster_involved || one == other
}

/// "You can't leave the house or use the front door unless a haunt says otherwise."
pub fn may_leave_house(haunt_allows: bool) -> bool {
    haunt_allows
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERO: Present = Present {
        camp: Camp::Hero,
        stunned: false,
        slows: true,
    };
    const VILLAIN: Present = Present {
        camp: Camp::Villain,
        stunned: false,
        slows: true,
    };

    #[test]
    fn a_room_costs_one_space_and_what_it_adds() {
        assert_eq!(entering(0), 1);
        assert_eq!(entering(1), 2);
    }

    #[test]
    fn opponents_cost_a_space_each_to_leave_after_the_haunt() {
        let others = [VILLAIN, VILLAIN, HERO];
        assert_eq!(slowed_by(Camp::Hero, true, &others), 2);
        assert_eq!(slowed_by(Camp::Villain, true, &others), 1);
        assert_eq!(slowed_by(Camp::Hero, false, &others), 0);
    }

    #[test]
    fn stunned_monsters_and_those_that_do_not_slow_do_not_slow() {
        let stunned = Present {
            stunned: true,
            ..VILLAIN
        };
        let roots = Present {
            slows: false,
            ..VILLAIN
        };
        assert_eq!(slowed_by(Camp::Hero, true, &[stunned, roots, VILLAIN]), 1);
    }

    #[test]
    fn a_step_costs_leaving_plus_entering() {
        assert_eq!(step(2, 0), 3);
        assert_eq!(step(0, 1), 2);
    }

    #[test]
    fn the_first_step_of_a_turn_is_always_allowed() {
        // Speed 2, in a room with 3 opponents: a step costs 4, and is still made once.
        assert!(can_step(2, 4, 0));
        assert_eq!(after_step(2, 4), 0);
        assert!(!can_step(2, 4, 1), "but not a second");
        assert!(can_step(4, 4, 1));
        assert!(!can_step(0, 1, 0), "nothing left to move with");
    }

    #[test]
    fn a_monster_that_rolls_zero_moves_one() {
        assert_eq!(monster_moves(0), 1);
        assert_eq!(monster_moves(5), 5);
    }

    #[test]
    fn a_barrier_is_crossed_by_its_roll_once_a_turn() {
        let chasm = Barrier {
            check: Stat::Speed,
            at_least: 3,
        };
        let mut attempts = Attempts::default();
        assert_eq!(try_crossing(&mut attempts, "chasm", chasm, 2), Some(false));
        assert_eq!(try_crossing(&mut attempts, "chasm", chasm, 6), None);
        attempts.new_turn();
        assert_eq!(try_crossing(&mut attempts, "chasm", chasm, 3), Some(true));
    }

    #[test]
    fn explorers_on_opposite_sides_of_a_barrier_cannot_interact_but_monsters_can() {
        assert!(can_interact(Part::One, Part::One, false));
        assert!(!can_interact(Part::One, Part::Two, false));
        assert!(can_interact(Part::One, Part::Two, true));
        assert_eq!(Part::One.other(), Part::Two);
    }

    #[test]
    fn the_front_door_stays_locked_unless_a_haunt_opens_it() {
        assert!(!may_leave_house(false));
        assert!(may_leave_house(true));
    }
}
