//! The screen's side of a turn: what the rules report back, the buttons and pictures for
//! what rooms hold, and turning a click on the map into a pick for the open card. The
//! rules themselves are in `rules::game`.

use ::rules::game::{Event, Pick};
use camera::Rect;
use cards::{Answer, Target};
use data::Area;
use glam::{Vec2, vec2};
use house::Pos;
use protocol::{Command, ServerMessage};

use super::reveal::NOTICE_TIME;
use super::{GLIDE_SPEED, Map};
use crate::gfx::{SpriteTable, TILE};
use crate::layout::{Layout, ROOM};
use crate::ui::dice::{DiceRoll, FightDice};
use crate::ui::widgets::button_width;
use crate::ui::{self, layout};

impl Map {
    /// Whether the dice have stopped, so that the card can show what came of them.
    pub(crate) fn settled(&self) -> bool {
        !self.dice.as_ref().is_some_and(DiceRoll::tumbling)
    }

    /// Asks the server for something. If it refuses, the reason comes back as a message and
    /// is shown by the next `apply_events`.
    pub(super) fn send(&mut self, command: Command) {
        self.game.send(command);
    }

    /// What the server has said since last asked, as the events to show. A refusal is put
    /// on the status line.
    fn messages(&mut self) -> Vec<Event> {
        let mut events = Vec::new();
        for message in self.game.poll() {
            match message {
                ServerMessage::Events(more) => events.extend(more),
                ServerMessage::Rejected { reason } => {
                    self.notice = Some((reason, super::reveal::NOTICE_TIME));
                }
                // Play was taken back or forward: what belonged to the old present goes.
                ServerMessage::Rewound { to, .. } => {
                    self.rewound();
                    self.notice =
                        Some((format!("Play is now at: {to}"), super::reveal::NOTICE_TIME));
                }
                // The link has put the state into its copy of the game already.
                ServerMessage::Welcome { .. }
                | ServerMessage::State(_)
                | ServerMessage::Cheats(_)
                | ServerMessage::Resumed { .. } => {}
            }
        }
        events
    }

    /// Puts away everything on the screen that belongs to a present that was taken back or
    /// forward from: cards being read, dice, covers, pictures of rooms. The view then goes to
    /// whoever is to play.
    fn rewound(&mut self) {
        self.reading = None;
        self.items = None;
        self.giving = None;
        self.dice = None;
        self.attack_dice = None;
        self.fight = None;
        self.split = 0;
        self.pick_ready = None;
        self.sheets.clear();
        self.passed = None;
        self.unread = None;
        self.look = None;
        self.pinned = None;
        self.peek = None;
        self.views.clear();
        self.pan_to_active = true;
    }

    /// Takes what the rules report and shows it: where the view goes, the dice, what is
    /// said on the status line, and whose pictures are out of date.
    pub(super) fn apply_events(&mut self) {
        self.apply_events_in(None);
    }

    /// As `apply_events`; `placed` is the layout from before a room was put down and how
    /// large the viewport is, so that the view can stay where it was.
    pub(super) fn apply_events_in(&mut self, placed: Option<(&Layout, Vec2)>) {
        for event in self.messages() {
            match event {
                Event::TurnStarted(member) => {
                    // Back to the view from before an unseen turn, so that where it
                    // was left says nothing, and with a cover for them to step away.
                    if let Some(view) = self.view_before_unseen.take() {
                        self.camera = view;
                        self.sheets.push_back(crate::sheet_view::Sheet::Cover {
                            to: "everyone".to_owned(),
                            names: Vec::new(),
                        });
                    }
                    // An invisible explorer takes their turn unseen by the others.
                    let unseen = self.unseen(member);
                    if unseen {
                        self.view_before_unseen = Some(self.camera);
                        self.sheets.push_back(crate::sheet_view::Sheet::Cover {
                            to: self
                                .looks
                                .get(member)
                                .map_or_else(String::new, |look| look.character.name.clone()),
                            names: Vec::new(),
                        });
                    }
                    self.pan_to_active = !unseen;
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
                Event::AttackThrown(faces) => self.attack_dice = Some(faces),
                Event::Thrown(faces) => {
                    // A defence is shown against the attack's dice, which were rolled with it.
                    if let Some(attack) = self.attack_dice.take() {
                        let defender = self
                            .game
                            .card
                            .as_ref()
                            .and_then(|card| card.resolution.rolled())
                            .and_then(|rolled| self.looks.get(rolled.member))
                            .map_or_else(|| "You".to_owned(), |look| look.character.name.clone());
                        self.fight = Some(FightDice::new(
                            &attack,
                            &faces,
                            "Attack".to_owned(),
                            defender,
                        ));
                    }
                    self.dice = Some(DiceRoll::new(&faces));
                }
                Event::CardOpened => {
                    self.split = 0;
                    self.pick_ready = None;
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
                // The end screen says how it ended, once the game is put away.
                Event::HauntOutcome { .. } => {}
                Event::MonstersChanged | Event::Logged(_) => {}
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
        let placing = self.game.asking().is_some_and(|ask| ask.placing.is_some());
        let hovered = if self.picking().is_some() && self.game.falling.is_some() || placing {
            let layout = Layout::new(&self.game.house);
            self.pointer_on_map(viewport)
                .map(|at| self.camera().screen_to_world(at, viewport))
                .and_then(|world| layout.pick(world))
        } else {
            None
        };
        self.send(Command::Turn {
            quarter_turns,
            hovered,
        });
    }

    /// Passes a player's decision to the open card.
    pub(super) fn answer(&mut self, answer: Answer) {
        if self.card_waits_for().is_some() {
            return;
        }
        self.split = 0;
        self.send(Command::Answer(answer));
        self.apply_events();
    }

    /// Puts away the open card, if it has been resolved and its dice have been seen.
    pub(super) fn dismiss(&mut self) {
        if self.settled() && self.card_waits_for().is_none() {
            self.send(Command::Dismiss);
            self.apply_events();
        }
    }

    pub(super) fn use_item(&mut self, serial: u32) {
        self.send(Command::UseItem { serial });
        self.apply_events();
    }

    /// The buttons for what the active character can do with the room they are in, in UI
    /// units, under the End turn button.
    pub(crate) fn fixture_buttons(&self, viewport: Vec2) -> Vec<(u32, String, Rect)> {
        let above = self.end_turn_button(viewport);
        if self.veiled() {
            return Vec::new();
        }
        self.game
            .usable_fixtures()
            .into_iter()
            .enumerate()
            .map(|(i, fixture)| {
                let label = match &fixture.rule.prompt {
                    Some(prompt) => prompt.clone(),
                    None => format!("Use: {}", fixture.name),
                };
                let width = button_width(&label, 140.0);
                let min = vec2(above.max.x - width, above.max.y + 6.0 + i as f32 * 22.0);
                let rect = layout::rect(min, vec2(width, 18.0));
                (fixture.id, label, rect)
            })
            .collect()
    }

    /// Takes a click at `world` as the pick the open card is waiting for, and adds the
    /// pictures of any room that comes of it.
    pub(super) fn pick_target(&mut self, table: &mut SpriteTable, world: Vec2) {
        let member = self
            .game
            .card
            .as_ref()
            .and_then(|card| card.resolution.member());
        let Some(here) = member.and_then(|index| self.game.room_of(index)) else {
            return;
        };
        let picked = Layout::new(&self.game.house).pick(world);
        let pick = match self.picking() {
            Some(
                Target::Room { .. }
                | Target::AnyRoom
                | Target::Link { .. }
                | Target::OneOf(_)
                | Target::Explorer
                | Target::Adjacent { .. },
            ) => picked.map(|(area, pos)| Pick::Room(area, pos)),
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
            // Whatever the card asks for next is read first too.
            self.pick_ready = None;
            self.send(Command::Pick(pick));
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
