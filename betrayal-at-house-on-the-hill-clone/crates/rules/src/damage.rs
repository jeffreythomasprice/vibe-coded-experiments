//! Taking damage (rulebook pages 5 and 12, and "damage" in the glossary).
//!
//! Physical damage is divided between Might and Speed as the player chooses, mental
//! damage between Sanity and Knowledge. Before the haunt nobody can die: a trait stays on
//! its lowest value. Once it has begun, a trait that reaches the skull kills.

use data::{DamageKind, Stat};
use stats::{Stats, damaged, kind_of};

use crate::roll;

/// What lessens or changes damage, from what a character holds.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Shields {
    /// Points taken off physical damage each time it is taken (Armor).
    pub physical: u32,
    /// Mental damage can all be taken as physical damage instead (Skull).
    pub mental_as_physical: bool,
}

/// The kind of damage that is taken, given that the player may turn mental damage into
/// physical.
pub fn kind_taken(kind: DamageKind, shields: Shields, as_physical: bool) -> DamageKind {
    if kind == DamageKind::Mental && shields.mental_as_physical && as_physical {
        DamageKind::Physical
    } else {
        kind
    }
}

/// What is left of `amount` after what lessens it.
pub fn reduced(kind: DamageKind, amount: u32, shields: Shields) -> u32 {
    match kind {
        DamageKind::Physical => amount.saturating_sub(shields.physical),
        DamageKind::Mental => amount,
    }
}

/// How many points one throw of dice makes: "take 1 die of physical damage".
pub fn rolled(dice: u32, rng: &mut fastrand::Rng) -> u32 {
    roll::Roll::throw(roll::Kind::Damage, roll::Pool::new(dice), rng).total()
}

/// `amount` shared between the two stats of the kind, the first taking `first` of it
/// (no more than `amount`).
pub fn shares(kind: DamageKind, amount: u32, first: u32) -> [(Stat, u32); 2] {
    let [one, two] = damaged(kind);
    let first = first.min(amount);
    [(one, first), (two, amount - first)]
}

/// What came of damage being taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Taken {
    /// The steps each stat really went down.
    pub steps: Vec<(Stat, u32)>,
    /// The stat that ran out, if the damage killed. Only after the haunt has begun.
    pub killed_by: Option<Stat>,
}

/// Takes the shares off the stats. With `lethal` (the haunt has begun), a stat can run out
/// and kill; without it, none can go below its lowest value.
pub fn take(stats: &mut Stats, shares: &[(Stat, u32)], lethal: bool) -> Taken {
    let mut steps = Vec::new();
    for &(stat, amount) in shares {
        let delta = -i32::try_from(amount).unwrap_or(i32::MAX);
        let track = stats.get_mut(stat);
        let before = track.level();
        if lethal {
            track.adjust(delta);
        } else {
            track.adjust_alive(delta);
        }
        steps.push((stat, (before - track.level()) as u32));
    }
    Taken {
        steps,
        killed_by: if lethal { stats.dead_stat() } else { None },
    }
}

/// "Take 1 die of mental damage", all of it, with the split decided by the caller.
pub fn is_physical(stat: Stat) -> bool {
    kind_of(stat) == DamageKind::Physical
}

/// The trait that sets: "reduce to its lowest value" for a stat. Never the skull.
pub fn lower_to_lowest(stats: &mut Stats, stat: Stat) {
    stats.get_mut(stat).to_lowest();
}

/// Every stat to its lowest value above the skull (the Dark Dice).
pub fn lower_all_to_lowest(stats: &mut Stats) {
    for stat in Stat::ALL {
        lower_to_lowest(stats, stat);
    }
}

#[cfg(test)]
mod tests {
    use data::GameData;

    use super::*;

    fn stats() -> Result<Stats, Box<dyn std::error::Error>> {
        let data: GameData = include_str!("../../../data.toml").parse()?;
        let character = data.characters.first().ok_or("no characters")?;
        let mut rng = fastrand::Rng::with_seed(1);
        Ok(Stats::new(&character.stats, &data.stats, &mut rng))
    }

    #[test]
    fn physical_damage_goes_to_might_and_speed_mental_to_sanity_and_knowledge()
    -> Result<(), Box<dyn std::error::Error>> {
        let [(a, _), (b, _)] = shares(DamageKind::Physical, 3, 2);
        assert_eq!([a, b], [Stat::Might, Stat::Speed]);
        let [(a, _), (b, _)] = shares(DamageKind::Mental, 3, 2);
        assert_eq!([a, b], [Stat::Sanity, Stat::Knowledge]);
        assert_eq!(shares(DamageKind::Physical, 3, 9)[0].1, 3);
        Ok(())
    }

    #[test]
    fn the_players_split_adds_up_to_the_damage() {
        for first in 0..=5 {
            let [(_, one), (_, two)] = shares(DamageKind::Physical, 5, first);
            assert_eq!(one + two, 5);
        }
    }

    #[test]
    fn before_the_haunt_no_trait_goes_below_its_lowest_value()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut stats = stats()?;
        let taken = take(&mut stats, &[(Stat::Might, 99)], false);
        assert_eq!(taken.killed_by, None);
        assert!(stats.might.at_lowest());
        assert!(!stats.is_dead());
        Ok(())
    }

    #[test]
    fn after_the_haunt_a_trait_that_reaches_the_skull_kills()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut stats = stats()?;
        let taken = take(&mut stats, &[(Stat::Sanity, 99)], true);
        assert_eq!(taken.killed_by, Some(Stat::Sanity));
        assert!(stats.is_dead());
        Ok(())
    }

    #[test]
    fn damage_that_does_not_reach_the_skull_does_not_kill() -> Result<(), Box<dyn std::error::Error>>
    {
        let mut stats = stats()?;
        let level = stats.speed.level();
        let taken = take(&mut stats, &[(Stat::Speed, 1)], true);
        assert_eq!(taken.killed_by, None);
        assert_eq!(stats.speed.level(), level - 1);
        assert_eq!(taken.steps, vec![(Stat::Speed, 1)]);
        Ok(())
    }

    #[test]
    fn armor_takes_one_off_physical_damage_but_not_mental() {
        let armor = Shields {
            physical: 1,
            ..Shields::default()
        };
        assert_eq!(reduced(DamageKind::Physical, 3, armor), 2);
        assert_eq!(reduced(DamageKind::Physical, 0, armor), 0);
        assert_eq!(reduced(DamageKind::Mental, 3, armor), 3);
    }

    #[test]
    fn the_skull_lets_mental_damage_be_taken_as_physical() {
        let skull = Shields {
            mental_as_physical: true,
            ..Shields::default()
        };
        assert_eq!(
            kind_taken(DamageKind::Mental, skull, true),
            DamageKind::Physical
        );
        assert_eq!(
            kind_taken(DamageKind::Mental, skull, false),
            DamageKind::Mental
        );
        assert_eq!(
            kind_taken(DamageKind::Mental, Shields::default(), true),
            DamageKind::Mental
        );
        assert_eq!(
            kind_taken(DamageKind::Physical, skull, true),
            DamageKind::Physical
        );
    }

    #[test]
    fn dark_dice_lowers_every_trait_to_the_lowest_value_above_the_skull()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut stats = stats()?;
        lower_all_to_lowest(&mut stats);
        assert!(
            Stat::ALL
                .into_iter()
                .all(|stat| stats.get(stat).at_lowest())
        );
        assert!(!stats.is_dead());
        Ok(())
    }
}
