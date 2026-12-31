//! Haunt 48, Stacked Like Cordwood.

use data::Stat;

use super::heroes_win;
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript, RollCard, RollDice};
use crate::haunt::Role;

/// The weapons that may be the cursed one.
const CURSED: [&str; 4] = ["axe", "spear", "blood_dagger", "sacrificial_dagger"];
const FEAR: &str = "fear";
/// The pairs of traits the fear can take a point from, as offered.
const FEARS: [(Stat, Stat); 4] = [
    (Stat::Sanity, Stat::Might),
    (Stat::Sanity, Stat::Speed),
    (Stat::Knowledge, Stat::Might),
    (Stat::Knowledge, Stat::Speed),
];
const NERVE: &str = "jack_nerve";
const STUDIED: &str = "jack_study";
const STUDY_MIGHT: &str = "study_might";
const STUDY_KNOWLEDGE: &str = "study_knowledge";

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Jack;

impl Jack {
    fn here(game: &Game, member: usize) -> bool {
        game.living_monsters("jack")
            .into_iter()
            .any(|jack| game.monster_room(jack) == game.room_of(member))
    }

    fn understood(game: &Game) -> bool {
        game.counter("study") >= i64::try_from(game.party.len()).unwrap_or(0)
    }

    /// Whether the member shares a room with a weapon that may be cursed.
    fn near_weapon(game: &Game, member: usize) -> bool {
        (0..game.party.len()).any(|each| {
            game.room_of(each) == game.room_of(member)
                && CURSED.iter().any(|id| game.held(each, id) > 0)
        })
    }
}

impl HauntScript for Jack {
    /// He comes back to the front door, stronger.
    fn turn_start(&mut self, game: &mut Game, member: usize, role: Role, _rng: &mut fastrand::Rng) {
        if role != Role::Hero {
            if game.living_monsters("jack").is_empty()
                && let Some((area, pos)) = game.house.find("entrance_hall")
            {
                let returns = u32::try_from(game.counter("returns")).unwrap_or(0);
                game.spawn_haunt_monster("jack", area, pos, 1);
                if let Some(jack) = game.monsters.last_mut() {
                    for (_, value) in &mut jack.kind.stats {
                        *value += returns;
                    }
                }
                game.notice("Crimson Jack returns, stronger");
            }
        } else if Self::here(game, member) {
            game.roll_card(
                RollCard::new(NERVE, member, "Face Crimson Jack", RollDice::Trait(Stat::Sanity, 0))
                    .text("Keep your nerve: Sanity 3+, or lose a point from a mental and a physical trait.")
                    .pass(3, "You hold firm", "Fear takes hold"),
            );
        }
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        _total: u32,
        member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == NERVE && row != 0 {
            game.ask(
                member,
                FEAR,
                &format!(
                    "{}: lose a point from a mental and a physical trait",
                    game.name_of(member)
                ),
                FEARS
                    .iter()
                    .map(|(mental, physical)| format!("{} and {}", mental.name(), physical.name()))
                    .collect(),
            );
        } else if key == STUDIED && row == 0 {
            game.change_counter("study", 1);
        }
    }

    /// The hero says which mental and which physical trait the fear takes a point from.
    fn chose(
        &mut self,
        game: &mut Game,
        key: &str,
        option: usize,
        member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == FEAR
            && let Some(&(mental, physical)) = FEARS.get(option)
        {
            game.change_trait(member, mental, -1);
            game.change_trait(member, physical, -1);
        }
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        let Foe::Monster(token) = fight.loser else {
            return false;
        };
        if !game.living_monsters("jack").contains(&token) {
            return false;
        }
        let cursed = fight
            .weapon
            .as_deref()
            .is_some_and(|weapon| CURSED.contains(&weapon));
        if cursed && Self::understood(game) {
            game.finish(heroes_win("Crimson Jack is dead for good"));
        } else {
            game.monsters.retain(|each| each.monster.token != token);
            game.change_counter("returns", 1);
            game.notice("Crimson Jack is gone, for now");
        }
        true
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        match id {
            "find_weapon" => {
                let _ = CURSED
                    .iter()
                    .any(|weapon| game.take_card(member, weapon, rng));
            }
            STUDY_MIGHT | STUDY_KNOWLEDGE => {
                let stat = if id == STUDY_MIGHT {
                    Stat::Might
                } else {
                    Stat::Knowledge
                };
                game.roll_card(
                    RollCard::new(
                        STUDIED,
                        member,
                        "Study the weapon",
                        RollDice::Trait(stat, 0),
                    )
                    .text(format!(
                        "Work out the weapon's curse: {} 5+ adds to what the heroes understand.",
                        stat.name()
                    ))
                    .pass(5, "You learn something", "It stays a mystery"),
                );
            }
            _ => {}
        }
    }

    fn may_use(&self, game: &Game, _member: usize, action: &str) -> bool {
        action != "find_weapon" || !CURSED.iter().any(|weapon| game.in_play(weapon))
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        if game.role(member) != Role::Hero
            || Self::understood(game)
            || !Self::near_weapon(game, member)
            || game.acted(STUDY_MIGHT)
            || game.acted(STUDY_KNOWLEDGE)
        {
            return Vec::new();
        }
        vec![
            HauntOption::new(STUDY_MIGHT, "Study the weapon (Might 5+)"),
            HauntOption::new(STUDY_KNOWLEDGE, "Study the weapon (Knowledge 5+)"),
        ]
    }
}
