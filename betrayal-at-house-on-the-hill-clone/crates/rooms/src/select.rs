//! Matching textures and things to a room by their tags.

use data::{Fill, GameData, Layout, Placement, Room, Surface, Thing};

use crate::GenError;

fn shares_tag(a: &[String], b: &[String]) -> bool {
    a.iter().any(|tag| b.contains(tag))
}

/// Picks one of the room's overrides, or else a texture that shares a tag with it.
pub(crate) fn texture(
    data: &GameData,
    room: &Room,
    surface: Surface,
    rng: &mut fastrand::Rng,
) -> Result<String, GenError> {
    let overrides = match surface {
        Surface::Floor => &room.floor,
        Surface::Wall => &room.wall,
        Surface::Fill => &Vec::new(),
    };
    let candidates: Vec<&String> = if overrides.is_empty() {
        data.textures
            .iter()
            .filter(|t| t.surface == surface && shares_tag(&t.tags, &room.tags))
            .map(|t| &t.id)
            .collect()
    } else {
        overrides.iter().collect()
    };
    rng.choice(candidates)
        .cloned()
        .ok_or_else(|| GenError::NoTexture {
            room: room.id.clone(),
            surface,
        })
}

/// The layout's fill, checked to exist.
pub(crate) fn fill(data: &GameData, room: &Room) -> Result<Option<Fill>, GenError> {
    let fill = match &room.layout {
        Layout::Hallway { fill, .. } | Layout::Maze { fill, .. } => fill,
        Layout::Open { .. } | Layout::Grid { .. } => return Ok(None),
    };
    match fill {
        Fill::Texture(id) if !data.textures.iter().any(|t| &t.id == id) => Err(unknown(room, id)),
        _ => Ok(Some(fill.clone())),
    }
}

pub(crate) fn thing<'a>(data: &'a GameData, room: &Room, id: &str) -> Result<&'a Thing, GenError> {
    data.things
        .iter()
        .find(|thing| thing.id == id)
        .ok_or_else(|| unknown(room, id))
}

/// The things that may be scattered in the room. Signature things are left out: each
/// belongs to its own room, and appears there once unless its layout asks for more.
pub(crate) fn pool<'a>(data: &'a GameData, room: &Room, placement: Placement) -> Vec<&'a Thing> {
    data.things
        .iter()
        .filter(|thing| thing.placement == placement && shares_tag(&thing.tags, &room.tags))
        .filter(|thing| !data.rooms.iter().any(|r| r.signature == thing.id))
        .collect()
}

fn unknown(room: &Room, id: &str) -> GenError {
    GenError::UnknownId {
        room: room.id.clone(),
        id: id.to_owned(),
    }
}
