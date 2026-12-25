//! Making an attack (rulebook pages 13–14, and "attack", "stunned" and "steal" in the
//! glossary).
//!
//! The caller rolls the dice (see [`crate::roll`]): the attacker's pool is its stat plus
//! any one weapon's dice, the defender's is the same stat with no weapon. This module
//! says who may attack whom, and what the two totals come to.

use data::{DamageKind, Stat};
use stats::kind_of;

use crate::roll::{MAX_DICE, Pool};

/// Which of the two in a fight.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Side {
    Attacker,
    Defender,
}

impl Side {
    pub fn other(self) -> Self {
        match self {
            Side::Attacker => Side::Defender,
            Side::Defender => Side::Attacker,
        }
    }
}

/// What the rules need to know of one who is fighting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fighter {
    /// A monster, rather than an explorer. Monsters are stunned instead of hurt, and
    /// cannot make special attacks.
    pub monster: bool,
    pub stunned: bool,
}

impl Fighter {
    pub const EXPLORER: Self = Self {
        monster: false,
        stunned: false,
    };
}

/// How an attack is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Attack {
    /// The stat both sides roll. Might, unless a card or monster says otherwise.
    pub stat: Stat,
    /// Made on someone in another room, in line of sight (the Revolver, and some
    /// monsters).
    pub distance: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error("nobody can attack until the haunt starts")]
    BeforeTheHaunt,
    #[error("only one attack can be made each turn")]
    AlreadyAttacked,
    #[error("a stunned monster cannot attack")]
    Stunned,
    #[error("the target has no {0:?} to defend with")]
    TargetLacks(Stat),
    #[error("an attack on someone in another room needs a distance weapon")]
    TooFar,
}

/// Whether an attack may be made. `target_has` are the stats the target has (a monster
/// may have only some). `same_room` is false for a target in another room, which only a
/// distance attack reaches.
pub fn may_attack(
    haunt_started: bool,
    already_attacked: bool,
    attacker: Fighter,
    attack: Attack,
    target_has: &[Stat],
    same_room: bool,
) -> Result<(), Refused> {
    if !haunt_started {
        return Err(Refused::BeforeTheHaunt);
    }
    if already_attacked {
        return Err(Refused::AlreadyAttacked);
    }
    if attacker.stunned {
        return Err(Refused::Stunned);
    }
    if !target_has.contains(&attack.stat) {
        return Err(Refused::TargetLacks(attack.stat));
    }
    if !same_room && !attack.distance {
        return Err(Refused::TooFar);
    }
    Ok(())
}

/// The attacker's dice: the stat's value and a weapon's extra dice, to at most 8.
/// Only one weapon is used in an attack, and the defender never has one.
pub fn attack_pool(stat_value: u32, weapon_dice: u32) -> Pool {
    Pool::new(stat_value).with(weapon_dice as i32)
}

/// The defender's dice.
pub fn defence_pool(stat_value: u32) -> Pool {
    Pool::new(stat_value)
}

/// Whether the dice of this pool are at the limit already.
pub fn at_the_limit(pool: Pool) -> bool {
    pool.dice() >= MAX_DICE
}

/// What an attack comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Outcome {
    /// Who rolled less. `None` on a tie, when no one is hurt.
    pub loser: Option<Side>,
    /// The difference between the totals.
    pub margin: u32,
    /// Physical for Might and Speed, mental for Sanity and Knowledge.
    pub kind: DamageKind,
    /// Who takes damage, and how much, if anyone does.
    pub hurt: Option<(Side, u32)>,
    /// A monster that lost is stunned instead.
    pub stunned: Option<Side>,
    /// The winner may take an item from the loser instead of the damage.
    pub may_steal: bool,
}

/// Compares the two totals.
pub fn resolve(
    attacker: Fighter,
    defender: Fighter,
    attack: Attack,
    attack_total: u32,
    defence_total: u32,
) -> Outcome {
    let kind = kind_of(attack.stat);
    let (loser, margin) = match attack_total.cmp(&defence_total) {
        std::cmp::Ordering::Greater => (Some(Side::Defender), attack_total - defence_total),
        std::cmp::Ordering::Less => (Some(Side::Attacker), defence_total - attack_total),
        std::cmp::Ordering::Equal => (None, 0),
    };
    let mut outcome = Outcome {
        loser,
        margin,
        kind,
        hurt: None,
        stunned: None,
        may_steal: false,
    };
    let Some(loser_side) = loser else {
        return outcome;
    };
    let (loser_fighter, winner_fighter) = match loser_side {
        Side::Attacker => (attacker, defender),
        Side::Defender => (defender, attacker),
    };
    if loser_fighter.monster {
        // "If a monster would take any damage, it is stunned."
        outcome.stunned = Some(loser_side);
        return outcome;
    }
    // An attacker who loses a distance attack takes no damage, and neither does one who
    // loses to a stunned monster, which still rolls to defend.
    let spared = loser_side == Side::Attacker && (attack.distance || winner_fighter.stunned);
    if !spared {
        outcome.hurt = Some((loser_side, margin));
    }
    // "If you attack someone and inflict 2 or more points of physical damage, you can steal
    // a tradable item instead." Not by a distance attack, and not by a monster.
    outcome.may_steal = loser_side == Side::Defender
        && !attacker.monster
        && !attack.distance
        && kind == DamageKind::Physical
        && margin >= 2;
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIGHT: Attack = Attack {
        stat: Stat::Might,
        distance: false,
    };
    const MONSTER: Fighter = Fighter {
        monster: true,
        stunned: false,
    };

    fn explorer_fight(attack: u32, defence: u32) -> Outcome {
        resolve(Fighter::EXPLORER, Fighter::EXPLORER, MIGHT, attack, defence)
    }

    #[test]
    fn nobody_can_attack_before_the_haunt() {
        let allowed = may_attack(false, false, Fighter::EXPLORER, MIGHT, &Stat::ALL, true);
        assert_eq!(allowed, Err(Refused::BeforeTheHaunt));
    }

    #[test]
    fn one_attack_a_turn() {
        let allowed = may_attack(true, true, Fighter::EXPLORER, MIGHT, &Stat::ALL, true);
        assert_eq!(allowed, Err(Refused::AlreadyAttacked));
        assert_eq!(
            may_attack(true, false, Fighter::EXPLORER, MIGHT, &Stat::ALL, true),
            Ok(())
        );
    }

    #[test]
    fn a_stunned_monster_cannot_attack() {
        let stunned = Fighter {
            monster: true,
            stunned: true,
        };
        let allowed = may_attack(true, false, stunned, MIGHT, &Stat::ALL, true);
        assert_eq!(allowed, Err(Refused::Stunned));
    }

    #[test]
    fn a_trait_cannot_be_used_against_one_without_it() {
        let sanity = Attack {
            stat: Stat::Sanity,
            distance: false,
        };
        let has = [Stat::Might, Stat::Speed];
        let allowed = may_attack(true, false, Fighter::EXPLORER, sanity, &has, true);
        assert_eq!(allowed, Err(Refused::TargetLacks(Stat::Sanity)));
    }

    #[test]
    fn another_room_needs_a_distance_attack() {
        let near = may_attack(true, false, Fighter::EXPLORER, MIGHT, &Stat::ALL, false);
        assert_eq!(near, Err(Refused::TooFar));
        let revolver = Attack {
            stat: Stat::Speed,
            distance: true,
        };
        let far = may_attack(true, false, Fighter::EXPLORER, revolver, &Stat::ALL, false);
        assert_eq!(far, Ok(()));
    }

    #[test]
    fn the_example_of_combat_is_three_points_of_physical_damage() {
        // Jenny rolls 5 against the Werewolf's 8: she takes 3 (page 14).
        let werewolf = resolve(Fighter::EXPLORER, MONSTER, MIGHT, 5, 8);
        assert_eq!(werewolf.loser, Some(Side::Attacker));
        assert_eq!(werewolf.hurt, Some((Side::Attacker, 3)));
        assert_eq!(werewolf.kind, DamageKind::Physical);
    }

    #[test]
    fn the_higher_roll_wins_by_the_difference() {
        let outcome = explorer_fight(6, 5);
        assert_eq!(outcome.hurt, Some((Side::Defender, 1)));
        assert!(!outcome.may_steal, "one point is not enough to steal with");
    }

    #[test]
    fn a_tie_hurts_no_one() {
        let outcome = explorer_fight(4, 4);
        assert_eq!(outcome.loser, None);
        assert_eq!(outcome.hurt, None);
        assert_eq!(outcome.stunned, None);
    }

    #[test]
    fn mental_attacks_deal_mental_damage() {
        let sanity = Attack {
            stat: Stat::Sanity,
            distance: false,
        };
        let outcome = resolve(Fighter::EXPLORER, Fighter::EXPLORER, sanity, 7, 3);
        assert_eq!(outcome.kind, DamageKind::Mental);
        assert_eq!(outcome.hurt, Some((Side::Defender, 4)));
        assert!(!outcome.may_steal, "only physical damage steals");
    }

    #[test]
    fn a_monster_that_loses_is_stunned_not_hurt() {
        let outcome = resolve(Fighter::EXPLORER, MONSTER, MIGHT, 6, 2);
        assert_eq!(outcome.stunned, Some(Side::Defender));
        assert_eq!(outcome.hurt, None);
    }

    #[test]
    fn a_hero_who_loses_to_a_stunned_monster_takes_no_damage() {
        let stunned = Fighter {
            monster: true,
            stunned: true,
        };
        let outcome = resolve(Fighter::EXPLORER, stunned, MIGHT, 2, 6);
        assert_eq!(outcome.loser, Some(Side::Attacker));
        assert_eq!(outcome.hurt, None);
    }

    #[test]
    fn losing_a_distance_attack_costs_nothing() {
        let revolver = Attack {
            stat: Stat::Speed,
            distance: true,
        };
        let outcome = resolve(Fighter::EXPLORER, Fighter::EXPLORER, revolver, 1, 5);
        assert_eq!(outcome.hurt, None);
        // But winning one still hurts the target, and cannot steal.
        let outcome = resolve(Fighter::EXPLORER, Fighter::EXPLORER, revolver, 5, 1);
        assert_eq!(outcome.hurt, Some((Side::Defender, 4)));
        assert!(!outcome.may_steal);
    }

    #[test]
    fn two_points_of_physical_damage_can_be_a_theft_instead() {
        let outcome = explorer_fight(5, 3);
        assert!(outcome.may_steal);
        // The damage is still what a player who does not steal takes.
        assert_eq!(outcome.hurt, Some((Side::Defender, 2)));
        assert!(!explorer_fight(4, 3).may_steal);
    }

    #[test]
    fn monsters_make_no_special_attacks() {
        let outcome = resolve(MONSTER, Fighter::EXPLORER, MIGHT, 8, 1);
        assert!(!outcome.may_steal);
        assert_eq!(outcome.hurt, Some((Side::Defender, 7)));
    }

    #[test]
    fn a_weapon_adds_dice_but_never_past_eight() {
        assert_eq!(attack_pool(4, 2).dice(), 6);
        assert_eq!(attack_pool(7, 3).dice(), 8);
        assert_eq!(defence_pool(7).dice(), 7);
        assert!(at_the_limit(attack_pool(7, 3)));
    }
}
