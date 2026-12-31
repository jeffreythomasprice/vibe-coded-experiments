//! Haunt 13, Perchance to Dream.

use data::{DamageKind, Stat};

use super::{Room, traitor_wins};
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript, RollCard, RollDice};
use crate::haunt::Role;

/// The rooms that open to the outside.
const WAYS_OUT: [&str; 12] = [
    "grand_staircase",
    "master_bedroom",
    "bedroom",
    "chapel",
    "dining_room",
    "conservatory",
    "entrance_hall",
    "gardens",
    "graveyard",
    "patio",
    "tower",
    "balcony",
];
const WHICH: &str = "which_way_out";
const WHERE: &str = "place_way_out:";
const USED: &str = "escape_token";
const ASLEEP: &str = "asleep";
const WAKE_SANITY: &str = "wake_sanity";
const WAKE_MIGHT: &str = "wake_might";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Dream {
    bed: Option<Room>,
    dreamer: Option<usize>,
    /// The ways out the traitor was offered to add.
    offered: Vec<String>,
}

impl Dream {
    /// The ways out that no Nightmare has used.
    fn open_ways(game: &Game) -> Vec<Room> {
        game.found(&WAYS_OUT)
            .into_iter()
            .filter(|at| {
                !game
                    .tokens
                    .get(at)
                    .is_some_and(|tokens| tokens.iter().any(|token| token == USED))
            })
            .collect()
    }

    fn unleash(&self, game: &mut Game) {
        if let Some((area, pos)) = self.bed {
            game.spawn_haunt_monster("nightmare", area, pos, 1);
        }
    }

    fn escape(&mut self, game: &mut Game, token: u32) {
        let Some(at) = game.monster_room(token) else {
            return;
        };
        if !Self::open_ways(game).contains(&at) {
            return;
        }
        game.tokens.entry(at).or_default().push(USED.to_owned());
        game.kill_monster(token);
        game.notice("A Nightmare escapes");
        if game.change_counter("escapes", 1) >= game.counter("needed") {
            game.finish(traitor_wins("the Nightmares are loose in the world"));
        } else {
            self.unleash(game);
        }
    }

    /// Whether the Holy Symbol is by the dreamer, and the member too.
    fn can_wake(&self, game: &Game, member: usize) -> bool {
        game.role(member) == Role::Hero
            && game.room_of(member) == self.bed
            && game.holder_of("holy_symbol").is_some_and(|holder| {
                game.role(holder) == Role::Hero && game.room_of(holder) == self.bed
            })
    }
}

impl Dream {
    /// The traitor, with the house short of ways out, says which of those not yet in it is
    /// added and where, one at a time. The count they write down stays secret, but the rooms
    /// are there to see.
    fn add_ways(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let (Some(traitor), true) = (self.dreamer, game.found(&WAYS_OUT).len() < game.party.len())
        else {
            self.finish(game);
            return;
        };
        let mut rooms: Vec<&'static str> = WAYS_OUT.to_vec();
        rooms.retain(|&room| game.house.find(room).is_none());
        rooms.retain(|&room| !game.places_for_room(room, rng).is_empty());
        match rooms.as_slice() {
            [] => self.finish(game),
            &[only] => self.ask_where(game, only, rng),
            _ => {
                let names = rooms.iter().map(|room| room.replace('_', " ")).collect();
                game.ask(
                    traitor,
                    WHICH,
                    "Which way out is added to the house?",
                    names,
                );
                self.offered = rooms.iter().map(|room| (*room).to_owned()).collect();
            }
        }
    }

    fn ask_where(&mut self, game: &mut Game, room: &str, rng: &mut fastrand::Rng) {
        let Some(traitor) = self.dreamer else {
            return;
        };
        let prompt = format!("Where does the {} go?", room.replace('_', " "));
        if !game.ask_build(traitor, &format!("{WHERE}{room}"), &prompt, room, None, rng) {
            if game.build_room(room, rng).is_some() {
                self.add_ways(game, rng);
            } else {
                self.finish(game);
            }
        }
    }

    /// The ways out are all in: the traitor writes the number down, and the Nightmares come.
    fn finish(&mut self, game: &mut Game) {
        let ways = game.found(&WAYS_OUT).len();
        game.set_counter("needed", i64::try_from(ways).unwrap_or(0));
        for _ in 0..game.party.len() {
            self.unleash(game);
        }
    }
}

impl HauntScript for Dream {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let Some(traitor) = game.traitor() else {
            return;
        };
        self.dreamer = Some(traitor);
        for item in ["dog", "girl", "madman"] {
            game.take_item(traitor, item);
        }
        game.drop_everything(traitor);
        game.add_state(traitor, ASLEEP);
        self.bed = game.room_of(traitor);
        self.add_ways(game, rng);
    }

    fn chose(
        &mut self,
        game: &mut Game,
        key: &str,
        option: usize,
        _member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if key == WHICH
            && let Some(room) = self.offered.get(option).cloned()
        {
            self.offered.clear();
            self.ask_where(game, &room, rng);
        }
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: Room,
        _member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if let Some(room) = key.strip_prefix(WHERE)
            && let Some(&room) = WAYS_OUT.iter().find(|&&each| each == room)
        {
            game.build_room_at(room, at, rng);
            self.add_ways(game, rng);
        }
    }

    fn monster_targets(&self, game: &Game, _token: u32) -> Option<Vec<Room>> {
        let ways = Self::open_ways(game);
        (!ways.is_empty()).then_some(ways)
    }

    fn monster_turn(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        self.escape(game, token);
    }

    fn monster_moved(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        self.escape(game, token);
    }

    fn may_attack(
        &self,
        _game: &Game,
        _attacker: Foe,
        defender: Foe,
        _stat: Option<Stat>,
        _weapon: Option<&str>,
    ) -> bool {
        self.dreamer.map(Foe::Explorer) != Some(defender)
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        match (fight.winner, fight.loser) {
            (Foe::Monster(_), Foe::Explorer(victim)) => {
                game.damage(victim, DamageKind::Mental, fight.margin);
                true
            }
            (Foe::Explorer(_), Foe::Monster(token)) => {
                // Killed when a hero goes for it; only stunned when it goes for them.
                if fight.attacker == Foe::Monster(token) {
                    game.stun_monster(token);
                } else {
                    game.kill_monster(token);
                    self.unleash(game);
                }
                true
            }
            _ => false,
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        if self.can_wake(game, member) && !game.acted(WAKE_SANITY) && !game.acted(WAKE_MIGHT) {
            vec![
                HauntOption::new(WAKE_SANITY, "Wake the dreamer (Sanity 5+)"),
                HauntOption::new(WAKE_MIGHT, "Wake the dreamer (Might 5+)"),
            ]
        } else {
            Vec::new()
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        let (stat, title) = match id {
            WAKE_SANITY => (Stat::Sanity, "Wake the dreamer with your mind"),
            WAKE_MIGHT => (Stat::Might, "Wake the dreamer by force"),
            _ => return,
        };
        game.roll_card(
            RollCard::new(id, member, title, RollDice::Trait(stat, 0))
                .text("A roll of 5+ brings the dreamer closer to waking.")
                .pass(5, "The dreamer stirs", "The dreamer sleeps on"),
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
        if (key == WAKE_SANITY || key == WAKE_MIGHT) && row == 0 {
            game.change_counter("wake", 1);
            game.check_outcome();
        }
    }
}
