//! The first screen: picking who will play, from a grid of portraits.

use std::collections::BTreeSet;

use camera::Rect;
use data::GameData;
use glam::{Vec2, vec2};
use rules::turns::MIN_PLAYERS;

use crate::colors::{base, darken, lighten, shaded};
use crate::gfx::{Color, DrawList, FontId, Sprite, SpriteId, SpriteTable, WHITE};
use crate::scene::{Ctx, Scene, Transition};
use crate::scenes::game;
use crate::ui::layout::rect;
use crate::ui::widgets::{self, Button, Style};
use crate::ui::{UI_LAYER, contains, label, ui_scale, wrap};

const TITLE: &str = "Choose who will enter the house";
const START: &str = "Start";

/// The width and height of a portrait.
const PORTRAIT: f32 = 96.0;
/// The space one character takes: a portrait, and a name of up to three lines.
const CELL: Vec2 = vec2(116.0, 136.0);
const BUTTON: Vec2 = vec2(160.0, 32.0);
/// Above the grid, for the title.
const HEADER: f32 = 40.0;
/// Between the grid and the button.
const FOOTER: f32 = 16.0;

/// Over the portraits not picked.
const UNSELECTED_TINT: Color = [150, 150, 150, 255];
/// How much of its color the edge of a portrait not picked keeps.
const UNSELECTED_DARKEN: f32 = 0.45;
const SELECTED_LIGHTEN: f32 = 0.3;
/// The alpha of the color behind a portrait picked.
const SELECTED_BACKING_ALPHA: u8 = 70;

struct Entry {
    name: String,
    portrait: SpriteId,
    /// What marks them, before being told apart from their pair.
    color: Color,
}

/// Where everything is, in UI units.
struct SelectLayout {
    title: Vec2,
    /// One for each character, the whole of what can be clicked.
    cells: Vec<Rect>,
    start: Rect,
}

pub(crate) struct CharacterSelect {
    font: FontId,
    /// In the order of the data.
    entries: Vec<Entry>,
    selected: BTreeSet<usize>,
    /// For each entry, the place of the other character it shares a color with.
    pairs: Vec<Option<usize>>,
    /// In device pixels, when the pointer is over the page.
    cursor: Option<Vec2>,
}

impl CharacterSelect {
    pub fn new(data: &GameData, table: &mut SpriteTable, font: FontId) -> Self {
        let entries = data
            .characters
            .iter()
            .map(|character| Entry {
                name: character.name.clone(),
                portrait: table.resolve(&format!("portraits/{}", character.id)),
                color: base(character.color),
            })
            .collect();
        let pairs = data
            .characters
            .iter()
            .map(|character| {
                data.characters
                    .iter()
                    .position(|other| other.id == character.pair)
            })
            .collect();
        Self {
            font,
            entries,
            pairs,
            selected: BTreeSet::new(),
            cursor: None,
        }
    }

    /// What to tell the player about those picked, one for each pair with both picked.
    /// It does not stop them starting.
    fn warnings(&self) -> Vec<String> {
        let names = |index: usize| self.entries.get(index).map(|entry| entry.name.as_str());
        self.selected
            .iter()
            .filter_map(|&index| {
                let pair = self.pairs.get(index).copied().flatten()?;
                if pair < index || !self.selected.contains(&pair) {
                    return None;
                }
                let (a, b) = names(index).zip(names(pair))?;
                Some(format!(
                    "Both {a} and {b} are selected. Normally only one of the two can play at a time."
                ))
            })
            .collect()
    }

    /// The grid and button in the middle of the window, with as many columns as fit, but
    /// no more than makes two rows.
    fn layout(&self, viewport: Vec2) -> SelectLayout {
        let window = viewport / ui_scale(viewport);
        let count = self.entries.len();
        let fit = (window.x / CELL.x) as usize;
        let columns = fit.min(count.div_ceil(2)).max(1);
        let rows = count.div_ceil(columns);
        let grid = vec2(columns as f32, rows as f32) * CELL;
        let height = HEADER + grid.y + FOOTER + BUTTON.y;
        let top = ((window.y - height) / 2.0).max(8.0).round();
        let left = ((window.x - grid.x) / 2.0).round();

        let cells = (0..count)
            .map(|index| {
                let slot = vec2((index % columns) as f32, (index / columns) as f32);
                let min = vec2(left, top + HEADER) + slot * CELL;
                Rect {
                    min,
                    max: min + CELL,
                }
            })
            .collect();
        let min = vec2(
            ((window.x - BUTTON.x) / 2.0).round(),
            top + HEADER + grid.y + FOOTER,
        );
        SelectLayout {
            title: vec2((window.x / 2.0).round(), top),
            cells,
            start: Rect {
                min,
                max: min + BUTTON,
            },
        }
    }

    /// Picks or drops the character under the pointer. Returns those picked, as places in
    /// the data's characters, once Start is clicked with at least [`MIN_PLAYERS`].
    fn press(&mut self, viewport: Vec2) -> Option<Vec<usize>> {
        let at = self.cursor? / ui_scale(viewport);
        let layout = self.layout(viewport);
        if contains(layout.start, at) {
            let chosen: Vec<usize> = self.selected.iter().copied().collect();
            return (chosen.len() >= MIN_PLAYERS).then_some(chosen);
        }
        if let Some(index) = layout.cells.iter().position(|&cell| contains(cell, at))
            && !self.selected.remove(&index)
        {
            self.selected.insert(index);
        }
        None
    }

    fn draw_screen(&self, ui: &mut DrawList, viewport: Vec2) {
        let layout = self.layout(viewport);
        let window = viewport / ui_scale(viewport);
        let pointer = self.cursor.map(|cursor| cursor / ui_scale(viewport));
        let hovered = |rect| pointer.is_some_and(|at| contains(rect, at));

        let title = wrap(ui.table(), self.font, TITLE, 2.0, window.x - 16.0);
        label(ui, self.font, &title, layout.title, 2.0, UI_LAYER);

        for (index, (entry, &cell)) in self.entries.iter().zip(&layout.cells).enumerate() {
            let selected = self.selected.contains(&index);
            let corner = cell.min + vec2((CELL.x - PORTRAIT) / 2.0, 4.0);
            // Both of a pair playing get shades of their color.
            let partner = self
                .pairs
                .get(index)
                .copied()
                .flatten()
                .filter(|pair| self.selected.contains(pair));
            let color = shaded(entry.color, index, partner);
            let edge = if selected {
                let mut backing = color;
                backing[3] = SELECTED_BACKING_ALPHA;
                ui.rect(cell.min, CELL - 2.0, backing, UI_LAYER);
                lighten(color, SELECTED_LIGHTEN)
            } else if hovered(cell) {
                color
            } else {
                darken(color, UNSELECTED_DARKEN)
            };
            let width = if selected { 4.0 } else { 2.0 };
            let frame = rect(corner, Vec2::splat(PORTRAIT));
            widgets::border(ui, frame, width, edge, UI_LAYER);
            let mut portrait = Sprite::new(entry.portrait, corner);
            portrait.layer = UI_LAYER;
            if !selected && !hovered(cell) {
                portrait.tint = UNSELECTED_TINT;
            }
            ui.sprite(portrait);

            let middle = cell.min.x + CELL.x / 2.0;
            let name = wrap(ui.table(), self.font, &entry.name, 1.0, CELL.x - 8.0);
            for (row, line) in name.iter().enumerate() {
                let y = corner.y + PORTRAIT + 8.0 + 10.0 * row as f32;
                widgets::text_centered(ui, self.font, line, vec2(middle, y), 1.0, WHITE, UI_LAYER);
            }
        }

        let ready = self.selected.len() >= MIN_PLAYERS;
        let style = if ready { Style::Go } else { Style::Disabled };
        let start = Button::new(layout.start, START, style);
        start.draw(ui, self.font, pointer, 2.0, UI_LAYER);
        let mut below = vec2(layout.title.x, layout.start.max.y + 8.0);
        let mut notes = self.warnings();
        if !ready {
            notes.insert(0, format!("Select at least {MIN_PLAYERS}"));
        }
        for note in notes {
            let lines = wrap(ui.table(), self.font, &note, 1.0, window.x - 16.0);
            label(ui, self.font, &lines, below, 1.0, UI_LAYER);
            below.y += 10.0 * lines.len() as f32 + 6.0;
        }
    }
}

impl Scene for CharacterSelect {
    fn name(&self) -> &'static str {
        "select"
    }

    fn cursor_moved(&mut self, to: Option<Vec2>, _viewport: Vec2) {
        self.cursor = to;
    }

    fn click(&mut self, ctx: &mut Ctx, viewport: Vec2) -> Transition {
        let Some(chosen) = self.press(viewport) else {
            return Transition::None;
        };
        match game::start(ctx, &chosen) {
            Ok(map) => Transition::Replace(Box::new(map)),
            Err(error) => {
                tracing::error!(%error, "cannot start the game");
                Transition::None
            }
        }
    }

    fn draw(&self, _world: &mut DrawList, ui: &mut DrawList, viewport: Vec2, _time: f32) {
        self.draw_screen(ui, viewport);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::test_bundle;

    const VIEWPORT: Vec2 = vec2(1600.0, 900.0);

    fn click(screen: &mut CharacterSelect, rect: Rect) -> Option<Vec<usize>> {
        let middle = (rect.min + rect.max) / 2.0;
        screen.cursor_moved(Some(middle * ui_scale(VIEWPORT)), VIEWPORT);
        screen.press(VIEWPORT)
    }

    #[test]
    fn starts_only_with_enough_selected() -> Result<(), Box<dyn std::error::Error>> {
        let data: GameData = include_str!("../../../data.toml").parse()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut screen = CharacterSelect::new(&data, &mut table, font);
        let layout = screen.layout(VIEWPORT);
        assert_eq!(layout.cells.len(), data.characters.len());
        let cell = |index: usize| layout.cells.get(index).copied().ok_or("no cell");

        assert_eq!(click(&mut screen, layout.start), None);
        assert_eq!(click(&mut screen, cell(3)?), None);
        assert_eq!(click(&mut screen, cell(1)?), None);
        assert_eq!(click(&mut screen, cell(5)?), None);
        // Clicking again drops them.
        assert_eq!(click(&mut screen, cell(5)?), None);
        // Two are too few.
        assert_eq!(click(&mut screen, layout.start), None);
        click(&mut screen, cell(5)?);
        assert_eq!(click(&mut screen, layout.start), Some(vec![1, 3, 5]));
        Ok(())
    }

    #[test]
    fn both_of_a_pair_can_be_picked_with_a_warning() -> Result<(), Box<dyn std::error::Error>> {
        let data: GameData = include_str!("../../../data.toml").parse()?;
        let mut table = SpriteTable::default();
        table.install(&test_bundle(&["white", "missing"]));
        let font = table.resolve_font("gameboy");
        let mut screen = CharacterSelect::new(&data, &mut table, font);
        let layout = screen.layout(VIEWPORT);
        let cell = |index: usize| layout.cells.get(index).copied().ok_or("no cell");
        let partner = data
            .characters
            .iter()
            .position(|c| c.id == data.characters[0].pair)
            .ok_or("no partner")?;
        let other = (0..data.characters.len())
            .find(|&i| i != 0 && i != partner)
            .ok_or("no third")?;

        click(&mut screen, cell(0)?);
        click(&mut screen, cell(other)?);
        assert!(screen.warnings().is_empty());
        click(&mut screen, cell(partner)?);
        let warnings = screen.warnings();
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains(&data.characters[0].name));
        assert!(warnings[0].contains(&data.characters[partner].name));
        // Starting is still allowed.
        let mut chosen = vec![0, partner, other];
        chosen.sort();
        assert_eq!(click(&mut screen, layout.start), Some(chosen));

        // Both of a second pair adds a second warning.
        let again = data
            .characters
            .iter()
            .position(|c| c.id == data.characters[other].pair)
            .ok_or("no partner")?;
        click(&mut screen, cell(again)?);
        assert_eq!(screen.warnings().len(), 2);
        Ok(())
    }
}
