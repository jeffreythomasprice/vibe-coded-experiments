//! Scenario files. The types are generated from `schemas/scenario.schema.json`, so change
//! their shape there. This module adds loading and the checks a schema cannot express.

use std::path::{Path, PathBuf};

use data::{GameData, HauntDef};

mod generated {
    include!(concat!(env!("OUT_DIR"), "/scenario.rs"));
}
pub use generated::*;

/// The most who can play.
const MAX_PLAYERS: usize = 6;

#[derive(Debug, thiserror::Error)]
pub enum ScenarioError {
    #[error("cannot read {}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("bad scenario: {0}")]
    Parse(Box<toml::de::Error>),
    #[error("a scenario needs a haunt number or a player count")]
    Nothing,
    #[error(transparent)]
    Play(#[from] crate::play::PlayError),
    #[error("{MIN} to {MAX_PLAYERS} can play, not {0}", MIN = rules::turns::MIN_PLAYERS)]
    Players(usize),
    #[error("{field}: there is no {what} `{id}`")]
    Unknown {
        field: &'static str,
        what: &'static str,
        id: String,
    },
    #[error("characters: `{0}` is named twice")]
    Twice(String),
    #[error("haunt.revealer: `{0}` is not one of the characters named")]
    Revealer(String),
    #[error("haunt.number: the chart has no haunt {0}; give `omen` and `room`")]
    Chart(u32),
    #[error("characters: {character}'s {stat} track has no {value}; it has {track:?}")]
    Stat {
        character: String,
        stat: &'static str,
        value: u32,
        track: Vec<u32>,
    },
    #[error("{field}: the {room} does not fit in the house")]
    NoFit { field: &'static str, room: String },
    #[error("characters: the card `{0}` cannot be had: someone holds it or it is gone")]
    CardTaken(String),
    #[error("cannot start the game: {0}")]
    Game(#[from] rules::game::GameError),
}

/// What a haunt number stands for on the chart.
pub(crate) struct Start {
    pub omen: String,
    pub room: String,
}

impl Scenario {
    pub fn parse(text: &str) -> Result<Self, ScenarioError> {
        toml::from_str(text).map_err(|error| ScenarioError::Parse(Box::new(error)))
    }

    pub fn load(path: &Path) -> Result<Self, ScenarioError> {
        let text = std::fs::read_to_string(path).map_err(|source| ScenarioError::Io {
            path: path.to_owned(),
            source,
        })?;
        Self::parse(&text)
    }

    /// A scenario that says no more than the haunt, if any, and how many play.
    pub fn quick(haunt: Option<u32>, players: u32) -> Result<Self, ScenarioError> {
        let mut text = format!("players = {players}\n");
        if let Some(number) = haunt {
            text.push_str(&format!("[haunt]\nnumber = {number}\n"));
        }
        Self::parse(&text)
    }

    /// The seeds the scenario asks for.
    pub fn seed_range(&self) -> std::ops::Range<u64> {
        let first = self.seed.unwrap_or(1);
        first..first.saturating_add(u64::from(self.seeds.unwrap_or(1).max(1)))
    }

    /// How many play.
    pub(crate) fn player_count(&self) -> Result<usize, ScenarioError> {
        if self.haunt.is_none() && self.players.is_none() && self.characters.is_empty() {
            return Err(ScenarioError::Nothing);
        }
        let count = match self.players {
            Some(players) => (players as usize).max(self.characters.len()),
            None if self.characters.is_empty() => rules::turns::MIN_PLAYERS,
            None => self.characters.len().max(rules::turns::MIN_PLAYERS),
        };
        if !(rules::turns::MIN_PLAYERS..=MAX_PLAYERS).contains(&count) {
            return Err(ScenarioError::Players(count));
        }
        Ok(count)
    }

    pub(crate) fn haunt_def<'a>(&self, data: &'a GameData) -> Option<&'a HauntDef> {
        data.haunt_def(self.haunt.as_ref()?.number)
    }

    /// The omen and room of the haunt, from the scenario or else the chart.
    pub(crate) fn start(&self, data: &GameData) -> Result<Option<Start>, ScenarioError> {
        let Some(haunt) = &self.haunt else {
            return Ok(None);
        };
        let chart = &data.haunt_chart;
        let cell = chart.cells.iter().enumerate().find_map(|(row, cells)| {
            let column = cells.iter().position(|&cell| cell == haunt.number)?;
            Some((chart.omens.get(column)?, chart.rooms.get(row)?))
        });
        let omen = haunt.omen.as_ref().or(cell.map(|cell| cell.0));
        let room = haunt.room.as_ref().or(cell.map(|cell| cell.1));
        match (omen, room) {
            (Some(omen), Some(room)) => Ok(Some(Start {
                omen: omen.clone(),
                room: room.clone(),
            })),
            _ => Err(ScenarioError::Chart(haunt.number)),
        }
    }

    /// Checks that everything named is in the game data.
    pub fn validate(&self, data: &GameData) -> Result<(), ScenarioError> {
        self.player_count()?;
        let unknown = |field, what, id: &str| ScenarioError::Unknown {
            field,
            what,
            id: id.to_owned(),
        };
        let room = |field, id: &str| {
            let known = data.rooms.iter().any(|room| room.id == id);
            known
                .then_some(())
                .ok_or_else(|| unknown(field, "room", id))
        };
        if let Some(haunt) = &self.haunt
            && data.haunt(haunt.number).is_none()
        {
            return Err(unknown("haunt.number", "haunt", &haunt.number.to_string()));
        }
        let def = self.haunt_def(data);

        for id in &self.rooms {
            room("rooms", id)?;
        }
        for token in &self.tokens {
            room("tokens.room", &token.room)?;
            // The haunts' own tokens are among the game's.
            if data.token(&token.token).is_none() {
                return Err(unknown("tokens.token", "token", &token.token));
            }
        }

        let mut named: Vec<&str> = Vec::new();
        for character in &self.characters {
            let id = character.id.as_str();
            if !data.characters.iter().any(|each| each.id == id) {
                return Err(unknown("characters.id", "character", id));
            }
            if named.contains(&id) {
                return Err(ScenarioError::Twice(id.to_owned()));
            }
            named.push(id);
            if let Some(at) = &character.at {
                room("characters.at", at)?;
            }
            for item in &character.items {
                let card = data
                    .card(item)
                    .is_some_and(|card| cards::Item::from_card(card).is_some());
                let of_haunt = def.is_some_and(|def| def.items.iter().any(|each| each.id == *item));
                if !card && !of_haunt {
                    return Err(unknown("characters.items", "item", item));
                }
            }
        }

        let Some(haunt) = &self.haunt else {
            return Ok(());
        };
        if let Some(revealer) = &haunt.revealer
            && !named.contains(&revealer.as_str())
        {
            return Err(ScenarioError::Revealer(revealer.clone()));
        }
        if let Some(start) = self.start(data)? {
            room("haunt.room", &start.room)?;
            if data.card(&start.omen).is_none() {
                return Err(unknown("haunt.omen", "card", &start.omen));
            }
        }
        for id in haunt.counters.keys() {
            if !def.is_some_and(|def| def.counters.iter().any(|each| each.id == *id)) {
                return Err(unknown("haunt.counters", "counter of this haunt", id));
            }
        }
        for monster in &haunt.monsters {
            room("haunt.monsters.room", &monster.room)?;
            if !def.is_some_and(|def| def.monsters.iter().any(|each| each.id == monster.id)) {
                return Err(unknown(
                    "haunt.monsters.id",
                    "monster of this haunt",
                    &monster.id,
                ));
            }
        }
        Ok(())
    }
}
