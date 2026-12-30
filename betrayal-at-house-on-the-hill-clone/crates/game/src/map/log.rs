//! The screen's side of the event log dialog: what it lists, opening it, and its buttons.

use glam::Vec2;

use protocol::{Cheat, Command};

use super::Map;
use crate::gfx::SpriteTable;
use crate::log_view::{LogControl, LogLayout, LogLine};
use crate::map_view::Screen;
use crate::ui::ui_scale;

/// The log, while it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LogDialog {
    /// The first line shown. Starts past the end, which is kept in range, so that it opens
    /// at the latest entries.
    pub scroll: usize,
    /// Only what concerns this explorer, as a place in `party`, if one is picked.
    pub filter: Option<usize>,
}

impl Map {
    /// Opens the log at its latest entries.
    pub(crate) fn open_log(&mut self) {
        self.pinned = None;
        self.peek = None;
        self.log_dialog = Some(LogDialog {
            scroll: usize::MAX,
            filter: None,
        });
    }

    /// The lines of the log to show, under a heading for each turn.
    pub(crate) fn log_lines(&self, filter: Option<usize>) -> Vec<LogLine> {
        let mut lines = Vec::new();
        let mut turn = None;
        // The points play can be taken back to, shown among the entries only while the
        // cheats are on and nothing narrows them.
        let cheats = self.game.cheats();
        let marks: &[protocol::Mark] = if cheats.enabled && filter.is_none() {
            &cheats.past
        } else {
            &[]
        };
        let mut next_mark = 0;
        for (place, entry) in self.game.log().iter().enumerate() {
            while let Some(mark) = marks.get(next_mark).filter(|mark| mark.log_len <= place) {
                lines.push(LogLine {
                    text: format!("> Go back to: {}", mark.label),
                    rewind: Some(next_mark),
                    ..LogLine::default()
                });
                next_mark += 1;
            }
            if filter.is_some_and(|member| !entry.members.contains(&member)) {
                continue;
            }
            if turn != Some(entry.turn) {
                turn = Some(entry.turn);
                let text = match entry.turn_of.and_then(|member| self.game.party.get(member)) {
                    Some(member) if entry.turn > 0 => {
                        format!("Turn {}: {}", entry.turn, member.name)
                    }
                    _ => "Before play".to_owned(),
                };
                lines.push(LogLine {
                    header: true,
                    text,
                    ..LogLine::default()
                });
            }
            lines.push(LogLine {
                text: entry.text(),
                ..LogLine::default()
            });
        }
        for (place, mark) in marks.iter().enumerate().skip(next_mark) {
            lines.push(LogLine {
                text: format!("> Go back to: {}", mark.label),
                rewind: Some(place),
                ..LogLine::default()
            });
        }
        if cheats.enabled && filter.is_none() && !cheats.future.is_empty() {
            lines.push(LogLine {
                header: true,
                text: "Undone".to_owned(),
                ..LogLine::default()
            });
            let back = cheats.past.len();
            for (place, mark) in cheats.future.iter().enumerate() {
                lines.push(LogLine {
                    text: format!("> Go forward to: {}", mark.label),
                    rewind: Some(back + place),
                    dim: true,
                    ..LogLine::default()
                });
            }
        }
        if lines.is_empty() {
            lines.push(LogLine {
                text: "Nothing has happened yet.".to_owned(),
                ..LogLine::default()
            });
        }
        lines
    }

    /// The layout of the dialog, when it is open.
    pub(crate) fn log_layout(&self, table: &SpriteTable, viewport: Vec2) -> Option<LogLayout> {
        let dialog = self.log_dialog.as_ref()?;
        let shown = match dialog.filter.and_then(|member| self.game.party.get(member)) {
            Some(member) => format!("Showing: {}", member.name),
            None => "Showing: everyone".to_owned(),
        };
        let layout = LogLayout::new(
            "Event log",
            &self.log_lines(dialog.filter),
            Some(&shown),
            dialog.scroll,
            table,
            self.font,
            viewport,
        );
        let cheats = self.game.cheats();
        Some(if cheats.enabled {
            layout.with_timeline(!cheats.past.is_empty(), !cheats.future.is_empty())
        } else {
            layout
        })
    }

    /// Shows the next explorer's entries, and after the last, everyone's.
    fn next_log_filter(&mut self) {
        let count = self.game.party.len();
        if let Some(dialog) = &mut self.log_dialog {
            dialog.filter = match dialog.filter {
                None if count > 0 => Some(0),
                Some(member) if member + 1 < count => Some(member + 1),
                _ => None,
            };
            dialog.scroll = usize::MAX;
        }
    }

    /// A click while the dialog is open: on one of its buttons, or off it to put it away.
    pub(super) fn click_log(&mut self, table: &SpriteTable, cursor: Vec2, viewport: Vec2) {
        if self.press_scrollbar(table, cursor, viewport) {
            return;
        }
        let at = cursor / ui_scale(viewport);
        let Some(layout) = self.log_layout(table, viewport) else {
            self.log_dialog = None;
            return;
        };
        match layout.control_at(at) {
            Some(LogControl::Filter) => self.next_log_filter(),
            Some(LogControl::Close) => self.log_dialog = None,
            Some(LogControl::Undo) => self.send(Command::Cheat(Cheat::Undo)),
            Some(LogControl::Redo) => self.send(Command::Cheat(Cheat::Redo)),
            Some(LogControl::Rewind(to)) => self.send(Command::Cheat(Cheat::Rewind { to })),
            None if !layout.covers(at) => self.log_dialog = None,
            None => {}
        }
    }

    /// Draws the dialog.
    pub(crate) fn draw_log(&self, ui: &mut crate::gfx::DrawList, screen: &Screen) {
        let pointer = self.cursor.map(|at| at / ui_scale(screen.viewport()));
        if let Some(layout) = self.log_layout(ui.table(), screen.viewport()) {
            layout.draw(ui, self.font, pointer);
        }
    }
}
