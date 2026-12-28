//! A scrollbar for a list of items of any height that is too long for the space it has.
//! There is no clipping, so it scrolls by whole items, and only those that fit are shown.

use std::ops::Range;

use camera::Rect;
use glam::{Vec2, vec2};

use super::widgets;
use super::{contains, theme};
use crate::gfx::DrawList;

/// How wide the bar is, in UI units.
pub(crate) const BAR: f32 = 6.0;
/// The least the thumb is tall, so that it can be grabbed.
const LEAST_THUMB: f32 = 12.0;
/// How far outside the track a press still counts as on it.
const SLACK: f32 = 3.0;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Scrollbar {
    pub track: Rect,
    heights: Vec<f32>,
    /// How tall the space for items is.
    view: f32,
    first: usize,
}

impl Scrollbar {
    pub fn new(track: Rect, heights: Vec<f32>, view: f32, first: usize) -> Self {
        let mut bar = Self {
            track,
            heights,
            view,
            first: 0,
        };
        bar.first = first.min(bar.max_first());
        bar
    }

    /// The same bar `by` further along.
    pub fn moved(mut self, by: Vec2) -> Self {
        self.track.min += by;
        self.track.max += by;
        self
    }

    /// The first item shown, once kept in range.
    pub fn first(&self) -> usize {
        self.first
    }

    /// The last first item: the one from which the rest just fit.
    pub fn max_first(&self) -> usize {
        let mut used = 0.0;
        let mut first = self.heights.len();
        while first > 0 && used + self.heights[first - 1] <= self.view {
            first -= 1;
            used += self.heights[first];
        }
        first.min(self.heights.len().saturating_sub(1))
    }

    /// The items that fit in the view from the first, which is always at least one.
    pub fn shown(&self) -> Range<usize> {
        let mut used = 0.0;
        let mut end = self.first;
        while let Some(height) = self.heights.get(end) {
            if used + height > self.view && end > self.first {
                break;
            }
            used += height;
            end += 1;
        }
        self.first..end
    }

    /// Whether everything fits, so that there is nothing to scroll.
    pub fn fits(&self) -> bool {
        self.max_first() == 0
    }

    fn total(&self) -> f32 {
        self.heights.iter().sum::<f32>().max(1.0)
    }

    fn offset(&self, first: usize) -> f32 {
        self.heights.iter().take(first).sum()
    }

    pub fn thumb(&self) -> Rect {
        let length = self.track.size().y;
        let total = self.total();
        let tall = (length * (self.view / total).min(1.0))
            .max(LEAST_THUMB)
            .min(length);
        let top = self.track.min.y + (length - tall) * self.offset(self.first) / self.reach();
        Rect {
            min: vec2(self.track.min.x, top),
            max: vec2(self.track.max.x, top + tall),
        }
    }

    /// How far the first item can move, in the heights' units.
    fn reach(&self) -> f32 {
        self.offset(self.max_first()).max(1.0)
    }

    /// The first item for a thumb whose top is at `y`, as dragged.
    pub fn first_at(&self, y: f32) -> usize {
        let thumb = self.thumb().size().y;
        let span = (self.track.size().y - thumb).max(1.0);
        let wanted = ((y - self.track.min.y) / span).clamp(0.0, 1.0) * self.reach();
        let mut best = 0;
        let mut distance = f32::MAX;
        for first in 0..=self.max_first() {
            let away = (self.offset(first) - wanted).abs();
            if away < distance {
                distance = away;
                best = first;
            }
        }
        best
    }

    /// Whether a press at `at` is on the bar.
    pub fn contains(&self, at: Vec2) -> bool {
        let wide = Rect {
            min: self.track.min - Vec2::splat(SLACK),
            max: self.track.max + Vec2::splat(SLACK),
        };
        !self.fits() && contains(wide, at)
    }

    /// How far down the thumb a press at `at` holds it: where it is on the thumb, or the
    /// middle of it when it is on the track.
    pub fn grab(&self, at: Vec2) -> f32 {
        let thumb = self.thumb();
        if contains(thumb, at) {
            at.y - thumb.min.y
        } else {
            thumb.size().y / 2.0
        }
    }

    pub fn draw(&self, list: &mut DrawList, pointer: Option<Vec2>, layer: i32) {
        if self.fits() {
            return;
        }
        widgets::fill(list, self.track, theme::BACKING, layer);
        let thumb = self.thumb();
        let over = pointer.is_some_and(|at| contains(thumb, at));
        let color = if over {
            theme::BUTTON_HOVER
        } else {
            theme::BUTTON
        };
        widgets::fill(list, thumb, color, layer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(first: usize) -> Scrollbar {
        let track = Rect {
            min: vec2(0.0, 0.0),
            max: vec2(BAR, 100.0),
        };
        // Twenty lines of 10 in a view of 50.
        Scrollbar::new(track, vec![10.0; 20], 50.0, first)
    }

    #[test]
    fn the_first_item_is_kept_in_range() {
        assert_eq!(bar(100).first(), 15);
        assert_eq!(bar(100).shown(), 15..20);
        assert_eq!(bar(0).shown(), 0..5);
    }

    #[test]
    fn a_list_that_fits_has_nothing_to_scroll() {
        let track = Rect {
            min: Vec2::ZERO,
            max: vec2(BAR, 100.0),
        };
        let bar = Scrollbar::new(track, vec![10.0; 3], 50.0, 2);
        assert!(bar.fits());
        assert_eq!(bar.first(), 0);
        assert!(!bar.contains(vec2(1.0, 1.0)));
    }

    #[test]
    fn the_thumb_goes_from_the_top_to_the_bottom() {
        assert_eq!(bar(0).thumb().min.y, 0.0);
        assert_eq!(bar(15).thumb().max.y, 100.0);
        assert!(bar(0).thumb().size().y < 100.0);
    }

    #[test]
    fn dragging_gives_back_the_item_it_was_drawn_at() {
        for first in 0..=15 {
            let bar = bar(first);
            assert_eq!(bar.first_at(bar.thumb().min.y), first);
        }
        assert_eq!(bar(0).first_at(1000.0), 15);
        assert_eq!(bar(7).first_at(-1000.0), 0);
    }

    #[test]
    fn tall_items_are_not_split() {
        let track = Rect {
            min: Vec2::ZERO,
            max: vec2(BAR, 100.0),
        };
        let bar = Scrollbar::new(track, vec![30.0, 30.0, 30.0, 30.0], 70.0, 0);
        assert_eq!(bar.shown(), 0..2);
        assert_eq!(bar.max_first(), 2);
    }
}
