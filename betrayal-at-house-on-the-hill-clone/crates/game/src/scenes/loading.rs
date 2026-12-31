//! Shown while the main bundle downloads, if the title was left first.

use std::f32::consts::TAU;

use glam::{Vec2, vec2};

use crate::gfx::{DrawList, FontId, WHITE};
use crate::scene::{Ctx, Scene, Transition};
use crate::ui::{UI_LAYER, ui_scale};

pub(crate) struct Loading {
    font: FontId,
    /// Once loaded, the game that was kept is brought back, if it can be.
    resuming: bool,
}

impl Loading {
    pub fn new(font: FontId) -> Self {
        Self {
            font,
            resuming: false,
        }
    }

    /// Waiting for the sprites to bring back the game that was kept.
    pub fn resuming(font: FontId) -> Self {
        Self {
            font,
            resuming: true,
        }
    }

    /// The game that was kept, or, if it cannot be brought back, the title with the reason.
    fn resume(ctx: &mut Ctx) -> Transition {
        match super::game::resume(ctx) {
            Ok(Some(map)) => Transition::Replace(Box::new(map)),
            Ok(None) => Transition::Replace(super::select(ctx)),
            Err(error) => {
                tracing::warn!(%error, "the saved game was dropped");
                crate::saves::forget();
                Transition::Replace(Box::new(super::title::Title::with_notice(
                    ctx,
                    error.to_string(),
                )))
            }
        }
    }
}

impl Scene for Loading {
    fn name(&self) -> &'static str {
        "loading"
    }

    fn update(&mut self, ctx: &mut Ctx, _dt: f32, _viewport: Vec2) -> Transition {
        if ctx.main_ready && self.resuming {
            Self::resume(ctx)
        } else if ctx.main_ready {
            Transition::Replace(super::select(ctx))
        } else {
            Transition::None
        }
    }

    fn draw(&self, _world: &mut DrawList, ui: &mut DrawList, viewport: Vec2, time: f32) {
        const DOTS: u32 = 8;
        let center = (viewport / (2.0 * ui_scale(viewport))).round();
        let lead = (time * 1.2).fract() * DOTS as f32;
        for dot in 0..DOTS {
            let angle = dot as f32 / DOTS as f32 * TAU;
            let age = (lead - dot as f32).rem_euclid(DOTS as f32) / DOTS as f32;
            let alpha = (255.0 * (1.0 - age)) as u8;
            let pos = center + Vec2::from_angle(angle) * 60.0 - Vec2::splat(10.0);
            ui.rect(pos, Vec2::splat(20.0), [220, 220, 200, alpha], UI_LAYER);
        }
        let text_pos = center + vec2(-84.0, 100.0);
        ui.text(self.font, "LOADING...", text_pos, 3.0, WHITE, UI_LAYER);
    }
}
