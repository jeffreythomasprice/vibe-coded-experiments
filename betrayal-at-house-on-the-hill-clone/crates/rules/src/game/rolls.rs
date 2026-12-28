//! Rolls that scripts and the engine ask for. Every one is a card with its chart and a Roll
//! button, so that the player sees the dice and presses for them; nothing is rolled behind
//! their back. What comes of the roll is told to [`super::HauntScript::rolled`], or to the
//! engine for keys that start with [`ENGINE`].

use cards::check_face;
use data::{Effect, Outcome, Stat};

use super::{Game, Origin, Source};

/// The start of the id of the script effect that carries a roll card's row back.
pub(super) const ROLLED: &str = "script_roll:";

/// The start of the key of a roll the engine itself asked for, not a script.
pub const ENGINE: &str = "engine:";

/// What is rolled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RollDice {
    /// The member's trait, with these extra dice (or fewer, if negative).
    Trait(Stat, i32),
    /// This many dice, whatever anyone's traits.
    Fixed(u32),
}

/// A roll to be put to a player: the card, and the chart of what each total comes to.
#[derive(Debug, Clone)]
pub struct RollCard {
    /// Told back to the script with the row.
    pub key: String,
    /// Whose player presses Roll, and whose trait is rolled.
    pub member: usize,
    pub title: String,
    /// What the roll is for.
    pub text: String,
    pub dice: RollDice,
    /// Not the roller's own roll (a monster's, say): their roll aids are not offered.
    pub aidless: bool,
    /// What each total comes to, from the highest `at_least` down, the last at 0.
    pub rows: Vec<(u32, String)>,
}

impl RollCard {
    pub fn new(
        key: impl Into<String>,
        member: usize,
        title: impl Into<String>,
        dice: RollDice,
    ) -> Self {
        Self {
            key: key.into(),
            member,
            title: title.into(),
            text: String::new(),
            dice,
            aidless: false,
            rows: Vec::new(),
        }
    }

    /// Makes it a roll the roller's own roll aids do not apply to.
    pub fn aidless(mut self) -> Self {
        self.aidless = true;
        self
    }

    /// Says what the roll is for.
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }

    /// Adds a row of the chart: a total of at least this much comes to this.
    pub fn row(mut self, at_least: u32, text: impl Into<String>) -> Self {
        self.rows.push((at_least, text.into()));
        self
    }

    /// A chart of two rows: this much or more is made, less is missed.
    pub fn pass(self, need: u32, made: &str, missed: &str) -> Self {
        self.row(need, made).row(0, missed)
    }

    /// A chart that gives the total itself, for rolls that are damage or a count: the
    /// script reads the total, not the row.
    pub fn total(self) -> Self {
        self.row(0, "")
    }
}

impl Game {
    /// Puts a roll to the player of `card.member` once what is open is done. The script
    /// hears of the row that came up by [`super::HauntScript::rolled`].
    pub fn roll_card(&mut self, card: RollCard) {
        let source = self.roll_source(card);
        self.queue.push_back(source);
    }

    /// As [`Self::roll_card`], but before anything else that is waiting.
    pub fn roll_card_first(&mut self, card: RollCard) {
        let source = self.roll_source(card);
        self.queue.push_front(source);
    }

    fn roll_source(&self, mut card: RollCard) -> Source {
        // A card for the dead is never put up, and what waits on its roll would wait for
        // good: someone alive rolls instead.
        if self.party.get(card.member).is_none_or(|each| each.dead) {
            card.member = self.villain_roller();
            card.aidless = true;
        }
        // Fixed dice rolled for the traitor are the game's, not theirs.
        if matches!(card.dice, RollDice::Fixed(_))
            && self.role(card.member) != crate::haunt::Role::Hero
        {
            card.aidless = true;
        }
        let RollCard {
            key,
            member,
            title,
            text,
            dice,
            aidless,
            mut rows,
        } = card;
        if rows.is_empty() {
            rows.push((0, String::new()));
        }
        let outcomes = rows
            .iter()
            .enumerate()
            .map(|(row, (at_least, text))| Outcome {
                at_least: *at_least,
                effects: vec![Effect::Script {
                    id: format!("{ROLLED}{row}:{key}"),
                }],
                text: (!text.is_empty()).then(|| text.clone()),
            })
            .collect();
        let mut face = match dice {
            RollDice::Trait(stat, extra) => {
                let mut face = check_face(&title, &text, stat, outcomes);
                let room = self
                    .room_of(member)
                    .map(|(area, pos)| self.room_name(area, pos));
                if extra != 0
                    && let Some(room) = room
                {
                    face.dice_modifiers.push((room, extra));
                }
                face
            }
            RollDice::Fixed(dice) => {
                let mut face = check_face(&title, &text, Stat::Might, outcomes);
                face.check = Vec::new();
                face.roll = Some(dice);
                face
            }
        };
        face.prompt = None;
        face.aidless = aidless;
        Source::Face {
            face: Box::new(face),
            member,
            origin: Origin::Other,
        }
    }

    /// The row of a roll card came up: the engine or a script is told.
    pub(super) fn script_rolled(&mut self, rest: &str, member: usize, rng: &mut fastrand::Rng) {
        let Some((row, key)) = rest.split_once(':') else {
            return;
        };
        let Ok(row) = row.parse::<usize>() else {
            return;
        };
        let total = self
            .card
            .as_ref()
            .and_then(|card| card.resolution.rolled())
            .map_or(0, |rolled| cards::dice::total(&rolled.faces));
        if let Some(engine) = key.strip_prefix(ENGINE) {
            self.engine_rolled(engine, row, total, member, rng);
        } else {
            self.with_scripts(|script, game| script.rolled(game, key, row, total, member, rng));
        }
        self.check_outcome();
    }

    /// Throws dice the game rolls for itself, such as a monster's moves, and shows them on
    /// screen, labelled, before anything is said of what they came to. Gives the dice.
    pub(super) fn throw_shown(
        &mut self,
        label: &str,
        dice: u32,
        rng: &mut fastrand::Rng,
    ) -> crate::roll::Roll {
        let thrown =
            crate::roll::Roll::throw(crate::roll::Kind::Fixed, crate::roll::Pool::new(dice), rng);
        self.events.push(super::Event::Shown {
            label: label.to_owned(),
            faces: thrown.faces().to_vec(),
        });
        thrown
    }

    /// A monster's moves, thrown for and shown.
    pub(crate) fn shown_moves(&mut self, label: &str, speed: u32, rng: &mut fastrand::Rng) -> u32 {
        let thrown = self.throw_shown(&format!("{label} moves"), speed, rng);
        crate::movement::monster_moves(thrown.total())
    }

    /// Whose player rolls for the monsters and for what the haunt itself does: the traitor,
    /// if there is one alive, and else whoever's turn it is.
    pub fn villain_roller(&self) -> usize {
        let alive = |member: usize| self.party.get(member).is_some_and(|each| !each.dead);
        self.traitor()
            .filter(|&traitor| alive(traitor))
            .or_else(|| alive(self.active).then_some(self.active))
            .or_else(|| (0..self.party.len()).find(|&member| alive(member)))
            .unwrap_or(self.active)
    }

    /// Says what came of a roll on the card it was rolled on, as well as on the status line.
    pub fn note_card(&mut self, text: impl Into<String>) {
        let text = text.into();
        if let Some(card) = &mut self.card {
            card.resolution.note(text.clone());
        }
        self.notice(text);
    }

    /// A roll the engine asked for has come out.
    fn engine_rolled(
        &mut self,
        key: &str,
        row: usize,
        total: u32,
        _member: usize,
        rng: &mut fastrand::Rng,
    ) {
        let mut parts = key.splitn(2, ':');
        let (kind, rest) = (
            parts.next().unwrap_or_default(),
            parts.next().unwrap_or_default(),
        );
        match kind {
            "stairs" => {
                if row != 0 {
                    self.walk = None;
                    self.note_card("They cannot manage the stairs");
                    self.end_turn_soon();
                    self.refresh_reach();
                }
            }
            "elevator" => {
                if let Ok(token) = rest.parse::<u32>() {
                    self.monster_elevator_rolled(token, total);
                }
            }
            "damage" => self.setup_damage_rolled(rest, total),
            "area" => self.area_rolled(rest, row),
            "moves" | "mesmerize" => self.monster_rolled(kind, rest, row, total),
            "leap" => self.leap_rolled(rest, row, rng),
            _ => tracing::warn!(key, "an engine roll nobody is waiting for"),
        }
    }

    /// A monster has rolled against a blast: it is beaten if the row that came up hurts.
    fn area_rolled(&mut self, rest: &str, row: usize) {
        let mut parts = rest.splitn(3, ':');
        let token = parts.next().and_then(|part| part.parse::<u32>().ok());
        let mask = parts.next().and_then(|part| part.parse::<u32>().ok());
        let source = parts
            .next()
            .filter(|source| *source != "-")
            .map(str::to_owned);
        let (Some(token), Some(mask)) = (token, mask) else {
            return;
        };
        if mask & (1 << row.min(31)) != 0 {
            self.defeat_monster(token, None, source, 1);
        }
    }

    /// The dice of a haunt's setup damage have been rolled for the member.
    fn setup_damage_rolled(&mut self, rest: &str, total: u32) {
        let mut parts = rest.splitn(2, ':');
        let member = parts.next().and_then(|member| member.parse::<usize>().ok());
        let kind = match parts.next() {
            Some("mental") => data::DamageKind::Mental,
            _ => data::DamageKind::Physical,
        };
        if let Some(member) = member {
            self.damage(member, kind, total);
        }
    }

    /// They are clear of the room at once; with a choice of ways they may go further.
    fn leap_clear(&mut self, member: usize, at: (data::Area, house::Pos), rng: &mut fastrand::Rng) {
        let open: Vec<(data::Area, house::Pos)> = self
            .rooms_beside(at, false)
            .into_iter()
            .filter(|&room| !self.is_closed(room))
            .collect();
        let Some(&first) = open.first() else {
            return;
        };
        self.place_explorer(member, first, rng);
        if open.len() > 1 {
            self.ask_room(
                member,
                super::LEAP,
                "Which room do you leap into?",
                open,
                Vec::new(),
            );
        }
    }

    /// Someone in a room that is falling in has rolled to leap clear of it. The room closes
    /// once the last of them has.
    fn leap_rolled(&mut self, rest: &str, row: usize, rng: &mut fastrand::Rng) {
        let mut parts = rest.splitn(6, ':');
        let member = parts.next().and_then(|part| part.parse::<usize>().ok());
        let last = parts.next() == Some("1");
        let at = parse_place(&mut parts);
        let what = parts.next().unwrap_or_default().to_owned();
        let (Some(member), Some(at)) = (member, at) else {
            return;
        };
        if row == 0 && !self.party[member].dead && self.room_of(member) == Some(at) {
            self.leap_clear(member, at, rng);
        }
        if last {
            self.close_room(at, &what);
        }
    }
}

/// A place in a key: its area's name and its two numbers.
pub fn place_key(at: (data::Area, house::Pos)) -> String {
    let area = match at.0 {
        data::Area::Basement => "basement",
        data::Area::GroundFloor => "ground",
        data::Area::SecondFloor => "second",
    };
    format!("{area}:{}:{}", at.1.x, at.1.y)
}

/// The place that [`place_key`] made, taken from the next three parts.
pub fn parse_place<'a>(
    parts: &mut impl Iterator<Item = &'a str>,
) -> Option<(data::Area, house::Pos)> {
    let area = match parts.next()? {
        "basement" => data::Area::Basement,
        "ground" => data::Area::GroundFloor,
        "second" => data::Area::SecondFloor,
        _ => return None,
    };
    let x = parts.next()?.parse().ok()?;
    let y = parts.next()?.parse().ok()?;
    Some((area, house::Pos { x, y }))
}

/// Whether the face is a roll card put up by [`Game::roll_card`].
pub(super) fn is_roll_card(face: &cards::Face) -> bool {
    face.outcomes.iter().any(|outcome| {
        outcome
            .effects
            .iter()
            .any(|effect| matches!(effect, Effect::Script { id } if id.starts_with(ROLLED)))
    })
}
