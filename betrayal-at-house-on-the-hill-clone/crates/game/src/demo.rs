//! A demo of building the house: a loading screen, then the map.

use std::f32::consts::TAU;

use data::GameData;
use glam::{Vec2, vec2};

use crate::gfx::{Camera, DrawList, FontId, SpriteTable, WHITE};
use crate::map::{Key, Map};
use crate::map_view::{Screen, ui_scale};

const UI_LAYER: i32 = 100;

const GAME_DATA: &str = include_str!("../../../data.toml");

pub struct Demo {
    font: FontId,
    rng: fastrand::Rng,
    data: GameData,
    /// Missing while loading.
    map: Option<Map>,
}

impl Demo {
    pub fn new(table: &mut SpriteTable, seed: u64) -> Result<Self, data::ParseError> {
        Ok(Self {
            font: table.resolve_font("gameboy"),
            rng: fastrand::Rng::with_seed(seed),
            data: GAME_DATA.parse()?,
            map: None,
        })
    }

    /// Builds the starting map; call once the sprites are there.
    pub fn start(&mut self, table: &mut SpriteTable) {
        match Map::new(&self.data, table, self.font, &mut self.rng) {
            Ok(map) => self.map = Some(map),
            Err(error) => tracing::error!(%error, "cannot start the map"),
        }
    }

    pub fn update(&mut self, dt: f32, viewport: Vec2) {
        if let Some(map) = &mut self.map {
            map.update(dt, viewport);
        }
    }

    pub fn cursor_moved(&mut self, to: Option<Vec2>, viewport: Vec2) {
        if let Some(map) = &mut self.map {
            map.cursor_moved(to, viewport);
        }
    }

    /// The left button was pressed.
    pub fn click(&mut self, table: &mut SpriteTable, viewport: Vec2) {
        if let Some(map) = &mut self.map
            && let Err(error) = map.click(&self.data, table, &mut self.rng, viewport)
        {
            tracing::error!(%error, "cannot handle the click");
        }
    }

    /// The right button was pressed or released.
    pub fn set_dragging(&mut self, dragging: bool) {
        if let Some(map) = &mut self.map {
            map.set_dragging(dragging);
        }
    }

    pub fn wheel(&mut self, notches: f32, viewport: Vec2) {
        if let Some(map) = &mut self.map {
            map.wheel(notches, viewport);
        }
    }

    pub fn key(&mut self, key: Key, pressed: bool, repeat: bool, viewport: Vec2) {
        if let Some(map) = &mut self.map {
            map.key(key, pressed, repeat, viewport);
        }
    }

    pub fn release_all(&mut self) {
        if let Some(map) = &mut self.map {
            map.release_all();
        }
    }

    /// The cameras for the two lists of [`Self::draw`].
    pub fn cameras(&self, viewport: Vec2) -> (Camera, Camera) {
        let scale = ui_scale(viewport);
        let ui = Camera {
            center: viewport / (2.0 * scale),
            zoom: scale,
        };
        let world = self.map.as_ref().map_or(ui, Map::camera);
        (world, ui)
    }

    /// `time` is in seconds.
    pub fn draw(&self, world: &mut DrawList, ui: &mut DrawList, viewport: Vec2, time: f32) {
        match &self.map {
            Some(map) => map.draw(world, ui, &Screen::new(map.camera(), viewport)),
            None => self.draw_loading(ui, viewport, time),
        }
    }

    fn draw_loading(&self, list: &mut DrawList, viewport: Vec2, time: f32) {
        const DOTS: u32 = 8;
        let center = (viewport / (2.0 * ui_scale(viewport))).round();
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
}
