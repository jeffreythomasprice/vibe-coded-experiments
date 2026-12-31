//! The first screen: the name of the game in horror-movie letters, and a click to go on.

use glam::{Vec2, vec2};

use crate::gfx::{DrawList, FontId, SpriteTable};
use crate::map::Key;
use crate::options_view::{OptionsControl, OptionsLayout};
use crate::scene::{Ctx, Scene, Transition};
use crate::ui::widgets::{self, Style};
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
    /// Why the game that was kept is gone, until it has been read.
    notice: Option<String>,
    cursor: Option<Vec2>,
}

impl Title {
    pub fn new(ctx: &mut Ctx) -> Self {
        Self {
            logo: ctx.table.resolve_font("horror"),
            prompt: ctx.font,
            notice: None,
            cursor: None,
        }
    }

    /// A title that first says why the game that was kept could not be brought back.
    pub fn with_notice(ctx: &mut Ctx, reason: String) -> Self {
        let mut title = Self::new(ctx);
        title.notice = Some(format!(
            "Your saved game could not be brought back. {reason} A new game will start."
        ));
        title
    }

    /// The box that says why a saved game is gone, if it is up.
    fn notice_box(&self, table: &SpriteTable, viewport: Vec2) -> Option<OptionsLayout> {
        let text = self.notice.as_deref()?;
        Some(OptionsLayout::new(
            "Save lost",
            Some(text),
            &[(OptionsControl::Close, "OK", Style::Go)],
            table,
            self.prompt,
            viewport,
        ))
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

impl Scene for Title {
    fn name(&self) -> &'static str {
        "title"
    }

    fn cursor_moved(&mut self, to: Option<Vec2>, _viewport: Vec2) {
        self.cursor = to;
    }

    fn click(&mut self, ctx: &mut Ctx, viewport: Vec2) -> Transition {
        if let Some(modal) = self.notice_box(ctx.table, viewport) {
            let at = self.cursor.map(|at| at / ui_scale(viewport));
            if at.is_some_and(|at| modal.control_at(at).is_some()) {
                self.notice = None;
            }
            return Transition::None;
        }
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
        if self.notice.is_some() {
            // The box is put away with Space or Enter, and nothing else gets through.
            if pressed && !repeat && matches!(key, Key::EndTurn | Key::Cancel) {
                self.notice = None;
            }
            Transition::None
        } else if pressed && !repeat && key == Key::EndTurn {
            Self::leave(ctx)
        } else {
            Transition::None
        }
    }

    fn draw(&self, _world: &mut DrawList, ui: &mut DrawList, viewport: Vec2, _time: f32) {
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
        let lit = 255;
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

        let y = (logo_bottom + EDITION_GAP + EDITION_HEIGHT + PROMPT_GAP).round();
        widgets::text_centered(
            ui,
            self.prompt,
            PROMPT,
            vec2((window.x / 2.0).round(), y),
            2.0,
            [200, 190, 170, 255],
            UI_LAYER,
        );
        if let Some(modal) = self.notice_box(ui.table(), viewport) {
            modal.draw(
                ui,
                self.prompt,
                self.cursor.map(|at| at / ui_scale(viewport)),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::{SpriteTable, test_bundle};
    use data::GameData;

    const VIEWPORT: Vec2 = vec2(1280.0, 720.0);

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn with<T>(
        act: impl FnOnce(&mut Title, &mut Ctx) -> T,
    ) -> Result<T, Box<dyn std::error::Error>> {
        let data: GameData = include_str!("../../../../data.toml").parse()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let mut rng = fastrand::Rng::with_seed(1);
        let font = table.resolve_font("gameboy");
        let mut ctx = Ctx {
            table: &mut table,
            data: &data,
            rng: &mut rng,
            font,
            main_ready: true,
        };
        let mut title = Title::with_notice(&mut ctx, "It changed.".to_owned());
        Ok(act(&mut title, &mut ctx))
    }

    #[test]
    fn a_notice_about_a_lost_save_must_be_put_away_before_the_title_goes_on() -> TestResult {
        with(|title, ctx| {
            // Space puts it away, and does not go on with it.
            let next = title.key(ctx, Key::EndTurn, true, false, VIEWPORT);
            assert!(matches!(next, Transition::None));
            assert!(title.notice.is_none());
            // Now the title goes on as usual.
            let next = title.key(ctx, Key::EndTurn, true, false, VIEWPORT);
            assert!(!matches!(next, Transition::None));
        })
    }

    #[test]
    fn clicking_off_the_notice_leaves_it_up_and_clicking_ok_puts_it_away() -> TestResult {
        with(|title, ctx| {
            let modal = title.notice_box(ctx.table, VIEWPORT).expect("a notice");
            let (button, _) = &modal.buttons[0];
            let ok = (button.rect.min + button.rect.max) / 2.0;
            title.cursor_moved(Some(vec2(2.0, 2.0) * ui_scale(VIEWPORT)), VIEWPORT);
            assert!(matches!(title.click(ctx, VIEWPORT), Transition::None));
            assert!(title.notice.is_some());
            title.cursor_moved(Some(ok * ui_scale(VIEWPORT)), VIEWPORT);
            assert!(matches!(title.click(ctx, VIEWPORT), Transition::None));
            assert!(title.notice.is_none());
        })
    }
}
