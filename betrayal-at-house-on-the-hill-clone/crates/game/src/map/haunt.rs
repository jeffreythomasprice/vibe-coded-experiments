//! The screen's side of a haunt: the pages each side reads and the covers before them,
//! the questions answered on the map, and the figures of the monsters.

use ::rules::game::MonsterToken;
use data::{HauntPage, Winner};
use glam::Vec2;
use protocol::Command;

use super::{END_WAIT, GLIDE_SPEED, Key, Map, PlayerCharacter, Spot};
use crate::gfx::{DrawList, SpriteTable};
use crate::layout::Layout;
use crate::map_view::Screen;
use crate::scenes::end::{EndMember, EndSummary};
use crate::sheet_view::{Sheet, SheetControl, SheetLayout, winning_words};
use crate::ui::ui_scale;

/// Who a cover is for when it is for all but the traitor.
const HEROES: &str = "the heroes";

impl Map {
    /// The sheet over the screen, if there is one: those waiting to be read, or else the
    /// cover before a question that is only for one player's eyes.
    pub(crate) fn sheet(&self) -> Option<Sheet> {
        if let Some(sheet) = self.sheets.front() {
            return Some(sheet.clone());
        }
        let ask = self.game.asking().filter(|ask| ask.secret)?;
        let passed = self.passed.as_ref() == Some(&(ask.chooser, ask.prompt.clone()));
        (!passed).then(|| Sheet::Cover {
            to: self.name_of(ask.chooser),
            names: Vec::new(),
        })
    }

    pub(crate) fn sheet_layout(&self, table: &SpriteTable, viewport: Vec2) -> Option<SheetLayout> {
        let sheet = self.sheet()?;
        Some(SheetLayout::new(&sheet, table, self.font, viewport))
    }

    fn name_of(&self, member: usize) -> String {
        self.looks.get(member).map_or_else(
            || "the next player".to_owned(),
            |look| look.character.name.clone(),
        )
    }

    /// Does what a button of the sheet asks.
    pub(super) fn turn_sheet(&mut self, control: SheetControl, pages: usize) {
        if let Some(Sheet::Page { page, .. }) = self.sheets.front_mut() {
            match control {
                SheetControl::Previous => {
                    *page = page.saturating_sub(1);
                    return;
                }
                SheetControl::Next => {
                    *page = (*page + 1).min(pages.saturating_sub(1));
                    return;
                }
                SheetControl::Done => {}
            }
        }
        if self.sheets.pop_front().is_none()
            && let Some(ask) = self.game.asking()
        {
            self.passed = Some((ask.chooser, ask.prompt.clone()));
        }
    }

    pub(super) fn click_sheet(&mut self, table: &SpriteTable, cursor: Vec2, viewport: Vec2) {
        let Some(layout) = self.sheet_layout(table, viewport) else {
            return;
        };
        if let Some(control) = layout.control_at(cursor / ui_scale(viewport)) {
            self.turn_sheet(control, layout.pages);
        }
    }

    pub(crate) fn draw_sheet(&self, ui: &mut DrawList, screen: &Screen) {
        let Some(layout) = self.sheet_layout(ui.table(), screen.viewport()) else {
            return;
        };
        let pointer = self.cursor.map(|at| at / ui_scale(screen.viewport()));
        layout.draw(ui, self.font, pointer);
    }

    fn haunt_pages(&self) -> Option<&HauntPage> {
        let number = self.game.haunt.as_ref()?.number;
        let pages = &self.game.data.haunt_pages;
        pages.iter().find(|page| page.number == number)
    }

    fn page(&self, side: &str, body: &str) -> Sheet {
        let (number, name) = self
            .game
            .haunt
            .as_ref()
            .map_or((0, ""), |haunt| (haunt.number, haunt.name.as_str()));
        Sheet::Page {
            title: format!("Haunt {number}: {name} - {side}"),
            body: body.to_owned(),
            page: 0,
        }
    }

    /// The traitor everyone knows of.
    pub(super) fn known_traitor(&self) -> Option<usize> {
        let haunt = self.game.haunt.as_ref()?;
        haunt.traitor.filter(|_| !haunt.hidden)
    }

    /// What to call the member's side once the haunt has begun: `None` before it, and
    /// while the traitor is hidden, when naming the heroes would give the traitor away.
    pub(crate) fn side_label(&self, member: usize) -> Option<&'static str> {
        let haunt = self.game.haunt.as_ref()?;
        if haunt.hidden {
            return None;
        }
        Some(if haunt.traitor == Some(member) {
            "Traitor"
        } else {
            "Hero"
        })
    }

    /// The traitor's page behind its cover.
    fn traitor_sheets(&self, traitor: usize, pages: &HauntPage) -> Vec<Sheet> {
        vec![
            Sheet::Cover {
                to: "the traitor".to_owned(),
                names: vec![self.name_of(traitor)],
            },
            self.page("the traitor", &pages.traitor),
        ]
    }

    /// Both books, for haunts where nobody has a side to keep them from.
    fn open_sheets(&self, pages: &HauntPage) -> Vec<Sheet> {
        [
            ("Secrets of Survival", &pages.heroes),
            ("Traitor's Tome", &pages.traitor),
        ]
        .into_iter()
        .filter(|(_, body)| !body.is_empty())
        .map(|(side, body)| self.page(side, body))
        .collect()
    }

    /// A member's secret tokens, behind a cover, if the haunt deals any.
    fn token_sheets(&self, member: usize) -> Vec<Sheet> {
        let held = self.game.tokens_held(member);
        if held.is_empty() {
            return Vec::new();
        }
        let numbers: Vec<String> = held.iter().map(u32::to_string).collect();
        let meaning = if held.contains(&1) {
            "You hold the 1: you are the traitor. Keep it to yourself."
        } else {
            "You do not hold the 1: you are not the traitor."
        };
        let name = self.name_of(member);
        vec![
            Sheet::Cover {
                to: name.clone(),
                names: Vec::new(),
            },
            Sheet::Page {
                title: format!("For {name} only"),
                body: format!("Your secret tokens: {}\n\n{meaning}", numbers.join(" and ")),
                page: 0,
            },
        ]
    }

    /// Lets the active player look at their tokens again.
    pub(super) fn look_at_tokens(&mut self) {
        let sheets = self.token_sheets(self.game.active);
        self.sheets.extend(sheets);
    }

    /// Lines up what is to be read as the haunt begins.
    pub(super) fn read_haunt_at_start(&mut self) {
        let Some(pages) = self.haunt_pages().cloned() else {
            return;
        };
        let sheets = match self.known_traitor() {
            Some(traitor) => {
                let mut sheets = vec![
                    Sheet::Cover {
                        to: HEROES.to_owned(),
                        names: self
                            .game
                            .heroes()
                            .into_iter()
                            .map(|member| self.name_of(member))
                            .collect(),
                    },
                    self.page("the heroes", &pages.heroes),
                ];
                sheets.extend(self.traitor_sheets(traitor, &pages));
                // So that the heroes do not come back to the traitor's page.
                sheets.push(Sheet::Cover {
                    to: "everyone".to_owned(),
                    names: Vec::new(),
                });
                sheets
            }
            None => self.open_sheets(&pages),
        };
        self.sheets.extend(sheets);
        // Then each in turn learns what they were dealt.
        let dealt: Vec<Sheet> = (0..self.looks.len())
            .flat_map(|member| self.token_sheets(member))
            .collect();
        if !dealt.is_empty() {
            self.sheets.extend(dealt);
            self.sheets.push_back(Sheet::Cover {
                to: "everyone".to_owned(),
                names: Vec::new(),
            });
        }
    }

    /// Opens the page of whoever's turn it is again.
    pub(super) fn open_haunt_pages(&mut self) {
        let Some(pages) = self.haunt_pages().cloned() else {
            return;
        };
        let sheets = match self.known_traitor() {
            Some(traitor) if traitor == self.game.active => self.traitor_sheets(traitor, &pages),
            Some(_) => vec![self.page("the heroes", &pages.heroes)],
            None => self.open_sheets(&pages),
        };
        self.sheets.extend(sheets);
    }

    /// Once the game is over and nothing is left to read, how long it has been, as a
    /// whole, and whether the end screen is due.
    pub(crate) fn end_due(&mut self, dt: f32) -> bool {
        let open = self.game.card.is_some() || self.reading.is_some() || !self.sheets.is_empty();
        if self.ended || !self.game.finished() || open {
            return false;
        }
        self.end_wait += dt;
        self.end_wait >= END_WAIT
    }

    /// How it ended, with what the books say to the winners, for the end screen.
    pub(crate) fn end_summary(&mut self) -> EndSummary {
        self.ended = true;
        let outcome = self.game.outcome().cloned();
        let mut words = String::new();
        if let (Some(outcome), Some(pages)) = (&outcome, self.haunt_pages()) {
            let page = match outcome.winners {
                Winner::Traitor => &pages.traitor,
                _ => &pages.heroes,
            };
            words = winning_words(page).unwrap_or_default();
        }
        let traitor = self.game.haunt.as_ref().and_then(|haunt| haunt.traitor);
        let party = self
            .looks
            .iter()
            .zip(&self.game.party)
            .enumerate()
            .map(|(index, (look, member))| EndMember {
                name: look.character.name.clone(),
                portrait: look.character.portrait,
                color: look.color,
                dead: member.dead,
                traitor: traitor == Some(index),
            })
            .collect();
        EndSummary {
            headline: outcome
                .as_ref()
                .map_or_else(|| "everyone is dead".to_owned(), |outcome| outcome.side()),
            reason: outcome.as_ref().map(|outcome| outcome.reason()),
            winners: outcome.map(|outcome| outcome.names).unwrap_or_default(),
            words,
            party,
            skull: self.skull,
        }
    }

    /// Whether the member cannot be seen just now.
    pub(crate) fn unseen(&self, member: usize) -> bool {
        self.game.effects_of(member).unseen
    }

    /// Whether it is an unseen explorer's turn and they are not peeking, so that nothing
    /// on screen may tell where they are.
    pub(crate) fn veiled(&self) -> bool {
        self.unseen(self.game.active) && !self.held.contains(&Key::Peek)
    }

    /// Whether the member is to be left off the screen.
    pub(crate) fn hidden_now(&self, member: usize) -> bool {
        self.unseen(member) && (member != self.game.active || self.veiled())
    }

    /// Takes a click on the map while a haunt's question waits for a room.
    pub(super) fn pick_asked_room(&mut self, world: Vec2) {
        let Some((area, pos)) = Layout::new(&self.game.house).pick(world) else {
            return;
        };
        let Some(ask) = self.game.asking() else {
            return;
        };
        if ask.rooms.contains(&(area, pos)) {
            self.send(Command::PickHauntRoom { area, pos });
        } else {
            let room = self.game.room_name(area, pos);
            if !room.is_empty() {
                self.read_room(room);
            }
        }
    }

    /// What a monster's frames are filed under: an Evil Twin borrows its explorer's.
    pub(crate) fn art_of(&self, monster: &MonsterToken) -> Option<String> {
        if let Some(twin) = &monster.twin_of {
            return Some(twin.clone());
        }
        let id = monster.kind.def.as_ref()?;
        let def = self.game.haunt_def()?;
        let found = def.monsters.iter().find(|each| &each.id == id)?;
        Some(found.art_id())
    }

    /// Looks up the figure of any monster not seen before.
    pub(super) fn add_monster_looks(&mut self, table: &mut SpriteTable) {
        for monster in &self.game.monsters {
            let Some(key) = self.art_of(monster) else {
                continue;
            };
            let name = monster.kind.name.clone();
            self.monster_looks
                .entry(key)
                .or_insert_with_key(|id| PlayerCharacter::of(id, name, table));
        }
    }

    /// Moves the view to a monster as its turn to be moved comes.
    pub(super) fn watch_monster(&mut self) {
        let current = self.game.current_monster().map(|(token, _)| token);
        if current == self.watched_monster {
            return;
        }
        self.watched_monster = current;
        let layout = Layout::new(&self.game.house);
        let spot = self
            .game
            .monsters
            .iter()
            .find(|each| Some(each.monster.token) == current)
            .and_then(|each| each.mob.as_ref())
            .and_then(|mob| Spot::of(&layout, mob));
        if let Some(spot) = spot {
            self.camera.glide_to(spot.center(), GLIDE_SPEED);
        }
    }
}
