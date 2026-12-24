//! The screen's side of discovering a room: which position is under the pointer, the
//! click that puts a room down, keeping the view still while the map grows, and what is
//! said when a draw fails. The rules are in `rules::game`.

use ::rules::game::Reveal;
use data::Area;
use glam::Vec2;
use house::Pos;

use super::Map;
use crate::gfx::SpriteTable;
use crate::layout::Layout;

/// How long what is said about a failed draw stays up, in seconds.
pub(super) const NOTICE_TIME: f32 = 5.0;

impl Map {
    /// The empty position under a world point.
    pub(crate) fn hovered(&self, layout: &Layout, world: Vec2) -> Option<(Area, Pos)> {
        let (area, pos) = layout.pick(world)?;
        self.game
            .house
            .board(area)?
            .is_empty_at(pos)
            .then_some((area, pos))
    }

    /// What is being said about a failed draw, while it still is.
    pub(crate) fn notice(&self) -> Option<&str> {
        self.notice.as_ref().map(|(text, _)| text.as_str())
    }

    /// A click on the map while a room is being discovered: on its position, once it
    /// is being turned, it is put there the way it is turned, and anything else does
    /// nothing.
    pub(super) fn click_reveal(&mut self, under: Vec2) {
        let Some(Reveal::Turning(opening, _)) = &self.game.reveal else {
            return;
        };
        let layout = Layout::new(&self.game.house);
        if layout.pick(under) != Some((opening.area, opening.pos)) {
            return;
        }
        self.game.place_drawn();
    }

    /// Takes discovering a room to its next step, once the character has got where they
    /// were going. Call every frame.
    pub fn step_reveal(
        &mut self,
        table: &mut SpriteTable,
        viewport: Vec2,
        rng: &mut fastrand::Rng,
    ) {
        self.add_views(table);
        let before = Layout::new(&self.game.house);
        self.game.step(rng);
        self.apply_events_in(Some((&before, viewport)));
        self.add_views(table);
    }

    /// A board that grew to the left pushed things along; follows the new room, so it
    /// does not jump away from where it was.
    pub(super) fn keep_in_view(&mut self, before: &Layout, area: Area, pos: Pos, viewport: Vec2) {
        let after = Layout::new(&self.game.house);
        let origin = |layout: &Layout| layout.column(area).map(|column| column.origin(pos));
        if let Some((old, new)) = origin(before).zip(origin(&after)) {
            self.follow(&after);
            self.camera
                .drag((old - new) * self.camera.camera().zoom, viewport);
        }
    }

    /// Counts the notice down.
    pub(super) fn age_notice(&mut self, dt: f32) {
        // What is said while a card is open stays until it has been seen.
        if self.game.card.is_some() {
            return;
        }
        if let Some((_, left)) = &mut self.notice {
            *left -= dt;
            if *left <= 0.0 {
                self.notice = None;
            }
        }
    }
}
