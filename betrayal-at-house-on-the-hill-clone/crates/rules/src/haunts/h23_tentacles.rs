//! Haunt 23, Tentacled Horror.

use data::{CardKind, Stat};

use super::grab::Pairs;
use super::{Room, heroes_win};
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript};
use crate::haunt::Role;

/// The rooms a Tentacle can grow from.
const LAIRS: [&str; 6] = [
    "furnace_room",
    "conservatory",
    "organ_room",
    "underground_lake",
    "gardens",
    "chasm",
];
/// Where the Head is, by the four dice.
const HEADS: [&str; 9] = [
    "larder",
    "kitchen",
    "organ_room",
    "chasm",
    "underground_lake",
    "underground_lake",
    "conservatory",
    "crypt",
    "furnace_room",
];
const GAZE: &str = "gaze";

#[derive(Default)]
pub(super) struct Tentacles {
    tentacles: Pairs,
    seen_head: bool,
}

impl Tentacles {
    /// The Suckers grow stronger as the creature lives.
    fn grow(game: &mut Game) {
        let (speed, might, sanity) = match game.counter("turn") {
            ..3 => (2, 4, 7),
            3..5 => (3, 5, 7),
            5..8 => (3, 7, 7),
            _ => (4, 8, 8),
        };
        for each in &mut game.monsters {
            if each.kind.def.as_deref() == Some("sucker") {
                each.kind.stats = vec![
                    (Stat::Speed, speed),
                    (Stat::Might, might),
                    (Stat::Sanity, sanity),
                ];
            }
        }
    }
}

impl HauntScript for Tentacles {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        if let Some(traitor) = game.traitor() {
            game.kill(traitor);
        }
        let players = game.party.len();
        let mut lairs: Vec<Room> = game.found(&LAIRS);
        for room in LAIRS {
            if lairs.len() >= players {
                break;
            }
            if game.house.find(room).is_none()
                && let Some(at) = game.build_room(room, rng)
            {
                lairs.push(at);
            }
        }
        for &at in lairs.iter().take(players) {
            self.tentacles.spawn(game, "arm", "sucker", at);
        }
    }

    fn round_end(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        game.change_counter("turn", 1);
        Self::grow(game);
    }

    fn monster_turn(&mut self, game: &mut Game, token: u32, rng: &mut fastrand::Rng) {
        self.tentacles.turn(game, token, rng);
    }

    fn may_attack(
        &self,
        game: &Game,
        attacker: Foe,
        defender: Foe,
        _stat: Option<Stat>,
        _weapon: Option<&str>,
    ) -> bool {
        self.tentacles.may_attack(game, attacker, defender)
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        match (fight.winner, fight.loser) {
            (Foe::Monster(sucker), Foe::Explorer(member)) if self.tentacles.is_grabber(sucker) => {
                self.tentacles.grab(game, sucker, member);
                true
            }
            (Foe::Explorer(_), Foe::Monster(token)) => {
                if self.tentacles.is_grabber(token) {
                    self.tentacles.beaten(game, token, true);
                    true
                } else if game.living_monsters("head").contains(&token) {
                    if game.change_counter("head", 1) >= 3 {
                        game.finish(heroes_win("the creature is destroyed"));
                    }
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        if !self.seen_head
            && game.role(member) == Role::Hero
            && game.held(member, "crystal_ball") > 0
            && !game.acted(GAZE)
        {
            vec![HauntOption::new(GAZE, "Find the Head (Knowledge 4+)")]
        } else {
            Vec::new()
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        if id != GAZE {
            return;
        }
        let rolled = game.trait_roll(member, Stat::Knowledge, 0, rng);
        if rolled < 4 {
            game.change_trait(member, Stat::Sanity, if rolled == 0 { -2 } else { -1 });
            return;
        }
        let place = usize::try_from(game.dice_roll(4, rng)).unwrap_or(0);
        let room = HEADS[place.min(HEADS.len() - 1)];
        let Some((area, pos)) = game.build_room(room, rng) else {
            game.notice("The Ball shows a room that is nowhere to be found");
            return;
        };
        self.seen_head = true;
        game.take_item(member, "crystal_ball");
        game.spawn_haunt_monster("head", area, pos, 1);
        game.notice("The Head is found, and the Ball shatters");
    }

    /// The Crystal Ball turns up when it is needed.
    fn before_draw(
        &mut self,
        game: &mut Game,
        member: usize,
        kind: CardKind,
        rng: &mut fastrand::Rng,
    ) -> bool {
        kind == CardKind::Omen
            && !self.seen_head
            && game.role(member) == Role::Hero
            && game.take_card(member, "crystal_ball", rng)
    }
}
