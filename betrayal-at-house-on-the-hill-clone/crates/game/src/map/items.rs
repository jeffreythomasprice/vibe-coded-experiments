//! The screen's side of the item dialog: what it lists, opening it, and its buttons.

use camera::Rect;
use cards::Face;
use data::ItemUse;
use glam::Vec2;
use protocol::Command;

use super::Map;
use crate::card_view::face_lines;
use crate::gfx::{DrawList, SpriteTable};
use crate::items_view::{ItemControl, ItemInfo, ItemsLayout};
use crate::map_view::Screen;
use crate::ui::ui_scale;

/// The dialog of the active character's items, while it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ItemsDialog {
    /// Whose items they are, as a place in `party`.
    pub member: usize,
    /// The item to point out, when it was opened from one.
    pub focus: Option<u32>,
    /// The first item shown.
    pub scroll: usize,
}

impl Map {
    /// Whether the active character has items that this seat may act on, which is when
    /// the dialog can be opened.
    pub(crate) fn can_open_items(&self) -> bool {
        let active = self.game.active;
        self.game.idle()
            && !self.game.finished()
            && !self.game.everyone_dead()
            && self.game.controls(active)
            && self
                .game
                .party
                .get(active)
                .is_some_and(|member| !member.inventory.items().is_empty())
    }

    /// Opens the dialog, pointing out `focus` if there is one.
    pub(crate) fn open_items(&mut self, focus: Option<u32>) {
        let member = self.game.active;
        let place = focus.and_then(|serial| {
            let items = self.game.party.get(member)?.inventory.items();
            items.iter().position(|item| item.serial() == serial)
        });
        // A panel is drawn over everything, and would hide it.
        self.pinned = None;
        self.peek = None;
        self.items = Some(ItemsDialog {
            member,
            focus,
            scroll: place.unwrap_or(0),
        });
    }

    /// Puts the dialog away if it no longer has anything to say: someone else's turn, a
    /// card in the way, or nothing left to hold.
    pub(crate) fn close_stale_items(&mut self) {
        let Some(dialog) = &self.items else {
            return;
        };
        let held = self
            .game
            .party
            .get(dialog.member)
            .is_some_and(|member| !member.inventory.items().is_empty());
        if dialog.member != self.game.active || !self.can_open_items() || !held {
            self.items = None;
        }
    }

    /// What the dialog lists: the active character's items.
    fn item_infos(&self, member: usize) -> Vec<ItemInfo> {
        let Some(holder) = self.game.party.get(member) else {
            return Vec::new();
        };
        let someone = !self.game.people_here().is_empty();
        holder
            .inventory
            .items()
            .iter()
            .map(|item| ItemInfo {
                serial: item.serial(),
                picture: self.item_pictures.get(&item.id).copied(),
                name: item.name.clone(),
                rules: cards::item_rules(item),
                usable: item.use_ != ItemUse::Passive && self.game.can_use(item),
                passive: item.use_ == ItemUse::Passive,
                giveable: item.tradable && someone,
                droppable: item.droppable,
                card: face_lines(&Face::using(item)),
            })
            .collect()
    }

    /// The layout of the dialog, when it is open.
    pub(crate) fn items_layout(&self, table: &SpriteTable, viewport: Vec2) -> Option<ItemsLayout> {
        let dialog = self.items.as_ref()?;
        let name = &self.looks.get(dialog.member)?.character.name;
        Some(ItemsLayout::new(
            &format!("{name}'s items"),
            &self.item_infos(dialog.member),
            dialog.focus,
            dialog.scroll,
            table,
            self.font,
            viewport,
        ))
    }

    /// The card of the item the pointer is over in the dialog, and where it goes, in UI
    /// units.
    pub(crate) fn items_tip(
        &self,
        table: &SpriteTable,
        viewport: Vec2,
    ) -> Option<(Vec<String>, Rect)> {
        let layout = self.items_layout(table, viewport)?;
        let at = self.cursor? / ui_scale(viewport);
        let (text, anchor) = layout.tip_at(at)?;
        Some((text.to_vec(), anchor))
    }

    /// A click while the dialog is open: on one of its buttons, or off it to put it away.
    pub(super) fn click_items(&mut self, table: &SpriteTable, cursor: Vec2, viewport: Vec2) {
        if self.press_scrollbar(table, cursor, viewport) {
            return;
        }
        let at = cursor / ui_scale(viewport);
        let Some(layout) = self.items_layout(table, viewport) else {
            self.items = None;
            return;
        };
        match layout.control_at(at) {
            Some(ItemControl::Use(serial)) => {
                self.items = None;
                self.use_item(serial);
            }
            Some(ItemControl::Give(serial)) => {
                self.items = None;
                self.giving = Some(serial);
            }
            Some(ItemControl::Drop(serial)) => {
                self.send(Command::DropItem { serial });
                self.apply_events();
                self.close_stale_items();
            }
            Some(ItemControl::Close) => self.items = None,
            None if !layout.covers(at) => self.items = None,
            None => {}
        }
    }

    /// Draws the dialog.
    pub(crate) fn draw_items(&self, ui: &mut DrawList, screen: &Screen) {
        let pointer = self.cursor.map(|at| at / ui_scale(screen.viewport()));
        if let Some(layout) = self.items_layout(ui.table(), screen.viewport()) {
            layout.draw(ui, self.font, pointer);
        }
    }
}
