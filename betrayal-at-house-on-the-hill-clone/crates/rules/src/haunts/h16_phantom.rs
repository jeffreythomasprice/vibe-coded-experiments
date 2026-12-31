//! Haunt 16, The Phantom's Embrace.

use data::{Area, CardKind, Stat};
use house::Pos;

use super::{Room, door, heroes_win, traitor_wins};
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript, RollCard, RollDice};
use crate::haunt::Role;

/// The roll that opens the front door.
const DOOR: u32 = 6;
const DEFUSE: &str = "defuse";
const HIDE: &str = "hide_phantom";
const BLAST: &str = "bomb_blast";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Phantom {
    /// Rooms it has been found in.
    haunted: Vec<Room>,
    /// Where it was killed, which is where the bomb is.
    bomb: Option<Room>,
    /// Who has to fight it now.
    forced: Option<usize>,
}

impl Phantom {
    /// What the bomb's dice must come to for the house to blow up.
    fn needed(game: &Game) -> u32 {
        match game.party.len() {
            ..=3 => 8,
            4 => 7,
            5 => 6,
            _ => 5,
        }
    }

    fn abroad(game: &Game) -> Option<u32> {
        game.living_monsters("phantom").first().copied()
    }

    fn appear(&mut self, game: &mut Game, at: Room) {
        if self.bomb.is_none() && Self::abroad(game).is_none() {
            self.haunted.push(at);
            game.spawn_haunt_monster("phantom", at.0, at.1, 1);
            game.notice("The Phantom is here, with the Girl");
        }
    }

    /// It slips away with the Girl.
    fn flee(game: &mut Game) {
        game.monsters
            .retain(|each| each.kind.def.as_deref() != Some("phantom"));
        game.notice("The Phantom escapes with the Girl");
    }
}

impl HauntScript for Phantom {
    fn before_draw(
        &mut self,
        game: &mut Game,
        member: usize,
        kind: CardKind,
        _rng: &mut fastrand::Rng,
    ) -> bool {
        let Some(at) = game.room_of(member) else {
            return false;
        };
        if game.role(member) != Role::Hero
            || at.0 != Area::Basement
            || kind == CardKind::Item
            || self.bomb.is_some()
            || Self::abroad(game).is_some()
        {
            return false;
        }
        self.appear(game, at);
        // Instead of the card, they have to fight it, there and then.
        self.forced = Some(member);
        game.attacked = false;
        game.must_attack = true;
        game.moves_left = 0;
        true
    }

    fn may_attack(
        &self,
        game: &Game,
        attacker: Foe,
        defender: Foe,
        _stat: Option<Stat>,
        _weapon: Option<&str>,
    ) -> bool {
        match (attacker, self.forced) {
            (Foe::Explorer(member), Some(forced)) if member == forced && game.active == member => {
                matches!(defender, Foe::Monster(token) if Self::abroad(game) == Some(token))
            }
            _ => true,
        }
    }

    /// It does not attack, but whoever fails to beat it sees it flee.
    fn settled(
        &mut self,
        game: &mut Game,
        _attacker: Foe,
        defender: Foe,
        winner: Option<Foe>,
        _rng: &mut fastrand::Rng,
    ) {
        if matches!(defender, Foe::Monster(token) if Self::abroad(game) == Some(token)) {
            self.forced = None;
            if winner.is_none() {
                Self::flee(game);
            }
        }
    }

    fn turn_end(
        &mut self,
        _game: &mut Game,
        _member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        self.forced = None;
    }

    fn round_end(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        // Once there is nothing left to explore down there, the traitor hides it.
        let explored = game
            .house
            .board(Area::Basement)
            .is_some_and(|board| board.openings().is_empty());
        if !explored || self.bomb.is_some() || Self::abroad(game).is_some() {
            return;
        }
        let basement: Vec<Room> = game
            .open_rooms()
            .into_iter()
            .filter(|room| room.1 == Area::Basement)
            .map(|room| (room.1, room.2))
            .collect();
        // Every room has had it once before any has it again.
        if basement.iter().all(|room| self.haunted.contains(room)) {
            self.haunted.clear();
        }
        let rooms: Vec<Room> = basement
            .into_iter()
            .filter(|room| !self.haunted.contains(room))
            .collect();
        match game.traitor() {
            Some(traitor) => {
                game.ask_room(
                    traitor,
                    HIDE,
                    "Where does the Phantom hide?",
                    rooms,
                    Vec::new(),
                );
            }
            None => {
                if let Some(at) = rng.choice(rooms) {
                    self.appear(game, at);
                }
            }
        }
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: (Area, Pos),
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == HIDE {
            self.appear(game, at);
        }
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        match (fight.winner, fight.loser) {
            (Foe::Explorer(hero), Foe::Monster(token)) => {
                self.bomb = game.monster_room(token);
                game.kill_monster(token);
                game.grant(hero, "girl");
                true
            }
            (Foe::Monster(_), Foe::Explorer(_)) => {
                Self::flee(game);
                false
            }
            _ => false,
        }
    }

    fn track_advanced(
        &mut self,
        game: &mut Game,
        _from: i64,
        to: i64,
        _events: &[usize],
        _rng: &mut fastrand::Rng,
    ) {
        let needed = Self::needed(game);
        let dice = u32::try_from(to).unwrap_or(0).min(cards::dice::MAX_DICE);
        if dice == 0 {
            return;
        }
        let member = game.villain_roller();
        game.roll_card(
            RollCard::new(BLAST, member, "The bomb ticks", RollDice::Fixed(dice))
                .text(format!(
                    "The traitor rolls one die for each step of the countdown. A total of {needed}+ and the house blows up."
                ))
                .pass(needed, "The house blows up", "The bomb ticks on"),
        );
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        _total: u32,
        member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        match key {
            BLAST if row == 0 => game.finish(traitor_wins("the house blows up")),
            DEFUSE if row == 0 => {
                game.finish(heroes_win("the Girl is saved and the bomb defused"));
            }
            _ => {
                door::rolled(game, key, row, member);
            }
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if game.role(member) != Role::Hero {
            return actions;
        }
        if self.bomb.is_some() && game.room_of(member) == self.bomb && !game.acted(DEFUSE) {
            actions.push(HauntOption::new(DEFUSE, "Defuse the bomb (Knowledge 7+)"));
        }
        actions.extend(door::actions(game, member, DOOR));
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        if id == DEFUSE {
            game.roll_card(
                RollCard::new(
                    DEFUSE,
                    member,
                    "Defuse the bomb",
                    RollDice::Trait(Stat::Knowledge, 0),
                )
                .text("A roll of 7+ defuses the bomb and saves the Girl.")
                .pass(7, "The bomb is defused", "The bomb ticks on"),
            );
            return;
        }
        let with_girl = game.held(member, "girl") > 0;
        if door::step(game, id, member, DOOR, rng) && with_girl {
            game.finish(heroes_win("the Girl gets out before the house blows up"));
        }
    }
}
