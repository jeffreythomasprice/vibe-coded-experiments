//! What goes over the whole screen during a haunt: a side's page from the books, and the
//! cover that asks for the screen to be passed to someone before they see something secret.

use camera::Rect;
use glam::{Vec2, vec2};

use crate::gfx::{Color, DrawList, FontId, SpriteTable, WHITE};
use crate::ui::layout::rect;
use crate::ui::scroll::{BAR, Scrollbar};
use crate::ui::widgets::{self, Button, Style};
use crate::ui::{self, TOOLTIP_LAYER, theme, ui_scale, wrap};

/// Over everything else.
const LAYER: i32 = TOOLTIP_LAYER + 1;
/// Nothing shows through a cover.
const CURTAIN: Color = [10, 10, 14, 255];
const WIDTH: f32 = 480.0;
const PAD: f32 = 10.0;
const LINE: f32 = 10.0;
const BUTTON: Vec2 = vec2(90.0, 18.0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Sheet {
    /// Hides the game until the named player says the screen is theirs.
    Cover { to: String, names: Vec<String> },
    /// Something to read, in the simple markup of the haunt pages: `# ` headings, `- `
    /// bullets and blank lines between paragraphs.
    Page {
        title: String,
        body: String,
        /// The first line shown.
        scroll: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SheetControl {
    /// Puts the sheet away.
    Done,
}

#[derive(Debug, Clone)]
struct Line {
    text: String,
    indent: f32,
    heading: bool,
}

pub(crate) struct SheetLayout {
    panel: Rect,
    title: Vec<String>,
    /// Who the cover is for, one to a line, under the title.
    names: Vec<String>,
    lines: Vec<Line>,
    pub(crate) buttons: Vec<(Button, SheetControl)>,
    cover: bool,
    /// Set when the text is longer than the sheet is tall.
    pub(crate) scroll: Option<Scrollbar>,
}

/// The lines of `body`, wrapped to `width`.
fn typeset(table: &SpriteTable, font: FontId, body: &str, width: f32) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    for raw in body.lines().map(str::trim) {
        let (text, indent, heading) = if let Some(heading) = raw.strip_prefix("# ") {
            (heading, 0.0, true)
        } else if let Some(bullet) = raw.strip_prefix("- ") {
            (bullet, 10.0, false)
        } else {
            (raw, 0.0, false)
        };
        if text.is_empty() {
            // One blank line between things, however many there were.
            if lines.last().is_some_and(|line| !line.text.is_empty()) {
                lines.push(Line {
                    text: String::new(),
                    indent: 0.0,
                    heading: false,
                });
            }
            continue;
        }
        let wrapped = wrap(table, font, text, 1.0, width - indent);
        lines.extend(wrapped.into_iter().enumerate().map(|(row, text)| Line {
            text: if indent > 0.0 && row == 0 {
                format!("- {text}")
            } else {
                text
            },
            indent: if row == 0 { 0.0 } else { indent },
            heading,
        }));
    }
    lines
}

impl SheetLayout {
    pub fn new(sheet: &Sheet, table: &SpriteTable, font: FontId, viewport: Vec2) -> Self {
        let window = viewport / ui_scale(viewport);
        match sheet {
            Sheet::Cover { to, names } => {
                let said = if names.is_empty() {
                    format!("Pass to {to}")
                } else {
                    format!("Pass to {to}:")
                };
                let title = wrap(table, font, &said, 2.0, window.x - 32.0);
                let button = rect(
                    (window / 2.0 - vec2(BUTTON.x, -20.0)).round(),
                    vec2(BUTTON.x * 2.0, BUTTON.y),
                );
                Self {
                    panel: rect(Vec2::ZERO, window),
                    title,
                    names: names.clone(),
                    lines: Vec::new(),
                    buttons: vec![(
                        Button::new(button, "I am ready", Style::Go),
                        SheetControl::Done,
                    )],
                    cover: true,
                    scroll: None,
                }
            }
            Sheet::Page {
                title,
                body,
                scroll,
            } => {
                let width = WIDTH.min(window.x - 16.0);
                let inner = width - 2.0 * PAD;
                let title = wrap(table, font, title, 2.0, inner);
                let mut lines = typeset(table, font, body, inner);
                let head = 2.0 * LINE * title.len() as f32 + PAD;
                let room = window.y - head - BUTTON.y - 4.0 * PAD - 8.0;
                let fit = ((room / LINE).floor() as usize).max(4);
                let long = lines.len() > fit;
                if long {
                    // Room for the bar beside the text.
                    lines = typeset(table, font, body, inner - BAR - PAD / 2.0);
                }
                // The same height whatever is scrolled to, so that the button stays put.
                let body_lines = if long { fit } else { lines.len() };
                let height = head + LINE * body_lines as f32 + BUTTON.y + 3.0 * PAD;
                let min = vec2(
                    (window.x - width) / 2.0,
                    ((window.y - height) / 2.0).max(4.0),
                );
                let panel = rect(min.round(), vec2(width, height.round()));

                let bar = long.then(|| {
                    let top = panel.min.y + head;
                    let track = rect(
                        vec2(panel.max.x - PAD - BAR, top),
                        vec2(BAR, LINE * fit as f32),
                    );
                    Scrollbar::new(track, vec![LINE; lines.len()], LINE * fit as f32, *scroll)
                });
                let shown: Vec<Line> = match &bar {
                    Some(bar) => lines[bar.shown()].to_vec(),
                    None => lines,
                };

                let total = BUTTON.x;
                let left = (window.x - total) / 2.0;
                let top = panel.max.y - PAD - BUTTON.y;
                let at = vec2(left, top).round();
                let buttons = vec![(
                    Button::new(rect(at, BUTTON), "Done", Style::Go),
                    SheetControl::Done,
                )];
                Self {
                    panel,
                    title,
                    names: Vec::new(),
                    lines: shown,
                    buttons,
                    cover: false,
                    scroll: bar,
                }
            }
        }
    }

    pub fn control_at(&self, at: Vec2) -> Option<SheetControl> {
        self.buttons
            .iter()
            .find(|(button, _)| button.hit(at))
            .map(|&(_, control)| control)
    }

    pub fn draw(&self, list: &mut DrawList, font: FontId, pointer: Option<Vec2>) {
        let middle = (self.panel.min.x + self.panel.max.x) / 2.0;
        let mut y = if self.cover {
            widgets::fill(list, self.panel, CURTAIN, LAYER);
            let rows = self.title.len() + self.names.len();
            (self.panel.max.y / 2.0 - 20.0 * rows as f32).round()
        } else {
            widgets::panel(list, self.panel, theme::EDGE, LAYER);
            self.panel.min.y + PAD
        };
        for line in &self.title {
            let at = vec2(middle, y);
            widgets::text_centered(list, font, line, at, 2.0, theme::ACCENT, LAYER);
            y += 2.0 * LINE;
        }
        for name in &self.names {
            let at = vec2(middle, y);
            widgets::text_centered(list, font, name, at, 2.0, WHITE, LAYER);
            y += 2.0 * LINE;
        }
        y += PAD;
        for line in &self.lines {
            let color = if line.heading { theme::ACCENT } else { WHITE };
            let at = vec2(self.panel.min.x + PAD + line.indent, y);
            ui::lines(
                list,
                font,
                std::slice::from_ref(&line.text),
                at,
                color,
                LAYER,
            );
            y += LINE;
        }
        if let Some(bar) = &self.scroll {
            bar.draw(list, pointer, LAYER);
        }
        for (button, _) in &self.buttons {
            button.draw(list, font, pointer, 1.0, LAYER);
        }
    }
}

/// The part of a haunt page under the heading about winning, for the end screen.
pub(crate) fn winning_words(body: &str) -> Option<String> {
    let mut lines = body.lines().skip_while(|line| {
        !(line.starts_with("# If ") && line.contains("Win") && !line.contains("Summon"))
    });
    lines.next()?;
    let words: Vec<&str> = lines.take_while(|line| !line.starts_with("# ")).collect();
    let words = words.join("\n").trim().to_owned();
    (!words.is_empty()).then_some(words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_for_winning_are_the_section_under_that_heading() {
        let body = "Story.\n\n# You Win When . . .\n\n. . . you win.\n\n# If You Win . . .\n\nThe house falls quiet.\n";
        assert_eq!(
            winning_words(body).as_deref(),
            Some("The house falls quiet.")
        );
        assert_eq!(winning_words("No heading."), None);
    }
}
