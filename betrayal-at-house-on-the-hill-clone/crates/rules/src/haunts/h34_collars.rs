//! Haunt 34, Guillotines. The Keys are taken by a button, with the roll the room asks.

use data::{Area, DamageKind, Stat};
use house::Pos;

use super::{Room, heroes_win, traitor_wins};
use crate::game::{Game, HauntOption, HauntScript, Outcome};

const KEY: &str = "key";
const KEY_TOKEN: &str = "key_token";
const COLLAR: &str = "collared";
const TAKE: &str = "take_key";
const UNLOCK: &str = "unlock:";
const JUMP: &str = "jump_for_key";
/// Left in a Vault that has been opened.
const OPENED: &str = "vault_empty_token";

/// The rooms with a Key, and the roll it takes to get at it.
const HIDING: [(&str, Option<(Stat, u32)>); 12] = [
    ("attic", Some((Stat::Speed, 3))),
    ("catacombs", Some((Stat::Sanity, 6))),
    ("chasm", Some((Stat::Speed, 3))),
    ("collapsed_room", Some((Stat::Speed, 5))),
    ("crypt", None),
    ("furnace_room", None),
    ("gallery", None),
    ("junk_room", Some((Stat::Might, 3))),
    ("operating_laboratory", None),
    ("pentagram_chamber", Some((Stat::Knowledge, 4))),
    ("tower", Some((Stat::Might, 3))),
    ("vault", None),
];

#[derive(Default)]
pub(super) struct Collars {
    /// Each explorer's number, by seat.
    numbers: Vec<i64>,
    begun: bool,
}

impl Collars {
    fn hide(game: &mut Game, at: Room) {
        let tokens = game.tokens.entry(at).or_default();
        tokens.push(KEY_TOKEN.to_owned());
    }

    fn hides(name: &str) -> bool {
        HIDING.iter().any(|each| each.0 == name)
    }

    fn key_here(game: &Game, member: usize) -> bool {
        game.room_of(member).is_some_and(|at| {
            game.tokens
                .get(&at)
                .is_some_and(|tokens| tokens.iter().any(|token| token == KEY_TOKEN))
        })
    }

    /// The member picks up the Key in their room.
    fn collect(game: &mut Game, member: usize) {
        if !game.party[member].dead
            && let Some(at) = game.room_of(member)
            && let Some(tokens) = game.tokens.get_mut(&at)
            && let Some(place) = tokens.iter().position(|token| token == KEY_TOKEN)
        {
            tokens.remove(place);
            game.grant(member, KEY);
            game.moves_left = 0;
        }
    }

    fn take(game: &mut Game, member: usize, rng: &mut fastrand::Rng) {
        let room = game.room_id_of(member);
        let got = match HIDING.iter().find(|each| each.0 == room) {
            Some(&(_, Some((stat, needed)))) => {
                let got = game.trait_roll(member, stat, 0, rng) >= needed;
                // As though leaving the room: failing costs what its tile says.
                let cost = match room.as_str() {
                    "attic" => Some(Stat::Might),
                    "junk_room" => Some(Stat::Speed),
                    "pentagram_chamber" => Some(Stat::Sanity),
                    _ => None,
                };
                if let Some(lost) = cost.filter(|_| !got) {
                    game.change_trait(member, lost, -1);
                }
                got
            }
            // The X-ray shows the Key inside them.
            Some(("operating_laboratory", None)) => {
                let all = Stat::ALL
                    .iter()
                    .all(|&stat| game.trait_roll(member, stat, 0, rng) >= 3);
                let harm = game.dice_roll(2, rng);
                game.damage(member, DamageKind::Physical, harm);
                all
            }
            _ => true,
        };
        if got {
            Self::collect(game, member);
        }
    }
}

impl HauntScript for Collars {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        for member in 0..game.party.len() {
            game.add_state(member, COLLAR);
        }
        self.numbers = (1..=game.party.len() as i64).collect();
        rng.shuffle(&mut self.numbers);
        if game.party.len() >= 5 {
            game.set_counter("turn", 1);
        }
        game.build_room("ballroom", rng);
        let names: Vec<&str> = HIDING.iter().map(|each| each.0).collect();
        for at in game.found(&names) {
            Self::hide(game, at);
        }
        for (member, number) in self.numbers.clone().into_iter().enumerate() {
            game.notice(format!(
                "{}'s collar is number {number}",
                game.name_of(member)
            ));
        }
        self.begun = true;
    }

    fn on_room_discovered(
        &mut self,
        game: &mut Game,
        area: Area,
        pos: Pos,
        _rng: &mut fastrand::Rng,
    ) {
        if Self::hides(&game.room_name(area, pos)) {
            Self::hide(game, (area, pos));
        }
    }

    fn plays_when_dead(&self, game: &Game, member: usize) -> bool {
        game.haunt
            .as_ref()
            .is_some_and(|haunt| haunt.revealer == member)
    }

    /// The collars tighten at the end of each of the revealer's turns.
    fn turn_end(
        &mut self,
        game: &mut Game,
        member: usize,
        _role: crate::haunt::Role,
        rng: &mut fastrand::Rng,
    ) {
        // The first to end a turn in the opened Vault has its Key.
        let opened = game.room_of(member).is_some_and(|at| {
            game.room_id_of(member) == "vault"
                && game
                    .tokens
                    .get(&at)
                    .is_some_and(|tokens| tokens.iter().any(|token| token == OPENED))
        });
        if opened && Self::key_here(game, member) {
            Self::collect(game, member);
        }
        if game
            .haunt
            .as_ref()
            .is_none_or(|haunt| haunt.revealer != member)
        {
            return;
        }
        let turn = game.change_counter("turn", 1);
        for wearer in game.in_state(COLLAR) {
            if game.party[wearer].dead || self.numbers.get(wearer).is_none_or(|&n| n > turn) {
                continue;
            }
            if i64::from(game.dice_roll(3, rng)) < turn {
                game.notice(format!("{}'s collar snaps shut", game.name_of(wearer)));
                game.kill(wearer);
            }
        }
        game.check_outcome();
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if Self::key_here(game, member) && !game.acted(TAKE) {
            match game.room_id_of(member).as_str() {
                // It is only to be had by opening the Vault and ending a turn there.
                "vault" => {}
                "gallery" => {
                    if game.house.find("ballroom").is_some() {
                        actions.push(HauntOption::new(JUMP, "Jump to the Ballroom for the Key"));
                    }
                }
                _ => actions.push(HauntOption::new(TAKE, "Take the Key")),
            }
        }
        if game.held(member, KEY) >= 2 {
            for wearer in game.in_state(COLLAR) {
                if !game.party[wearer].dead && game.room_of(wearer) == game.room_of(member) {
                    actions.push(HauntOption::new(
                        format!("{UNLOCK}{wearer}"),
                        format!("Unlock {}'s collar", game.name_of(wearer)),
                    ));
                }
            }
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        if id == TAKE {
            Self::take(game, member, rng);
        } else if id == JUMP {
            let Some(to) = game.house.find("ballroom") else {
                return;
            };
            Self::collect(game, member);
            game.place_explorer(member, to, rng);
            let harm = game.dice_roll(1, rng);
            game.damage(member, DamageKind::Physical, harm);
        } else if let Some(wearer) = id.strip_prefix(UNLOCK).and_then(|s| s.parse().ok()) {
            game.take_item(member, KEY);
            game.take_item(member, KEY);
            game.remove_state(wearer, COLLAR);
            game.check_outcome();
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        if !self.begun {
            return None;
        }
        let began = game.rt.as_ref().map_or(0, |rt| rt.heroes_at_start);
        let alive = game.heroes().len();
        if (began - alive.min(began)) * 2 > began {
            Some(traitor_wins("most of the heroes have lost their heads"))
        } else {
            game.heroes()
                .iter()
                .all(|&hero| !game.has_state(hero, COLLAR))
                .then(|| heroes_win("every collar is off"))
        }
    }
}
