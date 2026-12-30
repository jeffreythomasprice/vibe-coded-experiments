//! The options menu, which Esc opens when nothing else is there to put away: the way to the
//! game's info, the haunt's pages, the event log and a new game.

use glam::Vec2;

use super::Map;
use crate::gfx::SpriteTable;
use crate::map_view::Screen;
use crate::options_view::{OptionsControl, OptionsLayout};
use crate::ui::ui_scale;
use crate::ui::widgets::Style;

/// The options menu, while it is open.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct OptionsMenu {
    /// Asking whether to leave this game, which is not to be done by accident.
    pub confirming: bool,
    /// Asking whether to turn the cheats on, which is not to be done by accident.
    pub enabling_cheats: bool,
}

impl Map {
    /// Opens the menu.
    pub(crate) fn open_options(&mut self) {
        self.pinned = None;
        self.peek = None;
        self.options = Some(OptionsMenu::default());
    }

    /// The layout of the menu, when it is open.
    pub(crate) fn options_layout(
        &self,
        table: &SpriteTable,
        viewport: Vec2,
    ) -> Option<OptionsLayout> {
        let menu = self.options.as_ref()?;
        Some(if menu.enabling_cheats {
            OptionsLayout::new(
                "Cheats",
                Some(
                    "Turn on cheats? You will be able to force dice and undo play. \
                     Everything done with them is written in the event log.",
                ),
                &[
                    (OptionsControl::ConfirmCheats, "Turn on", Style::Go),
                    (OptionsControl::Back, "Cancel", Style::Plain),
                ],
                table,
                self.font,
                viewport,
            )
        } else if menu.confirming {
            OptionsLayout::new(
                "New game",
                Some("Leave this game and go back to the title? It cannot be got back."),
                &[
                    (OptionsControl::ConfirmNewGame, "New game", Style::Go),
                    (OptionsControl::Back, "Cancel", Style::Plain),
                ],
                table,
                self.font,
                viewport,
            )
        } else {
            let mut entries = vec![(OptionsControl::Info, "Info", Style::Plain)];
            if self.game.haunt.is_some() {
                entries.push((OptionsControl::Haunt, "Haunt", Style::Plain));
            }
            let cheats = if self.game.cheats().enabled {
                "[x] Cheats"
            } else {
                "[ ] Cheats"
            };
            entries.extend([
                (OptionsControl::Log, "Event log", Style::Plain),
                (OptionsControl::Cheats, cheats, Style::Plain),
                (OptionsControl::NewGame, "New game", Style::Plain),
                (OptionsControl::Close, "Close", Style::Go),
            ]);
            OptionsLayout::new("Options", None, &entries, table, self.font, viewport)
        })
    }

    /// A key while the menu is open: Esc puts it away, or goes back from the question.
    /// Nothing else gets through to the game under it.
    pub(super) fn options_key(&mut self, cancel: bool) {
        if !cancel {
            return;
        }
        match &mut self.options {
            Some(menu) if menu.confirming || menu.enabling_cheats => {
                menu.confirming = false;
                menu.enabling_cheats = false;
            }
            _ => self.options = None,
        }
    }

    /// A click while the menu is open: on one of its buttons, or off it to put it away.
    pub(super) fn click_options(&mut self, table: &SpriteTable, cursor: Vec2, viewport: Vec2) {
        let at = cursor / ui_scale(viewport);
        let Some(layout) = self.options_layout(table, viewport) else {
            self.options = None;
            return;
        };
        let Some(control) = layout.control_at(at) else {
            if !layout.covers(at) {
                self.options_key(true);
            }
            return;
        };
        match control {
            OptionsControl::Info => {
                self.options = None;
                self.open_info();
            }
            OptionsControl::Haunt => {
                self.options = None;
                self.open_haunt_pages();
            }
            OptionsControl::Log => {
                self.options = None;
                self.open_log();
            }
            OptionsControl::NewGame => {
                if let Some(menu) = &mut self.options {
                    menu.confirming = true;
                }
            }
            OptionsControl::Cheats => {
                if self.game.cheats().enabled {
                    self.send(protocol::Command::Cheat(protocol::Cheat::Enable(false)));
                } else if let Some(menu) = &mut self.options {
                    menu.enabling_cheats = true;
                }
            }
            OptionsControl::ConfirmCheats => {
                self.send(protocol::Command::Cheat(protocol::Cheat::Enable(true)));
                if let Some(menu) = &mut self.options {
                    menu.enabling_cheats = false;
                }
            }
            OptionsControl::Close => self.options = None,
            OptionsControl::ConfirmNewGame => {
                self.options = None;
                self.leave_requested = true;
            }
            OptionsControl::Back => self.options_key(true),
        }
    }

    /// Whether the player has asked to leave the game for the title, which is said once.
    pub(crate) fn take_leave(&mut self) -> bool {
        std::mem::take(&mut self.leave_requested)
    }

    /// Draws the menu.
    pub(crate) fn draw_options(&self, ui: &mut crate::gfx::DrawList, screen: &Screen) {
        let pointer = self.cursor.map(|at| at / ui_scale(screen.viewport()));
        if let Some(layout) = self.options_layout(ui.table(), screen.viewport()) {
            layout.draw(ui, self.font, pointer);
        }
    }
}
