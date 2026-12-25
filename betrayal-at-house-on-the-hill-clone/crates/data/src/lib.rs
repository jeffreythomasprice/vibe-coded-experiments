//! The game content in `data.toml`, shared by the game and the tools.
//!
//! The types are generated from `schemas/data.schema.json`, so change their shape there.
//! This module adds loading, the checks a schema cannot express, and helpers.

use std::path::{Path, PathBuf};
use std::str::FromStr;

mod generated {
    include!(concat!(env!("OUT_DIR"), "/data.rs"));
}
pub use generated::*;

mod cards;
mod haunts;
pub mod pairs;
pub use haunts::MonsterArt;
mod pose;
pub use cards::all_effects;
pub use pose::{Action, Facing, Frame, Pose};

#[derive(Debug, thiserror::Error)]
pub enum DataError {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("bad game data {}: {source}", path.display())]
    Parse { path: PathBuf, source: ParseError },
}

/// Why some text is not game data.
#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error(transparent)]
    Toml(Box<toml::de::Error>),
    #[error(transparent)]
    Invalid(#[from] Invalid),
}

/// Data of the right shape with impossible values.
#[derive(Debug, thiserror::Error)]
pub enum Invalid {
    #[error("{room}: a room has 1 to 4 doors, each on a side of its own")]
    Doors { room: String },
    #[error("{room}: {problem}")]
    Room { room: String, problem: String },
    #[error("there is no starting room for the {}", .0.title())]
    NoStart(Area),
    #[error("{room}: things must have min <= max, not [{min}, {max}]")]
    Things { room: String, min: u32, max: u32 },
    #[error("stats: {name} must be a [min, max], not [{min}, {max}]")]
    StatBounds {
        name: &'static str,
        min: u32,
        max: u32,
    },
    #[error("stats: the highest values of {0} tracks may be below the lowest")]
    StatOrder(&'static str),
    #[error("stats: a track needs at least 2 values, not {0}")]
    StatLength(u32),
    #[error(
        "character {character}: {stat} track must not decrease, and start on one of its values"
    )]
    Track {
        character: String,
        stat: &'static str,
    },
    #[error(
        "character {character}: their pair must be another character of the same color, whose pair is them"
    )]
    Pair { character: String },
    #[error("card {card}: {problem}")]
    Card { card: String, problem: &'static str },
    #[error("haunts: {0}")]
    Haunts(String),
}

impl Fill {
    /// The id of the texture to fill with, or `None` for inner walls.
    pub fn texture(&self) -> Option<&str> {
        Some(self.as_str()).filter(|&name| name != "wall")
    }
}

impl Layout {
    /// The name used in `data.toml`.
    pub fn style(&self) -> &'static str {
        match self {
            Self::Open { .. } => "open",
            Self::Grid { .. } => "grid",
            Self::Hallway { .. } => "hallway",
            Self::Maze { .. } => "maze",
        }
    }

    /// The number of loose floor things, if the room says.
    fn things(&self) -> Option<ThingRange> {
        match self {
            Self::Open { things }
            | Self::Grid { things, .. }
            | Self::Hallway { things, .. }
            | Self::Maze { things, .. } => *things,
        }
    }
}

impl Area {
    /// The name shown to players.
    pub fn title(self) -> &'static str {
        match self {
            Self::GroundFloor => "Ground Floor",
            Self::SecondFloor => "Second Floor",
            Self::Basement => "Basement",
        }
    }
}

impl Placement {
    /// The name used in `data.toml`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Floor => "floor",
            Self::FloorDecal => "floor_decal",
            Self::Wall => "wall",
            Self::WallDecal => "wall_decal",
            Self::Ceiling => "ceiling",
        }
    }
}

impl GameData {
    pub fn load(path: &Path) -> Result<Self, DataError> {
        let text = std::fs::read_to_string(path).map_err(|source| DataError::Io {
            path: path.to_owned(),
            source,
        })?;
        text.parse().map_err(|source| DataError::Parse {
            path: path.to_owned(),
            source,
        })
    }

    /// Checks what deserializing does not.
    fn validate(&self) -> Result<(), Invalid> {
        let stats = &self.stats;
        if stats.length < 2 {
            return Err(Invalid::StatLength(stats.length));
        }
        for (name, range) in [
            ("good", &stats.good),
            ("average", &stats.average),
            ("poor", &stats.poor),
        ] {
            for &Bounds([min, max]) in [&range.lowest, &range.highest] {
                if min > max {
                    return Err(Invalid::StatBounds { name, min, max });
                }
            }
            if range.highest.0[0] < range.lowest.0[1] {
                return Err(Invalid::StatOrder(name));
            }
        }
        for character in &self.characters {
            let paired = self
                .characters
                .iter()
                .find(|other| other.id == character.pair)
                .is_some_and(|other| {
                    other.id != character.id
                        && other.pair == character.id
                        && other.color == character.color
                });
            if !paired {
                let character = character.id.clone();
                return Err(Invalid::Pair { character });
            }
            let s = &character.stats;
            for (stat, track) in [
                ("might", &s.might),
                ("speed", &s.speed),
                ("sanity", &s.sanity),
                ("knowledge", &s.knowledge),
            ] {
                if let StatTrack::FixedTrack(FixedTrack { track, start }) = track
                    && (!track.is_sorted() || *start as usize >= track.len())
                {
                    let character = character.id.clone();
                    return Err(Invalid::Track { character, stat });
                }
            }
        }
        for room in &self.rooms {
            let mut sides = room.doors.clone();
            sides.sort_by_key(|&side| side as u8);
            sides.dedup();
            if sides.len() != room.doors.len() || !(1..=4).contains(&sides.len()) {
                let room = room.id.clone();
                return Err(Invalid::Doors { room });
            }
            if let Some(ThingRange([min, max])) = room.layout.things()
                && min > max
            {
                let room = room.id.clone();
                return Err(Invalid::Things { room, min, max });
            }
        }
        self.validate_rooms()?;
        self.validate_cards()?;
        self.validate_haunts()
    }

    /// Checks how the rooms refer to each other, and the starting layout.
    fn validate_rooms(&self) -> Result<(), Invalid> {
        let known = |id: &str| self.rooms.iter().any(|room| room.id == id);
        let bad = |room: &Room, problem: String| Invalid::Room {
            room: room.id.clone(),
            problem,
        };
        let mut starts: Vec<(Area, [i32; 2])> = Vec::new();
        for room in &self.rooms {
            if let Some(stairs) = &room.stairs {
                if !known(&stairs.to) {
                    return Err(bad(
                        room,
                        format!("stairs lead to unknown room {}", stairs.to),
                    ));
                }
                if !self.things.iter().any(|thing| thing.id == stairs.thing) {
                    return Err(bad(room, format!("unknown stairs thing {}", stairs.thing)));
                }
            }
            for rule in &room.rules {
                if let Some(other) = &rule.requires
                    && !known(other)
                {
                    return Err(bad(room, format!("a rule needs unknown room {other}")));
                }
                if let Err(problem) = self.validate_fixture(rule) {
                    return Err(bad(room, format!("a rule is wrong: {problem}")));
                }
            }
            if let Some(side) = room.front_door
                && (room.start != Some([0, 0]) || !room.doors.contains(&side))
            {
                return Err(bad(
                    room,
                    "the front door is on a door of the room at [0, 0]".to_owned(),
                ));
            }
            if let Some(at) = room.start {
                let [area] = room.areas[..] else {
                    return Err(bad(room, "a starting room is on one board".to_owned()));
                };
                if starts.contains(&(area, at)) {
                    return Err(bad(room, format!("another room starts at {at:?}")));
                }
                starts.push((area, at));
            }
        }
        for area in [Area::Basement, Area::GroundFloor, Area::SecondFloor] {
            if !starts
                .iter()
                .any(|&(other, at)| other == area && at == [0, 0])
            {
                return Err(Invalid::NoStart(area));
            }
        }
        Ok(())
    }
}

impl FromStr for GameData {
    type Err = ParseError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let data: Self =
            toml::from_str(text).map_err(|source| ParseError::Toml(Box::new(source)))?;
        data.validate()?;
        Ok(data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn real() -> Result<GameData, ParseError> {
        include_str!("../../../data.toml").parse()
    }

    #[test]
    fn the_real_data_parses() -> Result<(), ParseError> {
        let data = real()?;
        assert!(!data.rooms.is_empty());
        assert!(!data.textures.is_empty());
        for room in &data.rooms {
            assert!(
                data.things.iter().any(|thing| thing.id == room.signature),
                "{} has an unknown signature",
                room.id
            );
        }
        Ok(())
    }

    #[test]
    fn printed_tracks_start_on_values_summing_to_fifteen() -> Result<(), ParseError> {
        for character in &real()?.characters {
            let s = &character.stats;
            let start = |track: &StatTrack| match track {
                StatTrack::FixedTrack(f) => f.track.get(f.start as usize).copied(),
                StatTrack::Quality(_) => None,
            };
            let values: Option<Vec<u32>> = [&s.might, &s.speed, &s.sanity, &s.knowledge]
                .into_iter()
                .map(start)
                .collect();
            let total = values.map(|v| v.iter().sum::<u32>());
            assert_eq!(total, Some(15), "{}", character.id);
        }
        Ok(())
    }

    #[test]
    fn every_color_is_worn_by_exactly_two() -> Result<(), ParseError> {
        let data = real()?;
        for character in &data.characters {
            let worn = data
                .characters
                .iter()
                .filter(|other| other.color == character.color)
                .count();
            assert_eq!(worn, 2, "{}", character.id);
        }
        Ok(())
    }

    #[test]
    fn characters_can_be_drawn() -> Result<(), ParseError> {
        let data = real()?;
        for (i, character) in data.characters.iter().enumerate() {
            let id = &character.id;
            // Ids go into file names, where `-` separates the parts.
            assert!(
                !id.is_empty() && id.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
                "{id}: bad id"
            );
            assert!(
                data.characters[..i].iter().all(|other| &other.id != id),
                "{id} is used twice"
            );
            let appearance = character.appearance.to_lowercase();
            for color in ["pink", "purple", "magenta", "violet"] {
                assert!(!appearance.contains(color), "{id}: {color} is cut out");
            }
        }
        Ok(())
    }

    #[test]
    fn icons_have_file_names_of_their_own() -> Result<(), ParseError> {
        let data = real()?;
        for (i, icon) in data.icons.iter().enumerate() {
            let id = &icon.id;
            assert!(
                !id.is_empty() && id.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
                "{id}: bad id"
            );
            // Things and icons share the folder of raw sheets.
            assert!(
                data.icons[..i].iter().all(|other| &other.id != id)
                    && data.things.iter().all(|thing| &thing.id != id),
                "{id} is used twice"
            );
        }
        Ok(())
    }

    #[test]
    fn both_decks_have_cards_and_every_card_has_a_picture() -> Result<(), ParseError> {
        let data = real()?;
        // Haunts add the pictures of their own tokens and items.
        let icons = data.all_icons();
        assert!(icons.len() > data.icons.len() + data.cards.len() + data.tokens.len());
        // A raw sheet holds things and icons alike, so no id may be both.
        for icon in &icons {
            assert!(
                data.things.iter().all(|thing| thing.id != icon.id),
                "{} is a thing and an icon",
                icon.id
            );
        }
        for (i, card) in data.cards.iter().enumerate() {
            let id = card.id();
            assert!(
                !id.is_empty() && id.chars().all(|c| c.is_ascii_lowercase() || c == '_'),
                "{i} {id}: bad id"
            );
        }
        Ok(())
    }

    #[test]
    fn every_token_says_what_it_is_and_figures_have_art() -> Result<(), ParseError> {
        let data = real()?;
        let art = data.monster_art();
        for token in data.every_token() {
            assert!(token.text.is_some(), "{} has no text", token.id);
            if token.shown == TokenShown::Figure {
                assert!(
                    art.iter().any(|art| art.id == token.art_id()),
                    "{}",
                    token.id
                );
            }
        }
        Ok(())
    }

    #[test]
    fn rooms_only_name_what_exists() -> Result<(), ParseError> {
        let data = real()?;
        let texture = |id: &str, surfaces: &[Surface]| {
            data.textures
                .iter()
                .any(|t| t.id == id && surfaces.contains(&t.surface))
        };
        for room in &data.rooms {
            for (surface, overrides) in [(Surface::Floor, &room.floor), (Surface::Wall, &room.wall)]
            {
                for id in overrides {
                    assert!(texture(id, &[surface]), "{}: no texture {id}", room.id);
                }
                let tagged = data.textures.iter().any(|t| {
                    t.surface == surface && t.tags.iter().any(|tag| room.tags.contains(tag))
                });
                assert!(
                    tagged || !overrides.is_empty(),
                    "{}: no {surface:?} texture",
                    room.id
                );
            }
            let fill = match &room.layout {
                Layout::Open { .. } => None,
                Layout::Grid { pitch, motif, .. } => {
                    assert!(pitch.iter().all(|&p| p > 0), "{}: zero pitch", room.id);
                    assert!(!motif.is_empty(), "{}: empty motif", room.id);
                    for id in motif.iter().flat_map(|entry| &entry.things) {
                        assert!(
                            data.things
                                .iter()
                                .any(|t| &t.id == id && t.placement == Placement::Floor),
                            "{}: no floor thing {id}",
                            room.id
                        );
                    }
                    None
                }
                Layout::Hallway { widths, fill, .. } => {
                    assert!(room.doors.len() >= 2, "{}: hallways need 2 doors", room.id);
                    assert!(!widths.is_empty(), "{}: no widths", room.id);
                    Some(fill)
                }
                Layout::Maze { fill, .. } => Some(fill),
            };
            if let Some(id) = fill.and_then(Fill::texture) {
                assert!(
                    texture(id, &[Surface::Fill, Surface::Wall]),
                    "{}: no fill {id}",
                    room.id
                );
            }
        }
        Ok(())
    }

    #[test]
    fn rooms_that_refer_to_each_other_must_exist() {
        let text = include_str!("../../../data.toml");
        let bad = [
            text.replace("to = \"upper_landing\"", "to = \"nowhere\""),
            text.replace("requires = \"ballroom\"", "requires = \"nowhere\""),
            text.replace("start = [0, -2]", "start = [0, -1]"),
            // Stairs made of something that does not exist.
            text.replace(
                "front_door = \"south\"",
                "front_door = \"south\"\nstairs = { thing = \"nothing\", to = \"foyer\" }",
            ),
        ];
        for text in bad {
            assert!(text.parse::<GameData>().is_err());
        }
        assert!(text.parse::<GameData>().is_ok());
    }

    #[test]
    fn every_board_has_a_landing_and_every_room_is_on_one() -> Result<(), ParseError> {
        let data = real()?;
        for area in [Area::Basement, Area::GroundFloor, Area::SecondFloor] {
            let starts = data
                .rooms
                .iter()
                .filter(|room| room.start == Some([0, 0]) && room.areas == [area]);
            assert_eq!(starts.count(), 1, "{area:?}");
        }
        assert!(data.rooms.iter().all(|room| !room.areas.is_empty()));
        Ok(())
    }
}
