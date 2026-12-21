//! The game content in `data.toml`, shared by the game and the tools.

use std::path::{Path, PathBuf};
use std::str::FromStr;

use serde::Deserialize;

#[derive(Debug, thiserror::Error)]
pub enum DataError {
    #[error("{}: {source}", path.display())]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("bad game data {}: {source}", path.display())]
    Parse {
        path: PathBuf,
        source: Box<toml::de::Error>,
    },
}

#[derive(Debug, Clone, Deserialize)]
pub struct GameData {
    pub rooms: Vec<Room>,
    pub things: Vec<Thing>,
    pub textures: Vec<Texture>,
}

/// A part of the house a room may appear in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Area {
    Grounds,
    GroundFloor,
    SecondFloor,
    Basement,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Room {
    pub id: String,
    pub name: String,
    pub areas: Vec<Area>,
    pub description: String,
    pub tags: Vec<String>,
    /// The id of the thing that defines the room.
    pub signature: String,
}

/// Where a thing goes and how it is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Placement {
    Floor,
    FloorDecal,
    Wall,
    WallDecal,
    Ceiling,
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

#[derive(Debug, Clone, Deserialize)]
pub struct Thing {
    pub id: String,
    pub name: String,
    pub description: String,
    pub tags: Vec<String>,
    pub placement: Placement,
    /// Sprite `[width, height]` in tiles.
    pub size: [u32; 2],
    /// Space reserved on the placement surface, in tiles.
    pub footprint: [u32; 2],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Surface {
    Floor,
    Wall,
}

/// A default floor or wall style.
#[derive(Debug, Clone, Deserialize)]
pub struct Texture {
    pub id: String,
    pub name: String,
    pub surface: Surface,
    pub description: String,
    pub tags: Vec<String>,
}

impl GameData {
    pub fn load(path: &Path) -> Result<Self, DataError> {
        let text = std::fs::read_to_string(path).map_err(|source| DataError::Io {
            path: path.to_owned(),
            source,
        })?;
        text.parse().map_err(|source| DataError::Parse {
            path: path.to_owned(),
            source: Box::new(source),
        })
    }
}

impl FromStr for GameData {
    type Err = toml::de::Error;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        toml::from_str(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_real_data_parses() -> Result<(), toml::de::Error> {
        let data: GameData = include_str!("../../../data.toml").parse()?;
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
}
