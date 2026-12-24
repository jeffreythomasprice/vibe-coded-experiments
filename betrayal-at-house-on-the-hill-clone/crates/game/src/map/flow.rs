//! The screen's side of a turn: what the rules report back, the buttons and pictures for
//! what rooms hold, and turning a click on the map into a pick for the open card. The
//! rules themselves are in `rules::game`.

use ::rules::game::{Event, Lasting, Pick};
use camera::Rect;
use cards::{Answer, Target, fixture_details};
use data::{Area, Fixture};
use glam::{Vec2, vec2};
use house::Pos;

use super::reveal::NOTICE_TIME;
use super::{GLIDE_SPEED, Map};
use crate::gfx::{SpriteTable, TILE};
use crate::layout::{Layout, ROOM};
use crate::ui::dice::{DiceRoll, FightDice};
use crate::ui::{self, layout, ui_scale};

/// How much of a wall cell a room effect's picture fills, so it never reaches the next cell.
const MARKER_SHARE: f32 = 0.8;

/// The wall cells (column, row) that room effects' pictures go on, in order: the corners,
/// which are always bare wall, then the side walls out from them, clear of the doors.
const MARKER_CELLS: [(u32, u32); 12] = {
    let last = rooms::ROOM_SIZE - 1;
    [
        (0, 0),
        (last, 0),
        (0, last),
        (last, last),
        (0, 1),
        (last, 1),
        (0, last - 1),
        (last, last - 1),
        (0, 2),
        (last, 2),
        (0, last - 2),
        (last, last - 2),
    ]
};

/// A room effect's picture on the map.
pub(crate) struct Marker<'a> {
    pub at: (Area, Pos),
    pub fixture: &'a Lasting<Fixture>,
    pub rect: Rect,
}

impl Map {
    /// Whether the dice have stopped, so that the card can show what came of them.
    pub(crate) fn settled(&self) -> bool {
        !self.dice.as_ref().is_some_and(DiceRoll::tumbling)
    }

    /// Takes what the rules report and shows it: where the view goes, the dice, what is
    /// said on the status line, and whose pictures are out of date.
    pub(super) fn apply_events(&mut self) {
        self.apply_events_in(None);
    }

    /// As `apply_events`; `placed` is the layout from before a room was put down and how
    /// large the viewport is, so that the view can stay where it was.
    pub(super) fn apply_events_in(&mut self, placed: Option<(&Layout, Vec2)>) {
        for event in self.game.take_events() {
            match event {
                Event::TurnStarted(member) => {
                    // An invisible explorer takes their turn unseen by the others.
                    if self.unseen(member) {
                        self.sheets.push_back(crate::sheet_view::Sheet::Cover {
                            to: self
                                .looks
                                .get(member)
                                .map_or_else(String::new, |look| look.character.name.clone()),
                        });
                    }
                    self.pan_to_active = true;
                    self.fight = None;
                }
                Event::Fought {
                    attacker,
                    defender,
                    attacker_name,
                    defender_name,
                } => {
                    self.fight = Some(FightDice::new(
                        &attacker,
                        &defender,
                        attacker_name,
                        defender_name,
                    ));
                }
                Event::Thrown(faces) => self.dice = Some(DiceRoll::new(&faces)),
                Event::CardOpened => {
                    self.split = 0;
                    self.reading = None;
                }
                Event::NothingDrawn { room } => self.unread = Some(room),
                Event::CardClosed => self.dice = None,
                Event::Died(deaths) => self.notice = Some((deaths.join(". "), NOTICE_TIME)),
                Event::Moved(index) => self.look = Some(index),
                Event::MovedWith(index) => {
                    self.look.get_or_insert(index);
                }
                Event::RoomsChanged(rooms) => {
                    for room in rooms {
                        self.views.remove(&room);
                    }
                }
                Event::RoomPlaced { area, pos } => {
                    if let Some((before, viewport)) = placed {
                        self.keep_in_view(before, area, pos, viewport);
                    }
                }
                Event::FallingDrawn { area, spots } => self.glide_to_spots(area, &spots),
                Event::Notice(text) => self.notice = Some((text, NOTICE_TIME)),
                Event::ItemUsed => {
                    self.pinned = None;
                    self.peek = None;
                }
                Event::HauntBegan { number, name } => {
                    self.notice = Some((format!("Haunt {number}: {name}"), NOTICE_TIME));
                    self.read_haunt_at_start();
                }
                // The outcome stays on the status line for good, unlike a notice.
                Event::HauntOutcome { .. } => self.read_outcome(),
                Event::HauntRoll { .. } | Event::MonstersChanged => {}
            }
        }
        self.say_nothing_drawn();
    }

    /// Brings the view to where a room that is to be fallen into can go.
    fn glide_to_spots(&mut self, area: Area, spots: &[(Pos, u8)]) {
        let layout = Layout::new(&self.game.house);
        if let Some(column) = layout.column(area) {
            let centers: Vec<Vec2> = spots
                .iter()
                .map(|&(pos, _)| column.origin(pos) + Vec2::splat(ROOM / 2.0))
                .collect();
            let sum: Vec2 = centers.iter().copied().sum();
            self.camera
                .glide_to(sum / centers.len().max(1) as f32, GLIDE_SPEED);
        }
    }

    /// Turns the room just drawn, or the one that is to be fallen into.
    pub(super) fn turn_either(&mut self, quarter_turns: u8, viewport: Vec2) {
        let hovered = if self.game.falling.is_some() {
            let layout = Layout::new(&self.game.house);
            self.pointer_on_map(viewport)
                .map(|at| self.camera().screen_to_world(at, viewport))
                .and_then(|world| layout.pick(world))
        } else {
            None
        };
        self.game.turn(quarter_turns, hovered);
    }

    /// Passes a player's decision to the open card.
    pub(super) fn answer(&mut self, answer: Answer, rng: &mut fastrand::Rng) {
        self.split = 0;
        self.game.answer(answer, rng);
        self.apply_events();
    }

    /// Puts away the open card, if it has been resolved and its dice have been seen.
    pub(super) fn dismiss(&mut self, rng: &mut fastrand::Rng) {
        if self.settled() {
            self.game.dismiss(rng);
            self.apply_events();
        }
    }

    pub(super) fn use_item(&mut self, serial: u32, rng: &mut fastrand::Rng) {
        self.game.use_item(serial, rng);
        self.apply_events();
    }

    /// The buttons for what the active character can do with the room they are in, in UI
    /// units, under the End turn button.
    pub(crate) fn fixture_buttons(&self, viewport: Vec2) -> Vec<(u32, String, Rect)> {
        let above = self.end_turn_button(viewport);
        self.game
            .usable_fixtures()
            .into_iter()
            .enumerate()
            .map(|(i, fixture)| {
                let width = 140.0;
                let min = vec2(above.max.x - width, above.max.y + 6.0 + i as f32 * 22.0);
                let rect = layout::rect(min, vec2(width, 18.0));
                let label = match &fixture.rule.prompt {
                    Some(prompt) => prompt.clone(),
                    None => format!("Use: {}", fixture.name),
                };
                (fixture.id, label, rect)
            })
            .collect()
    }

    /// A picture for each thing left in a room, in UI units. Every fixture gets one,
    /// whatever it does. They sit on the room's walls, starting at the corners, so that
    /// they mark the room without covering what is in it, and each is a little smaller
    /// than a cell at any zoom.
    pub(crate) fn room_markers(&self, viewport: Vec2) -> Vec<Marker<'_>> {
        let board = Layout::new(&self.game.house);
        let camera = self.camera();
        let scale = ui_scale(viewport);
        let size = Vec2::splat(TILE * camera.zoom / scale * MARKER_SHARE);
        let mut markers = Vec::new();
        for (&(area, pos), fixtures) in &self.game.fixtures {
            let Some(origin) = board.column(area).map(|column| column.origin(pos)) else {
                continue;
            };
            let pictured = fixtures.iter().filter(|fixture| !fixture.printed);
            markers.extend(pictured.enumerate().map(|(i, fixture)| {
                let (col, row) = MARKER_CELLS[i % MARKER_CELLS.len()];
                let middle = origin + vec2(col as f32 + 0.5, row as f32 + 0.5) * TILE;
                let middle = camera.world_to_screen(middle, viewport) / scale;
                Marker {
                    at: (area, pos),
                    fixture,
                    rect: layout::rect(middle - size / 2.0, size),
                }
            }));
        }
        markers
    }

    /// What to say about the room effect pointed at, on its button or its picture, and
    /// where that is.
    pub(crate) fn fixture_tip(&self, viewport: Vec2) -> Option<(Vec<String>, Rect)> {
        if self.reading.is_some() {
            return None;
        }
        let at = self.cursor? / ui_scale(viewport);
        let described = |fixture: &Lasting<Fixture>| {
            let mut text = vec![fixture.name.clone()];
            text.extend(fixture_details(&fixture.rule));
            text
        };
        let button = self.fixture_buttons(viewport).into_iter();
        let mut button = button.filter(|(_, _, rect)| ui::contains(*rect, at));
        if let Some((id, _, rect)) = button.next() {
            let here = self
                .game
                .fixtures
                .get(&self.game.room_of(self.game.active)?)?;
            let fixture = here.iter().find(|fixture| fixture.id == id)?;
            return Some((described(fixture), rect));
        }
        // Not through a bar, a panel or a card that is over the picture.
        self.pointer_on_map(viewport)?;
        let marker = self
            .room_markers(viewport)
            .into_iter()
            .find(|marker| ui::contains(marker.rect, at))?;
        let mut text = described(marker.fixture);
        let here = self.game.room_of(self.game.active) == Some(marker.at);
        if here && self.game.used_this_turn(marker.fixture.id) {
            text.push("Used this turn.".to_owned());
        }
        Some((text, marker.rect))
    }

    /// Takes a click at `world` as the pick the open card is waiting for, and adds the
    /// pictures of any room that comes of it.
    pub(super) fn pick_target(
        &mut self,
        table: &mut SpriteTable,
        world: Vec2,
        rng: &mut fastrand::Rng,
    ) {
        let member = self
            .game
            .card
            .as_ref()
            .and_then(|card| card.resolution.member());
        let Some(here) = member.and_then(|index| self.game.room_of(index)) else {
            return;
        };
        let picked = Layout::new(&self.game.house).pick(world);
        let pick = match self.game.targeting() {
            Some(Target::Room { .. } | Target::AnyRoom) => {
                picked.map(|(area, pos)| Pick::Room(area, pos))
            }
            Some(Target::NewRoom(_)) => picked.map(|(area, pos)| Pick::NewRoom(area, pos)),
            Some(Target::Doorway) => self
                .doorways(here)
                .into_iter()
                .find(|(_, rect)| ui::contains(*rect, world))
                .map(|(side, _)| Pick::Doorway(side)),
            Some(Target::Spot(_)) => picked.map(|(area, pos)| Pick::Spot(area, pos)),
            None => None,
        };
        if let Some(pick) = pick {
            self.game.pick(pick, rng);
            self.apply_events();
            self.add_views(table);
        }
    }

    /// The blocked doorways of a room that can be opened, with where to click for each, in
    /// world space.
    pub(crate) fn doorways(&self, (area, pos): (Area, Pos)) -> Vec<(rooms::Side, camera::Rect)> {
        let layout = Layout::new(&self.game.house);
        let Some(origin) = layout.column(area).map(|column| column.origin(pos)) else {
            return Vec::new();
        };
        let cell = |(col, row): (u32, u32)| origin + vec2(col as f32, row as f32) * TILE;
        self.game
            .house
            .openable_doors(area, pos)
            .into_iter()
            .map(|side| {
                let [a, b] = side.door_cells().map(cell);
                let rect = camera::Rect {
                    min: a.min(b),
                    max: a.max(b) + TILE,
                };
                // Wider than the doorway, to be easy to hit.
                (side, layout::grow(rect, TILE))
            })
            .collect()
    }
}
