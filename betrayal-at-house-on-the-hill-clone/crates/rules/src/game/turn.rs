//! Whose turn it is and how it goes on: speed, the end of a turn and what ends the
//! moving.

use cards::{condition_face, upkeep_face};
use data::{Hindrance, Trigger, Who};

use super::{Event, Game, Origin, Reveal, Source};

/// Where passing the turn has got to.
#[derive(Debug, Clone, Copy, serde::Deserialize, serde::Serialize)]
pub(crate) enum Passing {
    /// The turn's end is done, and the next has not begun.
    Turn,
    /// The monsters are to move, and then this seat takes its turn.
    Monsters(usize),
}

impl Game {
    /// Opens waiting cards, and when there are none, moves the turn on as far as it
    /// should go.
    pub fn advance(&mut self, rng: &mut fastrand::Rng) {
        loop {
            self.advance_turns(rng);
            self.haunt_watch(rng);
            // What the haunt made of what it saw may have cards and questions to show.
            let waiting = !self.queue.is_empty() || !self.asks.is_empty();
            if !waiting || self.card.is_some() || self.attacking.is_some() || self.is_over() {
                break;
            }
        }
    }

    fn advance_turns(&mut self, rng: &mut fastrand::Rng) {
        while self.card.is_none() && !self.is_over() && self.due.is_none() {
            // While the monsters are moved, what comes of it is shown, but no turn goes on.
            let waiting = self.phase.is_some();
            if let Some(source) = self.queue.pop_front() {
                self.open(source, rng);
            } else if self.phase.as_ref().is_some_and(|phase| phase.has_resume()) {
                self.resume_monster(rng);
            } else if let Some(area) = self.rearrange_due.take() {
                self.start_rearranging(area);
            } else if let Some(member) = self.part_due.take() {
                self.start_part_choice(member);
            } else if let Some(member) = self.errand_due.take() {
                self.start_errand(member);
            } else if let Some((op, stack, count)) = self.stack_due.take() {
                self.start_stack(op, stack, count);
            } else if let Some((foe, stat, weapon, faces)) = self.strike_due.take() {
                // The roll for the attack was made on a card that is put away now: its
                // dice are the attacker's.
                self.prerolled = Some(faces);
                self.make_attack(foe, stat, weapon, false, rng);
                if self.pending_attack.is_none() {
                    self.prerolled = None;
                }
            } else if let Some((foe, stat, weapon)) = self.pending_attack.take() {
                // The weapon has made its own check: the attack goes ahead unless it was
                // barred by what came of it.
                if !self.attack_barred {
                    self.make_attack(foe, stat, weapon, true, rng);
                }
            } else if self.attacking.is_none() && !self.asks.is_empty() {
                self.open_ask();
            } else if self.attacking.is_none()
                && let Some(passing) = self.passing.take()
            {
                self.go_on_passing(passing, rng);
            } else if self.grant_due && !waiting {
                self.grant_moves();
            } else if !waiting
                && self.passing.is_none()
                && (self.turn_over || self.lingering && !self.can_act_still())
                && self.attacking.is_none()
                && !self.everyone_dead()
                && self.reveal.is_none()
                && self.walk.is_none()
            {
                // A card put off until the moving ended is drawn now.
                if self.draw_pending(self.active) {
                    continue;
                }
                // What the room does to those who end their turn in it comes first.
                if !std::mem::replace(&mut self.end_rules_done, true) {
                    let sources = self.end_turn_sources();
                    if !sources.is_empty() {
                        self.queue.extend(sources);
                        continue;
                    }
                }
                // A room that nobody may end a turn in sends them on.
                if let Some((area, pos)) = self.room_of(self.active)
                    && self.room_flag(&self.room_name(area, pos), |room| room.no_end_turn)
                    && !std::mem::replace(&mut self.pushed_on, true)
                {
                    let active = self.active;
                    self.drop_adjacent(active, area, pos, rng);
                }
                // An omen drawn this turn is followed by the haunt roll, which the turn
                // waits on.
                if self.revealed_omen.is_some() {
                    self.open_haunt_roll(rng);
                    continue;
                }
                self.next_turn(rng);
            } else if !waiting && self.must_attack && self.attacking.is_none() && self.can_attack()
            {
                // Some cards leave no choice but to attack.
                self.must_attack = false;
                self.begin_attack();
                if let Some(attacking) = &mut self.attacking {
                    attacking.forced();
                }
                break;
            } else {
                break;
            }
        }
    }

    /// The monsters have their turn. `false` if it waits on the traitor, and `seat` takes
    /// the next turn once they are done.
    fn move_the_monsters(&mut self, seat: usize, rng: &mut fastrand::Rng) -> bool {
        if self.start_monster_phase(seat, rng) {
            return false;
        }
        self.end_monster_turn();
        self.round_ended(rng);
        true
    }

    /// Goes on passing the turn once a haunt's questions on the way are answered.
    fn go_on_passing(&mut self, passing: Passing, rng: &mut fastrand::Rng) {
        match passing {
            Passing::Turn => self.pass_turn(rng),
            Passing::Monsters(seat) => {
                if self.move_the_monsters(seat, rng) {
                    self.hand_over(seat, rng);
                }
            }
        }
    }

    /// Passes the turn to the next who is alive.
    pub(super) fn next_turn(&mut self, rng: &mut fastrand::Rng) {
        self.haunt_turn_end(rng);
        if self.is_over() {
            return;
        }
        // What the haunt asks, or has rolled for, as a turn ends is done before the next
        // begins.
        if self.asks.is_empty() && self.queue.is_empty() {
            self.pass_turn(rng);
        } else {
            self.passing = Some(Passing::Turn);
        }
    }

    fn pass_turn(&mut self, rng: &mut fastrand::Rng) {
        self.cure_conditions(true);
        self.turns = 0;
        self.attacking = None;
        let count = self.party.len();
        let next = if let Some(seat) = self.extra_turn.take() {
            self.restart_order = None;
            Some(seat)
        } else if self.haunt_started() {
            let first = self.restart_order == Some(self.active);
            let Some((seat, round_over)) = self.next_in_haunt() else {
                return;
            };
            if !first {
                for dead in self.dead_before(seat) {
                    self.haunt_dead_turn(dead, rng);
                }
                if self.is_over() {
                    return;
                }
            }
            if round_over {
                self.haunt_monster_phase(rng);
                if !self.asks.is_empty() || !self.queue.is_empty() {
                    self.passing = Some(Passing::Monsters(seat));
                    return;
                }
                if !self.move_the_monsters(seat, rng) {
                    return;
                }
            }
            Some(seat)
        } else {
            (1..=count)
                .map(|step| (self.active + step) % count)
                .find(|&index| self.party.get(index).is_some_and(|member| !member.dead))
        };
        if let Some(next) = next {
            self.hand_over(next, rng);
        }
    }

    /// Gives the turn to this seat, or to whoever is next if they have died since.
    pub(super) fn hand_over(&mut self, seat: usize, rng: &mut fastrand::Rng) {
        if self.is_over() {
            return;
        }
        let count = self.party.len();
        let next = (0..count)
            .map(|step| (seat + step) % count)
            .find(|&index| !self.party[index].dead);
        if let Some(next) = next {
            self.active = next;
            tracing::info!(name = %self.party[next].name, "turn begins");
            self.emit(Event::TurnStarted(next));
        }
        self.turn_over = false;
        self.lingering = false;
        self.begin_turn();
        self.haunt_turn_start(rng);
    }

    /// Readies the active character: what they hold can be used again, and whatever is on
    /// them is checked before they are given their speed.
    pub fn begin_turn(&mut self) {
        self.used_fixtures.clear();
        self.attempts.new_turn();
        self.ledger.new_turn();
        self.attacked = false;
        self.stepped = false;
        self.attack_barred = false;
        self.pending_attack = None;
        self.must_attack = false;
        self.pushed_on = false;
        self.drew_card = false;
        self.attacking = None;
        self.end_rules_done = false;
        self.undrawn_rooms.clear();
        self.moves_left = 0;
        self.grant_due = true;
        let active = self.active;
        self.cure_conditions(false);
        if let Some(member) = self.party.get_mut(active) {
            member.inventory.new_turn();
            // After too many failed tries, whatever others can free someone from lets go.
            member.conditions.retain_mut(|condition| {
                let Some(freeing) = &condition.rule.freeable_by_others else {
                    return true;
                };
                if condition.attempts >= freeing.max_attempts {
                    return false;
                }
                condition.attempts += 1;
                true
            });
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
        // And an open Music Box in the room plays for whoever starts a turn there.
        let music = self.mesmerize_sources(active);
        self.queue.extend(music);
        self.refresh_reach();
    }

    /// Lets go of what the active character has done what it takes to be rid of: holding an
    /// item, and at the end of their turn being in a room or with another explorer.
    fn cure_conditions(&mut self, turn_ends: bool) {
        let active = self.active;
        let here = self.room_of(active);
        let room = here.map(|(area, pos)| self.room_name(area, pos));
        let company = (0..self.party.len()).any(|other| {
            other != active
                && self.party.get(other).is_some_and(|other| !other.dead)
                && self.room_of(other) == here
        });
        let Some(member) = self.party.get_mut(active) else {
            return;
        };
        let held: Vec<String> = member.inventory.ids().map(str::to_owned).collect();
        member.conditions.retain(|condition| {
            let Some(cure) = &condition.rule.cured_by else {
                return true;
            };
            let by_item = cure
                .holds_item
                .as_ref()
                .is_some_and(|item| held.contains(item));
            let by_room = turn_ends && room.as_ref().is_some_and(|room| cure.rooms.contains(room));
            let by_company = turn_ends && cure.ends_turn_with_explorer && company;
            !(by_item || by_room || by_company)
        });
    }

    /// Gives whoever's turn it is their speed to move with, less what hinders them.
    pub(super) fn grant_moves(&mut self) {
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
        if hindered(Hindrance::OneRoom) {
            speed = speed.min(1);
        }
        let stuck = hindered(Hindrance::Stuck);
        let extra = member.inventory.extra_moves();
        let effects = self.effects_of(self.active);
        let mut speed = effects.speed.unwrap_or(speed) + extra;
        let lost = effects.speed_less + self.burden(self.active);
        if lost > 0 && speed > 0 {
            speed = speed.saturating_sub(lost).max(1);
        }
        let speed = self.haunt_speed(self.active, speed);
        // Anything already gained this turn is kept.
        if !stuck && !effects.no_move {
            self.moves_left += speed;
        }
        self.refresh_reach();
    }

    /// Ends the turn as soon as nothing is left to deal with.
    pub fn end_turn(&mut self, rng: &mut fastrand::Rng) {
        if self.idle() {
            self.turn_over = true;
            self.advance(rng);
        }
    }

    /// Those a face drawn by `member` is for: them first, then the others it reaches.
    pub(super) fn reached_by(&self, who: Who, member: usize, rooms: &[String]) -> Vec<usize> {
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
                    Who::Basement => there.is_some_and(|at| at.0 == data::Area::Basement),
                    Who::Exposed => there.is_some_and(|(area, pos)| {
                        rooms.contains(&self.room_name(area, pos))
                            || self
                                .house
                                .board(area)
                                .is_some_and(|board| board.is_exposed(pos))
                    }),
                };
                alive && reached
            })
            .collect()
    }

    /// Uses up the rest of the active character's moving this turn, and any walk.
    pub(super) fn stop_moving(&mut self) {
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

    /// Whether the active character has something left to do once they can no longer move:
    /// a fixture to use, an attack to make, an item to set off.
    pub(super) fn can_act_still(&self) -> bool {
        self.can_use_here()
            || self.attacking.is_some()
            || (self.haunt_started() && !self.attacked && !self.foes().is_empty())
            || self.party.get(self.active).is_some_and(|member| {
                member
                    .inventory
                    .items()
                    .iter()
                    .any(|item| item.use_ != data::ItemUse::Passive && self.can_use(item))
            })
    }

    /// Whether the active character is in a room with something to use that they have not.
    pub(super) fn can_use_here(&self) -> bool {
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
}
