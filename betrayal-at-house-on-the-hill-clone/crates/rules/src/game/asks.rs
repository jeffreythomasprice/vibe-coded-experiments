//! Questions a haunt puts to a player: a choice of answers shown as buttons, or a room to
//! pick on the map. They wait their turn and nothing else goes on meanwhile.

use data::Area;
use house::Pos;

use super::{Attacking, Choice, Game};

/// Who the question is about or for, and how it is answered.
#[derive(Debug, Clone, PartialEq, Eq)]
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
}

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
        });
    }

    /// Makes the last question asked one that only its chooser may see.
    pub fn ask_in_secret(&mut self) {
        if let Some(ask) = self.asks.back_mut() {
            ask.secret = true;
        }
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
        if self.monster_picked(&ask, (area, pos), rng) {
            self.advance(rng);
            return;
        }
        let member = ask.chooser;
        self.with_scripts(|script, game| {
            script.picked(game, &ask.key, (area, pos), member, rng);
        });
        self.check_outcome();
        self.advance(rng);
    }
}
