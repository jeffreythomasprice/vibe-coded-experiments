//! The first screen: the name of the game in horror-movie letters, and a click to go on.

use glam::{Vec2, vec2};

use crate::gfx::{DrawList, FontId};
use crate::map::Key;
use crate::scene::{Ctx, Scene, Transition};
use crate::ui::widgets;
use crate::ui::{UI_LAYER, ui_scale};

/// One line each.
const LOGO: [&str; 3] = ["BETRAYAL", "AT HOUSE", "ON THE HILL"];
const PROMPT: &str = "CLICK TO CONTINUE";
const EDITION: &str = "2nd Edition";
/// The edition line is drawn in the interface font, baked at 8 px.
const EDITION_SCALE: f32 = 3.0;
const EDITION_HEIGHT: f32 = 8.0 * EDITION_SCALE;
/// Space between the logo and the edition line, and between that and the prompt.
const EDITION_GAP: f32 = 16.0;
const PROMPT_GAP: f32 = 40.0;

/// The size the logo's font is baked at, which is the height of a line at scale 1.
pub(crate) const LOGO_PX: f32 = 64.0;
/// The widest the logo gets, in how much of the window it spans.
const LOGO_SPAN: f32 = 0.8;
const MAX_SCALE: f32 = 2.0;
const BACKGROUND: [u8; 4] = [8, 5, 8, 255];
const GLOW: [u8; 3] = [140, 10, 10];

pub(crate) struct Title {
    logo: FontId,
    prompt: FontId,
}

impl Title {
    pub fn new(ctx: &mut Ctx) -> Self {
        Self {
            logo: ctx.table.resolve_font("horror"),
            prompt: ctx.font,
        }
    }

    /// On to choosing who plays, or to waiting for the sprites if they are not here yet.
    fn leave(ctx: &mut Ctx) -> Transition {
        if ctx.main_ready {
            Transition::Replace(super::select(ctx))
        } else {
            Transition::Replace(Box::new(super::loading::Loading::new(ctx.font)))
        }
    }
}

/// A line in the horror font with a glow of blood behind it; `lit` is how bright the
/// letters are, out of 255.
pub(crate) fn horror_line(
    ui: &mut DrawList,
    font: FontId,
    text: &str,
    top_middle: Vec2,
    scale: f32,
    lit: u8,
) {
    for (offset, alpha) in [(vec2(0.0, 6.0), 90), (vec2(0.0, 3.0), 160)] {
        let color = [GLOW[0], GLOW[1], GLOW[2], alpha];
        let at = top_middle + offset * scale;
        widgets::text_centered(ui, font, text, at, scale, color, UI_LAYER);
    }
    let color = [235, 225, 205, lit];
    widgets::text_centered(ui, font, text, top_middle, scale, color, UI_LAYER);
}

/// The light of the logo as a failing bulb has it: steady, with the odd dip.
fn flicker(time: f32) -> f32 {
    if (time * 23.0).sin() * (time * 7.3).sin() > 0.93 {
        0.55
    } else {
        1.0
    }
}

impl Scene for Title {
    fn name(&self) -> &'static str {
        "title"
    }

    fn click(&mut self, ctx: &mut Ctx, _viewport: Vec2) -> Transition {
        Self::leave(ctx)
    }

    fn key(
        &mut self,
        ctx: &mut Ctx,
        key: Key,
        pressed: bool,
        repeat: bool,
        _viewport: Vec2,
    ) -> Transition {
        if pressed && !repeat && key == Key::EndTurn {
            Self::leave(ctx)
        } else {
            Transition::None
        }
    }

    fn draw(&self, _world: &mut DrawList, ui: &mut DrawList, viewport: Vec2, time: f32) {
        let window = viewport / ui_scale(viewport);
        ui.rect(Vec2::ZERO, window, BACKGROUND, UI_LAYER);

        let widest = LOGO
            .iter()
            .map(|line| ui.text_width(self.logo, line, 1.0))
            .fold(0.0, f32::max);
        if widest <= 0.0 {
            // The font is not here yet.
            return;
        }
        let scale = (window.x * LOGO_SPAN / widest).min(MAX_SCALE);
        let line = LOGO_PX * scale;
        let extra = EDITION_GAP + EDITION_HEIGHT + PROMPT_GAP;
        let top = (window.y * 0.5 - line * LOGO.len() as f32 * 0.6 - extra * 0.5).round();
        let lit = (255.0 * flicker(time)) as u8;
        for (index, text) in LOGO.iter().enumerate() {
            let y = top + index as f32 * line;
            let middle = (window.x / 2.0).round();
            horror_line(ui, self.logo, text, vec2(middle, y), scale, lit);
        }

        let logo_bottom = top + line * LOGO.len() as f32;
        widgets::text_centered(
            ui,
            self.prompt,
            EDITION,
            vec2(
                (window.x / 2.0).round(),
                (logo_bottom + EDITION_GAP).round(),
            ),
            EDITION_SCALE,
            [235, 225, 205, lit],
            UI_LAYER,
        );

        let pulse = 0.5 + 0.5 * (time * 2.5).sin();
        let alpha = (110.0 + 145.0 * pulse) as u8;
        let y = (logo_bottom + EDITION_GAP + EDITION_HEIGHT + PROMPT_GAP).round();
        widgets::text_centered(
            ui,
            self.prompt,
            PROMPT,
            vec2((window.x / 2.0).round(), y),
            2.0,
            [200, 190, 170, alpha],
            UI_LAYER,
        );
    }
}
