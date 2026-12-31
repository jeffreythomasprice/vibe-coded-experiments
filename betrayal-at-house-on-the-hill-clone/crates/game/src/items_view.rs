//! The dialog of what the active character holds: each item with what it does, and
//! buttons to use it, give it to someone in the room or drop it. A long list scrolls.

use camera::Rect;
use glam::{Vec2, vec2};

use crate::gfx::{DrawList, FontId, SpriteId, SpriteTable, WHITE};
use crate::ui::layout::{self, Column};
use crate::ui::scroll::{BAR, Scrollbar};
use crate::ui::widgets::{self, Button, Style};
use crate::ui::{self, CARD_LAYER, theme, ui_scale, wrap};

const WIDTH: f32 = 360.0;
const PAD: f32 = 10.0;
const PICTURE: f32 = 28.0;
const BUTTON_HEIGHT: f32 = 22.0;
const ROW_BUTTON: f32 = 16.0;
const ROW_BUTTON_WIDTH: f32 = 44.0;
const GAP: f32 = 6.0;

/// One held item, and what can be done with it.
pub(crate) struct ItemInfo {
    pub serial: u32,
    pub picture: Option<SpriteId>,
    pub name: String,
    /// What is printed on it.
    pub rules: String,
    /// It can be used right now.
    pub usable: bool,
    /// It is never used, so has no button for it.
    pub passive: bool,
    pub giveable: bool,
    pub droppable: bool,
    /// The card as it is shown when used, to read without using it.
    pub card: Vec<String>,
}

/// What a click on the dialog does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ItemControl {
    Use(u32),
    Give(u32),
    Drop(u32),
    Close,
}

struct Row {
    rect: Rect,
    picture: Option<SpriteId>,
    title: Vec<String>,
    lines: Vec<String>,
    focused: bool,
    buttons: Vec<(Button, ItemControl)>,
    card: Vec<String>,
}

/// An item with its text broken to the width there is.
struct Wrapped<'a> {
    info: &'a ItemInfo,
    title: Vec<String>,
    lines: Vec<String>,
}

impl Wrapped<'_> {
    fn height(&self) -> f32 {
        let text = 10.0 * (self.title.len() + self.lines.len()) as f32 + 8.0;
        text.max(PICTURE + 8.0) + ROW_BUTTON + 4.0
    }
}

pub(crate) struct ItemsLayout {
    pub(crate) panel: Rect,
    title: (Vec<String>, Vec2),
    rows: Vec<Row>,
    pub(crate) buttons: Vec<(Button, ItemControl)>,
    /// Set when there are more items than fit.
    pub(crate) scroll: Option<Scrollbar>,
}

impl ItemsLayout {
    /// `focus` is the item to outline, and `scroll` the first one shown.
    pub fn new(
        title: &str,
        items: &[ItemInfo],
        focus: Option<u32>,
        scroll: usize,
        table: &SpriteTable,
        font: FontId,
        viewport: Vec2,
    ) -> Self {
        let window = viewport / ui_scale(viewport);
        let inner = WIDTH - 2.0 * PAD;
        let left = ((window.x - WIDTH) / 2.0).round();
        let wrapped = |text: &str, scale: f32, width: f32| wrap(table, font, text, scale, width);

        // Laid out from zero, then moved to the middle once the height is known.
        let mut column = Column::new(vec2(left + PAD, PAD), inner, GAP);
        let name = wrapped(title, 2.0, inner);
        let name_at = column.next(20.0 * name.len() as f32).min;
        let start = column.bottom() + GAP;

        let wrap_items = |beside: f32| -> Vec<Wrapped> {
            items
                .iter()
                .map(|info| Wrapped {
                    info,
                    title: wrapped(&info.name, 1.0, beside),
                    lines: wrapped(&info.rules, 1.0, beside),
                })
                .collect()
        };
        let heights =
            |items: &[Wrapped]| -> Vec<f32> { items.iter().map(|i| i.height() + GAP).collect() };
        let room = window.y - start - BUTTON_HEIGHT - 3.0 * GAP - 2.0 * PAD;
        let beside = inner - PICTURE - 16.0;
        let mut shown = wrap_items(beside);
        let scrolling = heights(&shown).iter().sum::<f32>() - GAP > room;
        if scrolling {
            shown = wrap_items(beside - BAR - GAP);
        }

        let mut places = 0..shown.len();
        let mut view = None;
        if scrolling {
            let bar = Scrollbar::new(
                layout::rect(
                    vec2(left + WIDTH - PAD - BAR, start),
                    vec2(BAR, (room - GAP).max(1.0)),
                ),
                heights(&shown),
                room,
                scroll,
            );
            places = bar.shown();
            view = Some(bar);
        }
        let mut rows = Vec::new();
        for place in places {
            let item = &shown[place];
            let mut rect = column.next(item.height());
            if scrolling {
                rect.max.x -= BAR + GAP;
            }
            rows.push(Self::row(item, rect, focus));
        }
        // The same height whatever is scrolled to, so that the buttons stay put.
        let height = if scrolling {
            (start + room - GAP + PAD).round()
        } else {
            (column.bottom() + PAD).round()
        };

        let under = GAP + BUTTON_HEIGHT;
        let top = ((window.y - height - under) / 2.0).max(4.0).round();
        let down = vec2(0.0, top);
        let moved = |rect: Rect| Rect {
            min: rect.min + down,
            max: rect.max + down,
        };
        let close_width = 70.0;
        let close = layout::rect(
            vec2(
                (window.x / 2.0 - close_width / 2.0).round(),
                top + height + GAP,
            ),
            vec2(close_width, BUTTON_HEIGHT),
        );

        for row in &mut rows {
            row.rect = moved(row.rect);
            for (button, _) in &mut row.buttons {
                button.rect = moved(button.rect);
            }
        }
        Self {
            panel: moved(layout::rect(vec2(left, 0.0), vec2(WIDTH, height))),
            title: (name, name_at + down),
            rows,
            buttons: vec![(Button::new(close, "Close", Style::Go), ItemControl::Close)],
            scroll: view.map(|bar| bar.moved(down)),
        }
    }

    /// One item's row, and the buttons along its bottom.
    fn row(item: &Wrapped, rect: Rect, focus: Option<u32>) -> Row {
        let info = item.info;
        let use_style = if info.usable {
            Style::Go
        } else {
            Style::Disabled
        };
        let wanted = [
            (
                "Use",
                use_style,
                ItemControl::Use(info.serial),
                !info.passive,
            ),
            (
                "Give",
                Style::Plain,
                ItemControl::Give(info.serial),
                info.giveable,
            ),
            (
                "Drop",
                Style::Plain,
                ItemControl::Drop(info.serial),
                info.droppable,
            ),
        ];
        let mut x = rect.min.x + PICTURE + 10.0;
        let y = rect.max.y - 2.0 - ROW_BUTTON;
        let mut buttons = Vec::new();
        for (text, style, control, shown) in wanted {
            if !shown {
                continue;
            }
            let at = layout::rect(vec2(x, y), vec2(ROW_BUTTON_WIDTH, ROW_BUTTON));
            buttons.push((Button::new(at, text, style), control));
            x += ROW_BUTTON_WIDTH + GAP;
        }
        Row {
            rect,
            picture: info.picture,
            title: item.title.clone(),
            lines: item.lines.clone(),
            focused: focus == Some(info.serial),
            buttons,
            card: info.card.clone(),
        }
    }

    /// The buttons of the item rows shown, in order.
    #[cfg(test)]
    pub fn row_buttons(&self) -> Vec<ItemControl> {
        let all = self.rows.iter().flat_map(|row| row.buttons.iter());
        all.map(|&(_, control)| control).collect()
    }

    /// Where the button for `control` is, if it is shown and can be pressed.
    #[cfg(test)]
    pub fn button_rect(&self, control: ItemControl) -> Option<Rect> {
        let all = self.rows.iter().flat_map(|row| row.buttons.iter());
        all.chain(self.buttons.iter())
            .find(|(button, each)| *each == control && button.style != Style::Disabled)
            .map(|(button, _)| button.rect)
    }

    /// The button at `at`, in UI units.
    pub fn control_at(&self, at: Vec2) -> Option<ItemControl> {
        let all = self.rows.iter().flat_map(|row| row.buttons.iter());
        all.chain(self.buttons.iter())
            .find(|(button, _)| button.hit(at))
            .map(|&(_, control)| control)
    }

    /// The card of the item whose row `at` is on, anywhere on it, and where to put it: just
    /// beside the dialog, level with the row.
    pub fn tip_at(&self, at: Vec2) -> Option<(&[String], Rect)> {
        let row = self.rows.iter().find(|row| ui::contains(row.rect, at))?;
        let x = self.panel.max.x + 4.0;
        let anchor = Rect {
            min: vec2(x, row.rect.min.y),
            max: vec2(x, row.rect.min.y),
        };
        Some((&row.card, anchor))
    }

    /// Whether `at` is on the dialog or one of its buttons.
    pub fn covers(&self, at: Vec2) -> bool {
        ui::contains(self.panel, at)
            || self
                .buttons
                .iter()
                .any(|(button, _)| ui::contains(button.rect, at))
    }

    pub fn draw(&self, list: &mut DrawList, font: FontId, pointer: Option<Vec2>) {
        widgets::panel(list, self.panel, theme::EDGE, CARD_LAYER);
        let middle = (self.panel.min.x + self.panel.max.x) / 2.0;
        let (title, at) = &self.title;
        for (row, line) in title.iter().enumerate() {
            let at = vec2(middle, at.y + 20.0 * row as f32);
            widgets::text_centered(list, font, line, at, 2.0, theme::ACCENT, CARD_LAYER);
        }
        for row in &self.rows {
            widgets::fill(list, row.rect, theme::BACKING, CARD_LAYER);
            if row.focused {
                widgets::outline(list, row.rect, theme::ACCENT, CARD_LAYER);
            }
            if let Some(picture) = row.picture {
                let at = row.rect.min + Vec2::splat(4.0);
                widgets::image(list, picture, at, Vec2::splat(PICTURE), CARD_LAYER);
            }
            let at = row.rect.min + vec2(PICTURE + 10.0, 4.0);
            ui::lines(list, font, &row.title, at, theme::ACCENT, CARD_LAYER);
            let at = at + vec2(0.0, 10.0 * row.title.len() as f32);
            ui::lines(list, font, &row.lines, at, WHITE, CARD_LAYER);
            for (button, _) in &row.buttons {
                button.draw(list, font, pointer, 1.0, CARD_LAYER);
            }
        }
        if let Some(bar) = &self.scroll {
            bar.draw(list, pointer, CARD_LAYER);
        }
        for (button, _) in &self.buttons {
            button.draw(list, font, pointer, 1.0, CARD_LAYER);
        }
    }
}
