//! Questions a haunt puts to a player: a choice of answers shown as buttons, or a room to
//! pick on the map. They wait their turn and nothing else goes on meanwhile.

use data::Area;
use house::Pos;

use super::{Attacking, Choice, Game};

/// Who the question is about or for, and how it is answered.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Ask {
    /// Told to the script with the answer.
    pub key: String,
    pub prompt: String,
    /// The answers offered as buttons.
    pub options: Vec<String>,
    /// Rooms that can be picked on the map.
    pub rooms: Vec<(Area, Pos)>,
    /// Whose player answers.
    pub chooser: usize,
    /// Only the chooser may see it: the screen is passed to them first.
    pub secret: bool,
    /// A room from the stack that the pick puts down: the chooser is then asked which
    /// way round it goes, if more than one way fits.
    pub build: Option<String>,
}

/// A room picked for building, waiting to hear which way round it goes.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub(crate) struct Turning {
    ask: Ask,
    at: (Area, Pos),
    turns: Vec<u8>,
}

/// The question a hero is put when leaping clear of a ruined room.
pub const LEAP: &str = "leap_clear";

const TURN_KEY: &str = "which_way_round";

/// The start of the key of the question that puts a room searched out of the stack down.
pub(super) const PLACE_TILE: &str = "place_tile:";

/// How far from the revealer a room is to be put when it is to be far from them.
pub(super) const FAR_ENOUGH: u32 = 5;

impl Game {
    /// Puts a choice to the chooser's player. The script hears of the answer by
    /// [`super::HauntScript::chose`]. With one answer it is taken at once.
    pub fn ask(&mut self, chooser: usize, key: &str, prompt: &str, options: Vec<String>) {
        if options.is_empty() {
            return;
        }
        self.asks.push_back(Ask {
            key: key.to_owned(),
            prompt: prompt.to_owned(),
            options,
            rooms: Vec::new(),
            chooser,
            secret: false,
            build: None,
        });
    }

    /// Asks the chooser's player to pick one of these rooms, with `options` as further
    /// buttons. The script hears by [`super::HauntScript::picked`] or `chose`.
    pub fn ask_room(
        &mut self,
        chooser: usize,
        key: &str,
        prompt: &str,
        rooms: Vec<(Area, Pos)>,
        options: Vec<String>,
    ) {
        if rooms.is_empty() && options.is_empty() {
            return;
        }
        self.asks.push_back(Ask {
            key: key.to_owned(),
            prompt: prompt.to_owned(),
            options,
            rooms,
            chooser,
            secret: false,
            build: None,
        });
    }

    /// Makes the last question asked one that only its chooser may see.
    pub fn ask_in_secret(&mut self) {
        if let Some(ask) = self.asks.back_mut() {
            ask.secret = true;
        }
    }

    /// Makes the last question asked one whose pick builds this room from the stack, so
    /// that the chooser also says which way round it goes.
    pub fn ask_builds(&mut self, room: &str) {
        if let Some(ask) = self.asks.back_mut() {
            ask.build = Some(room.to_owned());
        }
    }

    /// Who picks for the heroes when the books say only "a hero": the revealer, if they are
    /// one, else the first living hero to the traitor's left.
    pub fn hero_chooser(&self) -> usize {
        let Some(haunt) = &self.haunt else {
            return self.active;
        };
        if self.role(haunt.revealer) == crate::haunt::Role::Hero && !self.party[haunt.revealer].dead
        {
            return haunt.revealer;
        }
        let from = haunt.traitor.unwrap_or(haunt.anchor);
        let count = self.party.len();
        (1..=count)
            .map(|step| (from + step) % count.max(1))
            .find(|&seat| !self.party[seat].dead && self.role(seat) == crate::haunt::Role::Hero)
            .unwrap_or(haunt.revealer)
    }

    /// Asks the chooser's player where the room, which is still in the stack, goes, and
    /// which way round if it can go more than one. `places` are the places to choose from,
    /// or any that it fits if `None`. The script hears of the place by
    /// [`super::HauntScript::picked`], and puts it down with [`Game::build_room_at`], which
    /// takes the way round that was picked. `false` if there is nowhere to put it.
    pub fn ask_build(
        &mut self,
        chooser: usize,
        key: &str,
        prompt: &str,
        room: &str,
        places: Option<Vec<(Area, Pos)>>,
        rng: &mut fastrand::Rng,
    ) -> bool {
        let fits = self.places_for_room(room, rng);
        let places: Vec<(Area, Pos)> = match places {
            Some(wanted) => wanted.into_iter().filter(|at| fits.contains(at)).collect(),
            None => fits,
        };
        if places.is_empty() {
            return false;
        }
        self.ask_room(chooser, key, prompt, places, Vec::new());
        self.ask_builds(room);
        true
    }

    /// The ways round the room fits at this place, as its doors are then.
    fn turn_choices(
        &mut self,
        room: &str,
        (area, pos): (Area, Pos),
        rng: &mut fastrand::Rng,
    ) -> Vec<(u8, String)> {
        let Some(tile) = self.house.take_tile(room, rng) else {
            return Vec::new();
        };
        let choices = self
            .house
            .fitting_turns(&tile, area, pos)
            .into_iter()
            .map(|turns| {
                let doors: Vec<String> = tile
                    .turned(turns)
                    .doors
                    .iter()
                    .map(|side| format!("{side:?}").to_lowercase())
                    .collect();
                (turns, format!("Doors {}", doors.join(", ")))
            })
            .collect();
        self.house.return_tile(tile);
        choices
    }

    /// The question on the table, if one is.
    pub fn asking(&self) -> Option<&Ask> {
        self.asking.as_ref()
    }

    /// Puts the next waiting question on the table.
    pub(super) fn open_ask(&mut self) {
        let Some(ask) = self.asks.pop_front() else {
            return;
        };
        let mut prompt = Attacking::blank();
        prompt.ask(
            &ask.prompt,
            ask.options
                .iter()
                .enumerate()
                .map(|(index, label)| (Choice::Haunt(index), label.clone()))
                .collect(),
        );
        self.attacking = Some(prompt);
        self.asking = Some(ask);
    }

    /// Takes the answer at this place.
    pub(super) fn answer_ask(&mut self, option: usize, rng: &mut fastrand::Rng) {
        let Some(ask) = self.asking.take() else {
            return;
        };
        self.attacking = None;
        if ask.key == TURN_KEY
            && let Some(turning) = self.turning.take()
        {
            self.chosen_turn = turning.turns.get(option).copied();
            let member = turning.ask.chooser;
            self.room_picked(&turning.ask.key, turning.at, member, rng);
            self.chosen_turn = None;
            self.check_outcome();
            self.advance(rng);
            return;
        }
        if self.monster_answer(&ask, option, rng) || self.pull_answer(&ask, option) {
            self.advance(rng);
            return;
        }
        let member = ask.chooser;
        self.with_scripts(|script, game| script.chose(game, &ask.key, option, member, rng));
        self.check_outcome();
        self.advance(rng);
    }

    /// Takes a room picked on the map for the question on the table. Anything else is
    /// ignored.
    pub fn pick_haunt_room(&mut self, area: Area, pos: Pos, rng: &mut fastrand::Rng) {
        if !self
            .asking
            .as_ref()
            .is_some_and(|ask| ask.rooms.contains(&(area, pos)))
        {
            return;
        }
        let Some(ask) = self.asking.take() else {
            return;
        };
        self.attacking = None;
        if let Some(room) = ask.build.clone() {
            let choices = self.turn_choices(&room, (area, pos), rng);
            let name = room.replace('_', " ");
            if choices.len() > 1 {
                let turns = choices.iter().map(|&(turns, _)| turns).collect();
                let labels = choices.into_iter().map(|(_, label)| label).collect();
                self.turning = Some(Turning {
                    ask: ask.clone(),
                    at: (area, pos),
                    turns,
                });
                self.asks.push_front(Ask {
                    key: TURN_KEY.to_owned(),
                    prompt: format!("Which way round does the {name} go?"),
                    options: labels,
                    rooms: Vec::new(),
                    chooser: ask.chooser,
                    secret: false,
                    build: None,
                });
                self.advance(rng);
                return;
            }
        }
        if ask.key == LEAP {
            self.place_explorer(ask.chooser, (area, pos), rng);
            self.advance(rng);
            return;
        }
        if self.monster_picked(&ask, (area, pos), rng) {
            self.advance(rng);
            return;
        }
        let member = ask.chooser;
        self.room_picked(&ask.key, (area, pos), member, rng);
        self.check_outcome();
        self.advance(rng);
    }

    /// A room has been picked for the question with this key: one that the engine asked for
    /// is built, and the script hears of it either way.
    fn room_picked(&mut self, key: &str, at: (Area, Pos), member: usize, rng: &mut fastrand::Rng) {
        if let Some(room) = key.strip_prefix(PLACE_TILE) {
            self.build_room_at(room, at, rng);
        }
        self.with_scripts(|script, game| script.picked(game, key, at, member, rng));
    }
}
