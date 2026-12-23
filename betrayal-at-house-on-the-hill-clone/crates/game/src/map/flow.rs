//! What happens in a turn besides walking: cards being drawn and resolved, items used,
//! things left in rooms and on characters, death, and whose turn it is.

use camera::Rect;
use cards::{
    Answer, Command, CommandKind, Face, Holder, Item, Resolution, Step, Table, Target,
    condition_face, fixture_details, fixture_face, upkeep_face,
};
use data::{
    Area, CardKind, Destination, Effect, Fixture, GameData, Hindrance, ItemUse, Trigger, Who,
};
use glam::{Vec2, vec2};
use house::{Location, Placement, Pos, Tile};

use super::reveal::NOTICE_TIME;
use super::{Map, Member, Reveal};
use crate::gfx::{SpriteTable, TILE};
use crate::layout::{Layout, ROOM};
use crate::ui::dice::DiceRoll;
use crate::ui::{self, layout, ui_scale};

/// Something a card left behind, in a room or on a character.
#[derive(Debug, Clone)]
pub(crate) struct Lasting<T> {
    /// Told apart from all the others.
    pub id: u32,
    pub name: String,
    pub text: String,
    /// The id of the card that left it, whose picture it goes by.
    pub icon: Option<String>,
    /// Whether it is printed on its room, rather than left by a card. Those have no
    /// picture of their own.
    pub printed: bool,
    pub rule: T,
}

/// A room drawn for someone to fall into, which the player is putting down.
#[derive(Debug, Clone)]
pub(crate) struct Falling {
    pub tile: Tile,
    /// How far it is turned, in clockwise quarter turns.
    pub turns: u8,
}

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

/// Where the open card came from, for what ends with it.
#[derive(Debug, Clone)]
pub(crate) enum Origin {
    /// Drawn from a deck.
    Card(String),
    Fixture {
        at: (Area, Pos),
        id: u32,
    },
    Condition {
        id: u32,
    },
    /// A held item.
    Other,
}

/// A card waiting its turn to be shown. What it rolls is only settled then.
#[derive(Debug, Clone)]
pub(crate) enum Source {
    Draw {
        kind: CardKind,
        member: usize,
    },
    Face {
        face: Box<Face>,
        member: usize,
        origin: Origin,
    },
}

/// The card on screen.
#[derive(Debug, Clone)]
pub(crate) struct OpenCard {
    pub resolution: Resolution,
    pub origin: Origin,
    /// The first stat's share of damage being split.
    pub split: u32,
    /// The number of the last throw shown.
    thrown: u32,
}

struct Party<'a>(&'a mut Vec<Member>);

impl Table for Party<'_> {
    fn holder(&mut self, member: usize) -> Option<Holder<'_>> {
        self.0.get_mut(member).map(|member| Holder {
            stats: &mut member.stats,
            inventory: &mut member.inventory,
        })
    }
}

impl Map {
    /// Whether nothing is waiting to be dealt with.
    pub(crate) fn idle(&self) -> bool {
        self.card.is_none() && self.queue.is_empty() && self.reveal.is_none() && self.walk.is_none()
    }

    pub(crate) fn everyone_dead(&self) -> bool {
        self.party.iter().all(|member| member.dead)
    }

    /// What the open card wants picked on the map, if anything.
    pub(crate) fn targeting(&self) -> Option<Target> {
        match self.card.as_ref()?.resolution.step() {
            Step::Target(target) => Some(target.clone()),
            _ => None,
        }
    }

    /// The room the member is in or heading for.
    pub(crate) fn room_of(&self, index: usize) -> Option<(Area, Pos)> {
        let at = self.party.get(index)?.mob.destination();
        Some((at.area, at.pos))
    }

    /// Whether the dice have stopped, so that the card can show what came of them.
    pub(crate) fn settled(&self) -> bool {
        !self.dice.as_ref().is_some_and(DiceRoll::tumbling)
    }

    /// Opens waiting cards, and when there are none, moves the turn on as far as it
    /// should go.
    pub(super) fn advance(&mut self, rng: &mut fastrand::Rng) {
        while self.card.is_none() {
            if let Some(source) = self.queue.pop_front() {
                self.open(source, rng);
            } else if self.grant_due {
                self.grant_moves();
            } else if (self.turn_over || self.lingering && !self.can_use_here())
                && !self.everyone_dead()
                && self.reveal.is_none()
                && self.walk.is_none()
            {
                // What the room does to those who end their turn in it comes first.
                if !std::mem::replace(&mut self.end_rules_done, true) {
                    let sources = self.end_turn_sources();
                    if !sources.is_empty() {
                        self.queue.extend(sources);
                        continue;
                    }
                }
                self.next_turn();
            } else {
                break;
            }
        }
    }

    /// Whether the active character is in a room with something to use that they have not.
    fn can_use_here(&self) -> bool {
        self.room_of(self.active)
            .and_then(|at| self.fixtures.get(&at))
            .is_some_and(|fixtures| {
                fixtures.iter().any(|fixture| {
                    fixture.rule.trigger == Some(Trigger::Use)
                        && !self.used_fixtures.contains(&fixture.id)
                        && self.in_force(fixture, self.active)
                })
            })
    }

    /// Passes the turn to the next who is alive.
    fn next_turn(&mut self) {
        self.turns = 0;
        let count = self.party.len();
        let next = (1..=count)
            .map(|step| (self.active + step) % count)
            .find(|&index| self.party.get(index).is_some_and(|member| !member.dead));
        if let Some(next) = next {
            self.active = next;
            self.pan_to_active = true;
        }
        self.turn_over = false;
        self.lingering = false;
        self.begin_turn();
    }

    /// Readies the active character: what they hold can be used again, and whatever is on
    /// them is checked before they are given their speed.
    pub(super) fn begin_turn(&mut self) {
        self.used_fixtures.clear();
        self.end_rules_done = false;
        self.moves_left = 0;
        self.grant_due = true;
        let active = self.active;
        if let Some(member) = self.party.get_mut(active) {
            member.inventory.new_turn();
            let conditions = member.conditions.iter().map(|condition| Source::Face {
                face: Box::new(condition_face(
                    &condition.name,
                    &condition.text,
                    &condition.rule,
                )),
                member: active,
                origin: Origin::Condition { id: condition.id },
            });
            let upkeep = member.inventory.items().iter();
            let upkeep = upkeep
                .filter(|item| !item.each_turn.is_empty())
                .map(|item| Source::Face {
                    face: Box::new(upkeep_face(item)),
                    member: active,
                    origin: Origin::Other,
                });
            self.queue.extend(conditions.chain(upkeep));
        }
        self.refresh_reach();
    }

    /// Gives whoever's turn it is their speed to move with, less what hinders them.
    fn grant_moves(&mut self) {
        self.grant_due = false;
        let Some(member) = self.party.get(self.active) else {
            return;
        };
        let speed = member.stats.speed.value().unwrap_or(0);
        let hindered = |kind| {
            member
                .conditions
                .iter()
                .any(|condition| condition.rule.movement == Some(kind))
        };
        let mut speed = speed;
        if hindered(Hindrance::Halved) {
            speed = speed.div_ceil(2);
        }
        if hindered(Hindrance::Slowed) {
            speed = speed.saturating_sub(1);
        }
        // Anything already gained this turn is kept.
        if !hindered(Hindrance::Stuck) {
            self.moves_left += speed + member.inventory.extra_moves();
        }
        self.refresh_reach();
    }

    /// Ends the turn as soon as nothing is left to deal with.
    pub(super) fn end_turn(&mut self, rng: &mut fastrand::Rng) {
        if self.idle() {
            self.turn_over = true;
            self.advance(rng);
        }
    }

    /// Those a face drawn by `member` is for: them first, then the others it reaches.
    fn reached_by(&self, who: Who, member: usize) -> Vec<usize> {
        let count = self.party.len();
        let room = self.room_of(member);
        (0..count)
            .map(|step| (member + step) % count)
            .filter(|&other| {
                let alive = self.party.get(other).is_some_and(|member| !member.dead);
                let there = self.room_of(other);
                let reached = match who {
                    Who::You => other == member,
                    Who::Room => there == room,
                    Who::Floor => there.map(|at| at.0) == room.map(|at| at.0),
                    Who::House => true,
                };
                alive && reached
            })
            .collect()
    }

    fn open(&mut self, source: Source, rng: &mut fastrand::Rng) {
        let (face, member, origin) = match source {
            Source::Draw {
                kind: CardKind::Omen,
                member,
            } => {
                self.draw_omen(member);
                return;
            }
            Source::Draw { kind, member } => {
                let Some(card) = self.decks.draw(kind, rng) else {
                    tracing::warn!(?kind, "no cards left to draw");
                    return;
                };
                let origin = Origin::Card(card.id().to_owned());
                (Face::drawn(&card), member, origin)
            }
            Source::Face {
                face,
                member,
                origin,
            } => (*face, member, origin),
        };
        if self.party.get(member).is_none_or(|member| member.dead) {
            if let Origin::Card(id) = &origin {
                self.decks.discard(id);
            }
            return;
        }
        let members = self.reached_by(face.who, member);
        let (resolution, commands) =
            Resolution::new(face, members, &mut Party(&mut self.party), rng);
        self.card = Some(OpenCard {
            resolution,
            origin,
            split: 0,
            thrown: 0,
        });
        self.follow_up(member, commands, rng);
    }

    /// Draws an omen card for the member. Omens are not in the game yet, so this only says
    /// that one was drawn; it is where they will go.
    fn draw_omen(&mut self, member: usize) {
        let name = self
            .party
            .get(member)
            .map(|member| member.character.name.as_str())
            .unwrap_or_default();
        tracing::info!(
            name,
            "omen drawn; omens and the haunt are not implemented yet"
        );
    }

    /// Shows any new dice, carries out what the card asked for, and buries the dead.
    fn follow_up(&mut self, drawer: usize, commands: Vec<Command>, rng: &mut fastrand::Rng) {
        if let Some(card) = &mut self.card {
            let (number, faces) = card.resolution.thrown();
            if number != card.thrown {
                card.thrown = number;
                self.dice = Some(DiceRoll::new(faces));
            }
        }
        for command in commands {
            self.carry_out(command, drawer, rng);
        }
        self.bury();
        self.prepare_pick(rng);
    }

    /// Gets ready for what the open card wants picked. A room that was to move, with
    /// nowhere that it can: it stays, and the card says so. A fall into a new room draws
    /// it, and brings the view to where it can go; with none left to draw, the card asks
    /// for a room that is there instead.
    fn prepare_pick(&mut self, rng: &mut fastrand::Rng) {
        let member = self.card.as_ref().and_then(|card| card.resolution.member());
        match self.targeting() {
            Some(Target::Spot(areas)) => {
                let Some(here) = member.and_then(|member| self.room_of(member)) else {
                    return;
                };
                let from = self.spot_source(here);
                if self.house.spots_for(from, &areas).is_empty() {
                    self.answer(Answer::Nowhere, rng);
                }
            }
            Some(Target::NewRoom(area)) if self.falling.is_none() => {
                let Some(tile) = self.house.draw_anywhere(area, rng) else {
                    self.answer(Answer::Nowhere, rng);
                    return;
                };
                let spots = self.house.spots_in(&tile, area);
                let turns = spots.first().map_or(0, |&(_, turns)| turns);
                let layout = Layout::new(&self.house);
                if let Some(column) = layout.column(area) {
                    let centers: Vec<Vec2> = spots
                        .iter()
                        .map(|&(pos, _)| column.origin(pos) + Vec2::splat(ROOM / 2.0))
                        .collect();
                    let sum: Vec2 = centers.iter().copied().sum();
                    self.camera
                        .glide_to(sum / centers.len().max(1) as f32, super::GLIDE_SPEED);
                }
                self.falling = Some(Falling { tile, turns });
            }
            _ => {}
        }
    }

    /// Turns the room just drawn, or the one that is to be fallen into.
    pub(super) fn turn_either(&mut self, quarter_turns: u8, viewport: Vec2) {
        if self.falling.is_some() {
            self.turn_falling(quarter_turns, viewport);
        } else {
            self.turn_drawn(quarter_turns);
        }
    }

    /// Turns the room to be fallen into to the next way that fits where the pointer is,
    /// or else anywhere.
    fn turn_falling(&mut self, quarter_turns: u8, viewport: Vec2) {
        let (Some(Target::NewRoom(area)), Some(falling)) = (self.targeting(), &self.falling) else {
            return;
        };
        let layout = Layout::new(&self.house);
        let over = self
            .pointer_on_map(viewport)
            .map(|at| self.camera().screen_to_world(at, viewport))
            .and_then(|world| layout.pick(world))
            .filter(|&(on, _)| on == area)
            .map(|(_, pos)| self.house.fitting_turns(&falling.tile, area, pos))
            .filter(|fitting| !fitting.is_empty());
        let fitting = over.unwrap_or_else(|| {
            let openings = self.house.board(area).map(|board| board.openings());
            openings
                .into_iter()
                .flatten()
                .flat_map(|pos| self.house.fitting_turns(&falling.tile, area, pos))
                .collect()
        });
        let next = (1..4)
            .map(|step| (falling.turns + quarter_turns * step) % 4)
            .find(|turns| fitting.contains(turns));
        if let (Some(turns), Some(falling)) = (next, &mut self.falling) {
            falling.turns = turns;
        }
    }

    /// How the room to be fallen into would lie at `pos`: as it is turned if it fits
    /// so, else the first way that does.
    pub(crate) fn falling_turns_at(&self, area: Area, pos: Pos) -> Option<u8> {
        let falling = self.falling.as_ref()?;
        let fitting = self.house.fitting_turns(&falling.tile, area, pos);
        if fitting.contains(&falling.turns) {
            Some(falling.turns)
        } else {
            fitting.first().copied()
        }
    }

    /// Passes a player's decision to the open card.
    pub(super) fn answer(&mut self, answer: Answer, rng: &mut fastrand::Rng) {
        let Some(card) = &mut self.card else {
            return;
        };
        let member = card.resolution.member();
        let commands = card
            .resolution
            .answer(answer, &mut Party(&mut self.party), rng);
        card.split = 0;
        // Using an item that only points at the map leaves nothing to read.
        let face = card.resolution.face();
        let nothing_to_show = card.resolution.is_cancelled()
            || (answer == Answer::Targeted
                && card.resolution.is_done()
                && face.check.is_empty()
                && face.roll.is_none()
                && matches!(card.origin, Origin::Other));
        self.follow_up(member.unwrap_or(self.active), commands, rng);
        if nothing_to_show {
            self.close(rng);
        }
    }

    /// Puts away the open card, if it has been resolved and its dice have been seen.
    pub(super) fn dismiss(&mut self, rng: &mut fastrand::Rng) {
        let done = self
            .card
            .as_ref()
            .is_some_and(|card| card.resolution.is_done());
        if done && self.settled() {
            self.close(rng);
        }
    }

    fn close(&mut self, rng: &mut fastrand::Rng) {
        let Some(card) = self.card.take() else {
            return;
        };
        self.dice = None;
        if let Origin::Card(id) = &card.origin
            && card.resolution.face().item.is_none()
        {
            self.decks.discard(id);
        }
        self.advance(rng);
    }

    fn lasting<T>(&mut self, rule: T) -> Option<Lasting<T>> {
        let face = self.card.as_ref()?.resolution.face();
        let (name, text) = (face.name.clone(), face.text.clone());
        let icon = face.icon.clone();
        self.next_id += 1;
        Some(Lasting {
            id: self.next_id,
            name,
            text,
            icon,
            printed: false,
            rule,
        })
    }

    fn carry_out(&mut self, command: Command, drawer: usize, rng: &mut fastrand::Rng) {
        let Command { member, kind } = command;
        let origin = self.card.as_ref().map(|card| card.origin.clone());
        match kind {
            CommandKind::Move(to) => self.move_member(member, to, rng),
            CommandKind::Moves(amount) => {
                if member == self.active {
                    self.moves_left += amount;
                    self.refresh_reach();
                }
            }
            CommandKind::EndTurn => self.turn_over |= member == self.active,
            CommandKind::Draw(kind) => {
                // Ahead of anything else that is waiting.
                self.queue.push_front(Source::Draw { kind, member });
            }
            CommandKind::AddFixture(rule) => {
                if let Some((at, fixture)) = self.room_of(drawer).zip(self.lasting(rule)) {
                    self.fixtures.entry(at).or_default().push(fixture);
                    self.refresh_reach();
                }
            }
            CommandKind::AddCondition(rule) => {
                if let Some(condition) = self.lasting(rule)
                    && let Some(member) = self.party.get_mut(member)
                {
                    member.conditions.push(condition);
                }
            }
            CommandKind::Cure => {
                if let Some(Origin::Condition { id }) = origin
                    && let Some(member) = self.party.get_mut(member)
                {
                    member.conditions.retain(|condition| condition.id != id);
                }
            }
            CommandKind::RemoveFixture => {
                if let Some(Origin::Fixture { at, id }) = origin
                    && let Some(fixtures) = self.fixtures.get_mut(&at)
                {
                    fixtures.retain(|fixture| fixture.id != id);
                    self.refresh_reach();
                }
            }
            CommandKind::Discard(id) => self.decks.discard(&id),
            CommandKind::StopMoving => {
                if member == self.active {
                    self.stop_moving();
                }
            }
            CommandKind::MoveToRoom(room) => self.move_to_room(member, &room, rng),
        }
    }

    /// Marks as dead anyone whose stats have run out. They leave the board and the turn
    /// order, but what they had can still be looked at.
    pub(super) fn bury(&mut self) {
        let mut deaths = Vec::new();
        for index in 0..self.party.len() {
            let Some(member) = self.party.get_mut(index) else {
                continue;
            };
            if member.dead || !member.stats.is_dead() {
                continue;
            }
            tracing::info!(name = %member.character.name, "has died");
            let name = &member.character.name;
            deaths.push(match member.stats.dead_stat() {
                Some(stat) => format!("{name} has died: {} ran out", stat.name()),
                None => format!("{name} has died"),
            });
            member.dead = true;
            member.conditions.clear();
            for id in member.inventory.ids() {
                self.decks.discard(id);
            }
            self.turn_over |= index == self.active;
            self.queue.retain(|source| match source {
                Source::Draw { member, .. } | Source::Face { member, .. } => *member != index,
            });
        }
        // Said on the card, and after it is put away, on the status line.
        for death in &deaths {
            if let Some(card) = &mut self.card {
                card.resolution.note(death.clone());
            }
        }
        if !deaths.is_empty() {
            self.notice = Some((deaths.join(". "), NOTICE_TIME));
        }
    }

    /// Moves the member at once, or walking, as the card has it.
    fn move_member(&mut self, index: usize, to: Destination, rng: &mut fastrand::Rng) {
        let Some(here) = self.room_of(index) else {
            return;
        };
        let area = match to {
            Destination::Basement => Area::Basement,
            Destination::RandomRoom | Destination::Choose => here.0,
        };
        let rooms: Vec<Pos> = self
            .house
            .board(area)
            .map(|board| board.rooms().map(|(pos, _)| pos).collect())
            .unwrap_or_default();
        let elsewhere: Vec<Pos> = rooms
            .iter()
            .copied()
            .filter(|&pos| (area, pos) != here)
            .collect();
        let Some(pos) = rng.choice(elsewhere).or_else(|| rng.choice(rooms)) else {
            return;
        };
        if let Some(target) = self.cell_in(index, area, pos, rng)
            && let Some(member) = self.party.get_mut(index)
        {
            member.mob.teleport(target);
            self.look = Some(index);
            self.arrive(index, area, pos);
        }
    }

    /// A random cell of a room for the member, one that nobody else is on or heading for
    /// if there is such a cell.
    pub(super) fn cell_in(
        &self,
        index: usize,
        area: Area,
        pos: Pos,
        rng: &mut fastrand::Rng,
    ) -> Option<Location> {
        let taken = self.taken(index);
        let cells: Vec<Location> = self.house.standable_cells(area, pos).collect();
        let free: Vec<Location> = cells
            .iter()
            .copied()
            .filter(|cell| !taken.contains(cell))
            .collect();
        rng.choice(free).or_else(|| rng.choice(cells))
    }

    /// Sets off whatever the room has for those who enter it.
    pub(super) fn arrive(&mut self, index: usize, area: Area, pos: Pos) {
        if index == self.active {
            self.refresh_reach();
        }
        let cards = self.sources_at((area, pos), index, |trigger| {
            trigger == Some(Trigger::Enter)
        });
        self.queue.extend(cards);
    }

    /// Uses up the rest of the active character's moving this turn, and any walk.
    fn stop_moving(&mut self) {
        self.moves_left = 0;
        self.lingering = true;
        self.walk = None;
        // A room that was being discovered is given up on.
        match self.reveal.take() {
            Some(Reveal::Turning(_, tile) | Reveal::Entering { tile, .. }) => {
                self.house.return_tile(tile);
            }
            Some(Reveal::Approach(_)) | None => {}
            inside @ Some(Reveal::Inside { .. }) => self.reveal = inside,
        }
        self.refresh_reach();
    }

    /// Takes the member to the room with this id, if it is in the house.
    fn move_to_room(&mut self, member: usize, room: &str, rng: &mut fastrand::Rng) {
        let Some((area, pos)) = self.house.find(room) else {
            return;
        };
        self.drop_into(member, area, pos, rng);
    }

    /// Puts the member in a random cell of the room at once.
    fn drop_into(&mut self, member: usize, area: Area, pos: Pos, rng: &mut fastrand::Rng) {
        if let Some(target) = self.cell_in(member, area, pos, rng)
            && let Some(who) = self.party.get_mut(member)
        {
            who.mob.teleport(target);
            who.entered_by = None;
            self.look = Some(member);
            self.arrive(member, area, pos);
        }
    }

    /// The member has fallen into the new room just put down at `pos`.
    fn landed(
        &mut self,
        member: usize,
        area: Area,
        pos: Pos,
        changed: &[(Area, Pos)],
        rng: &mut fastrand::Rng,
    ) {
        self.made_again(area, changed, rng);
        self.add_rules(area, pos);
        self.drop_into(member, area, pos, rng);
        self.discover(member, area, pos);
        if member == self.active && self.room_has_card(&self.room_name(area, pos)) {
            self.moves_left = 0;
            self.lingering = true;
        }
    }

    /// The id of the room at a place, or nothing.
    pub(super) fn room_name(&self, area: Area, pos: Pos) -> String {
        self.house
            .board(area)
            .and_then(|board| board.room(pos))
            .map(|room| room.tile.room.clone())
            .unwrap_or_default()
    }

    /// Forgets the pictures of rooms that were made again, and stands anyone in them
    /// where there is room.
    pub(super) fn made_again(
        &mut self,
        area: Area,
        changed: &[(Area, Pos)],
        rng: &mut fastrand::Rng,
    ) {
        let _ = area;
        for &room in changed {
            self.views.remove(&room);
            self.resettle(room, rng);
        }
    }

    /// What entering a room costs beyond the one, from what has been left in it.
    pub(super) fn extra_cost(&self, area: Area, pos: Pos) -> u32 {
        self.fixtures.get(&(area, pos)).map_or(0, |fixtures| {
            fixtures.iter().map(|fixture| fixture.rule.extra_cost).sum()
        })
    }

    /// The buttons for what the active character can do with the room they are in, in UI
    /// units, under the End turn button.
    pub(crate) fn fixture_buttons(&self, viewport: Vec2) -> Vec<(u32, String, Rect)> {
        if !self.idle() || self.everyone_dead() {
            return Vec::new();
        }
        let Some(fixtures) = self
            .room_of(self.active)
            .and_then(|at| self.fixtures.get(&at))
        else {
            return Vec::new();
        };
        let above = self.end_turn_button(viewport);
        fixtures
            .iter()
            .filter(|fixture| fixture.rule.trigger == Some(Trigger::Use))
            .filter(|fixture| !self.used_fixtures.contains(&fixture.id))
            .filter(|fixture| self.in_force(fixture, self.active))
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
        let board = Layout::new(&self.house);
        let camera = self.camera();
        let scale = ui_scale(viewport);
        let size = Vec2::splat(TILE * camera.zoom / scale * MARKER_SHARE);
        let mut markers = Vec::new();
        for (&(area, pos), fixtures) in &self.fixtures {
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
        let at = self.cursor? / ui_scale(viewport);
        let described = |fixture: &Lasting<Fixture>| {
            let mut text = vec![fixture.name.clone()];
            text.extend(fixture_details(&fixture.rule));
            text
        };
        let button = self.fixture_buttons(viewport).into_iter();
        let mut button = button.filter(|(_, _, rect)| ui::contains(*rect, at));
        if let Some((id, _, rect)) = button.next() {
            let here = self.fixtures.get(&self.room_of(self.active)?)?;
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
        let here = self.room_of(self.active) == Some(marker.at);
        if here && self.used_fixtures.contains(&marker.fixture.id) {
            text.push("Used this turn.".to_owned());
        }
        Some((text, marker.rect))
    }

    pub(super) fn use_fixture(&mut self, id: u32, rng: &mut fastrand::Rng) {
        let Some(at) = self.room_of(self.active) else {
            return;
        };
        let fixture = self
            .fixtures
            .get(&at)
            .and_then(|fixtures| fixtures.iter().find(|fixture| fixture.id == id));
        let Some(fixture) = fixture else {
            return;
        };
        if !self.in_force(fixture, self.active) {
            return;
        }
        let face = fixture_face(&fixture.name, &fixture.text, &fixture.rule);
        if fixture.rule.limit.is_some() {
            self.spent.insert((id, self.active));
        }
        self.used_fixtures.insert(id);
        self.queue.push_back(Source::Face {
            face: Box::new(face),
            member: self.active,
            origin: Origin::Fixture { at, id },
        });
        self.advance(rng);
    }

    /// Whether the active character can set off this item of theirs right now.
    pub(crate) fn can_use(&self, item: &Item) -> bool {
        if !self.idle() || !item.is_usable() || self.everyone_dead() {
            return false;
        }
        let opens = item.effects.contains(&Effect::OpenDoor);
        let room = self.room_of(self.active);
        !opens || room.is_some_and(|(area, pos)| !self.house.openable_doors(area, pos).is_empty())
    }

    pub(super) fn use_item(&mut self, serial: u32, rng: &mut fastrand::Rng) {
        let member = self.active;
        let item = self
            .party
            .get(member)
            .and_then(|member| member.inventory.get(serial));
        if !item.is_some_and(|item| item.use_ != ItemUse::Passive && self.can_use(item)) {
            return;
        }
        let Some((resolution, commands)) =
            Resolution::use_item(member, serial, &mut Party(&mut self.party), rng)
        else {
            return;
        };
        self.card = Some(OpenCard {
            resolution,
            origin: Origin::Other,
            split: 0,
            thrown: 0,
        });
        self.pinned = None;
        self.peek = None;
        self.follow_up(member, commands, rng);
    }

    /// Gives up an item of the active character's.
    pub(super) fn drop_item(&mut self, serial: u32) {
        let Some(member) = self.party.get_mut(self.active) else {
            return;
        };
        if let Some(item) = member.inventory.lose(serial, &mut member.stats) {
            self.decks.discard(&item.id);
            self.refresh_reach();
        }
    }

    /// Takes a click at `world` as the pick the open card is waiting for.
    pub(super) fn pick_target(
        &mut self,
        data: &GameData,
        table: &mut SpriteTable,
        world: Vec2,
        rng: &mut fastrand::Rng,
    ) {
        let member = self.card.as_ref().and_then(|card| card.resolution.member());
        let Some((index, here)) = member.and_then(|index| Some((index, self.room_of(index)?)))
        else {
            return;
        };
        let layout = Layout::new(&self.house);
        match self.targeting() {
            Some(Target::Room { area: onto, .. }) => {
                let on = onto.unwrap_or(here.0);
                let picked = layout.pick(world).filter(|&(area, pos)| {
                    let board = self.house.board(area);
                    area == on && board.is_some_and(|board| board.room(pos).is_some())
                });
                let Some((area, pos)) = picked else {
                    return;
                };
                if onto.is_some() {
                    // Another floor is fallen to, not walked to.
                    self.drop_into(index, area, pos, rng);
                } else if let Some(target) = self.cell_in(index, area, pos, rng) {
                    self.send(index, target);
                    self.arrive(index, area, pos);
                }
            }
            Some(Target::NewRoom(area)) => {
                let picked = layout
                    .pick(world)
                    .filter(|&(on, _)| on == area)
                    .and_then(|(_, pos)| Some((pos, self.falling_turns_at(area, pos)?)));
                let (Some((pos, turns)), Some(falling)) = (picked, self.falling.clone()) else {
                    return;
                };
                let placement = Placement { area, pos, turns };
                match self.house.place_in(data, &falling.tile, placement, rng) {
                    Ok(changed) => {
                        self.falling = None;
                        self.landed(index, area, pos, &changed, rng);
                    }
                    Err(error) => {
                        tracing::warn!(%error, "cannot put the room there");
                        return;
                    }
                }
            }
            Some(Target::Doorway) => {
                let Some(side) = self
                    .doorways(here)
                    .into_iter()
                    .find(|(_, rect)| crate::ui::contains(*rect, world))
                    .map(|(side, _)| side)
                else {
                    return;
                };
                match self.house.open_door(data, here.0, here.1, side, rng) {
                    Ok(changed) => {
                        self.views.remove(&(here.0, changed));
                        self.add_views(table);
                        self.resettle((here.0, changed), rng);
                        self.refresh_reach();
                    }
                    Err(error) => {
                        tracing::warn!(%error, "cannot open the door");
                        self.answer(Answer::Cancel, rng);
                        return;
                    }
                }
            }
            Some(Target::Spot(areas)) => {
                let from = self.spot_source(here);
                let spots = self.house.spots_for(from, &areas);
                let picked = layout.pick(world);
                let Some(&(area, pos, turns)) = spots
                    .iter()
                    .find(|&&(area, pos, _)| picked == Some((area, pos)))
                else {
                    return;
                };
                match self.house.move_room(data, from, (area, pos, turns), rng) {
                    Ok(changed) => self.moved_room(from, (area, pos), &changed, rng),
                    Err(error) => {
                        tracing::warn!(%error, "cannot move the room");
                        self.answer(Answer::Cancel, rng);
                        return;
                    }
                }
            }
            None => return,
        }
        self.answer(Answer::Targeted, rng);
    }

    /// The blocked doorways of a room that can be opened, with where to click for each, in
    /// world space.
    pub(crate) fn doorways(&self, (area, pos): (Area, Pos)) -> Vec<(rooms::Side, camera::Rect)> {
        let layout = Layout::new(&self.house);
        let Some(origin) = layout.column(area).map(|column| column.origin(pos)) else {
            return Vec::new();
        };
        let cell = |(col, row): (u32, u32)| origin + vec2(col as f32, row as f32) * TILE;
        self.house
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

    /// The room that the open card is about moving: the one with the fixture being used,
    /// or else the room `here`.
    pub(crate) fn spot_source(&self, here: (Area, Pos)) -> (Area, Pos) {
        match self.card.as_ref().map(|card| &card.origin) {
            Some(Origin::Fixture { at, .. }) => *at,
            _ => here,
        }
    }

    /// What follows a room being moved from one place to another: what is in it goes
    /// with it, and so does everyone in it.
    fn moved_room(
        &mut self,
        from: (Area, Pos),
        to: (Area, Pos),
        changed: &[(Area, Pos)],
        rng: &mut fastrand::Rng,
    ) {
        self.views.remove(&from);
        self.views.remove(&to);
        if let Some(fixtures) = self.fixtures.remove(&from) {
            self.fixtures.entry(to).or_default().extend(fixtures);
        }
        if let Some(card) = &mut self.card
            && let Origin::Fixture { at, .. } = &mut card.origin
            && *at == from
        {
            *at = to;
        }
        for index in 0..self.party.len() {
            let there = self.party.get(index).map(|member| member.mob.destination());
            if there.is_none_or(|at| (at.area, at.pos) != from) {
                continue;
            }
            if let Some(target) = self.cell_in(index, to.0, to.1, rng)
                && let Some(member) = self.party.get_mut(index)
            {
                member.mob.teleport(target);
                member.entered_by = None;
                self.look.get_or_insert(index);
            }
        }
        self.made_again(to.0, changed, rng);
        self.refresh_reach();
    }

    /// Stands anyone left inside a wall or a thing, after a room has been made again.
    fn resettle(&mut self, room: (Area, Pos), rng: &mut fastrand::Rng) {
        for index in 0..self.party.len() {
            let Some(at) = self.party.get(index).map(|member| member.mob.destination()) else {
                continue;
            };
            if (at.area, at.pos) != room {
                continue;
            }
            if let Some(target) = self.cell_in(index, at.area, at.pos, rng)
                && let Some(member) = self.party.get_mut(index)
            {
                member.mob.teleport(target);
            }
        }
    }
}
