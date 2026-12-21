//! The game content in `data.toml`, shared by the game and the tools.
//!
//! The types are generated from `schemas/data.schema.json`, so change their shape there.
//! This module adds loading, the checks a schema cannot express, and helpers.

use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::str::FromStr;

mod generated {
    include!(concat!(env!("OUT_DIR"), "/data.rs"));
}
pub use generated::*;

mod cards;
mod pose;
pub use pose::{Action, Facing, Frame, Pose};

/// The most doors a room can have: one per side.
pub const MAX_DOORS: u32 = 4;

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
    #[error("{room}: doors must be within 1..={MAX_DOORS} with min <= max, not [{min}, {max}]")]
    Doors { room: String, min: u32, max: u32 },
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
    #[error("card {card}: {problem}")]
    Card { card: String, problem: &'static str },
}

impl DoorCount {
    /// How many doors a room may have.
    pub fn range(self) -> RangeInclusive<u32> {
        match self {
            Self::Exactly(n) => n..=n,
            Self::Between([min, max]) => min..=max,
        }
    }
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
            Self::Grounds => "Grounds",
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
        for room in &self.rooms {
            let (min, max) = room.doors.range().into_inner();
            if min < 1 || min > max || max > MAX_DOORS {
                let room = room.id.clone();
                return Err(Invalid::Doors { room, min, max });
            }
            if let Some(ThingRange([min, max])) = room.layout.things()
                && min > max
            {
                let room = room.id.clone();
                return Err(Invalid::Things { room, min, max });
            }
        }
        self.validate_cards()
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
        assert_eq!(data.all_icons().len(), data.icons.len() + data.cards.len());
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
                    assert!(
                        *room.doors.range().start() >= 2,
                        "{}: hallways need 2 doors",
                        room.id
                    );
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
    fn door_counts() -> Result<(), ParseError> {
        let parse = |doors: &str| {
            format!(
                "characters = []\nthings = []\ntextures = []\nicons = []\ncards = []\n[[rooms]]\nid = \"a\"\nname = \"A\"\n\
                 areas = []\ncard = \"event\"\ndescription = \"\"\ntags = []\nsignature = \"\"\n\
                 doors = {doors}\nlayout = {{ style = \"open\" }}\n[stats]\nlength = 8\n\
                 good = {{ lowest = [2, 3], highest = [7, 8] }}\n\
                 average = {{ lowest = [2, 3], highest = [5, 6] }}\n\
                 poor = {{ lowest = [1, 2], highest = [4, 5] }}\n"
            )
            .parse::<GameData>()
            .map(|data| {
                data.rooms
                    .iter()
                    .map(|r| r.doors.range().into_inner())
                    .collect::<Vec<_>>()
            })
        };
        assert_eq!(parse("2")?, [(2, 2)]);
        assert_eq!(parse("[1, 3]")?, [(1, 3)]);
        for bad in ["0", "5", "[3, 2]"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        Ok(())
    }
}
