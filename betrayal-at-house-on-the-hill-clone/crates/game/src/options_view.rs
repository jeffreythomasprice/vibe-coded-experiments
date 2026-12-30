//! The options menu's layout: a column of buttons over the game, or, once New game is
//! chosen, the question that makes sure it was meant.

use camera::Rect;
use glam::{Vec2, vec2};

use crate::gfx::{DrawList, FontId, SpriteTable, WHITE};
use crate::ui::layout;
use crate::ui::widgets::{self, Button, Style};
use crate::ui::{self, CARD_LAYER, theme, ui_scale, wrap};

const WIDTH: f32 = 220.0;
const PAD: f32 = 12.0;
const GAP: f32 = 6.0;
const BUTTON_HEIGHT: f32 = 22.0;
const TITLE_HEIGHT: f32 = 20.0;

/// What a click on the menu does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OptionsControl {
    Info,
    Haunt,
    Log,
    /// Asks whether to leave this game.
    NewGame,
    Close,
    /// Leaves the game, for the title.
    ConfirmNewGame,
    /// The cheats' checkbox: ticking asks first, unticking turns them off.
    Cheats,
    /// Turns the cheats on, once asked.
    ConfirmCheats,
    /// Goes back from the question to the menu.
    Back,
}

pub(crate) struct OptionsLayout {
    pub(crate) panel: Rect,
    title: String,
    title_at: Vec2,
    text: Vec<String>,
    text_at: Vec2,
    pub(crate) buttons: Vec<(Button, OptionsControl)>,
}

impl OptionsLayout {
    /// `entries` are the buttons, top to bottom. With `question`, it is the question
    /// that is shown over them.
    pub fn new(
        title: &str,
        question: Option<&str>,
        entries: &[(OptionsControl, &str, Style)],
        table: &SpriteTable,
        font: FontId,
        viewport: Vec2,
    ) -> Self {
        let window = viewport / ui_scale(viewport);
        let inner = WIDTH - 2.0 * PAD;
        let text =
            question.map_or_else(Vec::new, |question| wrap(table, font, question, 1.0, inner));
        let text_height = if text.is_empty() {
            0.0
        } else {
            10.0 * text.len() as f32 + GAP
        };
        let height =
            PAD + TITLE_HEIGHT + text_height + entries.len() as f32 * (BUTTON_HEIGHT + GAP) - GAP
                + PAD;
        let min = vec2(
            ((window.x - WIDTH) / 2.0).round(),
            ((window.y - height) / 2.0).max(8.0).round(),
        );
        let text_at = vec2(min.x + PAD, min.y + PAD + TITLE_HEIGHT);
        let top = text_at.y + text_height;
        let buttons = entries
            .iter()
            .enumerate()
            .map(|(place, &(control, label, style))| {
                let at = vec2(min.x + PAD, top + place as f32 * (BUTTON_HEIGHT + GAP));
                let rect = layout::rect(at, vec2(inner, BUTTON_HEIGHT));
                (Button::new(rect, label, style), control)
            })
            .collect();
        Self {
            panel: layout::rect(min, vec2(WIDTH, height)),
            title: title.to_owned(),
            title_at: vec2(window.x / 2.0, min.y + PAD),
            text,
            text_at,
            buttons,
        }
    }

    /// The button at `at`, in UI units.
    pub fn control_at(&self, at: Vec2) -> Option<OptionsControl> {
        self.buttons
            .iter()
            .find(|(button, _)| button.hit(at))
            .map(|&(_, control)| control)
    }

    /// Whether `at` is on the menu.
    pub fn covers(&self, at: Vec2) -> bool {
        ui::contains(self.panel, at)
    }

    /// The labels of the buttons, for a test.
    #[cfg(test)]
    pub fn labels(&self) -> Vec<&str> {
        self.buttons
            .iter()
            .map(|(button, _)| button.text.as_str())
            .collect()
    }

    pub fn draw(&self, list: &mut DrawList, font: FontId, pointer: Option<Vec2>) {
        widgets::panel(list, self.panel, theme::EDGE, CARD_LAYER);
        widgets::text_centered(
            list,
            font,
            &self.title,
            self.title_at,
            2.0,
            theme::ACCENT,
            CARD_LAYER,
        );
        ui::lines(list, font, &self.text, self.text_at, WHITE, CARD_LAYER);
        for (button, _) in &self.buttons {
            button.draw(list, font, pointer, 1.0, CARD_LAYER);
        }
    }
}
