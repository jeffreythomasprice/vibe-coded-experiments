//! Scrolling a sheet or a room's list of cards that is too long for the screen: by the
//! wheel, by clicking on the bar, or by dragging its thumb.

use glam::Vec2;

use super::Map;
use crate::gfx::SpriteTable;
use crate::sheet_view::Sheet;
use crate::ui::scroll::Scrollbar;
use crate::ui::ui_scale;

/// Lines of a sheet to a notch of the wheel.
const SHEET_LINES: f32 = 3.0;
/// Cards of a room to a notch.
const ROOM_CARDS: f32 = 1.0;
/// Lines of the log to a notch.
const LOG_LINES: f32 = 3.0;

/// A thumb being dragged. The bar is as it was when it was pressed: there is no table to
/// lay the dialog out again while the pointer moves.
#[derive(Debug, Clone)]
pub(super) struct ScrollDrag {
    bar: Scrollbar,
    /// How far down the thumb it was held.
    grab: f32,
}

impl Map {
    /// The first item shown of whatever is open to scroll, with how many items a notch of
    /// the wheel moves it.
    fn scrolled(&mut self) -> Option<(&mut usize, f32)> {
        if let Some(sheet) = self.sheets.front_mut() {
            return match sheet {
                Sheet::Page { scroll, .. } => Some((scroll, SHEET_LINES)),
                Sheet::Cover { .. } => None,
            };
        }
        if let Some(dialog) = &mut self.log_dialog {
            return Some((&mut dialog.scroll, LOG_LINES));
        }
        if let Some(dialog) = &mut self.info {
            return Some((&mut dialog.scroll, LOG_LINES));
        }
        if let Some(dialog) = &mut self.items {
            return Some((&mut dialog.scroll, ROOM_CARDS));
        }
        match &mut self.reading {
            Some(reading) if reading.card.is_none() => Some((&mut reading.scroll, ROOM_CARDS)),
            _ => None,
        }
    }

    /// The scrollbar of what is open, as it is laid out now.
    fn scrollbar(&self, table: &SpriteTable, viewport: Vec2) -> Option<Scrollbar> {
        if self.sheet().is_some() {
            return self.sheet_layout(table, viewport)?.scroll;
        }
        if self.log_dialog.is_some() {
            return self.log_layout(table, viewport)?.scroll;
        }
        if self.info.is_some() {
            return self.info_layout(table, viewport)?.scroll;
        }
        if self.items.is_some() {
            return self.items_layout(table, viewport)?.scroll;
        }
        self.room_layout(table, viewport)?.scroll
    }

    /// Takes the wheel when something scrollable, or any dialog at all, is over the map.
    pub(super) fn scroll_by_wheel(&mut self, notches: f32) -> bool {
        let open = self.sheet().is_some()
            || self.reading.is_some()
            || self.items.is_some()
            || self.log_dialog.is_some()
            || self.info.is_some()
            || self.options.is_some();
        let mut rest = self.wheel_rest;
        if let Some((first, per_notch)) = self.scrolled() {
            // Positive notches are away from the user, which is up the page.
            rest -= notches * per_notch;
            let whole = rest.trunc();
            rest -= whole;
            *first = first.saturating_add_signed(whole as isize);
        } else {
            rest = 0.0;
        }
        self.wheel_rest = rest;
        open
    }

    /// A press on the bar: jumps there, and goes on to drag. Returns whether it was on it.
    pub(super) fn press_scrollbar(
        &mut self,
        table: &SpriteTable,
        cursor: Vec2,
        viewport: Vec2,
    ) -> bool {
        let at = cursor / ui_scale(viewport);
        let Some(bar) = self.scrollbar(table, viewport) else {
            return false;
        };
        if !bar.contains(at) {
            return false;
        }
        let grab = bar.grab(at);
        let first = bar.first_at(at.y - grab);
        if let Some((now, _)) = self.scrolled() {
            *now = first;
        }
        self.scroll_drag = Some(ScrollDrag { bar, grab });
        true
    }

    /// Moves the thumb being dragged to the pointer.
    pub(super) fn drag_scrollbar(&mut self, to: Option<Vec2>, viewport: Vec2) {
        let (Some(drag), Some(to)) = (&self.scroll_drag, to) else {
            return;
        };
        let first = drag.bar.first_at(to.y / ui_scale(viewport) - drag.grab);
        if let Some((now, _)) = self.scrolled() {
            *now = first;
        }
    }

    /// Brings a scroll that went past the end back to it, so that scrolling the other way
    /// is felt at once.
    pub(crate) fn clamp_scrolls(&mut self, table: &SpriteTable, viewport: Vec2) {
        let Some(bar) = self.scrollbar(table, viewport) else {
            return;
        };
        if let Some((now, _)) = self.scrolled() {
            *now = bar.first();
        }
    }
}
