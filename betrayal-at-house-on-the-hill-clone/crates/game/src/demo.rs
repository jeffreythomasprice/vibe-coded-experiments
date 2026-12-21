//! Shows off the graphics system: a loading screen, then a room of random sprites.

use std::f32::consts::TAU;

use glam::{Vec2, vec2};

use crate::gfx::{DrawList, FontId, Sprite, SpriteId, SpriteTable, TILE, WHITE};

const COLS: u32 = 14;
const ROWS: u32 = 10;
const THINGS: usize = 30;
/// Space around the room, in world pixels.
const MARGIN: f32 = TILE;

const FLOOR_LAYER: i32 = 0;
const THING_LAYER: i32 = 1;
const UI_LAYER: i32 = 2;

struct Thing {
    id: SpriteId,
    col: u32,
    row: u32,
    size: Vec2,
}

struct Room {
    floor: SpriteId,
    things: Vec<Thing>,
}

pub struct Demo {
    font: FontId,
    rng: fastrand::Rng,
    room: Option<Room>,
}

/// Picks non-overlapping grid places for up to `THINGS` of the sprites.
fn furnish(table: &mut SpriteTable, rng: &mut fastrand::Rng) -> Vec<Thing> {
    let mut names = table.names_with_prefix("things/");
    rng.shuffle(&mut names);
    let mut occupied = [[false; COLS as usize]; ROWS as usize];
    let mut things = Vec::new();
    for name in names {
        if things.len() == THINGS {
            break;
        }
        let id = table.resolve(&name);
        let Some(info) = table.get(id) else {
            continue;
        };
        let cols = (info.size.x / TILE).ceil() as u32;
        let rows = (info.size.y / TILE).ceil() as u32;
        if cols > COLS || rows > ROWS {
            continue;
        }
        let free = |&(col, row): &(u32, u32)| {
            (row..row + rows).all(|y| (col..col + cols).all(|x| !occupied[y as usize][x as usize]))
        };
        let places: Vec<(u32, u32)> = (0..=ROWS - rows)
            .flat_map(|row| (0..=COLS - cols).map(move |col| (col, row)))
            .filter(free)
            .collect();
        let Some(&(col, row)) = places.get(rng.usize(..places.len().max(1))) else {
            continue;
        };
        for y in row..row + rows {
            for x in col..col + cols {
                occupied[y as usize][x as usize] = true;
            }
        }
        things.push(Thing {
            id,
            col,
            row,
            size: info.size,
        });
    }
    things
}

impl Demo {
    pub fn new(table: &mut SpriteTable, seed: u64) -> Self {
        Self {
            font: table.resolve_font("gameboy"),
            rng: fastrand::Rng::with_seed(seed),
            room: None,
        }
    }

    /// The size of the area the demo draws in.
    pub fn size() -> Vec2 {
        vec2(COLS as f32, ROWS as f32) * TILE + Vec2::splat(2.0 * MARGIN)
    }

    /// Makes a new room from the loaded sprites; call once they are there.
    pub fn shuffle(&mut self, table: &mut SpriteTable) {
        let textures = table.names_with_prefix("textures/");
        if textures.is_empty() {
            return;
        }
        let floor = table.resolve(&textures[self.rng.usize(..textures.len())]);
        self.room = Some(Room {
            floor,
            things: furnish(table, &mut self.rng),
        });
    }

    /// `time` is in seconds.
    pub fn draw(&self, list: &mut DrawList, time: f32) {
        match &self.room {
            Some(room) => self.draw_room(list, room, time),
            None => self.draw_loading(list, time),
        }
    }

    fn draw_loading(&self, list: &mut DrawList, time: f32) {
        const DOTS: u32 = 8;
        let center = Self::size() / 2.0;
        let lead = (time * 1.2).fract() * DOTS as f32;
        for dot in 0..DOTS {
            let angle = dot as f32 / DOTS as f32 * TAU;
            let age = (lead - dot as f32).rem_euclid(DOTS as f32) / DOTS as f32;
            let alpha = (255.0 * (1.0 - age)) as u8;
            let pos = center + Vec2::from_angle(angle) * 60.0 - Vec2::splat(10.0);
            list.rect(pos, Vec2::splat(20.0), [220, 220, 200, alpha], UI_LAYER);
        }
        let text_pos = center + vec2(-84.0, 100.0);
        list.text(self.font, "LOADING...", text_pos, 3.0, WHITE, UI_LAYER);
    }

    fn draw_room(&self, list: &mut DrawList, room: &Room, time: f32) {
        let origin = Vec2::splat(MARGIN);
        // Dimmed, so the things stand out.
        for row in 0..ROWS {
            for col in 0..COLS {
                let mut tile = Sprite::at_tile(room.floor, col, row);
                tile.pos += origin;
                tile.tint = [140, 140, 140, 255];
                tile.layer = FLOOR_LAYER;
                list.sprite(tile);
            }
        }

        for (index, thing) in room.things.iter().enumerate() {
            let mut sprite = Sprite::at_tile(thing.id, thing.col, thing.row);
            sprite.pos += origin;
            sprite.layer = THING_LAYER;
            // The first two show off arbitrary transforms.
            if index < 2 {
                sprite.origin = Vec2::splat(0.5);
                sprite.pos += thing.size / 2.0;
                if index == 0 {
                    sprite.rotation = time;
                } else {
                    sprite.scale = Vec2::splat(1.0 + 0.25 * (time * 3.0).sin());
                }
            }
            list.sprite(sprite);
        }

        let far = origin + vec2(COLS as f32, ROWS as f32) * TILE;
        let corners = [origin, vec2(far.x, origin.y), far, vec2(origin.x, far.y)];
        for (i, &from) in corners.iter().enumerate() {
            let to = corners[(i + 1) % corners.len()];
            list.line(from, to, 6.0, [200, 170, 90, 255], UI_LAYER);
        }

        let caption = vec2(MARGIN, far.y + 20.0);
        list.text(self.font, "R: RESHUFFLE", caption, 3.0, WHITE, UI_LAYER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::test_bundle;

    #[test]
    fn places_things_without_overlap() {
        let mut table = SpriteTable::default();
        let names: Vec<String> = (0..12).map(|i| format!("things/{i:02}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        table.install(&test_bundle(&names));
        let things = furnish(&mut table, &mut fastrand::Rng::with_seed(1));
        assert_eq!(things.len(), names.len());
        for (i, a) in things.iter().enumerate() {
            assert!(a.col < COLS && a.row < ROWS);
            for b in &things[i + 1..] {
                assert!((a.col, a.row) != (b.col, b.row));
            }
        }
    }
}
