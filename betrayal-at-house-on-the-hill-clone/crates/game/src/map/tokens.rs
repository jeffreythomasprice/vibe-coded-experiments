//! Where on screen the tokens, item piles and monsters' numbers show. Effects are marked
//! on a room's walls, objects stand on its floor (`rules::game::Game::objects_in`) and
//! figures walk about it.

use std::collections::{BTreeSet, HashMap};

use ::rules::game::{Lasting, MonsterToken, Standing};
use camera::Rect;
use data::{Area, Fixture, TokenShown};
use glam::{Vec2, vec2};
use house::Pos;

use super::{Map, Spot};
use crate::gfx::TILE;
use crate::layout::Layout;
use crate::ui::{layout, ui_scale};

/// How much of a wall cell a marker fills, so it never reaches the next cell.
const MARKER_SHARE: f32 = 0.8;

/// The least width of a marker in UI units, so that it can still be made out from far off.
const MARKER_LEAST: f32 = 10.0;

/// The wall cells (column, row) that markers go on, in order: the corners, which are
/// always bare wall, then the side walls out from them, clear of the doors.
const MARKER_CELLS: [(u32, u32); 12] = {
    let last = rooms::ROOM_SIZE - 1;
    [
        (0, 0),
        (last, 0),
        (0, last),
        (last, last),
        (0, 1),
        (last, 1),
        (0, last - 1),
        (last, last - 1),
        (0, 2),
        (last, 2),
        (0, last - 2),
        (last, last - 2),
    ]
};

/// A picture on a room's walls, for something that is in it.
pub(crate) struct Marker<'a> {
    pub at: (Area, Pos),
    /// The id of the token it stands for, if it is one.
    pub token: Option<&'a str>,
    /// What a card left there with no token, or what can be done with the token.
    pub fixture: Option<&'a Lasting<Fixture>>,
    /// The id of its picture.
    pub picture: Option<&'a str>,
    /// How many of the token are there.
    pub count: usize,
    pub rect: Rect,
}

/// Something standing on a room's floor, and the cell it is on in UI units.
pub(crate) struct Stood {
    pub at: (Area, Pos),
    pub standing: Standing,
    pub rect: Rect,
}

/// Where a monster's number goes.
pub(crate) struct Tag<'a> {
    pub monster: &'a MonsterToken,
    /// Its figure, if it is drawn with one. Otherwise the tag is all there is of it.
    pub spot: Option<Spot>,
    /// The middle of the tag, or for a figure the top of its head, in UI units.
    pub at: Vec2,
    /// How large the tag is for a monster with no figure.
    pub size: Vec2,
}

impl Map {
    /// A world point in UI units.
    pub(crate) fn world_to_ui(&self, world: Vec2, viewport: Vec2) -> Vec2 {
        self.camera().world_to_screen(world, viewport) / ui_scale(viewport)
    }

    /// The markers on the walls of the rooms: one for each kind of token that is not on the
    /// floor or walking, and one for each thing a card left that is no token.
    pub(crate) fn wall_markers(&self, viewport: Vec2) -> Vec<Marker<'_>> {
        let board = Layout::new(&self.game.house);
        let cell = TILE * self.camera().zoom / ui_scale(viewport);
        let size = (cell * MARKER_SHARE).max(MARKER_LEAST);
        let margin = cell * (1.0 - MARKER_SHARE) / 2.0;
        // Against the outer edge of its cell, so that a marker too big for the cell grows
        // into the room.
        let along = |place: u32, start: f32| match place {
            0 => start + margin,
            last if last == rooms::ROOM_SIZE - 1 => start + cell - margin - size,
            _ => start + (cell - size) / 2.0,
        };
        let rooms: BTreeSet<(Area, Pos)> = self
            .game
            .tokens
            .keys()
            .chain(self.game.fixtures.keys())
            .copied()
            .collect();
        let mut markers = Vec::new();
        for at in rooms {
            let Some(origin) = board.column(at.0).map(|column| column.origin(at.1)) else {
                continue;
            };
            let fixtures = self.game.fixtures.get(&at);
            let mut here: Vec<Marker<'_>> = Vec::new();
            let blank = Marker {
                at,
                token: None,
                fixture: None,
                picture: None,
                count: 1,
                rect: layout::rect(Vec2::ZERO, Vec2::ZERO),
            };
            for id in self.game.tokens.get(&at).into_iter().flatten() {
                if self.game.token_shown(id) != TokenShown::Wall {
                    continue;
                }
                match here.iter_mut().find(|each| each.token == Some(id.as_str())) {
                    Some(each) => each.count += 1,
                    None => here.push(Marker {
                        token: Some(id),
                        fixture: self.token_fixture(at, id),
                        picture: Some(id),
                        ..blank
                    }),
                }
            }
            let loose = fixtures
                .into_iter()
                .flatten()
                .filter(|fixture| !fixture.printed && fixture.token.is_none());
            here.extend(loose.map(|fixture| Marker {
                fixture: Some(fixture),
                picture: fixture.icon.as_deref(),
                ..blank
            }));
            for (i, mut marker) in here.into_iter().enumerate() {
                let (col, row) = MARKER_CELLS[i % MARKER_CELLS.len()];
                let start =
                    self.world_to_ui(origin + vec2(col as f32, row as f32) * TILE, viewport);
                let min = vec2(along(col, start.x), along(row, start.y));
                marker.rect = layout::rect(min, Vec2::splat(size));
                markers.push(marker);
            }
        }
        markers
    }

    /// What can be done with a token in a room, if anything.
    pub(crate) fn token_fixture(&self, at: (Area, Pos), id: &str) -> Option<&Lasting<Fixture>> {
        let fixtures = self.game.fixtures.get(&at)?;
        fixtures
            .iter()
            .find(|fixture| fixture.token.as_deref() == Some(id))
    }

    /// Everything standing on a floor, with the cell it is on.
    pub(crate) fn stood(&self, viewport: Vec2) -> Vec<Stood> {
        let board = Layout::new(&self.game.house);
        let mut stood = Vec::new();
        for each in self.game.house.boards() {
            for (pos, _) in each.rooms() {
                let at = (each.area(), pos);
                for standing in self.game.objects_in(at) {
                    let cell = standing.cell;
                    let Some(origin) = board.column(at.0).map(|column| column.origin(at.1)) else {
                        continue;
                    };
                    let min = origin + vec2(cell.col as f32, cell.row as f32) * TILE;
                    let rect = Rect {
                        min: self.world_to_ui(min, viewport),
                        max: self.world_to_ui(min + Vec2::splat(TILE), viewport),
                    };
                    stood.push(Stood { at, standing, rect });
                }
            }
        }
        stood
    }

    /// The id of the picture of something standing on a floor.
    pub(crate) fn object_picture(standing: &Standing) -> &str {
        match &standing.object {
            ::rules::game::Object::Token(id) => id,
            ::rules::game::Object::Pile => "item_pile_token",
        }
    }

    /// Whether a monster is drawn as a figure rather than as a numbered marker. It may
    /// share the look of another haunt's monster just by having the same id.
    fn has_figure(&self, monster: &MonsterToken) -> bool {
        if monster.twin_of.is_some() {
            return true;
        }
        self.art_of(monster).is_some_and(|art| {
            let defs = self.game.data.haunt_defs.iter();
            defs.flat_map(|def| &def.monsters)
                .any(|each| each.appearance.is_some() && each.art_id() == art)
        })
    }

    /// Where the number of each living monster goes. Those with no figure are side by side
    /// in their rooms.
    pub(crate) fn monster_tags(&self, viewport: Vec2) -> Vec<Tag<'_>> {
        let board = Layout::new(&self.game.house);
        let cell = TILE * self.camera().zoom / ui_scale(viewport);
        let size = Vec2::splat(cell * 0.8).clamp(Vec2::splat(10.0), Vec2::splat(40.0));
        let mut crowd: HashMap<(Area, Pos), u32> = HashMap::new();
        let mut tags = Vec::new();
        for monster in &self.game.monsters {
            if monster.monster.dead || self.game.monster_unmarked(monster.monster.token) {
                continue;
            }
            let spot = monster
                .mob
                .as_ref()
                .filter(|_| self.has_figure(monster))
                .and_then(|mob| Spot::of(&board, mob));
            let world = match &spot {
                Some(spot) => spot.at + vec2(TILE / 2.0, 0.0),
                None => {
                    let (area, pos) = monster.at;
                    let Some(origin) = board.column(area).map(|column| column.origin(pos)) else {
                        continue;
                    };
                    let slot = crowd.entry(monster.at).or_default();
                    let place = vec2(2.5 + *slot as f32, 2.5);
                    *slot += 1;
                    origin + place * TILE
                }
            };
            let at = self.world_to_ui(world, viewport);
            tags.push(Tag {
                monster,
                spot,
                at,
                size,
            });
        }
        tags
    }
}
