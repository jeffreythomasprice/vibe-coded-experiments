//! Haunt 4, The Web of Destiny.

use data::{CardKind, Stat};

use super::{Room, door, heroes_win, traitor_wins};
use crate::game::{Foe, Game, HauntOption, HauntScript, RollCard, RollDice};
use crate::haunt::Role;

/// The roll that opens the front door.
const DOOR: u32 = 6;
const TRAPPED: &str = "trapped";
const INFESTED: &str = "infested";
const WEB: &str = "break_web";
const EGGS: &str = "destroy_eggs";
const SALVE: &str = "salve_eggs";
const WEB_HERO: &str = "web_hero";
const WEB_SPIDER: &str = "web_spider:";
/// The turn on which the eggs hatch.
const HATCH: i64 = 9;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Web {
    trapped: usize,
}

impl Web {
    fn eggs_gone(&self, game: &mut Game) {
        game.set_counter("eggs", 1);
        game.remove_state(self.trapped, INFESTED);
        game.notice("The eggs are destroyed");
    }

    fn players(game: &Game) -> i64 {
        i64::try_from(game.party.len()).unwrap_or(0)
    }

    /// The Spider grows with the turns.
    fn grow(game: &mut Game) {
        let (speed, might) = match game.counter("turn") {
            ..2 => (0, 2),
            2 => (1, 2),
            3 => (2, 4),
            4 => (4, 4),
            5 => (5, 5),
            6 => (6, 7),
            _ => (6, 8),
        };
        for each in &mut game.monsters {
            if each.kind.def.as_deref() == Some("spider") {
                each.kind.stats = vec![
                    (Stat::Speed, speed),
                    (Stat::Might, might),
                    (Stat::Sanity, 5),
                ];
                each.kind.fixed_moves = (speed == 0).then_some(0);
            }
        }
    }

    fn beside_trapped(&self, game: &Game, member: usize) -> bool {
        game.room_of(member) == game.room_of(self.trapped)
    }
}

impl HauntScript for Web {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        self.trapped = game.haunt.as_ref().map_or(0, |haunt| haunt.revealer);
        game.add_state(self.trapped, TRAPPED);
        game.add_state(self.trapped, INFESTED);
        let nest = game.holder_of("bite").unwrap_or(self.trapped);
        let at = game.room_of(nest);
        if game.party.len() <= 4
            && let Some(traitor) = game.traitor()
        {
            game.kill(traitor);
        }
        if let Some((area, pos)) = at {
            game.spawn_haunt_monster("spider", area, pos, 1);
        }
        Self::grow(game);
    }

    fn round_end(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        let turn = game.change_counter("turn", 1);
        Self::grow(game);
        if turn >= HATCH && game.counter("eggs") == 0 {
            game.finish(traitor_wins("the eggs hatch"));
        }
    }

    /// It goes for anyone but the one who carries its eggs.
    fn monster_targets(&self, game: &Game, _token: u32) -> Option<Vec<Room>> {
        Some(
            game.heroes()
                .into_iter()
                .filter(|&hero| hero != self.trapped)
                .filter_map(|hero| game.room_of(hero))
                .collect(),
        )
    }

    fn may_attack(
        &self,
        game: &Game,
        _attacker: Foe,
        defender: Foe,
        _stat: Option<Stat>,
        _weapon: Option<&str>,
    ) -> bool {
        defender != Foe::Explorer(self.trapped) || game.counter("eggs") > 0
    }

    fn before_draw(
        &mut self,
        game: &mut Game,
        member: usize,
        kind: CardKind,
        rng: &mut fastrand::Rng,
    ) -> bool {
        kind == CardKind::Item
            && game.role(member) == Role::Hero
            && game.take_card(member, "medical_kit", rng)
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if game.role(member) != Role::Hero {
            return actions;
        }
        let webbed = game.has_state(self.trapped, TRAPPED);
        if webbed && self.beside_trapped(game, member) && !game.attacked {
            actions.push(HauntOption::new(WEB, "Tear at the web (Might)"));
        }
        if game.counter("eggs") == 0 && self.beside_trapped(game, member) {
            if game.held(member, "medical_kit") > 0 && !game.acted(EGGS) {
                actions.push(HauntOption::new(EGGS, "Destroy the eggs (Knowledge 4+)"));
            }
            if game.held(member, "healing_salve") > 0 {
                actions.push(HauntOption::new(SALVE, "Destroy the eggs with the Salve"));
            }
        }
        if !webbed && game.counter("eggs") > 0 {
            actions.extend(door::actions(game, member, DOOR));
        }
        actions
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        total: u32,
        member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == WEB_HERO {
            let roller = game.villain_roller();
            game.roll_card(
                RollCard::new(
                    format!("{WEB_SPIDER}{total}"),
                    roller,
                    "The web pulls back",
                    RollDice::Fixed(4),
                )
                .text(format!(
                    "The web has 4 dice. The hero's roll was {total}; it must be beaten."
                ))
                .total(),
            );
        } else if let Some(hero) = key
            .strip_prefix(WEB_SPIDER)
            .and_then(|part| part.parse::<u32>().ok())
        {
            if hero > total && game.change_counter("web", 1) >= Self::players(game) {
                game.remove_state(self.trapped, TRAPPED);
                game.note_card("The web is torn apart");
            }
        } else if key == EGGS {
            if row == 0 {
                self.eggs_gone(game);
            }
        } else {
            door::rolled(game, key, row, member);
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        match id {
            WEB => {
                game.attacked = true;
                game.roll_card(
                    RollCard::new(
                        WEB_HERO,
                        member,
                        "Tear at the web",
                        RollDice::Trait(Stat::Might, 0),
                    )
                    .text("Your Might roll must beat the web's 4 dice, rolled next.")
                    .total(),
                );
            }
            EGGS | SALVE => {
                if id == SALVE {
                    game.take_item(member, "healing_salve");
                    self.eggs_gone(game);
                } else {
                    game.roll_card(
                        RollCard::new(
                            EGGS,
                            member,
                            "Destroy the eggs",
                            RollDice::Trait(Stat::Knowledge, 0),
                        )
                        .text("A roll of 4+ destroys the eggs.")
                        .pass(4, "The eggs are destroyed", "The eggs hold"),
                    );
                }
            }
            _ => {
                if door::step(game, id, member, DOOR, rng) {
                    game.finish(heroes_win("a hero gets out with the eggs destroyed"));
                }
            }
        }
    }
}
