//! Haunt 23, Tentacled Horror.

use data::{Area, Stat};
use house::Pos;

use super::grab::Pairs;
use super::{Room, heroes_win};
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript, RollCard, RollDice};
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
const WHERE: &str = "gaze_where";
const ARM: &str = "arm_room";
const GROW: &str = "arm_new";
const PLACE: &str = "arm_place";
const HEAD: &str = "head_place";
const ELEVATOR: &str = "mystic_elevator";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Tentacles {
    tentacles: Pairs,
    seen_head: bool,
    /// Who takes the Tentacles' side, the rooms that have one, and those still to get one.
    traitor: usize,
    lairs: Vec<Room>,
    arms_left: usize,
    /// The rooms offered to join the house, and the one being placed.
    offered: Vec<String>,
    joining: Option<String>,
    /// The room of the Head, waiting for a place.
    head_room: Option<String>,
    /// Who pulled free this turn, and pays double for each room.
    freed: Option<usize>,
}

impl Tentacles {
    fn arm(&mut self, game: &mut Game, at: Room) {
        self.lairs.push(at);
        self.arms_left = self.arms_left.saturating_sub(1);
        self.tentacles.spawn(game, "arm", "sucker", at);
    }

    /// Puts out the rest of the Arms, asking the traitor where while there is a choice.
    fn place_arms(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        while self.arms_left > 0 {
            let standing: Vec<Room> = game
                .found(&LAIRS)
                .into_iter()
                .filter(|room| !self.lairs.contains(room))
                .collect();
            if standing.len() > self.arms_left {
                game.ask_room(
                    self.traitor,
                    ARM,
                    "Which room grows a Tentacle?",
                    standing,
                    Vec::new(),
                );
                return;
            }
            if let Some(&at) = standing.first() {
                self.arm(game, at);
                continue;
            }
            self.offered = LAIRS
                .into_iter()
                .filter(|room| {
                    game.house.find(room).is_none() && !game.places_for_room(room, rng).is_empty()
                })
                .map(str::to_owned)
                .collect();
            match self.offered.clone().as_slice() {
                [] => self.arms_left = 0,
                [only] => {
                    self.join(game, only, rng);
                    return;
                }
                _ => {
                    let names = self
                        .offered
                        .iter()
                        .map(|room| room.replace('_', " "))
                        .collect();
                    game.ask(
                        self.traitor,
                        GROW,
                        "Which room joins the house for a Tentacle?",
                        names,
                    );
                    return;
                }
            }
        }
    }

    fn join(&mut self, game: &mut Game, room: &str, rng: &mut fastrand::Rng) {
        let places = game.places_for_room(room, rng);
        self.joining = Some(room.to_owned());
        let prompt = format!("Where does the {} go?", room.replace('_', " "));
        game.ask_room(self.traitor, PLACE, &prompt, places, Vec::new());
        game.ask_builds(room);
    }

    fn show_head(&mut self, game: &mut Game, at: Room) {
        game.spawn_haunt_monster("head", at.0, at.1, 1);
        game.notice("The Head is found, and the Ball shatters");
    }

    fn free(&mut self, game: &mut Game, sucker: u32) {
        let freed = self.tentacles.beaten(game, sucker, true);
        if freed == Some(game.active) {
            self.freed = freed;
            game.refresh_reach();
        }
    }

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
            self.traitor = traitor;
            game.kill(traitor);
        }
        self.arms_left = game.party.len();
        self.place_arms(game, rng);
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: (Area, Pos),
        _member: usize,
        rng: &mut fastrand::Rng,
    ) {
        match key {
            ARM => self.arm(game, at),
            PLACE => {
                if let Some(room) = self.joining.take()
                    && game.build_room_at(&room, at, rng)
                {
                    self.arm(game, at);
                }
            }
            HEAD => {
                if let Some(room) = self.head_room.take()
                    && game.build_room_at(&room, at, rng)
                {
                    self.show_head(game, at);
                }
                return;
            }
            _ => return,
        }
        self.place_arms(game, rng);
    }

    fn chose(
        &mut self,
        game: &mut Game,
        key: &str,
        option: usize,
        _member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if key == GROW
            && let Some(room) = self.offered.get(option).cloned()
        {
            self.join(game, &room, rng);
        }
    }

    fn round_end(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        game.change_counter("turn", 1);
        Self::grow(game);
    }

    fn monster_turn(&mut self, game: &mut Game, token: u32, rng: &mut fastrand::Rng) {
        self.tentacles.turn(game, token, rng);
    }

    fn turn_start(
        &mut self,
        _game: &mut Game,
        _member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        self.freed = None;
    }

    fn turn_end(
        &mut self,
        _game: &mut Game,
        _member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        self.freed = None;
    }

    fn step_surcharge(&self, _game: &Game, member: usize, _at: (Area, Pos)) -> u32 {
        u32::from(self.freed == Some(member))
    }

    /// A grabbed hero who does not beat what holds them is done for the turn.
    fn settled(
        &mut self,
        game: &mut Game,
        attacker: Foe,
        defender: Foe,
        winner: Option<Foe>,
        _rng: &mut fastrand::Rng,
    ) {
        if let (Foe::Explorer(member), Foe::Monster(sucker)) = (attacker, defender)
            && self.tentacles.held_by(member) == Some(sucker)
            && winner != Some(attacker)
        {
            game.end_turn_soon();
        }
    }

    /// Any defeat, a blast too, makes a Sucker let go.
    fn monster_defeated(&mut self, game: &mut Game, token: u32) {
        if self.tentacles.is_grabber(token) {
            self.free(game, token);
        }
    }

    fn elevator_works(&self, game: &Game) -> bool {
        let Some(elevator) = game.house.find(ELEVATOR) else {
            return true;
        };
        game.living_monsters("sucker")
            .into_iter()
            .all(|sucker| game.monster_room(sucker) != Some(elevator))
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
                // Holding them already, or beaten by their mind, it takes no new hold.
                if self.tentacles.holds(sucker) == Some(member) {
                    return true;
                }
                if !matches!(fight.stat, Stat::Might | Stat::Speed) {
                    return false;
                }
                self.tentacles.grab(game, sucker, member);
                true
            }
            (Foe::Explorer(_), Foe::Monster(token)) => {
                if self.tentacles.is_grabber(token) {
                    self.free(game, token);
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

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        if id != GAZE {
            return;
        }
        game.roll_card(
            RollCard::new(
                GAZE,
                member,
                "Gaze into the Crystal Ball",
                RollDice::Trait(Stat::Knowledge, 0),
            )
            .text(
                "Knowledge 4+ shows where the Head is. Less costs Sanity, and a roll of 0 costs 2.",
            )
            .row(4, "The Ball shows the Head")
            .row(1, "The Ball burns the mind: lose 1 Sanity")
            .row(0, "The Ball burns the mind: lose 2 Sanity"),
        );
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        total: u32,
        member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if key == GAZE {
            match row {
                0 => game.roll_card(
                    RollCard::new(WHERE, member, "Where is the Head?", RollDice::Fixed(4))
                        .text("The total says which room the Head is in.")
                        .total(),
                ),
                1 => game.change_trait(member, Stat::Sanity, -1),
                _ => game.change_trait(member, Stat::Sanity, -2),
            }
            return;
        }
        if key != WHERE {
            return;
        }
        let place = usize::try_from(total).unwrap_or(0);
        let room = HEADS[place.min(HEADS.len() - 1)];
        let standing = game.house.find(room);
        let places = match standing {
            Some(_) => Vec::new(),
            None => game.places_for_room(room, rng),
        };
        if standing.is_none() && places.is_empty() {
            game.note_card("The Ball shows a room that is nowhere to be found");
            return;
        }
        self.seen_head = true;
        game.take_item(member, "crystal_ball");
        match standing {
            Some(at) => self.show_head(game, at),
            None => {
                self.head_room = Some(room.to_owned());
                let prompt = format!("Where does the {} go?", room.replace('_', " "));
                game.ask_room(self.traitor, HEAD, &prompt, places, Vec::new());
                game.ask_builds(room);
            }
        }
    }
}
