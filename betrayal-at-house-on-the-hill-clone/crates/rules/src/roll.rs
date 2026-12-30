//! Attempting a die roll (rulebook pages 11–13).
//!
//! A roll is a pool of dice, which cards and tokens make bigger or smaller, thrown, and
//! then changed after the fact by whatever lets a roll be added to, thrown again or
//! swapped for a number.

use std::collections::HashSet;

use data::Stat;

pub use cards::dice::{MAX_DICE, Pool};

/// What a roll is for, which decides what can change it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum Kind {
    /// A roll of as many dice as the stat currently is (page 13).
    Trait(Stat),
    /// Might or another stat in a fight. Not a trait roll, even though it uses one.
    Attack(Stat),
    Defend(Stat),
    /// "Take 1 die of damage".
    Damage,
    /// Six dice at the end of a turn that drew an omen (page 15).
    Haunt,
    /// A roll of a fixed number of dice, which no trait is behind.
    Fixed,
    /// A haunt's task, such as an exorcism, of which one can be tried a turn (page 13).
    Task(String),
}

impl Kind {
    /// Whether a card that says "trait roll" applies.
    pub fn is_trait_roll(&self) -> bool {
        matches!(self, Kind::Trait(_))
    }
}

/// A roll that has been thrown, and may yet be changed.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Roll {
    pub kind: Kind,
    faces: Vec<u8>,
    /// Added to the total after the throw ("add 4 to the result").
    added: i32,
    /// A number used in place of the dice.
    replaced: Option<u32>,
}

impl Roll {
    pub fn throw(kind: Kind, pool: Pool, rng: &mut fastrand::Rng) -> Self {
        Self {
            kind,
            faces: cards::dice::roll(pool.dice(), rng),
            added: 0,
            replaced: None,
        }
    }

    /// A roll that came to this total, as dice that make it, because a cheat said so.
    pub fn forced(kind: Kind, pool: Pool, total: u32) -> Self {
        Self {
            kind,
            faces: cards::dice::forced(pool.dice(), total),
            added: 0,
            replaced: None,
        }
    }

    /// A roll made earlier on a card, used as this one: cut short or made up with new
    /// throws if the pool is not the size it was.
    pub fn from_faces(kind: Kind, mut faces: Vec<u8>, pool: Pool, rng: &mut fastrand::Rng) -> Self {
        let dice = pool.dice() as usize;
        faces.truncate(dice);
        let more = dice.saturating_sub(faces.len());
        faces.extend(cards::dice::roll(more as u32, rng));
        Self {
            kind,
            faces,
            added: 0,
            replaced: None,
        }
    }

    pub fn faces(&self) -> &[u8] {
        &self.faces
    }

    /// The most the dice could have made.
    pub fn most(&self) -> u32 {
        self.faces.len() as u32 * u32::from(cards::dice::MOST)
    }

    /// The result: what the rules compare with a chart or another roll.
    pub fn total(&self) -> u32 {
        match self.replaced {
            Some(number) => number,
            None => {
                let sum = i64::from(cards::dice::total(&self.faces)) + i64::from(self.added);
                u32::try_from(sum.max(0)).unwrap_or(u32::MAX)
            }
        }
    }

    /// "Add 4 to the result of that roll" (the Adrenaline Shot).
    pub fn add(&mut self, amount: i32) {
        self.added += amount;
    }

    /// "Call out a number from 0 to 8. Use that number instead of rolling" (the Angel
    /// Feather).
    pub fn call(&mut self, number: u32) {
        self.replaced = Some(number.min(MAX_DICE));
    }

    /// A number that was rolled earlier and kept, used instead of rolling. If it is more
    /// than this roll can make, the most it can make is used instead ("It Is Meant to
    /// Be").
    pub fn store(&mut self, number: u32) {
        self.replaced = Some(number.min(self.most()));
    }

    /// Throws some of the dice again, which keeps the second throw ("reroll 1 die" and
    /// "reroll any number of those dice"). Places past the last die are ignored.
    pub fn reroll(&mut self, places: &[usize], rng: &mut fastrand::Rng) {
        let places: HashSet<usize> = places.iter().copied().collect();
        for place in places {
            if let Some(face) = self.faces.get_mut(place) {
                *face = rng.u8(0..=cards::dice::MOST);
            }
        }
    }
}

/// The rolls that cannot be attempted twice in one turn ("you can't attempt the same roll
/// more than once per turn", and one task roll a turn). Each roll has a key: what it is
/// for, such as the Vault's door or an exorcism.
#[derive(Debug, Clone, Default, serde::Deserialize, serde::Serialize)]
pub struct Attempts(HashSet<String>);

impl Attempts {
    /// Notes the attempt. `false` if it was already made this turn, in which case it must
    /// not be made again.
    pub fn attempt(&mut self, key: &str) -> bool {
        self.0.insert(key.to_owned())
    }

    pub fn made(&self, key: &str) -> bool {
        self.0.contains(key)
    }

    pub fn new_turn(&mut self) {
        self.0.clear();
    }
}

/// Whether a total meets "N+", and whether it falls in a chart row "N-M".
pub fn at_least(total: u32, needed: u32) -> bool {
    total >= needed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn more_dice_stop_at_eight() {
        assert_eq!(Pool::new(6).with(3).dice(), 8);
        assert_eq!(Pool::new(5).with(2).dice(), 7);
    }

    #[test]
    fn fewer_dice_stop_at_one() {
        assert_eq!(Pool::new(2).with(-2).dice(), 1);
        assert_eq!(Pool::new(1).with(-1).dice(), 1);
        assert_eq!(Pool::new(5).with(-2).dice(), 3);
    }

    #[test]
    fn a_pool_already_over_eight_is_not_cut_by_a_bonus() {
        // A monster with more than 8 dice of Might keeps them.
        assert_eq!(Pool::new(9).with(1).dice(), 9);
    }

    #[test]
    fn bonuses_and_penalties_cancel_before_the_limits() {
        assert_eq!(Pool::new(8).with(2).with(-2).dice(), 8);
        assert_eq!(Pool::new(1).with(-1).with(1).dice(), 1);
    }

    #[test]
    fn a_roll_adds_up_its_dice() {
        let mut rng = fastrand::Rng::with_seed(7);
        let roll = Roll::throw(Kind::Fixed, Pool::new(6), &mut rng);
        assert_eq!(roll.faces().len(), 6);
        assert!(roll.faces().iter().all(|&face| face <= 2));
        assert_eq!(roll.total(), cards::dice::total(roll.faces()));
        assert_eq!(roll.most(), 12);
    }

    #[test]
    fn the_adrenaline_shot_adds_to_the_result() {
        let mut rng = fastrand::Rng::with_seed(3);
        let mut roll = Roll::throw(Kind::Trait(Stat::Might), Pool::new(3), &mut rng);
        let before = roll.total();
        roll.add(4);
        assert_eq!(roll.total(), before + 4);
    }

    #[test]
    fn the_angel_feather_replaces_the_dice_with_a_called_number() {
        let mut rng = fastrand::Rng::with_seed(3);
        let mut roll = Roll::throw(Kind::Trait(Stat::Might), Pool::new(2), &mut rng);
        roll.call(8);
        assert_eq!(roll.total(), 8);
        roll.call(30);
        assert_eq!(roll.total(), 8, "no more than 8 can be called");
    }

    #[test]
    fn a_stored_roll_is_capped_at_what_the_dice_could_make() {
        let mut rng = fastrand::Rng::with_seed(3);
        let mut roll = Roll::throw(Kind::Trait(Stat::Might), Pool::new(2), &mut rng);
        roll.store(7);
        assert_eq!(roll.total(), 4);
        roll.store(3);
        assert_eq!(roll.total(), 3);
    }

    #[test]
    fn rerolling_keeps_the_second_throw_and_only_of_those_dice() {
        let mut rng = fastrand::Rng::with_seed(11);
        let mut roll = Roll::throw(Kind::Fixed, Pool::new(8), &mut rng);
        let before = roll.faces().to_vec();
        roll.reroll(&[0, 99], &mut rng);
        assert_eq!(roll.faces().len(), 8);
        assert_eq!(roll.faces().get(1..), before.get(1..));
    }

    #[test]
    fn the_same_roll_cannot_be_attempted_twice_in_a_turn() {
        let mut attempts = Attempts::default();
        assert!(attempts.attempt("vault"));
        assert!(!attempts.attempt("vault"));
        assert!(attempts.attempt("exorcism"));
        attempts.new_turn();
        assert!(attempts.attempt("vault"));
    }
}
