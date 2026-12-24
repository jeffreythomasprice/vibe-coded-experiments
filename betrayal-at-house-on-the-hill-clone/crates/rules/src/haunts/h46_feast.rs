//! Haunt 46, The Feast. The Victims flee where chance takes them unless a hero leads.

use data::Stat;

use super::{Room, door, heroes_win, traitor_wins};
use crate::game::{Game, HauntOption, HauntScript, Outcome};
use crate::haunt::Role;

const VICTIM: &str = "victim_token";
const CORPSE: &str = "corpse_token";
const LEAD: &str = "lead_victim";
const SEND: &str = "send_victim_out";
const KILL: &str = "kill_victim";
const FEAST: &str = "feast";
/// How far one can be led.
const LED: u32 = 2;

#[derive(Default)]
pub(super) struct Feast {
    /// Whom each leading hero takes with them, and for how many rooms more.
    leading: Option<(usize, Room, u32)>,
    begun: bool,
    /// Victims or heroes lost.
    lost: bool,
}

fn count(game: &Game, at: Room, token: &str) -> usize {
    game.tokens.get(&at).map_or(0, |tokens| {
        tokens.iter().filter(|each| *each == token).count()
    })
}

fn remove(game: &mut Game, at: Room, token: &str) -> bool {
    let Some(tokens) = game.tokens.get_mut(&at) else {
        return false;
    };
    let Some(place) = tokens.iter().position(|each| each == token) else {
        return false;
    };
    tokens.remove(place);
    true
}

fn add(game: &mut Game, at: Room, token: &str) {
    game.tokens.entry(at).or_default().push(token.to_owned());
}

fn guarded(game: &Game, at: Room) -> bool {
    game.heroes()
        .into_iter()
        .any(|hero| game.room_of(hero) == Some(at))
}

impl Feast {
    fn rooms_with(game: &Game, token: &str) -> Vec<Room> {
        let mut rooms: Vec<Room> = game
            .tokens
            .iter()
            .filter(|(_, tokens)| tokens.iter().any(|each| each == token))
            .map(|(&at, _)| at)
            .collect();
        rooms.sort_by_key(|&(area, pos)| (area, pos.x, pos.y));
        rooms
    }

    fn slay(&mut self, game: &mut Game, at: Room) {
        if remove(game, at, VICTIM) {
            add(game, at, CORPSE);
            self.lost = true;
            game.change_counter("victims", -1);
            game.change_counter("eaten", 1);
            game.check_outcome();
        }
    }
}

impl HauntScript for Feast {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let heroes = game.heroes().len();
        if let Some((area, pos)) = game.build_room("dining_room", rng) {
            let count = u32::try_from(heroes).unwrap_or(0);
            game.spawn_haunt_monster("freak", area, pos, count);
        }
        if let Some(attic) = game.build_room("attic", rng) {
            for _ in 0..heroes {
                add(game, attic, VICTIM);
            }
            game.set_counter("victims", i64::try_from(heroes).unwrap_or(0));
            self.begun = true;
        }
    }

    /// Unguarded Victims wander.
    fn round_end(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        for at in Self::rooms_with(game, VICTIM) {
            for _ in 0..count(game, at, VICTIM) {
                let mut now = at;
                for _ in 0..2 {
                    if guarded(game, now) {
                        break;
                    }
                    let Some(next) = rng.choice(game.rooms_beside(now, false)) else {
                        break;
                    };
                    now = next;
                }
                if now != at && remove(game, at, VICTIM) {
                    add(game, now, VICTIM);
                }
            }
        }
    }

    fn monster_targets(&self, game: &Game, _token: u32) -> Option<Vec<Room>> {
        let prey = Self::rooms_with(game, VICTIM);
        (!prey.is_empty()).then_some(prey)
    }

    fn monster_turn(&mut self, game: &mut Game, token: u32, rng: &mut fastrand::Rng) {
        if let Some(at) = game.monster_room(token)
            && count(game, at, VICTIM) > 0
            && game.dice_roll(4, rng) > game.dice_roll(3, rng)
        {
            self.slay(game, at);
        }
    }

    fn turn_start(
        &mut self,
        _game: &mut Game,
        _member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        self.leading = None;
    }

    fn on_enter_room(
        &mut self,
        game: &mut Game,
        member: usize,
        area: data::Area,
        pos: house::Pos,
        _rng: &mut fastrand::Rng,
    ) {
        if let Some((leader, from, left)) = self.leading
            && leader == member
            && left > 0
            && remove(game, from, VICTIM)
        {
            add(game, (area, pos), VICTIM);
            self.leading = Some((member, (area, pos), left - 1));
        }
    }

    fn on_death(&mut self, game: &mut Game, member: usize) {
        self.lost |= game.role(member) == Role::Hero;
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        let Some(here) = game.room_of(member) else {
            return actions;
        };
        let victim = count(game, here, VICTIM) > 0;
        if game.role(member) == Role::Hero {
            if victim && self.leading.is_none() {
                actions.push(HauntOption::new(LEAD, "Lead a Victim (2 rooms)"));
            }
            let open = game.rt.as_ref().is_some_and(|rt| rt.exit_open);
            if victim && open && game.room_id_of(member) == "entrance_hall" && game.moves_left > 0 {
                actions.push(HauntOption::new(SEND, "Send a Victim out (1 move)"));
            }
            actions.extend(door::actions(game, member));
        } else {
            if victim && !game.attacked {
                actions.push(HauntOption::new(KILL, "Attack a Victim"));
            }
            if count(game, here, CORPSE) > 0 && !guarded(game, here) && !game.acted(FEAST) {
                actions.push(HauntOption::new(FEAST, "Feast (ends the turn)"));
            }
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        let Some(here) = game.room_of(member) else {
            return;
        };
        match id {
            LEAD => self.leading = Some((member, here, LED)),
            SEND => {
                if remove(game, here, VICTIM) {
                    game.moves_left = game.moves_left.saturating_sub(1);
                    game.change_counter("victims", -1);
                    game.change_counter("saved", 1);
                    game.check_outcome();
                }
            }
            KILL => {
                game.attacked = true;
                if game.trait_roll(member, Stat::Might, 0, rng) > game.dice_roll(3, rng) {
                    self.slay(game, here);
                }
            }
            FEAST => {
                if remove(game, here, CORPSE) {
                    for stat in Stat::ALL {
                        game.change_trait(member, stat, 1);
                    }
                    game.end_turn_soon();
                }
            }
            _ => {
                door::step(game, id, member, rng);
            }
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        if !self.begun {
            return None;
        }
        let villains_dead = game
            .traitor()
            .is_none_or(|traitor| game.party[traitor].dead)
            && game.living_monsters("freak").is_empty();
        let all_out = game.counter("victims") == 0 && game.heroes().is_empty() && !self.lost;
        if villains_dead {
            Some(heroes_win("the cannibals are all dead"))
        } else if all_out && !game.escaped().is_empty() {
            Some(heroes_win("everyone gets away"))
        } else if game.counter("victims") == 0 && game.counter("saved") == 0 {
            Some(traitor_wins("every Victim is eaten"))
        } else {
            None
        }
    }
}
