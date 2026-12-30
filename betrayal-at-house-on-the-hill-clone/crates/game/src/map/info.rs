//! The info dialog: figures about the house, the haunt and the party, read from the copy of
//! the game the server has sent, so it shows only what this seat may know.

use data::CardKind;
use glam::Vec2;

use super::Map;
use crate::gfx::SpriteTable;
use crate::log_view::{LogControl, LogLayout, LogLine};
use crate::map_view::Screen;
use crate::ui::ui_scale;

/// The info dialog, while it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InfoDialog {
    /// The first line shown.
    pub scroll: usize,
}

/// `bite` as `Bite`, `entrance_hall` as `Entrance hall`.
fn spoken(id: &str) -> String {
    let mut text = id.replace('_', " ");
    if let Some(first) = text.get(..1) {
        text = first.to_uppercase() + &text[1..];
    }
    text
}

impl Map {
    pub(crate) fn open_info(&mut self) {
        self.pinned = None;
        self.peek = None;
        self.info = Some(InfoDialog { scroll: 0 });
    }

    /// The lines of the dialog, under a heading for each part.
    pub(crate) fn info_lines(&self) -> Vec<LogLine> {
        let mut lines = Vec::new();
        let head = |lines: &mut Vec<LogLine>, text: &str| {
            lines.push(LogLine {
                header: true,
                text: text.to_owned(),
                ..LogLine::default()
            });
        };
        let say = |lines: &mut Vec<LogLine>, text: String| {
            lines.push(LogLine {
                header: false,
                text,
                ..LogLine::default()
            });
        };
        let game = &self.game;

        head(&mut lines, "The house");
        for board in game.house.boards() {
            let rooms = board.rooms().count();
            say(
                &mut lines,
                format!("{}: {rooms} rooms", board.area().title()),
            );
        }
        say(
            &mut lines,
            format!(
                "Room tiles left to discover: {} (discarded: {})",
                game.house.deck_len(),
                game.house.discard_len()
            ),
        );
        say(
            &mut lines,
            format!(
                "Cards left: {} events, {} items, {} omens",
                game.decks.len(CardKind::Event),
                game.decks.len(CardKind::Item),
                game.decks.len(CardKind::Omen)
            ),
        );
        say(
            &mut lines,
            format!(
                "Omens drawn: {}. Cards drawn in all: {}",
                game.omens_drawn,
                game.history.len()
            ),
        );
        let turn = game.log().last().map_or(0, |entry| entry.turn);
        say(&mut lines, format!("Turn: {turn}"));

        head(&mut lines, "The haunt");
        match &game.haunt {
            None => {
                say(&mut lines, "It has not begun.".to_owned());
                say(
                    &mut lines,
                    format!(
                        "The next omen starts it if the haunt roll comes to less than {}.",
                        rules::haunt::hold_off_at(game.omens_drawn + 1)
                    ),
                );
            }
            Some(haunt) => {
                say(
                    &mut lines,
                    format!("Haunt {}: {}", haunt.number, haunt.name),
                );
                say(
                    &mut lines,
                    format!(
                        "Begun by {} with the {} in the {}",
                        self.name_of(haunt.revealer),
                        spoken(&haunt.omen),
                        spoken(&haunt.room)
                    ),
                );
                match self.known_traitor() {
                    Some(traitor) => say(
                        &mut lines,
                        format!("The traitor is {}", self.name_of(traitor)),
                    ),
                    None if haunt.hidden => say(&mut lines, "The traitor is hidden.".to_owned()),
                    None => say(&mut lines, "There is no traitor.".to_owned()),
                }
                say(&mut lines, haunt.goal.clone());
                say(&mut lines, format!("Rounds: {}", game.rounds()));
                if let Some(hud) = game.haunt_hud() {
                    say(&mut lines, hud);
                }
                say(&mut lines, format!("Monsters: {}", game.monsters.len()));
            }
        }

        head(&mut lines, "The party");
        let alive = game
            .party
            .iter()
            .enumerate()
            .filter(|&(index, member)| !member.dead && !game.has_escaped(index))
            .count();
        say(
            &mut lines,
            format!("{alive} of {} in the house", game.party.len()),
        );
        for (index, member) in game.party.iter().enumerate() {
            let state = if game.has_escaped(index) {
                "escaped"
            } else if member.dead {
                "dead"
            } else {
                "alive"
            };
            let side = self
                .side_label(index)
                .map_or_else(String::new, |side| format!(", {side}"));
            say(
                &mut lines,
                format!(
                    "{}: {state}{side}, holding {}",
                    member.name,
                    member.inventory.items().len()
                ),
            );
        }

        let cheats = self.game.cheats();
        head(&mut lines, "Cheats");
        let yes_no = |on: bool| if on { "yes" } else { "no" };
        say(&mut lines, format!("On now: {}", yes_no(cheats.enabled)));
        say(
            &mut lines,
            format!(
                "Ever turned on in this game: {}",
                yes_no(cheats.ever_enabled)
            ),
        );
        lines
    }

    /// The layout of the dialog, when it is open.
    pub(crate) fn info_layout(&self, table: &SpriteTable, viewport: Vec2) -> Option<LogLayout> {
        let dialog = self.info.as_ref()?;
        Some(LogLayout::new(
            "Info",
            &self.info_lines(),
            None,
            dialog.scroll,
            table,
            self.font,
            viewport,
        ))
    }

    /// A click while the dialog is open: on Close, or off it to put it away.
    pub(super) fn click_info(&mut self, table: &SpriteTable, cursor: Vec2, viewport: Vec2) {
        if self.press_scrollbar(table, cursor, viewport) {
            return;
        }
        let at = cursor / ui_scale(viewport);
        let Some(layout) = self.info_layout(table, viewport) else {
            self.info = None;
            return;
        };
        match layout.control_at(at) {
            Some(LogControl::Close) => self.info = None,
            Some(_) => {}
            None if !layout.covers(at) => self.info = None,
            None => {}
        }
    }

    /// Draws the dialog.
    pub(crate) fn draw_info(&self, ui: &mut crate::gfx::DrawList, screen: &Screen) {
        let pointer = self.cursor.map(|at| at / ui_scale(screen.viewport()));
        if let Some(layout) = self.info_layout(ui.table(), screen.viewport()) {
            layout.draw(ui, self.font, pointer);
        }
    }
}
