//! Haunt 28, Ring of King Solomon.

use std::collections::BTreeSet;

use data::{CardKind, Stat};

use super::{Room, by_distance, far_room, heroes_win};
use crate::game::{AttackInfo, AttackMods, FightReport, Foe, Game, HauntScript};
use crate::haunt::Role;
use crate::monsters::Mover;

const RING: &str = "ring";
const LORD: &str = "demon_lord";

#[derive(Default)]
pub(super) struct Solomon {
    /// The Demons the Ring holds.
    bound: BTreeSet<u32>,
}

impl Solomon {
    fn is_lord(game: &Game, token: u32) -> bool {
        game.living_monsters(LORD).contains(&token)
    }

    /// The hero with the Ring, if a hero has it.
    fn bearer(game: &Game) -> Option<usize> {
        game.holder_of(RING)
            .filter(|&member| game.role(member) == Role::Hero)
    }

    fn bind(&mut self, game: &mut Game, token: u32, bound: bool) {
        if let Some(each) = game.monsters.iter_mut().find(|e| e.monster.token == token) {
            each.kind.attacks = !bound;
            each.kind.slows = !bound;
            each.kind.mover = if bound { Mover::Nobody } else { Mover::Game };
        }
        if bound {
            self.bound.insert(token);
        } else {
            self.bound.remove(&token);
        }
    }

    fn lord_beaten(game: &mut Game, token: u32) {
        if game.change_counter("banished", 1) >= 2 {
            game.finish(heroes_win("the Demon Lord is destroyed"));
        } else {
            game.stun_monster(token);
        }
    }
}

impl HauntScript for Solomon {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let heroes = game.heroes();
        let near: Vec<Room> = heroes
            .iter()
            .filter_map(|&hero| game.room_of(hero))
            .collect();
        // An empty event room at least four from everyone, or as far as can be.
        let mut rooms: Vec<(u32, Room)> = game
            .open_rooms()
            .into_iter()
            .filter(|(id, ..)| game.room_cards.get(id).copied().flatten() == Some(CardKind::Event))
            .map(|(_, area, pos)| (area, pos))
            .filter(|room| !near.contains(room))
            .map(|room| {
                let closest = near
                    .iter()
                    .filter_map(|&hero| game.rooms_between(hero, room))
                    .min()
                    .unwrap_or(u32::MAX);
                (closest, room)
            })
            .collect();
        rooms.sort_by_key(|&(distance, _)| std::cmp::Reverse(distance));
        let portal = far_room(&rooms, 4, rng).or_else(|| {
            let from = near.first().copied()?;
            far_room(&by_distance(game, from, None), 4, rng)
        });
        let Some((area, pos)) = portal else {
            return;
        };
        game.spawn_haunt_monster(LORD, area, pos, 1);
        for number in 1..=heroes.len().min(4) {
            game.spawn_haunt_monster(&format!("demon_{number}"), area, pos, 1);
        }
    }

    fn attack_modifiers(&mut self, game: &Game, attack: &AttackInfo) -> AttackMods {
        let mut mods = AttackMods::default();
        if attack.stat == Stat::Sanity
            && let (Foe::Explorer(hero), Foe::Monster(token)) = (attack.attacker, attack.defender)
            && Self::is_lord(game, token)
            && game.held(hero, RING) > 0
        {
            mods.attacker_total = 2;
        }
        mods
    }

    fn may_attack(
        &self,
        _game: &Game,
        attacker: Foe,
        defender: Foe,
        _stat: Option<Stat>,
        _weapon: Option<&str>,
    ) -> bool {
        !matches!(attacker, Foe::Monster(token) if self.bound.contains(&token))
            && !matches!(defender, Foe::Monster(token) if self.bound.contains(&token))
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        match (fight.winner, fight.loser) {
            (Foe::Explorer(hero), Foe::Monster(token)) if game.role(hero) == Role::Hero => {
                let ringed = game.held(hero, RING) > 0;
                if Self::is_lord(game, token) {
                    // Only the Ring can end it.
                    if ringed {
                        Self::lord_beaten(game, token);
                    } else {
                        game.stun_monster(token);
                    }
                    true
                } else if ringed && fight.stat == Stat::Sanity {
                    self.bind(game, token, true);
                    game.notice("The Ring binds the Demon");
                    true
                } else {
                    // Its attack failing against a hero leaves it standing.
                    false
                }
            }
            // A Demon takes the Ring rather than doing harm.
            (Foe::Monster(token), Foe::Explorer(victim)) if game.held(victim, RING) > 0 => {
                if Self::is_lord(game, token) || !game.take_item(victim, RING) {
                    return false;
                }
                let ring = game.make_item(RING);
                if let (Some(ring), Some(demon)) = (
                    ring,
                    game.monsters.iter_mut().find(|e| e.monster.token == token),
                ) {
                    demon.carried.push(ring);
                }
                game.notice("The Demon takes the Ring");
                true
            }
            _ => false,
        }
    }

    fn turn_end(&mut self, game: &mut Game, _member: usize, _role: Role, _rng: &mut fastrand::Rng) {
        // Without the Ring in a hero's hand, the bound ones go free.
        if Self::bearer(game).is_none() {
            let bound: Vec<u32> = self.bound.iter().copied().collect();
            for token in bound {
                self.bind(game, token, false);
            }
        }
    }
}
