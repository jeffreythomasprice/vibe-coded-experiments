//! A demo of building the house: a loading screen, picking characters, then the map.

use std::f32::consts::TAU;

use data::GameData;
use glam::{Vec2, vec2};

use crate::gfx::{Camera, DrawList, FontId, SpriteTable, WHITE};
use crate::map::{Key, Map};
use crate::map_view::Screen;
use crate::select::CharacterSelect;
use crate::ui::{UI_LAYER, ui_scale};

const GAME_DATA: &str = include_str!("../../../data.toml");

/// What is on screen.
enum Phase {
    Loading,
    Selecting(CharacterSelect),
    Playing(Box<Map>),
}

pub struct Demo {
    font: FontId,
    rng: fastrand::Rng,
    data: GameData,
    phase: Phase,
}

impl Demo {
    pub fn new(table: &mut SpriteTable, seed: u64) -> Result<Self, data::ParseError> {
        Ok(Self {
            font: table.resolve_font("gameboy"),
            rng: fastrand::Rng::with_seed(seed),
            data: GAME_DATA.parse()?,
            phase: Phase::Loading,
        })
    }

    /// Asks who is playing; call once the sprites are there.
    pub fn start(&mut self, table: &mut SpriteTable) {
        self.phase = Phase::Selecting(CharacterSelect::new(&self.data, table, self.font));
    }

    /// Skips picking characters and goes straight into haunt `number` with this many
    /// players, for trying it out.
    pub fn start_haunt(&mut self, table: &mut SpriteTable, number: u32, players: usize) {
        // Every other one, so that no two share a color.
        let chosen: Vec<usize> = (0..players.clamp(1, 6)).map(|i| i * 2).collect();
        match Map::new(
            &self.data,
            table,
            self.font,
            &chosen,
            today(),
            &mut self.rng,
        ) {
            Ok(mut map) => {
                map.debug_haunt(number, table, &mut self.rng);
                self.phase = Phase::Playing(Box::new(map));
            }
            Err(error) => tracing::error!(%error, "cannot start the map"),
        }
    }

    fn map(&mut self) -> Option<&mut Map> {
        match &mut self.phase {
            Phase::Playing(map) => Some(map),
            Phase::Loading | Phase::Selecting(_) => None,
        }
    }

    pub fn update(&mut self, dt: f32, viewport: Vec2, table: &mut SpriteTable) {
        if let Phase::Playing(map) = &mut self.phase {
            map.update(dt, viewport, &mut self.rng);
            map.step_reveal(table, viewport, &mut self.rng);
        }
    }

    pub fn cursor_moved(&mut self, to: Option<Vec2>, viewport: Vec2) {
        match &mut self.phase {
            Phase::Loading => {}
            Phase::Selecting(select) => select.cursor_moved(to),
            Phase::Playing(map) => map.cursor_moved(to, viewport),
        }
    }

    /// The left button was pressed.
    pub fn click(&mut self, table: &mut SpriteTable, viewport: Vec2) {
        match &mut self.phase {
            Phase::Loading => {}
            Phase::Selecting(select) => {
                let Some(chosen) = select.click(viewport) else {
                    return;
                };
                match Map::new(
                    &self.data,
                    table,
                    self.font,
                    &chosen,
                    today(),
                    &mut self.rng,
                ) {
                    Ok(map) => self.phase = Phase::Playing(Box::new(map)),
                    Err(error) => tracing::error!(%error, "cannot start the map"),
                }
            }
            Phase::Playing(map) => {
                if let Err(error) = map.click(table, &mut self.rng, viewport) {
                    tracing::error!(%error, "cannot handle the click");
                }
            }
        }
    }

    /// The left button was released.
    pub fn release(&mut self) {
        if let Some(map) = self.map() {
            map.release();
        }
    }

    /// The right button was pressed or released.
    pub fn set_dragging(&mut self, dragging: bool, viewport: Vec2) {
        if let Some(map) = self.map() {
            map.set_dragging(dragging, viewport);
        }
    }

    pub fn wheel(&mut self, notches: f32, viewport: Vec2) {
        if let Some(map) = self.map() {
            map.wheel(notches, viewport);
        }
    }

    pub fn key(&mut self, key: Key, pressed: bool, repeat: bool, viewport: Vec2) {
        if let Phase::Playing(map) = &mut self.phase {
            map.key(key, pressed, repeat, viewport, &mut self.rng);
        }
    }

    pub fn release_all(&mut self) {
        if let Some(map) = self.map() {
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
        let world = match &self.phase {
            Phase::Playing(map) => map.camera(),
            Phase::Loading | Phase::Selecting(_) => ui,
        };
        (world, ui)
    }

    /// `time` is in seconds.
    pub fn draw(&self, world: &mut DrawList, ui: &mut DrawList, viewport: Vec2, time: f32) {
        match &self.phase {
            Phase::Loading => self.draw_loading(ui, viewport, time),
            Phase::Selecting(select) => select.draw(ui, viewport),
            Phase::Playing(map) => map.draw(world, ui, &Screen::new(map.camera(), viewport)),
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

/// The day of the year it is, which decides who goes first.
#[cfg(target_arch = "wasm32")]
fn today() -> u32 {
    let now = js_sys::Date::new_0();
    rules::turns::day_of_year(now.get_month() + 1, now.get_date()).unwrap_or(1)
}

/// Off the web there is no clock to ask.
#[cfg(not(target_arch = "wasm32"))]
fn today() -> u32 {
    1
}
