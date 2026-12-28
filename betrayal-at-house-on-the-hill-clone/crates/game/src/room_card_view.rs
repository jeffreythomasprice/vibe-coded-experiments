//! A room being read, as a card: its name and text, and the cards that were drawn in it,
//! each of which can be opened. A long list of cards scrolls.

use camera::Rect;
use glam::{Vec2, vec2};

use crate::gfx::{DrawList, FontId, SpriteId, SpriteTable, WHITE};
use crate::ui::layout::{self, Column};
use crate::ui::scroll::{BAR, Scrollbar};
use crate::ui::widgets::{self, Button, Style};
use crate::ui::{self, CARD_LAYER, theme, ui_scale, wrap};

const WIDTH: f32 = 320.0;
const PAD: f32 = 10.0;
const PICTURE: f32 = 28.0;
const BUTTON_HEIGHT: f32 = 22.0;
const GAP: f32 = 6.0;
/// What is said of a room with no text in which nothing has been drawn.
pub(crate) const NOTHING: &str = "Nothing in this room";

/// One card drawn in the room.
pub(crate) struct CardLine {
    /// Its place in the game's history.
    pub place: usize,
    pub picture: Option<SpriteId>,
    pub title: String,
    /// Who drew it, and where it has got to.
    pub lines: Vec<String>,
}

/// What there is to say about a room.
pub(crate) struct RoomInfo {
    /// A small line above the name, for a room that is shown for another reason.
    pub banner: Option<String>,
    pub name: String,
    pub text: Option<String>,
    /// What else is known of the room, a line each.
    pub details: Vec<String>,
    pub cards: Vec<CardLine>,
}

/// What a click on a room being read does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RoomControl {
    Card(usize),
    Close,
}

struct Row {
    rect: Rect,
    place: usize,
    picture: Option<SpriteId>,
    title: Vec<String>,
    lines: Vec<String>,
}

impl Row {
    fn height(title: &[String], lines: &[String]) -> f32 {
        (10.0 * (title.len() + lines.len()) as f32 + 6.0).max(PICTURE + 8.0)
    }
}

pub(crate) struct RoomLayout {
    pub(crate) panel: Rect,
    banner: Option<(String, Vec2)>,
    name: (Vec<String>, Vec2),
    pub(crate) text: (Vec<String>, Vec2),
    details: (Vec<String>, Vec2),
    rows: Vec<Row>,
    pub(crate) buttons: Vec<(Button, RoomControl)>,
    /// Set when there are more cards than fit.
    pub(crate) scroll: Option<Scrollbar>,
}

impl RoomLayout {
    pub fn new(
        info: &RoomInfo,
        scroll: usize,
        table: &SpriteTable,
        font: FontId,
        viewport: Vec2,
    ) -> Self {
        let window = viewport / ui_scale(viewport);
        let inner = WIDTH - 2.0 * PAD;
        let left = ((window.x - WIDTH) / 2.0).round();
        let tall = |lines: &[String]| 10.0 * lines.len() as f32;
        let wrapped = |text: &str, scale: f32, width: f32| wrap(table, font, text, scale, width);

        // Laid out from zero, then moved to the middle once the height is known.
        let mut column = Column::new(vec2(left + PAD, PAD), inner, GAP);
        let banner = info
            .banner
            .as_ref()
            .map(|banner| (banner.clone(), column.next(10.0).min));
        let name = wrapped(&info.name, 2.0, inner);
        let name_at = column.next(2.0 * tall(&name)).min;
        let text = match &info.text {
            Some(text) => wrapped(text, 1.0, inner),
            None if info.cards.is_empty() && info.details.is_empty() => {
                wrapped(NOTHING, 1.0, inner)
            }
            None => Vec::new(),
        };
        let text_at = if text.is_empty() {
            Vec2::ZERO
        } else {
            column.next(tall(&text)).min
        };
        let details: Vec<String> = info
            .details
            .iter()
            .flat_map(|line| wrapped(line, 1.0, inner))
            .collect();
        let details_at = if details.is_empty() {
            Vec2::ZERO
        } else {
            column.next(tall(&details)).min
        };

        // The cards are listed in what is left of the screen, and scroll if they are too many.
        let beside = inner - PICTURE - 16.0;
        let wrap_cards = |beside: f32| -> Vec<(&CardLine, Vec<String>, Vec<String>)> {
            info.cards
                .iter()
                .map(|card| {
                    let title = wrapped(&card.title, 1.0, beside);
                    let lines = card
                        .lines
                        .iter()
                        .flat_map(|line| wrapped(line, 1.0, beside))
                        .collect();
                    (card, title, lines)
                })
                .collect()
        };
        let room = window.y - column.bottom() - BUTTON_HEIGHT - 3.0 * GAP - 2.0 * PAD;
        let heights = |cards: &[(&CardLine, Vec<String>, Vec<String>)]| -> Vec<f32> {
            cards
                .iter()
                .map(|(_, title, lines)| Row::height(title, lines) + GAP)
                .collect()
        };
        let mut wrapped_cards = wrap_cards(beside);
        let scrolling = heights(&wrapped_cards).iter().sum::<f32>() - GAP > room;
        if scrolling {
            wrapped_cards = wrap_cards(beside - BAR - GAP);
        }
        let heights = heights(&wrapped_cards);
        let start = column.bottom() + GAP;

        let mut rows = Vec::new();
        let mut view = None;
        if scrolling {
            let bar = Scrollbar::new(
                layout::rect(
                    vec2(left + WIDTH - PAD - BAR, start),
                    vec2(BAR, (room - GAP).max(1.0)),
                ),
                heights,
                room,
                scroll,
            );
            for place in bar.shown() {
                let (card, title, lines) = &wrapped_cards[place];
                let mut rect = column.next(Row::height(title, lines));
                rect.max.x -= BAR + GAP;
                rows.push(Row {
                    rect,
                    place: card.place,
                    picture: card.picture,
                    title: title.clone(),
                    lines: lines.clone(),
                });
            }
            view = Some(bar);
        } else {
            for (card, title, lines) in &wrapped_cards {
                rows.push(Row {
                    rect: column.next(Row::height(title, lines)),
                    place: card.place,
                    picture: card.picture,
                    title: title.clone(),
                    lines: lines.clone(),
                });
            }
        }
        // The same height whatever is scrolled to, so that the buttons stay put.
        let height = if scrolling {
            (start + room - GAP + PAD).round()
        } else {
            (column.bottom() + PAD).round()
        };

        let wanted = [("Close".to_owned(), Style::Go, RoomControl::Close, 70.0)];

        let under = GAP + BUTTON_HEIGHT;
        let top = ((window.y - height - under) / 2.0).max(4.0).round();
        let down = vec2(0.0, top);
        let moved = |rect: Rect| Rect {
            min: rect.min + down,
            max: rect.max + down,
        };
        let scroll = view.map(|bar| bar.moved(down));
        let total = wanted.iter().map(|(.., width)| width + GAP).sum::<f32>() - GAP;
        let mut x = (window.x / 2.0 - total / 2.0).round();
        let buttons = wanted
            .into_iter()
            .map(|(text, style, control, width)| {
                let at = vec2(x, top + height + GAP);
                x += width + GAP;
                let rect = layout::rect(at, vec2(width, BUTTON_HEIGHT));
                (Button::new(rect, text, style), control)
            })
            .collect();

        Self {
            panel: moved(layout::rect(vec2(left, 0.0), vec2(WIDTH, height))),
            banner: banner.map(|(banner, at)| (banner, at + down)),
            name: (name, name_at + down),
            text: (text, text_at + down),
            details: (details, details_at + down),
            rows: rows
                .into_iter()
                .map(|row| Row {
                    rect: moved(row.rect),
                    ..row
                })
                .collect(),
            buttons,
            scroll,
        }
    }

    /// The same layout `by` further along.
    pub fn shifted(mut self, by: Vec2) -> Self {
        let moved = |rect: Rect| Rect {
            min: rect.min + by,
            max: rect.max + by,
        };
        self.panel = moved(self.panel);
        if let Some((_, at)) = &mut self.banner {
            *at += by;
        }
        self.name.1 += by;
        self.text.1 += by;
        self.details.1 += by;
        for row in &mut self.rows {
            row.rect = moved(row.rect);
        }
        for (button, _) in &mut self.buttons {
            button.rect = moved(button.rect);
        }
        self.scroll = self.scroll.map(|bar| bar.moved(by));
        self
    }

    /// The same layout with nothing to press, for a room shown as part of something else.
    pub fn without_buttons(mut self) -> Self {
        self.buttons.clear();
        self
    }

    /// Where each card listed is, in order.
    #[cfg(test)]
    pub fn row_rects(&self) -> Vec<Rect> {
        self.rows.iter().map(|row| row.rect).collect()
    }

    /// The card or button at `at`, in UI units.
    pub fn control_at(&self, at: Vec2) -> Option<RoomControl> {
        let button = self.buttons.iter().find(|(button, _)| button.hit(at));
        let row = self.rows.iter().find(|row| ui::contains(row.rect, at));
        button
            .map(|&(_, control)| control)
            .or_else(|| row.map(|row| RoomControl::Card(row.place)))
    }

    /// Whether `at` is on the card or one of its buttons.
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
        if let Some((banner, at)) = &self.banner {
            let at = vec2(middle, at.y);
            widgets::text_centered(list, font, banner, at, 1.0, theme::DIMMED, CARD_LAYER);
        }
        let (name, at) = &self.name;
        for (row, line) in name.iter().enumerate() {
            let at = vec2(middle, at.y + 20.0 * row as f32);
            widgets::text_centered(list, font, line, at, 2.0, theme::ACCENT, CARD_LAYER);
        }
        ui::lines(list, font, &self.text.0, self.text.1, WHITE, CARD_LAYER);
        let (details, at) = &self.details;
        ui::lines(list, font, details, *at, theme::DIMMED, CARD_LAYER);
        for row in &self.rows {
            let over = pointer.is_some_and(|at| ui::contains(row.rect, at));
            let fill = if over {
                theme::HIGHLIGHT
            } else {
                theme::BACKING
            };
            widgets::fill(list, row.rect, fill, CARD_LAYER);
            if let Some(picture) = row.picture {
                let at = row.rect.min + Vec2::splat(4.0);
                widgets::image(list, picture, at, Vec2::splat(PICTURE), CARD_LAYER);
            }
            let at = row.rect.min + vec2(PICTURE + 10.0, 4.0);
            ui::lines(list, font, &row.title, at, theme::ACCENT, CARD_LAYER);
            let at = at + vec2(0.0, 10.0 * row.title.len() as f32);
            ui::lines(list, font, &row.lines, at, theme::DIMMED, CARD_LAYER);
        }
        if let Some(bar) = &self.scroll {
            bar.draw(list, pointer, CARD_LAYER);
        }
        for (button, _) in &self.buttons {
            button.draw(list, font, pointer, 1.0, CARD_LAYER);
        }
    }
}
