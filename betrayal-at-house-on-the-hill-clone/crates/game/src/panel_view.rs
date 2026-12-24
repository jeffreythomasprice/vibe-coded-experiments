//! A character's stats and what they hold, shown under their portrait.

use camera::Rect;
use glam::{Vec2, vec2};

use crate::map::Map;
use crate::ui::layout::{self};

/// The column of stat names, wide enough for the longest.
pub(crate) const STAT_NAMES: f32 = 80.0;
/// Between the points of a stat track.
pub(crate) const TRACK_STEP: f32 = 18.0;
/// The height of one stat: the arrow, the track and its numbers.
pub(crate) const STAT_ROW: f32 = 34.0;
/// Above the first stat, for the character's name.
pub(crate) const STATS_HEADER: f32 = 22.0;
pub(crate) const STATS_PAD: f32 = 8.0;
const SLOT: f32 = 28.0;
const SLOT_GAP: f32 = 4.0;
const DROP: f32 = 12.0;
/// From the portrait to the panel, which the pointer crosses to get there.
pub(crate) const PANEL_GAP: f32 = 6.0;

/// One held item in the panel.
pub(crate) struct ItemSlot {
    pub rect: Rect,
    pub serial: u32,
    /// Where to click to give it up, when its holder may.
    pub drop: Option<Rect>,
    /// Where to click to give it to someone in the room.
    pub give: Option<Rect>,
}

pub(crate) struct PanelLayout {
    pub rect: Rect,
    /// Where the conditions are listed, if there are any.
    pub conditions: Option<Vec2>,
    pub slots: Vec<ItemSlot>,
}

impl Map {
    /// Where the panel of the member at `index` in `party` goes, in UI units: under their
    /// portrait, and kept on screen.
    pub(crate) fn stat_panel(&self, index: usize, viewport: Vec2) -> Option<PanelLayout> {
        let mut portraits = self.portraits(viewport).into_iter();
        let (_, portrait, side) = portraits.find(|&(at, ..)| at == index)?;
        let member = self.game.party.get(index)?;
        let points = member.stats.might.values().len() + 1;
        let width = 2.0 * STATS_PAD + STAT_NAMES + points as f32 * TRACK_STEP;
        let left = portrait.x.min(self.status_width(viewport) - width).max(4.0);
        let top = portrait.y + side + PANEL_GAP;

        let mut height = STATS_HEADER + 4.0 * STAT_ROW;
        let conditions = (!member.conditions.is_empty()).then(|| {
            let at = vec2(left + STATS_PAD, top + height);
            height += 10.0 * member.conditions.len() as f32 + 4.0;
            at
        });

        // Only whoever's turn it is can give things up, and not in the middle of a card.
        let droppable = self.pinned == Some(index) && index == self.game.active && self.game.idle();
        let per_row = ((width - 2.0 * STATS_PAD + SLOT_GAP) / (SLOT + SLOT_GAP)) as usize;
        let row_height = SLOT + DROP + SLOT_GAP;
        let items = member.inventory.items();
        let slots = items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let at = vec2(
                    left + STATS_PAD + (i % per_row) as f32 * (SLOT + SLOT_GAP),
                    top + height + (i / per_row) as f32 * row_height,
                );
                let drop = (droppable && item.droppable)
                    .then(|| layout::rect(at + vec2(0.0, SLOT), vec2(SLOT / 2.0, DROP)));
                let give = (droppable && item.tradable && !self.game.people_here().is_empty())
                    .then(|| layout::rect(at + vec2(SLOT / 2.0, SLOT), vec2(SLOT / 2.0, DROP)));
                ItemSlot {
                    rect: layout::rect(at, Vec2::splat(SLOT)),
                    serial: item.serial(),
                    drop,
                    give,
                }
            })
            .collect();
        height += items.len().div_ceil(per_row) as f32 * row_height + STATS_PAD / 2.0;

        Some(PanelLayout {
            rect: layout::rect(vec2(left, top), vec2(width, height)),
            conditions,
            slots,
        })
    }
}
