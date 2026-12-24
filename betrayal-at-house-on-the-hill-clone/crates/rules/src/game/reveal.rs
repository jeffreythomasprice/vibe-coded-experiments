//! Discovering a room. The active character picks an empty position that a door of a
//! room they can reach opens onto, and walks into that room. Only then is a room drawn,
//! until one fits the position, or none ever will and the position is boarded up. The
//! player may turn the room it draws but not move it. They walk to the doorway, where it
//! is put down, step into it, and the room's card is shown once they are inside.

use data::Area;
use house::{HouseError, Location, Placement, Pos, Tile};

use super::{Event, Game, Opening, Reveal, Source};

impl Game {
    /// How the active character could open onto the empty position, if they have the
    /// speed for it: the cheapest door of a room they can get to.
    pub fn opening_at(&self, area: Area, pos: Pos) -> Option<Opening> {
        if self.reveal.is_some()
            || self.house.ended()
            || self.is_over()
            || self.effects_of(self.active).no_discover
        {
            return None;
        }
        let board = self.house.board(area)?;
        let best = board
            .entrances(pos)
            .into_iter()
            .filter_map(|(from, side)| {
                let reach = *self.reach.get(&(area, from))?;
                // Leaving the room beside it for the new one is slowed like any other step.
                let leaving = self.leaving_surcharge((area, from));
                Some(Opening {
                    area,
                    pos,
                    from,
                    side,
                    cost: reach + 1 + leaving,
                })
            })
            .min_by_key(|opening| opening.cost)?;
        let next_door = self
            .hops
            .get(&(area, best.from))
            .is_some_and(|&hops| hops == 0);
        let allowed =
            crate::movement::can_step(self.moves_left, best.cost, self.rooms_stepped(next_door));
        allowed.then_some(best)
    }

    /// The placed rooms the active character could move to now, other than the one they
    /// are in.
    pub fn reachable_rooms(&self) -> Vec<(Area, Pos)> {
        if self.reveal.is_some() {
            return Vec::new();
        }
        let here = self.room_of(self.active);
        let mut rooms: Vec<(Area, Pos)> = self
            .reach
            .keys()
            .copied()
            .filter(|&(area, pos)| Some((area, pos)) != here && self.move_cost(area, pos).is_some())
            .collect();
        // So that a seeded generator always picks the same.
        rooms.sort_unstable();
        rooms
    }

    /// Every empty position the active character could open onto now.
    pub fn openings(&self) -> Vec<Opening> {
        self.house
            .boards()
            .iter()
            .flat_map(|board| {
                let area = board.area();
                board
                    .openings()
                    .into_iter()
                    .filter_map(move |pos| self.opening_at(area, pos))
            })
            .collect()
    }

    /// Moves the active character to a placed room they can reach, paying for it, and
    /// takes the turn on as far as it goes.
    pub fn move_to(&mut self, area: Area, pos: Pos, rng: &mut fastrand::Rng) {
        let is_room = self
            .house
            .board(area)
            .is_some_and(|board| board.room(pos).is_some());
        if !is_room {
            return;
        }
        let Some(cost) = self.move_cost(area, pos) else {
            return;
        };
        let same = self.room_of(self.active) == Some((area, pos));
        self.moves_left = crate::movement::after_step(self.moves_left, cost);
        self.stepped = true;
        self.lingering |= self.moves_left == 0;
        self.go_active(area, pos, (!same).then_some((area, pos)), rng);
        if same {
            self.refresh_reach();
        }
        self.advance(rng);
    }

    /// Sets off for the room beside the position, whose cost was paid for.
    pub fn begin_reveal(&mut self, opening: Opening, rng: &mut fastrand::Rng) {
        self.moves_left = crate::movement::after_step(self.moves_left, opening.cost - 1);
        let beside = (opening.area, opening.from);
        let changes_room = self.room_of(self.active) != Some(beside);
        let arrive = changes_room.then_some(beside);
        self.reveal = Some(Reveal::Approach(opening));
        match self.door_cell(opening, rng) {
            Some(cell) => self.walk_active(cell, arrive, rng),
            None if changes_room => self.go_active(opening.area, opening.from, arrive, rng),
            None => {}
        }
        self.advance(rng);
    }

    /// A cell of the door the new room will be entered through, on the room beside it,
    /// preferring one that nobody else is on or heading for.
    fn door_cell(&self, opening: Opening, rng: &mut fastrand::Rng) -> Option<Location> {
        let cells: Vec<Location> = opening
            .side
            .door_cells()
            .into_iter()
            .map(|(col, row)| Location {
                area: opening.area,
                pos: opening.from,
                col,
                row,
            })
            .filter(|&at| self.house.is_standable(at))
            .collect();
        let taken = self.taken(self.active);
        let free: Vec<Location> = cells
            .iter()
            .copied()
            .filter(|cell| !taken.contains(cell))
            .collect();
        rng.choice(free).or_else(|| rng.choice(cells))
    }

    /// Turns the room being turned, by quarter turns, to the next way that fits.
    pub fn turn_drawn(&mut self, quarter_turns: u8) {
        let Some(Reveal::Turning(opening, tile)) = &self.reveal else {
            return;
        };
        let fitting = self
            .house
            .turns_for(tile, opening.area, opening.pos, opening.entry());
        let next = (1..4)
            .map(|step| (self.turns + quarter_turns * step) % 4)
            .find(|turns| fitting.contains(turns));
        if let Some(turns) = next {
            self.turns = turns;
        }
    }

    /// Puts the room being turned down at its position, the way it is turned, and sends
    /// the character to the doorway to put it there. Does nothing unless a room is being
    /// turned.
    pub fn place_drawn(&mut self) {
        let Some(Reveal::Turning(opening, tile)) = &self.reveal else {
            return;
        };
        // Already standing in the doorway, from walking to it, they stay put.
        let here = self
            .party
            .get(self.active)
            .map(|member| member.mob.destination());
        let in_doorway = here.filter(|at| {
            (at.area, at.pos) == (opening.area, opening.from)
                && opening.side.door_cells().contains(&(at.col, at.row))
        });
        let doorway =
            in_doorway.or_else(|| self.house.doorway(opening.area, opening.from, opening.side));
        let Some(doorway) = doorway else {
            tracing::warn!(?opening, "nowhere to stand in the doorway");
            return;
        };
        let (opening, tile, turns) = (*opening, tile.clone(), self.turns);
        self.send(self.active, doorway);
        self.reveal = Some(Reveal::Entering {
            opening,
            tile,
            turns,
            doorway,
            checked: false,
        });
    }

    /// Whether what discovering a room needs is still so: the character is in the room
    /// beside the position, and has the speed left to step into it.
    fn reveal_holds(&self, opening: Opening) -> bool {
        let beside = Some((opening.area, opening.from));
        let alive = self
            .party
            .get(self.active)
            .is_some_and(|member| !member.dead);
        alive && self.room_of(self.active) == beside && self.moves_left >= 1
    }

    /// Takes a walk or discovering a room to its next step, once the character has got
    /// where they were going. Call every frame.
    pub fn step(&mut self, rng: &mut fastrand::Rng) {
        self.step_reveal(rng);
        self.haunt_watch(rng);
        if (!self.queue.is_empty() || !self.asks.is_empty())
            && self.card.is_none()
            && self.attacking.is_none()
        {
            self.advance(rng);
        }
    }

    fn step_reveal(&mut self, rng: &mut fastrand::Rng) {
        self.step_walk(rng);
        let Some(reveal) = self.reveal.clone() else {
            return;
        };
        let arrived = self
            .party
            .get(self.active)
            .is_some_and(|member| member.mob.is_idle());
        if self.card.is_some() || !self.queue.is_empty() || !arrived || self.walk.is_some() {
            return;
        }
        match reveal {
            Reveal::Approach(opening) => {
                if !self.reveal_holds(opening) {
                    self.reveal = None;
                    self.advance(rng);
                    return;
                }
                self.draw_room(opening, rng);
            }
            Reveal::Turning(opening, _) => {
                if !self.reveal_holds(opening) {
                    self.reveal = None;
                    self.advance(rng);
                }
            }
            Reveal::Entering {
                opening,
                tile,
                turns,
                doorway,
                checked,
            } => {
                if !self.reveal_holds(opening) {
                    self.reveal = None;
                    self.advance(rng);
                } else if self.party.get(self.active).map(|m| m.mob.destination()) == Some(doorway)
                {
                    if !checked {
                        // Leaving the room beside it may have a rule for those who do.
                        if let Some(Reveal::Entering { checked, .. }) = &mut self.reveal {
                            *checked = true;
                        }
                        let entered = self.party.get(self.active).and_then(|m| m.entered_by);
                        let sources = self.leaving_sources(
                            (opening.area, opening.from),
                            Some(opening.side),
                            entered,
                            self.active,
                        );
                        if !sources.is_empty() {
                            self.queue.extend(sources);
                            self.advance(rng);
                            return;
                        }
                    }
                    self.put_down(opening, &tile, turns, rng);
                }
            }
            Reveal::Inside { area, pos } => {
                if self.room_of(self.active) == Some((area, pos)) {
                    self.reveal = None;
                    let member = self.active;
                    let card = self.room_has_card(&self.room_name(area, pos));
                    if card && self.moves_left > 0 && self.haunt_draws_at_end() {
                        self.undrawn_rooms.push((area, pos));
                    } else {
                        self.discover(member, area, pos);
                    }
                    self.arrive(member, area, pos);
                    self.advance(rng);
                } else {
                    // Turned back at the door, such as a Vampire by the Chapel.
                    self.reveal = None;
                    self.advance(rng);
                }
            }
        }
    }

    /// Draws rooms until one fits the position, or boards it up if none will.
    fn draw_room(&mut self, opening: Opening, rng: &mut fastrand::Rng) {
        let Opening { area, pos, .. } = opening;
        match self.house.draw_for(area, pos, opening.entry(), rng) {
            Ok(tile) => {
                let fitting = self.house.turns_for(&tile, area, pos, opening.entry());
                self.turns = fitting.first().copied().unwrap_or(0);
                self.reveal = Some(Reveal::Turning(opening, tile));
            }
            Err(HouseError::NeverFits) => {
                tracing::info!(?area, ?pos, "no room will ever fit; boarding it up");
                self.house.board_up(area, pos);
                self.free_doorways(area, opening.from, rng);
                self.events.push(Event::Notice(
                    "No room will ever fit there. Your turn ends.".to_owned(),
                ));
                if self.floor_is_sealed(area) {
                    self.rearrange_due = Some(area);
                }
                self.reveal = None;
                self.turn_over = true;
                self.refresh_reach();
                self.advance(rng);
            }
            Err(error) => {
                tracing::error!(%error, "cannot draw a room");
                self.reveal = None;
                self.advance(rng);
            }
        }
    }

    /// Moves anyone standing in a doorway that has just been boarded up.
    fn free_doorways(&mut self, area: Area, from: Pos, rng: &mut fastrand::Rng) {
        let stuck: Vec<usize> = (0..self.party.len())
            .filter(|&index| {
                let at = self.party.get(index).map(|m| m.mob.destination());
                at.is_some_and(|at| {
                    (at.area, at.pos) == (area, from) && !self.house.is_standable(at)
                })
            })
            .collect();
        for index in stuck {
            if let Some(target) = self.cell_in(index, area, from, rng)
                && let Some(member) = self.party.get_mut(index)
            {
                member.mob.teleport(target);
            }
        }
    }

    /// Puts the room down at the doorway, and sends the character in.
    fn put_down(&mut self, opening: Opening, tile: &Tile, turns: u8, rng: &mut fastrand::Rng) {
        let Opening { area, pos, .. } = opening;
        let placement = Placement { area, pos, turns };
        let changed = match self
            .house
            .place(&self.data, tile, placement, opening.entry(), rng)
        {
            Ok(changed) => changed,
            Err(error) => {
                tracing::error!(%error, "cannot put the room down");
                self.reveal = None;
                self.advance(rng);
                return;
            }
        };
        self.made_again(&changed, rng);
        self.add_rules(area, pos);
        self.discoverers.insert((area, pos), self.active);
        self.events.push(Event::RoomPlaced { area, pos });
        self.step_into_doorway(opening, rng);
        if let Some(member) = self.party.get_mut(self.active) {
            member.entered_by = Some(opening.entry());
            member.part = None;
        }
        // The last of the speed goes on stepping in. A room with a card to draw ends the
        // moving; one without does not.
        self.moves_left = self.moves_left.saturating_sub(1);
        if self.room_has_card(&tile.room) && !self.haunt_draws_at_end() {
            self.moves_left = 0;
        }
        self.lingering |= self.moves_left == 0;
        self.reveal = Some(Reveal::Inside { area, pos });
    }

    /// Sends the active character onto the cell of the new room's door nearest to where
    /// they stand, to stay in the doorway.
    fn step_into_doorway(&mut self, opening: Opening, rng: &mut fastrand::Rng) {
        let Opening { area, pos, .. } = opening;
        let here = self.party.get(self.active).map(|m| m.mob.destination());
        let nearest = opening
            .entry()
            .door_cells()
            .into_iter()
            .map(|(col, row)| Location {
                area,
                pos,
                col,
                row,
            })
            .filter(|&at| self.house.is_standable(at))
            .min_by_key(|at| {
                here.map_or(0, |here| {
                    here.col.abs_diff(at.col) + here.row.abs_diff(at.row)
                })
            });
        match nearest {
            Some(target) => self.send(self.active, target),
            None => self.send_active(area, pos, rng),
        }
    }

    /// Whether a room has a symbol on it, so that a card is drawn on discovering it.
    pub fn room_has_card(&self, room: &str) -> bool {
        self.room_cards.get(room).is_some_and(Option::is_some)
    }

    /// Draws what the room has for the member who has just got into it: an event, an item
    /// or an omen card, or nothing for a room without a symbol, which is said.
    pub(super) fn discover(&mut self, member: usize, area: Area, pos: Pos) {
        let room = self.room_name(area, pos);
        match self.room_cards.get(&room).copied().flatten() {
            Some(kind) => self.queue.push_back(Source::Draw {
                kind,
                member,
                room: Some(room),
            }),
            None => self.events.push(Event::NothingDrawn { room }),
        }
    }

    /// Draws the card put off for the room the member is in, if one was. `false` if not.
    pub fn draw_pending(&mut self, member: usize) -> bool {
        let Some(at) = self.room_of(member) else {
            return false;
        };
        let Some(place) = self.undrawn_rooms.iter().position(|&room| room == at) else {
            return false;
        };
        self.undrawn_rooms.remove(place);
        self.discover(member, at.0, at.1);
        true
    }

    /// Sends the active character to a random cell of a room, to arrive at `arrive`.
    pub(super) fn go_active(
        &mut self,
        area: Area,
        pos: Pos,
        arrive: Option<(Area, Pos)>,
        rng: &mut fastrand::Rng,
    ) {
        match self.cell_in(self.active, area, pos, rng) {
            Some(target) => self.walk_active(target, arrive, rng),
            None => tracing::warn!(?area, ?pos, "nowhere to stand in the room"),
        }
    }
}
