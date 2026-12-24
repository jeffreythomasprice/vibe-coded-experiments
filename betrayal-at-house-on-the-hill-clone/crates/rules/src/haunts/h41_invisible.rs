//! Haunt 41, Invisible Traitor. The screen hides the traitor's figure.

use data::{DamageKind, Stat};

use crate::game::{Foe, Game, HauntOption, HauntScript};
use crate::haunt::Role;

const UNSEEN: &str = "invisible";
const SNEAK: &str = "sneak:";
const PILFER: &str = "pilfer:";
const GROPE: &str = "grope";

#[derive(Default)]
pub(super) struct Invisible {
    /// Those a sneak attack has hit this turn.
    hit: Vec<usize>,
}

impl Invisible {
    fn beside(game: &Game, member: usize) -> Vec<usize> {
        game.heroes()
            .into_iter()
            .filter(|&hero| game.room_of(hero) == game.room_of(member))
            .collect()
    }

    fn sneak(&mut self, game: &mut Game, victim: usize, rng: &mut fastrand::Rng) {
        let began = game.rt.as_ref().map_or(0, |rt| rt.heroes_at_start);
        let harm = game.dice_roll(u32::try_from(began.div_ceil(2)).unwrap_or(1), rng);
        game.damage(victim, DamageKind::Physical, harm);
        self.hit.push(victim);
    }
}

impl HauntScript for Invisible {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        if let Some(traitor) = game.traitor() {
            game.add_state(traitor, UNSEEN);
        }
    }

    /// Bare hands never go for the unseen, and the unseen strike only from hiding.
    fn may_attack(
        &self,
        game: &Game,
        attacker: Foe,
        defender: Foe,
        _stat: Option<Stat>,
        weapon: Option<&str>,
    ) -> bool {
        match (attacker, defender) {
            (Foe::Explorer(member), Foe::Explorer(other)) => {
                let unseen = |each| game.has_state(each, UNSEEN);
                weapon.is_some() || (!unseen(member) && !unseen(other))
            }
            _ => true,
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if game.role(member) == Role::Hero {
            if !game.attacked {
                actions.push(HauntOption::new(GROPE, "Grope for the traitor (Might)"));
            }
            return actions;
        }
        for hero in Self::beside(game, member) {
            let name = game.name_of(hero);
            if !game.attacked {
                actions.push(HauntOption::new(
                    format!("{SNEAK}{hero}"),
                    format!("Sneak attack {name}"),
                ));
            }
            let pilfered = (0..game.party.len()).any(|each| game.acted(&format!("{PILFER}{each}")));
            if !pilfered && !game.party[hero].inventory.items().is_empty() {
                actions.push(HauntOption::new(
                    format!("{PILFER}{hero}"),
                    format!("Steal from {name} (Speed 4+)"),
                ));
            }
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        if let Some(victim) = id.strip_prefix(SNEAK).and_then(|s| s.parse::<usize>().ok()) {
            game.attacked = true;
            self.sneak(game, victim, rng);
        } else if let Some(victim) = id
            .strip_prefix(PILFER)
            .and_then(|s| s.parse::<usize>().ok())
        {
            let rolled = game.trait_roll(member, Stat::Speed, 0, rng);
            if rolled >= 4 {
                let item = game.party[victim]
                    .inventory
                    .items()
                    .iter()
                    .find(|item| item.stealable)
                    .map(|item| item.id.clone());
                if let Some(item) = item
                    && game.take_item(victim, &item)
                {
                    game.grant(member, &item);
                }
            } else if rolled == 0 {
                game.notice(format!("A hand fumbles at {}", game.name_of(victim)));
            }
        } else if id == GROPE {
            game.attacked = true;
            let traitor = game.traitor().filter(|&traitor| {
                !game.party[traitor].dead && game.room_of(traitor) == game.room_of(member)
            });
            let Some(traitor) = traitor else {
                game.notice("There is nothing there");
                return;
            };
            let mine = game.trait_roll(member, Stat::Might, 0, rng);
            let theirs = game.trait_roll(traitor, Stat::Might, 0, rng);
            if mine > theirs {
                game.damage(traitor, DamageKind::Physical, mine - theirs);
            } else {
                game.damage(member, DamageKind::Physical, theirs - mine);
            }
        }
    }

    /// Survivors may work out where the blow came from.
    fn turn_end(&mut self, game: &mut Game, member: usize, _role: Role, rng: &mut fastrand::Rng) {
        if game.traitor() != Some(member) {
            return;
        }
        for hero in std::mem::take(&mut self.hit) {
            if game.party[hero].dead {
                continue;
            }
            match game.trait_roll(hero, Stat::Knowledge, 0, rng) {
                3 | 4 => {
                    let still = game.room_of(hero) == game.room_of(member);
                    let word = if still { "still" } else { "no longer" };
                    game.notice(format!("The traitor is {word} here"));
                }
                5.. => {
                    if let Some((area, pos)) = game.room_of(member) {
                        let room = game.room_name(area, pos);
                        game.notice(format!("The traitor is in the {}", room.replace('_', " ")));
                    }
                }
                _ => {}
            }
        }
    }
}
