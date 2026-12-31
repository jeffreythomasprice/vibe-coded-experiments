//! Haunt 34, Guillotines. The Keys are taken by a button, with the roll the room asks.

use data::{Area, DamageKind, Stat};
use house::Pos;

use super::{Room, heroes_win, traitor_wins};
use crate::game::{Game, HauntOption, HauntScript, Outcome, RollCard, RollDice};

const KEY: &str = "key";
const KEY_TOKEN: &str = "key_token";
const COLLAR: &str = "collared";
const TAKE: &str = "take_key";
const UNLOCK: &str = "unlock:";
const JUMP: &str = "jump_for_key";
const GET: &str = "collars:get:";
const XRAY: &str = "collars:xray:";
const XRAY_HARM: &str = "collars:xray_harm:";
const SNAP: &str = "collars:snap:";
const LAND: &str = "collars:land:";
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

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Collars {
    /// Each explorer's number, by seat.
    numbers: Vec<i64>,
    begun: bool,
    /// Whether each explorer has passed every X-ray roll so far.
    xray: Vec<(usize, bool)>,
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

    fn take(&mut self, game: &mut Game, member: usize) {
        let room = game.room_id_of(member);
        match HIDING.iter().find(|each| each.0 == room) {
            Some(&(_, Some((stat, needed)))) => {
                game.roll_card(
                    RollCard::new(
                        format!("{GET}{member}:{room}"),
                        member,
                        "Reach the Key",
                        RollDice::Trait(stat, 0),
                    )
                    .text(format!(
                        "{stat:?} {needed}+ gets the Key out of the {}.",
                        room.replace('_', " ")
                    ))
                    .pass(needed, "You take the Key", "You cannot reach it"),
                );
            }
            // The X-ray shows the Key inside them.
            Some(("operating_laboratory", None)) => {
                self.xray.retain(|each| each.0 != member);
                self.xray.push((member, true));
                for stat in Stat::ALL {
                    game.roll_card(
                        RollCard::new(
                            format!("{XRAY}{member}"),
                            member,
                            format!("X-ray: {stat:?}"),
                            RollDice::Trait(stat, 0),
                        )
                        .text(format!(
                            "{stat:?} 3+ to master the X-ray; every trait must make it to get the Key."
                        ))
                        .pass(3, "Steady", "The X-ray gets the better of you"),
                    );
                }
                game.roll_card(
                    RollCard::new(
                        format!("{XRAY_HARM}{member}"),
                        member,
                        "X-ray burns",
                        RollDice::Fixed(2),
                    )
                    .text("Roll 2 dice; the total is physical damage.")
                    .total(),
                );
            }
            _ => Self::collect(game, member),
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
        _rng: &mut fastrand::Rng,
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
            let roller = game.villain_roller();
            game.roll_card(
                RollCard::new(
                    format!("{SNAP}{wearer}:{turn}"),
                    roller,
                    format!("{}'s collar", game.name_of(wearer)),
                    RollDice::Fixed(3),
                )
                .text(format!(
                    "Roll 3 dice. A total under {turn} and the collar snaps shut."
                ))
                .row(u32::try_from(turn).unwrap_or(0), "The collar holds")
                .row(0, "The collar snaps shut"),
            );
        }
        game.check_outcome();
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
        if let Some(rest) = key.strip_prefix(GET) {
            let room = rest.split_once(':').map_or("", |parts| parts.1);
            if row == 0 {
                Self::collect(game, member);
            } else {
                // As though leaving the room: failing costs what its tile says.
                let cost = match room {
                    "attic" => Some(Stat::Might),
                    "junk_room" => Some(Stat::Speed),
                    "pentagram_chamber" => Some(Stat::Sanity),
                    _ => None,
                };
                if let Some(lost) = cost {
                    game.change_trait(member, lost, -1);
                }
            }
        } else if key.starts_with(XRAY) {
            if row != 0
                && let Some(each) = self.xray.iter_mut().find(|each| each.0 == member)
            {
                each.1 = false;
            }
        } else if key.starts_with(XRAY_HARM) {
            game.damage(member, DamageKind::Physical, total);
            let passed = self
                .xray
                .iter()
                .find(|each| each.0 == member)
                .is_some_and(|each| each.1);
            self.xray.retain(|each| each.0 != member);
            if passed {
                Self::collect(game, member);
            }
        } else if let Some(rest) = key.strip_prefix(SNAP) {
            // The roll missed the turn: the collar snaps.
            if row != 0
                && let Some(wearer) = rest.split(':').next().and_then(|s| s.parse::<usize>().ok())
                && !game.party[wearer].dead
            {
                game.note_card(format!("{}'s collar snaps shut", game.name_of(wearer)));
                game.kill(wearer);
            }
        } else if key.starts_with(LAND) {
            game.damage(member, DamageKind::Physical, total);
        }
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
            self.take(game, member);
        } else if id == JUMP {
            let Some(to) = game.house.find("ballroom") else {
                return;
            };
            Self::collect(game, member);
            game.place_explorer(member, to, rng);
            game.roll_card(
                RollCard::new(
                    format!("{LAND}{member}"),
                    member,
                    "A rough landing",
                    RollDice::Fixed(1),
                )
                .text("Roll 1 die; the total is physical damage.")
                .total(),
            );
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
