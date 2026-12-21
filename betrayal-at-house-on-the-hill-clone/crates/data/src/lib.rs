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

/// The most doors a room can have: one per side.
pub const MAX_DOORS: u32 = 4;

/// How many doors a room may have. Written as `2` or `[min, max]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(try_from = "RawDoorCount")]
pub struct DoorCount {
    pub min: u32,
    pub max: u32,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawDoorCount {
    Exactly(u32),
    Between([u32; 2]),
}

#[derive(Debug, thiserror::Error)]
#[error("doors must be within 1..={MAX_DOORS} with min <= max, not [{min}, {max}]")]
pub struct DoorCountError {
    min: u32,
    max: u32,
}

impl TryFrom<RawDoorCount> for DoorCount {
    type Error = DoorCountError;

    fn try_from(raw: RawDoorCount) -> Result<Self, Self::Error> {
        let (min, max) = match raw {
            RawDoorCount::Exactly(n) => (n, n),
            RawDoorCount::Between([min, max]) => (min, max),
        };
        if min < 1 || min > max || max > MAX_DOORS {
            return Err(DoorCountError { min, max });
        }
        Ok(Self { min, max })
    }
}

/// What covers the parts of a room that are neither floor nor outer wall.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "String")]
pub enum Fill {
    /// Inner walls, in the room's own wall texture. Written as `"wall"`.
    Wall,
    /// The id of a `fill` or `wall` texture.
    Texture(String),
}

impl From<String> for Fill {
    fn from(name: String) -> Self {
        if name == "wall" {
            Self::Wall
        } else {
            Self::Texture(name)
        }
    }
}

/// One entry of a grid motif.
#[derive(Debug, Clone, Deserialize)]
pub struct MotifEntry {
    /// Offset in tiles from the motif's top left.
    pub at: [u32; 2],
    /// Ids of things, one of which is picked.
    pub things: Vec<String>,
}

/// How a room's interior is laid out. `things` is the `[min, max]` number of loose floor
/// things, with a default per style.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "style", rename_all = "snake_case", deny_unknown_fields)]
pub enum Layout {
    /// All floor, with things scattered about.
    Open { things: Option<[u32; 2]> },
    /// All floor, with a motif repeated on a lattice.
    Grid {
        /// Distance between the motifs' origins, in tiles.
        pitch: [u32; 2],
        motif: Vec<MotifEntry>,
        things: Option<[u32; 2]>,
    },
    /// Straight paths between the doors.
    Hallway {
        /// Widths to pick from, in tiles.
        widths: Vec<u32>,
        fill: Fill,
        things: Option<[u32; 2]>,
    },
    /// Narrow winding paths.
    Maze {
        fill: Fill,
        /// Walls knocked out after the maze is carved, to make loops.
        loops: u32,
        things: Option<[u32; 2]>,
    },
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
    pub doors: DoorCount,
    pub layout: Layout,
    /// Floor texture ids to use instead of picking by tag.
    #[serde(default)]
    pub floor: Vec<String>,
    /// Wall texture ids to use instead of picking by tag.
    #[serde(default)]
    pub wall: Vec<String>,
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
    /// An area that cannot be walked on, such as a chasm or water.
    Fill,
}

/// A default floor, wall or fill style.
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

    fn real() -> Result<GameData, toml::de::Error> {
        include_str!("../../../data.toml").parse()
    }

    #[test]
    fn the_real_data_parses() -> Result<(), toml::de::Error> {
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
    fn rooms_only_name_what_exists() -> Result<(), toml::de::Error> {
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
            match &room.layout {
                Layout::Open { .. } => {}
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
                }
                Layout::Hallway { widths, fill, .. } => {
                    assert!(room.doors.min >= 2, "{}: hallways need 2 doors", room.id);
                    assert!(!widths.is_empty(), "{}: no widths", room.id);
                    assert!(
                        widths.iter().all(|w| [2, 4, 6].contains(w)),
                        "{}: widths must be 2, 4 or 6",
                        room.id
                    );
                    if let Fill::Texture(id) = fill {
                        assert!(
                            texture(id, &[Surface::Fill, Surface::Wall]),
                            "{}: no fill {id}",
                            room.id
                        );
                    }
                }
                Layout::Maze { fill, .. } => {
                    if let Fill::Texture(id) = fill {
                        assert!(
                            texture(id, &[Surface::Fill, Surface::Wall]),
                            "{}: no fill {id}",
                            room.id
                        );
                    }
                }
            }
        }
        Ok(())
    }

    #[test]
    fn door_counts() -> Result<(), toml::de::Error> {
        #[derive(Debug, Deserialize)]
        struct Holder {
            doors: DoorCount,
        }
        let parse = |text: &str| toml::from_str::<Holder>(text).map(|h| h.doors);
        assert_eq!(parse("doors = 2")?, DoorCount { min: 2, max: 2 });
        assert_eq!(parse("doors = [1, 3]")?, DoorCount { min: 1, max: 3 });
        for bad in ["doors = 0", "doors = 5", "doors = [3, 2]"] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        Ok(())
    }
}
