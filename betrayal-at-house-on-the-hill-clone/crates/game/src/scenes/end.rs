//! Put over the game when it is over: how it ended, who was in it, and a way back to the
//! title. The board under it is still, and nothing can be done to it from here; the
//! player can only look at the house, or leave.

use camera::Rect;
use glam::{Vec2, vec2};

use crate::gfx::{Color, DrawList, FontId, Sprite, SpriteId, SpriteTable, WHITE};
use crate::map::Key;
use crate::scene::{Ctx, Scene, Transition};
use crate::scenes::title::{LOGO_PX, Title, horror_line};
use crate::ui::layout::rect;
use crate::ui::widgets::{self, Button, Style};
use crate::ui::{UI_LAYER, contains, theme, ui_scale, wrap};

const LOOK: &str = "Look at the house";
const BACK: &str = "Back to title";
const SHOW: &str = "Show the result";
const HINT: &str = "Drag, wheel or arrows to look around. Esc brings the result back.";

const PANEL_WIDTH: f32 = 600.0;
const PAD: f32 = 16.0;
const GAP: f32 = 10.0;
/// The side of a portrait.
const PORTRAIT: f32 = 64.0;
/// The space for one in the row, with their name under.
const CELL: Vec2 = vec2(88.0, 96.0);
const BUTTON: Vec2 = vec2(190.0, 32.0);
const SMALL_BUTTON: Vec2 = vec2(170.0, 24.0);
const VEIL: Color = [0, 0, 0, 170];
/// What the books say is shown in no more lines than this.
const MAX_WORDS: usize = 14;

/// What the end screen says about the cheats.
fn cheats_line(summary: &EndSummary) -> String {
    match (summary.cheats_ever, summary.cheats_on) {
        (false, _) => "Cheats: never used".to_owned(),
        (true, true) => "Cheats: used in this game (on at the end)".to_owned(),
        (true, false) => "Cheats: used in this game (off at the end)".to_owned(),
    }
}

/// One of the party, as the end screen shows them.
#[derive(Debug, Clone)]
pub(crate) struct EndMember {
    pub name: String,
    pub portrait: SpriteId,
    pub color: Color,
    /// Dead, and not got out of the house.
    pub dead: bool,
    pub escaped: bool,
    pub traitor: bool,
}

/// What the end screen says, as it was when the game ended.
#[derive(Debug, Clone)]
pub(crate) struct EndSummary {
    /// Who won, in a few words: `the heroes win`.
    pub headline: String,
    /// Why it ended.
    pub reason: Option<String>,
    /// Who won, when the haunt has winners of its own.
    pub winners: Vec<String>,
    /// What the books say to the winners.
    pub words: String,
    pub party: Vec<EndMember>,
    /// The cheats are on at the end.
    pub cheats_on: bool,
    /// The cheats were on at some point in the game.
    pub cheats_ever: bool,
    pub skull: SpriteId,
    pub escaped: SpriteId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// The result, over the board.
    Result,
    /// The board alone, to be looked around.
    Look,
}

/// Where everything is, in UI units.
struct EndLayout {
    panel: Rect,
    headline: Vec<String>,
    headline_top: f32,
    headline_scale: f32,
    reason: Vec<String>,
    reason_top: f32,
    words: Vec<String>,
    words_top: f32,
    cells: Vec<Rect>,
    cheats: String,
    cheats_top: f32,
    look: Rect,
    back: Rect,
    /// In looking mode: the button that brings the result back.
    show: Rect,
    window: Vec2,
}

pub(crate) struct EndScreen {
    summary: EndSummary,
    font: FontId,
    logo: FontId,
    mode: Mode,
    /// In device pixels, when the pointer is over the page.
    cursor: Option<Vec2>,
}

impl EndScreen {
    pub fn new(summary: EndSummary, ctx: &mut Ctx) -> Self {
        Self {
            summary,
            font: ctx.font,
            logo: ctx.table.resolve_font("horror"),
            mode: Mode::Result,
            cursor: None,
        }
    }

    fn layout(&self, table: &SpriteTable, viewport: Vec2) -> EndLayout {
        let window = viewport / ui_scale(viewport);
        let width = (window.x - 24.0).min(PANEL_WIDTH);
        let inner = width - 2.0 * PAD;
        let summary = &self.summary;

        let headline_text = summary.headline.to_uppercase();
        let headline_scale = 1.0;
        let headline = wrap(table, self.logo, &headline_text, headline_scale, inner);
        let headline_height = headline.len() as f32 * LOGO_PX * headline_scale;

        let mut reason_text = summary.reason.clone().unwrap_or_default();
        if !summary.winners.is_empty() {
            reason_text.push_str(&format!(" ({})", summary.winners.join(", ")));
        }
        let reason = wrap(table, self.font, &reason_text, 1.0, inner);

        let all_words = summary.words.replace('#', "");
        let mut words: Vec<String> = all_words
            .split("\n\n")
            .flat_map(|paragraph| {
                let mut lines = wrap(table, self.font, paragraph.trim(), 1.0, inner);
                lines.push(String::new());
                lines
            })
            .collect();
        while words.last().is_some_and(String::is_empty) {
            words.pop();
        }
        if words.len() > MAX_WORDS {
            words.truncate(MAX_WORDS);
            if let Some(last) = words.last_mut() {
                last.push_str("...");
            }
        }

        let party_height = CELL.y;
        let height = PAD
            + headline_height
            + GAP
            + 10.0 * reason.len() as f32
            + GAP
            + 10.0 * words.len() as f32
            + GAP
            + party_height
            + GAP
            + 10.0
            + GAP
            + BUTTON.y
            + PAD;
        let min = vec2(
            ((window.x - width) / 2.0).round(),
            ((window.y - height) / 2.0).max(8.0).round(),
        );
        let panel = rect(min, vec2(width, height));

        let headline_top = min.y + PAD;
        let reason_top = headline_top + headline_height + GAP;
        let words_top = reason_top + 10.0 * reason.len() as f32 + GAP;
        let party_top = words_top + 10.0 * words.len() as f32 + GAP;
        let count = summary.party.len() as f32;
        let left = (window.x - count * CELL.x) / 2.0;
        let cells = (0..summary.party.len())
            .map(|index| {
                rect(
                    vec2((left + index as f32 * CELL.x).round(), party_top),
                    CELL,
                )
            })
            .collect();

        let cheats_top = party_top + party_height + GAP;
        let buttons_top = cheats_top + 10.0 + GAP;
        let middle = window.x / 2.0;
        let look = rect(
            vec2(middle - GAP / 2.0 - BUTTON.x, buttons_top).round(),
            BUTTON,
        );
        let back = rect(vec2(middle + GAP / 2.0, buttons_top).round(), BUTTON);
        let show = rect(
            vec2(middle - SMALL_BUTTON.x / 2.0, window.y - 70.0).round(),
            SMALL_BUTTON,
        );
        EndLayout {
            panel,
            headline,
            headline_top,
            headline_scale,
            reason,
            reason_top,
            words,
            words_top,
            cells,
            cheats: cheats_line(summary),
            cheats_top,
            look,
            back,
            show,
            window,
        }
    }

    fn pointer(&self, viewport: Vec2) -> Option<Vec2> {
        self.cursor.map(|cursor| cursor / ui_scale(viewport))
    }

    fn draw_result(&self, ui: &mut DrawList, layout: &EndLayout, viewport: Vec2) {
        let pointer = self.pointer(viewport);
        ui.rect(Vec2::ZERO, layout.window, VEIL, UI_LAYER);
        widgets::panel(ui, layout.panel, theme::EDGE, UI_LAYER);
        let middle = ((layout.panel.min.x + layout.panel.max.x) / 2.0).round();

        let line = LOGO_PX * layout.headline_scale;
        for (row, text) in layout.headline.iter().enumerate() {
            let at = vec2(middle, layout.headline_top + row as f32 * line);
            horror_line(ui, self.logo, text, at, layout.headline_scale, 255);
        }
        for (row, text) in layout.reason.iter().enumerate() {
            let at = vec2(middle, layout.reason_top + 10.0 * row as f32);
            widgets::text_centered(ui, self.font, text, at, 1.0, theme::ACCENT, UI_LAYER);
        }
        for (row, text) in layout.words.iter().enumerate() {
            let at = vec2(middle, layout.words_top + 10.0 * row as f32);
            widgets::text_centered(ui, self.font, text, at, 1.0, WHITE, UI_LAYER);
        }

        for (member, cell) in self.summary.party.iter().zip(&layout.cells) {
            let corner = cell.min + vec2((CELL.x - PORTRAIT) / 2.0, 0.0);
            let edge = if member.dead {
                crate::colors::darken(member.color, 0.45)
            } else {
                member.color
            };
            widgets::border(ui, rect(corner, Vec2::splat(PORTRAIT)), 2.0, edge, UI_LAYER);
            let mut portrait = Sprite::new(member.portrait, corner);
            portrait.scale = Vec2::splat(PORTRAIT / 96.0);
            portrait.layer = UI_LAYER;
            if member.dead {
                portrait.tint = [120, 120, 120, 255];
            }
            ui.sprite(portrait);
            if member.dead || member.escaped {
                let at = corner + Vec2::splat(PORTRAIT / 2.0);
                let skull = if member.escaped {
                    self.summary.escaped
                } else {
                    self.summary.skull
                };
                widgets::icon(
                    ui,
                    skull,
                    at,
                    vec2(0.5, 0.5),
                    PORTRAIT * 0.6,
                    WHITE,
                    UI_LAYER,
                );
            }
            let x = cell.min.x + CELL.x / 2.0;
            let mut y = corner.y + PORTRAIT + 5.0;
            for text in wrap(ui.table(), self.font, &member.name, 1.0, CELL.x - 4.0) {
                widgets::text_centered(ui, self.font, &text, vec2(x, y), 1.0, WHITE, UI_LAYER);
                y += 10.0;
            }
            if member.traitor {
                let danger = theme::DANGER;
                widgets::text_centered(ui, self.font, "TRAITOR", vec2(x, y), 1.0, danger, UI_LAYER);
            }
        }

        let tint = if self.summary.cheats_ever {
            theme::DANGER
        } else {
            theme::ACCENT
        };
        widgets::text_centered(
            ui,
            self.font,
            &layout.cheats,
            vec2(middle, layout.cheats_top),
            1.0,
            tint,
            UI_LAYER,
        );

        Button::new(layout.look, LOOK, Style::Plain).draw(ui, self.font, pointer, 1.0, UI_LAYER);
        Button::new(layout.back, BACK, Style::Go).draw(ui, self.font, pointer, 1.0, UI_LAYER);
    }

    fn draw_look(&self, ui: &mut DrawList, layout: &EndLayout, viewport: Vec2) {
        let pointer = self.pointer(viewport);
        let hint = wrap(ui.table(), self.font, HINT, 1.0, layout.window.x - 16.0);
        let top = vec2(
            layout.window.x / 2.0,
            layout.show.min.y - 12.0 * hint.len() as f32,
        );
        crate::ui::label(ui, self.font, &hint, top, 1.0, UI_LAYER);
        Button::new(layout.show, SHOW, Style::Plain).draw(ui, self.font, pointer, 1.0, UI_LAYER);
    }
}

impl Scene for EndScreen {
    fn name(&self) -> &'static str {
        "end"
    }

    fn cursor_moved(&mut self, to: Option<Vec2>, _viewport: Vec2) {
        self.cursor = to;
    }

    fn click(&mut self, ctx: &mut Ctx, viewport: Vec2) -> Transition {
        let Some(at) = self.pointer(viewport) else {
            return Transition::None;
        };
        let layout = self.layout(ctx.table, viewport);
        match self.mode {
            Mode::Result => {
                if contains(layout.back, at) {
                    crate::saves::forget();
                    return Transition::Root(Box::new(Title::new(ctx)));
                }
                if contains(layout.look, at) {
                    self.mode = Mode::Look;
                }
                Transition::None
            }
            Mode::Look => {
                if contains(layout.show, at) {
                    self.mode = Mode::Result;
                    Transition::None
                } else {
                    Transition::Pass
                }
            }
        }
    }

    fn key(
        &mut self,
        _ctx: &mut Ctx,
        key: Key,
        pressed: bool,
        repeat: bool,
        _viewport: Vec2,
    ) -> Transition {
        match self.mode {
            // Nothing is pressed by accident here.
            Mode::Result => Transition::None,
            Mode::Look if pressed && !repeat && key == Key::Cancel => {
                self.mode = Mode::Result;
                Transition::None
            }
            Mode::Look => Transition::Pass,
        }
    }

    fn draws_below(&self) -> bool {
        true
    }

    fn updates_below(&self) -> bool {
        true
    }

    fn input_below(&self) -> bool {
        self.mode == Mode::Look
    }

    fn draw(&self, _world: &mut DrawList, ui: &mut DrawList, viewport: Vec2, _time: f32) {
        let layout = self.layout(ui.table(), viewport);
        match self.mode {
            Mode::Result => self.draw_result(ui, &layout, viewport),
            Mode::Look => self.draw_look(ui, &layout, viewport),
        }
    }
}

#[cfg(test)]
mod tests {
    use data::GameData;

    use super::*;
    use crate::gfx::test_bundle;

    const VIEWPORT: Vec2 = vec2(1600.0, 900.0);

    fn summary(table: &mut SpriteTable) -> EndSummary {
        let mut member = |name: &str, dead: bool, traitor: bool| EndMember {
            name: name.to_owned(),
            portrait: table.resolve("portraits/x"),
            color: [200, 50, 50, 255],
            dead,
            escaped: false,
            traitor,
        };
        EndSummary {
            headline: "the heroes win".to_owned(),
            reason: Some("The goal was met".to_owned()),
            winners: Vec::new(),
            words: "The house falls quiet.".to_owned(),
            party: vec![
                member("Ann", false, false),
                member("Bob", true, true),
                member("Cy", false, false),
            ],
            cheats_on: false,
            cheats_ever: true,
            skull: table.resolve("icons/skull"),
            escaped: table.resolve("icons/escaped"),
        }
    }

    struct Fixture {
        table: SpriteTable,
        data: GameData,
        rng: fastrand::Rng,
        screen: EndScreen,
    }

    impl Fixture {
        fn new() -> Result<Self, Box<dyn std::error::Error>> {
            let data: GameData = include_str!("../../../../data.toml").parse()?;
            let mut table = SpriteTable::default();
            table.install(&test_bundle(&["white", "missing"]));
            let mut rng = fastrand::Rng::with_seed(1);
            let summary = summary(&mut table);
            let font = table.resolve_font("gameboy");
            let screen = EndScreen::new(
                summary,
                &mut Ctx {
                    table: &mut table,
                    data: &data,
                    rng: &mut rng,
                    font,
                    main_ready: true,
                },
            );
            Ok(Self {
                table,
                data,
                rng,
                screen,
            })
        }

        fn click(&mut self, at: Vec2) -> Transition {
            self.screen
                .cursor_moved(Some(at * ui_scale(VIEWPORT)), VIEWPORT);
            let font = self.screen.font;
            self.screen.click(
                &mut Ctx {
                    table: &mut self.table,
                    data: &self.data,
                    rng: &mut self.rng,
                    font,
                    main_ready: true,
                },
                VIEWPORT,
            )
        }

        fn middle(rect: Rect) -> Vec2 {
            (rect.min + rect.max) / 2.0
        }
    }

    #[test]
    fn looking_at_the_house_lets_input_through_until_the_result_is_brought_back()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut fixture = Fixture::new()?;
        let layout = fixture.screen.layout(&fixture.table, VIEWPORT);
        assert!(!fixture.screen.input_below());
        // In the result, a click away from the buttons does nothing at all.
        assert!(matches!(fixture.click(vec2(3.0, 3.0)), Transition::None));

        assert!(matches!(
            fixture.click(Fixture::middle(layout.look)),
            Transition::None
        ));
        assert!(fixture.screen.input_below());
        assert!(matches!(fixture.click(vec2(3.0, 3.0)), Transition::Pass));
        let mut ctx = Ctx {
            table: &mut fixture.table,
            data: &fixture.data,
            rng: &mut fixture.rng,
            font: fixture.screen.font,
            main_ready: true,
        };
        let pass = |screen: &mut EndScreen, ctx: &mut Ctx, key| {
            matches!(
                screen.key(ctx, key, true, false, VIEWPORT),
                Transition::Pass
            )
        };
        assert!(pass(&mut fixture.screen, &mut ctx, Key::Left));
        assert!(pass(&mut fixture.screen, &mut ctx, Key::EndTurn));
        assert!(!pass(&mut fixture.screen, &mut ctx, Key::Cancel));
        assert!(!fixture.screen.input_below());
        Ok(())
    }

    #[test]
    fn keys_do_nothing_over_the_result() -> Result<(), Box<dyn std::error::Error>> {
        let mut fixture = Fixture::new()?;
        let mut ctx = Ctx {
            table: &mut fixture.table,
            data: &fixture.data,
            rng: &mut fixture.rng,
            font: fixture.screen.font,
            main_ready: true,
        };
        for key in [Key::EndTurn, Key::Cancel, Key::Left] {
            let moved = fixture.screen.key(&mut ctx, key, true, false, VIEWPORT);
            assert!(matches!(moved, Transition::None));
        }
        Ok(())
    }

    #[test]
    fn back_to_title_starts_again_from_the_title() -> Result<(), Box<dyn std::error::Error>> {
        let mut fixture = Fixture::new()?;
        let layout = fixture.screen.layout(&fixture.table, VIEWPORT);
        match fixture.click(Fixture::middle(layout.back)) {
            Transition::Root(scene) => assert_eq!(scene.name(), "title"),
            _ => return Err("did not go back to the title".into()),
        }
        Ok(())
    }

    #[test]
    fn every_portrait_has_a_cell_inside_the_window() -> Result<(), Box<dyn std::error::Error>> {
        let fixture = Fixture::new()?;
        let layout = fixture.screen.layout(&fixture.table, VIEWPORT);
        assert_eq!(layout.cells.len(), 3);
        for cell in &layout.cells {
            assert!(cell.min.x >= 0.0 && cell.max.x <= layout.window.x);
        }
        assert!(layout.back.max.y <= layout.panel.max.y);
        Ok(())
    }
}
