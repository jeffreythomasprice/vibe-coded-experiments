//! Haunt 30, Tomb of Dracula.

use std::collections::HashMap;

use data::Stat;

use super::{Room, by_distance, far_room, heroes_win};
use crate::game::{FightReport, Foe, Game, HauntScript, Outcome};
use crate::haunt::Role;
use crate::monsters::Mover;

#[derive(Default)]
pub(super) struct Dracula {
    /// Where each Vampire was last, to turn it back to.
    last: HashMap<u32, Room>,
    begun: bool,
}

impl Dracula {
    fn vampires(game: &Game) -> Vec<u32> {
        let mut all = game.living_monsters("dracula");
        all.extend(game.living_monsters("bride"));
        all
    }

    /// Whether the room is one a Vampire must brace itself to enter.
    fn warded(game: &Game, room: Room) -> bool {
        game.house.find("chapel") == Some(room)
            || game
                .holder_of("holy_symbol")
                .is_some_and(|member| game.room_of(member) == Some(room))
    }

    fn wake(game: &mut Game, awake: bool) {
        for each in &mut game.monsters {
            if each.kind.def.as_deref() == Some("dracula") {
                each.kind.attacks = awake;
                each.kind.mover = if awake { Mover::Traitor } else { Mover::Nobody };
            }
        }
    }

    /// A Vampire tries to bend a hero of the other sex to its will.
    fn dominate(game: &mut Game, token: u32, rng: &mut fastrand::Rng) {
        let Some(at) = game.monster_room(token) else {
            return;
        };
        let Some(sanity) = game
            .monsters
            .iter()
            .find(|each| each.monster.token == token)
            .and_then(|each| each.kind.stat(Stat::Sanity))
        else {
            return;
        };
        // The count and his bride each sway the other sex.
        let bride = game.living_monsters("bride").contains(&token);
        let near = game.rooms_beside(at, false);
        let prey: Vec<usize> = game
            .heroes()
            .into_iter()
            .filter(|&hero| {
                game.room_of(hero)
                    .is_some_and(|room| room == at || near.contains(&room))
            })
            .filter(|&hero| {
                let id = game.party[hero].id.as_str();
                game.data
                    .characters
                    .iter()
                    .find(|each| each.id == id)
                    .is_some_and(|each| (each.sex == data::CharacterSex::Male) == bride)
            })
            .collect();
        let Some(hero) = rng.choice(prey) else {
            return;
        };
        let call = game.dice_roll(sanity, rng);
        let will = game.trait_roll(hero, Stat::Sanity, 0, rng);
        if call <= will {
            return;
        }
        let drop = i32::try_from(call - will).unwrap_or(1);
        game.party[hero].stats.get_mut(Stat::Speed).adjust(-drop);
        game.notice(format!("{} falls under its sway", game.name_of(hero)));
        if game.party[hero].stats.get(Stat::Speed).is_dead() {
            Self::turn(game, hero);
        } else {
            game.place_explorer(hero, at, rng);
        }
    }

    /// The hero rises again as a Vampire.
    fn turn(game: &mut Game, member: usize) {
        game.join_villains(member);
        game.party[member].stats.get_mut(Stat::Speed).heal();
        for stat in Stat::ALL {
            game.party[member].stats.get_mut(stat).adjust(1);
        }
        game.notice(format!("{} is a Vampire now", game.name_of(member)));
    }

    fn weaken(game: &mut Game) {
        for member in 0..game.party.len() {
            if game.role(member) != Role::Hero && !game.party[member].dead {
                for stat in Stat::ALL {
                    game.party[member].stats.get_mut(stat).adjust(-1);
                }
            }
        }
        for token in Self::vampires(game) {
            let Some(each) = game.monsters.iter_mut().find(|e| e.monster.token == token) else {
                continue;
            };
            for (_, value) in &mut each.kind.stats {
                *value = value.saturating_sub(1);
            }
            if each.kind.stats.iter().any(|&(_, value)| value == 0) {
                game.kill_monster(token);
            }
        }
        game.bury();
    }
}

impl HauntScript for Dracula {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let Some(traitor) = game.traitor() else {
            return;
        };
        for stat in Stat::ALL {
            game.party[traitor].stats.get_mut(stat).adjust(1);
        }
        let near: Vec<Room> = game
            .heroes()
            .into_iter()
            .filter_map(|hero| game.room_of(hero))
            .collect();
        let tomb = rng.choice(game.found(&["crypt", "graveyard"])).or_else(|| {
            let from = near.first().copied()?;
            let rooms: Vec<(u32, Room)> = by_distance(game, from, None)
                .into_iter()
                .filter(|(_, room)| !near.contains(room))
                .collect();
            far_room(&rooms, 4, rng)
        });
        if let Some((area, pos)) = tomb {
            game.spawn_haunt_monster("dracula", area, pos, 1);
        }
        if let Some((area, pos)) = game.room_of(traitor) {
            game.spawn_haunt_monster("bride", area, pos, 1);
        }
        for token in Self::vampires(game) {
            if let Some(at) = game.monster_room(token) {
                self.last.insert(token, at);
            }
        }
        Self::wake(game, false);
        self.begun = true;
    }

    fn turn_start(&mut self, game: &mut Game, member: usize, _role: Role, rng: &mut fastrand::Rng) {
        if game.traitor() != Some(member) {
            return;
        }
        let turn = game.change_counter("turn", 1);
        if turn >= 2 {
            Self::wake(game, true);
        }
        if game.counter("sun") > 0 {
            Self::weaken(game);
        } else {
            let dice = u32::try_from(game.party.len()).unwrap_or(0);
            if i64::from(game.dice_roll(dice, rng)) < turn {
                game.set_counter("sun", 1);
                game.notice("The sun comes up");
            }
        }
    }

    fn monster_turn(&mut self, game: &mut Game, token: u32, rng: &mut fastrand::Rng) {
        let asleep = game.living_monsters("dracula").contains(&token) && game.counter("turn") < 2;
        if !asleep && Self::vampires(game).contains(&token) {
            Self::dominate(game, token, rng);
        }
    }

    fn monster_moved(&mut self, game: &mut Game, token: u32, rng: &mut fastrand::Rng) {
        if !Self::vampires(game).contains(&token) {
            return;
        }
        let Some(at) = game.monster_room(token) else {
            return;
        };
        if Self::warded(game, at)
            && game.dice_roll(6, rng) < 6
            && let Some(&back) = self.last.get(&token)
        {
            game.move_monster(token, back);
            game.notice("The Vampire cannot bring itself to enter");
        } else {
            self.last.insert(token, at);
        }
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        let staked = matches!(fight.winner, Foe::Explorer(hero) if game.role(hero) == Role::Hero)
            && fight.weapon.as_deref() == Some("spear")
            && fight.stat == Stat::Might;
        match fight.loser {
            Foe::Monster(token) if staked && Self::vampires(game).contains(&token) => {
                game.kill_monster(token);
                true
            }
            Foe::Explorer(vampire) if staked && game.role(vampire) != Role::Hero => {
                game.kill(vampire);
                true
            }
            _ => false,
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        (self.begun && Self::vampires(game).is_empty())
            .then(|| heroes_win("Dracula and his Bride are destroyed"))
    }
}
