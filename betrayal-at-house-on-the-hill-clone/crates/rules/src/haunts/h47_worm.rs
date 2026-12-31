//! Haunt 47, Worm Ouroboros.

use data::Stat;

use super::{Room, heroes_win, traitor_wins};
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript, Outcome, RollCard, RollDice};
use crate::haunt::Role;

const BODY: &str = "worm_body_token";
const SKULL: &str = "skull_card";
const WEAKEN: &str = "weaken_head";
const WEAKENED: &str = "worm:weaken:";
/// The lengths of body at which the house gives way.
const GROWN: i64 = 16;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Head {
    token: u32,
    at: Room,
    weak: bool,
    counter: String,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Worm {
    heads: Vec<Head>,
}

impl Worm {
    fn covered(game: &Game, at: Room) -> bool {
        game.tokens
            .get(&at)
            .is_some_and(|tokens| tokens.iter().any(|token| token == BODY))
    }

    /// Leaves body behind the head as it moves on.
    fn trail(&mut self, game: &mut Game, token: u32) {
        let Some(now) = game.monster_room(token) else {
            return;
        };
        let Some(head) = self.heads.iter_mut().find(|head| head.token == token) else {
            return;
        };
        let left = std::mem::replace(&mut head.at, now);
        if left != now && !Self::covered(game, left) {
            game.tokens.entry(left).or_default().push(BODY.to_owned());
            if game.change_counter("body", 1) >= GROWN {
                game.finish(traitor_wins("Ouroboros is large enough to break the house"));
            }
        }
    }

    fn head_here(&self, game: &Game, member: usize) -> Option<&Head> {
        self.heads
            .iter()
            .find(|head| !head.weak && game.monster_room(head.token) == game.room_of(member))
    }
}

impl HauntScript for Worm {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let Some(revealer) = game.haunt.as_ref().map(|haunt| haunt.revealer) else {
            return;
        };
        let at = game.room_of(revealer);
        if let Some(traitor) = game.traitor() {
            // Its things are left where the haunt was revealed.
            if let Some(at) = at
                && let Some(cell) = game.cell_in(traitor, at.0, at.1, rng)
            {
                game.party[traitor].mob.teleport(cell);
            }
            for item in ["girl", "dog", "madman"] {
                game.take_item(traitor, item);
            }
            game.kill(traitor);
        }
        if let Some(at) = at {
            for counter in ["hits_one", "hits_two"] {
                for token in game.spawn_haunt_monster("head", at.0, at.1, 1) {
                    self.heads.push(Head {
                        token,
                        at,
                        weak: false,
                        counter: counter.to_owned(),
                    });
                }
            }
        }
    }

    fn monster_moved(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        self.trail(game, token);
    }

    /// The body is in the heroes' way as the heads are.
    fn step_surcharge(&self, game: &Game, member: usize, at: Room) -> u32 {
        u32::from(game.role(member) == Role::Hero && Self::covered(game, at))
    }

    /// The elevator is no way for a head.
    fn may_enter(&self, game: &Game, member: Option<usize>, room: Room) -> bool {
        member.is_some() || game.room_name(room.0, room.1) != "mystic_elevator"
    }

    /// Nor are the secret stairs and passages.
    fn monster_blocked(&self, game: &Game, _token: u32, from: Room, to: Room) -> bool {
        game.links.iter().any(|link| link.other(from) == Some(to))
    }

    /// It goes where it has no body yet.
    fn monster_targets(&self, game: &Game, token: u32) -> Option<Vec<Room>> {
        let bare: Vec<Room> = game
            .open_rooms()
            .into_iter()
            .map(|room| (room.1, room.2))
            .filter(|&room| !Self::covered(game, room) && game.monster_room(token) != Some(room))
            .collect();
        (!bare.is_empty()).then_some(bare)
    }

    fn may_attack(
        &self,
        _game: &Game,
        attacker: Foe,
        defender: Foe,
        stat: Option<Stat>,
        weapon: Option<&str>,
    ) -> bool {
        let (Foe::Explorer(_), Foe::Monster(token)) = (attacker, defender) else {
            return true;
        };
        let weak = self
            .heads
            .iter()
            .any(|head| head.token == token && head.weak);
        let swift = stat == Some(Stat::Speed) || matches!(weapon, Some("revolver" | "dynamite"));
        weak && !swift
    }

    /// Heads are never stunned; enough blows destroy one.
    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        let (Foe::Explorer(_), Foe::Monster(token)) = (fight.winner, fight.loser) else {
            return false;
        };
        let Some(place) = self.heads.iter().position(|head| head.token == token) else {
            return false;
        };
        // A head that has not been weakened loses nothing by losing.
        if !self.heads[place].weak {
            return true;
        }
        let needed = i64::try_from(game.party.len().div_ceil(2)).unwrap_or(1);
        if game.change_counter(&self.heads[place].counter, 1) >= needed {
            self.heads.remove(place);
            game.kill_monster(token);
        }
        true
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        if game.held(member, SKULL) > 0
            && self.head_here(game, member).is_some()
            && !game.acted(WEAKEN)
        {
            vec![HauntOption::new(WEAKEN, "Weaken the Head (Sanity 5+)")]
        } else {
            Vec::new()
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        if id != WEAKEN {
            return;
        }
        let Some(token) = self.head_here(game, member).map(|head| head.token) else {
            return;
        };
        game.roll_card(
            RollCard::new(
                format!("{WEAKENED}{token}"),
                member,
                "Weaken the Head",
                RollDice::Trait(Stat::Sanity, 0),
            )
            .text("Sanity 5+ weakens the Head: its Might drops to 5.")
            .pass(5, "The Head is weakened", "The Head shrugs it off"),
        );
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        _total: u32,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        let Some(token) = key
            .strip_prefix(WEAKENED)
            .and_then(|token| token.parse::<u32>().ok())
        else {
            return;
        };
        if row != 0 {
            return;
        }
        if let Some(head) = self.heads.iter_mut().find(|head| head.token == token) {
            head.weak = true;
        }
        if let Some(each) = game.monsters.iter_mut().find(|e| e.monster.token == token) {
            for (stat, value) in &mut each.kind.stats {
                if *stat == Stat::Might {
                    *value = 5;
                }
            }
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        let began = !game.monsters.is_empty() || game.counter("hits_one") > 0;
        (began && game.living_monsters("head").is_empty()).then(|| heroes_win("Ouroboros is dead"))
    }
}
