//! Haunt 39, The Heir. The traitor's Assassins lie in wait for whoever walks in on them.
//! The traitor keeps them going after death, as after death they move monsters.

use data::{Area, DamageKind};

use super::{Room, heroes_win, traitor_wins};
use crate::game::{Game, HauntScript, Outcome, RollCard, RollDice};
use crate::haunt::Role;
use house::Pos;

const HEIR: &str = "choose_heir";
const TOLD: &str = "told_heir";
const HIDE: &str = "hide_assassin";
const CORRIDOR: &str = "place_throne";
const STRIKE: &str = "assassin:";
const BLADE: &str = "assassin_blow:";
const THRONE: &str = "statuary_corridor";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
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
        let Some(traitor) = game.traitor() else {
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

    /// Shows each hero but the one who chose who the heir is, behind a cover each.
    fn tell(&self, game: &mut Game, chooser: usize) {
        let Some(heir) = self.heir else {
            return;
        };
        let prompt = format!(
            "The heir is {}. Keep it from the traitor.",
            game.name_of(heir)
        );
        for hero in game.heroes() {
            if hero != chooser {
                game.ask(hero, TOLD, &prompt, vec!["I have it".to_owned()]);
                game.ask_in_secret();
            }
        }
    }
}

impl HauntScript for Heir {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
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
        // The traitor puts the throne where it is hardest to get to.
        if game.house.find(THRONE).is_none() {
            let places = game.places_for_room(THRONE, rng);
            match game.traitor().filter(|_| !places.is_empty()) {
                Some(traitor) => {
                    game.ask_room(
                        traitor,
                        CORRIDOR,
                        "Where does the Statuary Corridor go?",
                        places,
                        Vec::new(),
                    );
                    game.ask_builds(THRONE);
                }
                None => {
                    game.build_room(THRONE, rng);
                }
            }
        }
        self.send(game);
    }

    fn plays_when_dead(&self, game: &Game, member: usize) -> bool {
        game.traitor() == Some(member)
    }

    fn chose(
        &mut self,
        game: &mut Game,
        key: &str,
        option: usize,
        member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == HEIR {
            self.heir = self.candidates.get(option).copied();
            self.tell(game, member);
            game.check_outcome();
        } else if let Some(victim) = key.strip_prefix(STRIKE).and_then(|s| s.parse().ok())
            && option == 0
        {
            // A sneak attack of two dice, after which the Assassin takes poison.
            if let Some(at) = game.room_of(victim)
                && let Some(place) = self.assassins.iter().position(|&room| room == at)
            {
                self.assassins.remove(place);
                game.notice("An Assassin strikes");
                let name = game.name_of(victim);
                game.roll_card(
                    RollCard::new(
                        format!("{BLADE}{victim}"),
                        member,
                        "The Assassin strikes",
                        RollDice::Fixed(2),
                    )
                    .text(format!("{name} takes the total as physical damage."))
                    .total(),
                );
            }
        }
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        _row: usize,
        total: u32,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if let Some(victim) = key
            .strip_prefix(BLADE)
            .and_then(|s| s.parse::<usize>().ok())
        {
            game.damage(victim, DamageKind::Physical, total);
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
        if key == HIDE {
            self.assassins.push(at);
            self.waiting = self.waiting.saturating_sub(1);
            self.hide_next(game);
        } else if key == CORRIDOR {
            game.build_room_at(THRONE, at, rng);
        }
    }

    fn on_enter_room(
        &mut self,
        game: &mut Game,
        member: usize,
        area: Area,
        pos: Pos,
        _rng: &mut fastrand::Rng,
    ) {
        self.crown(game);
        if !game.is_over()
            && game.role(member) == Role::Hero
            && self.assassins.contains(&(area, pos))
            && let Some(traitor) = game.traitor()
        {
            let prompt = format!("{} walks in on an Assassin", game.name_of(member));
            let options = vec!["Strike".to_owned(), "Hold back".to_owned()];
            game.ask(traitor, &format!("{STRIKE}{member}"), &prompt, options);
            game.ask_in_secret();
        }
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
