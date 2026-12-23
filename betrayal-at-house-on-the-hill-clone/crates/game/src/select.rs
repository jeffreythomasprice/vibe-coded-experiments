//! The first screen: picking who will play, from a grid of portraits.

use std::collections::BTreeSet;

use camera::Rect;
use data::GameData;
use glam::{Vec2, vec2};

use crate::gfx::{Color, DrawList, FontId, Sprite, SpriteId, SpriteTable, WHITE};
use crate::ui::widgets::{Button, Style};
use crate::ui::{UI_LAYER, contains, label, ui_scale, wrap};

const TITLE: &str = "Choose who will enter the house";
const START: &str = "Start";
const NOBODY: &str = "Select at least one";

/// The width and height of a portrait.
const PORTRAIT: f32 = 96.0;
/// The space one character takes: a portrait, and a name of up to three lines.
const CELL: Vec2 = vec2(116.0, 136.0);
const BUTTON: Vec2 = vec2(160.0, 32.0);
/// Above the grid, for the title.
const HEADER: f32 = 40.0;
/// Between the grid and the button.
const FOOTER: f32 = 16.0;

const EDGE: Color = [90, 85, 75, 255];
const HOVER_EDGE: Color = [200, 195, 180, 255];
const SELECTED_EDGE: Color = [240, 190, 70, 255];
const SELECTED_BACKING: Color = [240, 190, 70, 70];
/// Over the portraits not picked.
const UNSELECTED_TINT: Color = [150, 150, 150, 255];

struct Entry {
    name: String,
    portrait: SpriteId,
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
    /// For each entry, the place of the other character it cannot be picked with.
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

    pub fn cursor_moved(&mut self, to: Option<Vec2>) {
        self.cursor = to;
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
    /// the data's characters, once Start is clicked with at least one.
    pub fn click(&mut self, viewport: Vec2) -> Option<Vec<usize>> {
        let at = self.cursor? / ui_scale(viewport);
        let layout = self.layout(viewport);
        if contains(layout.start, at) {
            let chosen: Vec<usize> = self.selected.iter().copied().collect();
            return (!chosen.is_empty()).then_some(chosen);
        }
        if let Some(index) = layout.cells.iter().position(|&cell| contains(cell, at))
            && !self.selected.remove(&index)
        {
            // Only one of a pair can play.
            if let Some(pair) = self.pairs.get(index).copied().flatten() {
                self.selected.remove(&pair);
            }
            self.selected.insert(index);
        }
        None
    }

    pub fn draw(&self, ui: &mut DrawList, viewport: Vec2) {
        let layout = self.layout(viewport);
        let window = viewport / ui_scale(viewport);
        let pointer = self.cursor.map(|cursor| cursor / ui_scale(viewport));
        let hovered = |rect| pointer.is_some_and(|at| contains(rect, at));

        let title = wrap(ui.table(), self.font, TITLE, 2.0, window.x - 16.0);
        label(ui, self.font, &title, layout.title, 2.0, UI_LAYER);

        for (index, (entry, &cell)) in self.entries.iter().zip(&layout.cells).enumerate() {
            let selected = self.selected.contains(&index);
            let corner = cell.min + vec2((CELL.x - PORTRAIT) / 2.0, 4.0);
            let edge = if selected {
                ui.rect(cell.min, CELL - 2.0, SELECTED_BACKING, UI_LAYER);
                SELECTED_EDGE
            } else if hovered(cell) {
                HOVER_EDGE
            } else {
                EDGE
            };
            let width = Vec2::splat(if selected { 4.0 } else { 2.0 });
            ui.rect(
                corner - width,
                Vec2::splat(PORTRAIT) + 2.0 * width,
                edge,
                UI_LAYER,
            );
            let mut portrait = Sprite::new(entry.portrait, corner);
            portrait.layer = UI_LAYER;
            if !selected && !hovered(cell) {
                portrait.tint = UNSELECTED_TINT;
            }
            ui.sprite(portrait);

            let middle = cell.min.x + CELL.x / 2.0;
            let name = wrap(ui.table(), self.font, &entry.name, 1.0, CELL.x - 8.0);
            for (row, line) in name.iter().enumerate() {
                let x = middle - ui.text_width(self.font, line, 1.0) / 2.0;
                let y = corner.y + PORTRAIT + 8.0 + 10.0 * row as f32;
                ui.text(self.font, line, vec2(x, y).round(), 1.0, WHITE, UI_LAYER);
            }
        }

        let ready = !self.selected.is_empty();
        let style = if ready { Style::Go } else { Style::Disabled };
        let start = Button::new(layout.start, START, style);
        start.draw(ui, self.font, pointer, 2.0, UI_LAYER);
        if !ready {
            let below = vec2(layout.title.x, layout.start.max.y + 8.0);
            label(ui, self.font, &[NOBODY.to_owned()], below, 1.0, UI_LAYER);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gfx::test_bundle;

    const VIEWPORT: Vec2 = vec2(1600.0, 900.0);

    fn click(screen: &mut CharacterSelect, rect: Rect) -> Option<Vec<usize>> {
        let middle = (rect.min + rect.max) / 2.0;
        screen.cursor_moved(Some(middle * ui_scale(VIEWPORT)));
        screen.click(VIEWPORT)
    }

    #[test]
    fn starts_only_with_somebody_selected() -> Result<(), Box<dyn std::error::Error>> {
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
        assert_eq!(click(&mut screen, layout.start), Some(vec![1, 3]));

        click(&mut screen, cell(1)?);
        click(&mut screen, cell(3)?);
        assert_eq!(click(&mut screen, layout.start), None);
        Ok(())
    }

    #[test]
    fn only_one_of_a_pair_is_picked() -> Result<(), Box<dyn std::error::Error>> {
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

        click(&mut screen, cell(0)?);
        click(&mut screen, cell(4)?);
        // Picking the partner swaps them in.
        click(&mut screen, cell(partner)?);
        let mut chosen = vec![partner, 4];
        chosen.sort();
        assert_eq!(click(&mut screen, layout.start), Some(chosen));
        Ok(())
    }
}
