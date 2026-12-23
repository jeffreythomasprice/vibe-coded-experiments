//! Walking to a room when rooms along the way have rules for those who leave them. The
//! character walks to the last cell of each such room and stops, its rules are
//! resolved, and if they do not say to stop moving they walk on.

use std::collections::VecDeque;

use data::{Area, Trigger};
use house::{Location, Pos, Step};
use rooms::Side;

use super::Map;
use super::flow::Source;

/// A room to stop at on the way, at the last cell inside it.
#[derive(Debug, Clone)]
pub(crate) struct Checkpoint {
    room: (Area, Pos),
    cell: Location,
    /// The side it is left by, if it is walked out of.
    side: Option<Side>,
    /// The side it was entered by, if walked into.
    entered: Option<Side>,
}

/// A walk of the active character that is still to be finished.
#[derive(Debug, Clone)]
pub(crate) struct Walk {
    target: Location,
    /// The room whose arrival rules are set off on getting there.
    arrive: Option<(Area, Pos)>,
    checkpoints: VecDeque<Checkpoint>,
    /// The rules of the first checkpoint have been queued.
    waiting: bool,
    /// The side the last room is entered by.
    entered: Option<Side>,
}

/// The side of a room that leads to the room at `to`, if they are neighbours.
fn side_towards(from: Pos, to: Pos) -> Option<Side> {
    Side::ALL
        .into_iter()
        .find(|side| from.neighbor(*side) == to)
}

impl Map {
    /// Whether a rule of this kind of leaving is for someone who entered by `entered`
    /// and is leaving by `side`.
    fn leaves_by(trigger: Option<Trigger>, side: Option<Side>, entered: Option<Side>) -> bool {
        match trigger {
            Some(Trigger::Exit) => true,
            Some(Trigger::Cross) => side.is_some() && entered.is_some() && side != entered,
            _ => false,
        }
    }

    /// The rules of the room at `at` for someone leaving by `side`, having come in by
    /// `entered`, as cards for `member`. Those that are used up are taken.
    pub(super) fn leaving_sources(
        &mut self,
        at: (Area, Pos),
        side: Option<Side>,
        entered: Option<Side>,
        member: usize,
    ) -> Vec<Source> {
        self.sources_at(at, member, |trigger| {
            Self::leaves_by(trigger, side, entered)
        })
    }

    /// Whether the room has any rule for someone leaving it this way.
    fn has_leaving_rules(
        &self,
        at: (Area, Pos),
        side: Option<Side>,
        entered: Option<Side>,
        member: usize,
    ) -> bool {
        self.fixtures.get(&at).is_some_and(|fixtures| {
            fixtures.iter().any(|fixture| {
                Self::leaves_by(fixture.rule.trigger, side, entered)
                    && self.in_force(fixture, member)
            })
        })
    }

    /// Sends the active character to `target`, to arrive at the room `arrive`: at once if
    /// no room on the way has rules for those who leave it, or else stopping at them.
    pub(super) fn walk_active(
        &mut self,
        target: Location,
        arrive: Option<(Area, Pos)>,
        rng: &mut fastrand::Rng,
    ) {
        let active = self.active;
        let Some(member) = self.party.get(active) else {
            return;
        };
        let from = member.mob.destination();
        let mut entered = member.entered_by;
        let mut checkpoints = VecDeque::new();
        let path = self.house.path(from, target).unwrap_or_default();
        let mut at = from;
        for step in &path {
            let to = step.to();
            let room = (at.area, at.pos);
            if room != (to.area, to.pos) {
                let side = match step {
                    Step::Walk(_) if at.area == to.area => side_towards(at.pos, to.pos),
                    _ => None,
                };
                if self.has_leaving_rules(room, side, entered, active) {
                    checkpoints.push_back(Checkpoint {
                        room,
                        cell: at,
                        side,
                        entered,
                    });
                }
                entered = side.map(Side::opposite);
            }
            at = to;
        }
        if checkpoints.is_empty() {
            self.send(active, target);
            if let Some(member) = self.party.get_mut(active)
                && (from.area, from.pos) != (target.area, target.pos)
            {
                member.entered_by = entered;
            }
            if let Some((area, pos)) = arrive {
                self.arrive(active, area, pos);
            }
            return;
        }
        self.walk = Some(Walk {
            target,
            arrive,
            checkpoints,
            waiting: false,
            entered,
        });
        self.step_walk(rng);
    }

    /// Takes a walk to its next stop, once whatever it was waiting for is over. Call
    /// every frame.
    pub(super) fn step_walk(&mut self, rng: &mut fastrand::Rng) {
        let Some(mut walk) = self.walk.take() else {
            return;
        };
        let active = self.active;
        let here = self
            .party
            .get(active)
            .map(|member| member.mob.destination());
        let idle = self
            .party
            .get(active)
            .is_some_and(|member| member.mob.is_idle());
        let dead = self.party.get(active).is_none_or(|member| member.dead);
        if dead {
            return;
        }
        if self.card.is_some() || !self.queue.is_empty() {
            self.walk = Some(walk);
            return;
        }
        if walk.waiting {
            // What it was waiting for is over.
            walk.checkpoints.pop_front();
            walk.waiting = false;
        }
        if let Some(checkpoint) = walk.checkpoints.front().cloned() {
            if here == Some(checkpoint.cell) && idle {
                let sources = self.leaving_sources(
                    checkpoint.room,
                    checkpoint.side,
                    checkpoint.entered,
                    active,
                );
                if sources.is_empty() {
                    walk.checkpoints.pop_front();
                    self.walk = Some(walk);
                    // Straight on to the next one.
                    self.step_walk(rng);
                } else {
                    walk.waiting = true;
                    self.walk = Some(walk);
                    self.queue.extend(sources);
                    self.advance(rng);
                }
            } else {
                if idle {
                    self.send(active, checkpoint.cell);
                }
                self.walk = Some(walk);
            }
            return;
        }
        if here != Some(walk.target) || !idle {
            if idle {
                self.send(active, walk.target);
            }
            self.walk = Some(walk);
            return;
        }
        if let Some(member) = self.party.get_mut(active) {
            member.entered_by = walk.entered;
        }
        if let Some((area, pos)) = walk.arrive {
            self.arrive(active, area, pos);
        }
        self.advance(rng);
    }
}
