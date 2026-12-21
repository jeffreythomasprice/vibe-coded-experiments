//! A viewer for generated rooms: a loading screen, then one room at a time.

use std::f32::consts::TAU;

use data::GameData;
use glam::{Vec2, vec2};
use rooms::ROOM_SIZE;

use crate::gfx::{DrawList, FontId, SpriteTable, TILE, WHITE};
use crate::room_view::RoomView;

/// Space around the room, in world pixels.
const MARGIN: f32 = TILE;

const UI_LAYER: i32 = 100;

const GAME_DATA: &str = include_str!("../../../data.toml");

pub struct Demo {
    font: FontId,
    rng: fastrand::Rng,
    data: GameData,
    /// Index into `data.rooms` of the room type on show.
    current: usize,
    room: Option<RoomView>,
}

impl Demo {
    pub fn new(table: &mut SpriteTable, seed: u64) -> Result<Self, data::ParseError> {
        Ok(Self {
            font: table.resolve_font("gameboy"),
            rng: fastrand::Rng::with_seed(seed),
            data: GAME_DATA.parse()?,
            current: 0,
            room: None,
        })
    }

    /// The size of the area the demo draws in.
    pub fn size() -> Vec2 {
        Vec2::splat(ROOM_SIZE as f32 * TILE + 2.0 * MARGIN)
    }

    /// Shows a room of a random type; call once the sprites are there.
    pub fn shuffle(&mut self, table: &mut SpriteTable) {
        self.current = self.rng.usize(..self.data.rooms.len().max(1));
        self.regenerate(table);
    }

    /// Shows the room type `by` places further along the list.
    pub fn step(&mut self, table: &mut SpriteTable, by: isize) {
        let count = self.data.rooms.len().max(1) as isize;
        self.current = (self.current as isize + by).rem_euclid(count) as usize;
        self.regenerate(table);
    }

    /// Makes a new instance of the current room type.
    pub fn regenerate(&mut self, table: &mut SpriteTable) {
        // Still loading.
        if table.names_with_prefix("textures/").is_empty() {
            return;
        }
        let Some(room) = self.data.rooms.get(self.current) else {
            return;
        };
        match rooms::generate(&self.data, &room.id, &mut self.rng) {
            Ok(plan) => {
                tracing::debug!(room = %plan.room, doors = ?plan.doors, "generated");
                self.room = Some(RoomView::new(plan, table));
            }
            Err(error) => tracing::error!(%error, "cannot generate room"),
        }
    }

    /// `time` is in seconds.
    pub fn draw(&self, list: &mut DrawList, time: f32) {
        match &self.room {
            Some(room) => self.draw_room(list, room),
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

    fn draw_room(&self, list: &mut DrawList, room: &RoomView) {
        let origin = Vec2::splat(MARGIN);
        room.draw(list, origin);

        let plan = room.plan();
        let below = origin.y + ROOM_SIZE as f32 * TILE;
        // The font has no ampersand.
        let name = plan.name.replace('&', "and");
        let title = vec2(MARGIN, below + 6.0);
        list.text(self.font, &name, title, 3.0, WHITE, UI_LAYER);
        let help = format!("{}  R:random  arrows:type  space:again", plan.style);
        let help_pos = vec2(MARGIN, below + 36.0);
        list.text(self.font, &help, help_pos, 2.0, WHITE, UI_LAYER);
    }
}
