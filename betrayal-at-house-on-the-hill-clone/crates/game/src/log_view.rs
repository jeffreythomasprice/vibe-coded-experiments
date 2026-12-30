//! The dialog of the game's event log: every card drawn, roll, change of stats or items,
//! death and haunt effect, oldest at the top, grouped under the turn they happened in.
//! It scrolls, and can be narrowed to one explorer.

use camera::Rect;
use glam::{Vec2, vec2};

use crate::gfx::{DrawList, FontId, SpriteTable, WHITE};
use crate::ui::layout;
use crate::ui::scroll::{BAR, Scrollbar};
use crate::ui::widgets::{self, Button, Style};
use crate::ui::{self, CARD_LAYER, theme, ui_scale, wrap};

const WIDTH: f32 = 480.0;
const PAD: f32 = 10.0;
const GAP: f32 = 3.0;
const BUTTON_HEIGHT: f32 = 22.0;
const MARGIN: f32 = 8.0;

/// One line of the log, as it is shown.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct LogLine {
    /// Opens the entries of a turn.
    pub header: bool,
    pub text: String,
    /// A place on the cheats' timeline, which clicking the line goes to.
    pub rewind: Option<usize>,
    /// Shown dimmed: play that was taken back.
    pub dim: bool,
}

/// What a click on the dialog does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LogControl {
    /// Shows the next explorer's entries, or everyone's.
    Filter,
    Close,
    /// Cheat: takes play back one step.
    Undo,
    /// Cheat: goes forward one step.
    Redo,
    /// Cheat: goes to a place on the timeline.
    Rewind(usize),
}

struct Row {
    rect: Rect,
    header: bool,
    lines: Vec<String>,
    rewind: Option<usize>,
    dim: bool,
}

pub(crate) struct LogLayout {
    pub(crate) panel: Rect,
    heading: String,
    title: Vec2,
    rows: Vec<Row>,
    pub(crate) buttons: Vec<(Button, LogControl)>,
    pub(crate) scroll: Option<Scrollbar>,
}

impl LogLayout {
    /// `heading` is the dialog's title, `filter` what the filter button says is shown (none
    /// for a dialog that has no filter), and `scroll` the first line shown.
    pub fn new(
        heading: &str,
        lines: &[LogLine],
        filter: Option<&str>,
        scroll: usize,
        table: &SpriteTable,
        font: FontId,
        viewport: Vec2,
    ) -> Self {
        let window = viewport / ui_scale(viewport);
        let left = ((window.x - WIDTH) / 2.0).round();
        let inner = WIDTH - 2.0 * PAD - BAR - GAP;
        let height = (window.y - 2.0 * MARGIN - BUTTON_HEIGHT - 2.0 * GAP).max(60.0);
        let start = MARGIN + PAD + 20.0 + 2.0 * GAP;
        let room = MARGIN + height - PAD - start;

        let wrapped: Vec<Vec<String>> = lines
            .iter()
            .map(|line| wrap(table, font, &line.text, 1.0, inner - 8.0))
            .collect();
        let heights: Vec<f32> = wrapped
            .iter()
            .map(|lines| 10.0 * lines.len().max(1) as f32 + 4.0 + GAP)
            .collect();
        let bar = Scrollbar::new(
            layout::rect(
                vec2(left + WIDTH - PAD - BAR, start),
                vec2(BAR, room.max(1.0)),
            ),
            heights.clone(),
            room,
            scroll,
        );
        let mut rows = Vec::new();
        let mut y = start;
        for place in bar.shown() {
            if lines.get(place).is_none() {
                break;
            }
            let tall = heights[place] - GAP;
            rows.push(Row {
                rect: layout::rect(vec2(left + PAD, y), vec2(inner, tall)),
                header: lines[place].header,
                lines: wrapped[place].clone(),
                rewind: lines[place].rewind,
                dim: lines[place].dim,
            });
            y += heights[place];
        }

        let under = MARGIN + height + GAP;
        // As wide as its words, as the explorer's name can be long.
        let filter_width = filter.map_or(0.0, |text| widgets::button_width(text, 120.0));
        let close_width = 70.0;
        let mut buttons = Vec::new();
        let close = if let Some(text) = filter {
            let middle = (window.x / 2.0).round() + ((filter_width - close_width) / 2.0).round();
            let filter_rect = layout::rect(
                vec2(middle - filter_width - GAP, under),
                vec2(filter_width, BUTTON_HEIGHT),
            );
            buttons.push((
                Button::new(filter_rect, text, Style::Plain),
                LogControl::Filter,
            ));
            layout::rect(vec2(middle + GAP, under), vec2(close_width, BUTTON_HEIGHT))
        } else {
            let at = vec2((window.x / 2.0 - close_width / 2.0).round(), under);
            layout::rect(at, vec2(close_width, BUTTON_HEIGHT))
        };
        buttons.push((Button::new(close, "Close", Style::Go), LogControl::Close));
        Self {
            panel: layout::rect(vec2(left, MARGIN), vec2(WIDTH, height)),
            heading: heading.to_owned(),
            title: vec2(window.x / 2.0, MARGIN + PAD),
            rows,
            buttons,
            scroll: Some(bar),
        }
    }

    /// Adds the cheats' Undo and Redo buttons at the sides of the buttons under the dialog,
    /// greyed out where there is nothing to go to.
    pub fn with_timeline(mut self, undo: bool, redo: bool) -> Self {
        let under = self.panel.max.y + GAP;
        let style = |on| if on { Style::Plain } else { Style::Disabled };
        let left = layout::rect(
            vec2(self.panel.min.x + PAD, under),
            vec2(70.0, BUTTON_HEIGHT),
        );
        let right = layout::rect(
            vec2(self.panel.max.x - PAD - 70.0, under),
            vec2(70.0, BUTTON_HEIGHT),
        );
        self.buttons
            .push((Button::new(left, "Undo", style(undo)), LogControl::Undo));
        self.buttons
            .push((Button::new(right, "Redo", style(redo)), LogControl::Redo));
        self
    }

    /// The button or timeline line at `at`, in UI units.
    pub fn control_at(&self, at: Vec2) -> Option<LogControl> {
        self.buttons
            .iter()
            .find(|(button, _)| button.hit(at))
            .map(|&(_, control)| control)
            .or_else(|| {
                self.rows
                    .iter()
                    .find(|row| ui::contains(row.rect, at))
                    .and_then(|row| row.rewind)
                    .map(LogControl::Rewind)
            })
    }

    /// Whether `at` is on the dialog or one of its buttons.
    pub fn covers(&self, at: Vec2) -> bool {
        ui::contains(self.panel, at)
            || self
                .buttons
                .iter()
                .any(|(button, _)| ui::contains(button.rect, at))
    }

    /// The lines shown, as text, for a test.
    #[cfg(test)]
    pub fn shown_text(&self) -> Vec<String> {
        self.rows.iter().map(|row| row.lines.join(" ")).collect()
    }

    pub fn draw(&self, list: &mut DrawList, font: FontId, pointer: Option<Vec2>) {
        widgets::panel(list, self.panel, theme::EDGE, CARD_LAYER);
        widgets::text_centered(
            list,
            font,
            &self.heading,
            self.title,
            2.0,
            theme::ACCENT,
            CARD_LAYER,
        );
        for row in &self.rows {
            let hovered =
                row.rewind.is_some() && pointer.is_some_and(|at| ui::contains(row.rect, at));
            if row.header || hovered {
                widgets::fill(list, row.rect, theme::BUTTON, CARD_LAYER);
            } else {
                widgets::fill(list, row.rect, theme::BACKING, CARD_LAYER);
            }
            let color = if row.header {
                theme::ACCENT
            } else if row.dim {
                theme::DIMMED
            } else {
                WHITE
            };
            let at = row.rect.min + vec2(4.0, 2.0);
            ui::lines(list, font, &row.lines, at, color, CARD_LAYER);
        }
        if let Some(bar) = &self.scroll {
            bar.draw(list, pointer, CARD_LAYER);
        }
        for (button, _) in &self.buttons {
            button.draw(list, font, pointer, 1.0, CARD_LAYER);
        }
    }
}
