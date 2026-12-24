//! Haunt 39, The Heir. The Assassins strike whoever walks in on them.

use data::{Area, DamageKind};

use super::{Room, heroes_win, traitor_wins};
use crate::game::{Game, HauntScript, Outcome};
use crate::haunt::Role;
use house::Pos;

const HEIR: &str = "choose_heir";
const HIDE: &str = "hide_assassin";
const THRONE: &str = "statuary_corridor";

#[derive(Default)]
pub(super) struct Heir {
    heir: Option<usize>,
    candidates: Vec<usize>,
    assassins: Vec<Room>,
    /// Assassins the traitor has yet to hide.
    waiting: usize,
}

impl Heir {
    /// Rooms an Assassin can be hidden in now.
    fn hideouts(&self, game: &Game) -> Vec<Room> {
        game.open_rooms()
            .into_iter()
            .filter(|room| room.0 != THRONE)
            .map(|room| (room.1, room.2))
            .filter(|room| {
                !self.assassins.contains(room)
                    && (0..game.party.len())
                        .all(|each| game.party[each].dead || game.room_of(each) != Some(*room))
            })
            .collect()
    }

    fn hide_next(&mut self, game: &mut Game) {
        let rooms = self.hideouts(game);
        let traitor = game.traitor().filter(|&traitor| !game.party[traitor].dead);
        let Some(traitor) = traitor else {
            self.waiting = 0;
            return;
        };
        if self.waiting == 0 || rooms.is_empty() {
            self.waiting = 0;
            return;
        }
        let prompt = format!("Hide an Assassin ({} to go)", self.waiting);
        game.ask_room(traitor, HIDE, &prompt, rooms, Vec::new());
        game.ask_in_secret();
    }

    fn send(&mut self, game: &mut Game) {
        let started = self.waiting > 0;
        self.waiting += game.party.len();
        if !started {
            self.hide_next(game);
        }
    }

    fn crown(&self, game: &mut Game) {
        let Some(heir) = self.heir else {
            return;
        };
        if game.room_id_of(heir) == THRONE
            && game.held(heir, "spear") > 0
            && game.held(heir, "ring") > 0
        {
            game.finish(heroes_win("the heir takes the throne"));
        }
    }
}

impl HauntScript for Heir {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        game.build_room(THRONE, rng);
        let revealer = game.haunt.as_ref().map_or(0, |haunt| haunt.revealer);
        self.candidates = game
            .heroes()
            .into_iter()
            .filter(|&hero| hero != revealer)
            .collect();
        if game.role(revealer) == Role::Hero {
            let names = self.candidates.iter().map(|&h| game.name_of(h)).collect();
            game.ask(revealer, HEIR, "Who is the heir?", names);
            game.ask_in_secret();
        } else {
            self.heir = rng.choice(self.candidates.iter().copied());
        }
        self.send(game);
    }

    fn chose(
        &mut self,
        game: &mut Game,
        key: &str,
        option: usize,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == HEIR {
            self.heir = self.candidates.get(option).copied();
            game.check_outcome();
        }
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: Room,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == HIDE {
            self.assassins.push(at);
            self.waiting = self.waiting.saturating_sub(1);
            self.hide_next(game);
        }
    }

    /// A sneak attack of two dice, after which the Assassin takes poison.
    fn on_enter_room(
        &mut self,
        game: &mut Game,
        member: usize,
        area: Area,
        pos: Pos,
        rng: &mut fastrand::Rng,
    ) {
        if game.role(member) == Role::Hero
            && let Some(place) = self.assassins.iter().position(|&at| at == (area, pos))
        {
            self.assassins.remove(place);
            let harm = game.dice_roll(2, rng);
            game.notice("An Assassin strikes");
            game.damage(member, DamageKind::Physical, harm);
        }
        self.crown(game);
    }

    fn on_item_gained(&mut self, game: &mut Game, _member: usize, _item: &str) {
        self.crown(game);
    }

    fn turn_end(&mut self, game: &mut Game, member: usize, _role: Role, _rng: &mut fastrand::Rng) {
        if game.traitor() == Some(member) && matches!(game.change_counter("turn", 1), 3 | 6) {
            self.send(game);
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        self.heir
            .filter(|&heir| game.party[heir].dead)
            .map(|_| traitor_wins("the heir is dead"))
    }
}
