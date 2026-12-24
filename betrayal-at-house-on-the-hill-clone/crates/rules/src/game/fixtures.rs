//! The rules printed on rooms, which are fixtures that come with the room: they are set
//! off by entering, leaving or crossing it, by ending a turn in it, or by someone in it
//! who asks.

use cards::fixture_face;
use data::{Area, Effect, Fixture, Limit, Outcome, Stat, Trigger};
use house::Pos;

use super::{Event, Game, Lasting, Origin, Source};

/// The roll to cross a barrier room, as a rule: pass, or stop moving.
pub(super) fn barrier_rule(check: Stat, at_least: u32) -> Fixture {
    Fixture {
        trigger: Some(Trigger::Cross),
        check: Some(check),
        outcomes: vec![
            Outcome {
                at_least,
                effects: Vec::new(),
                text: None,
            },
            Outcome {
                at_least: 0,
                effects: vec![Effect::StopMoving],
                text: None,
            },
        ],
        effects: Vec::new(),
        extra_cost: 0,
        roll: None,
        limit: None,
        requires: None,
        prompt: None,
        harmful: false,
        beneficial: false,
    }
}

impl Game {
    /// Gives every room already down its printed rules.
    pub fn add_all_rules(&mut self) {
        let placed: Vec<(Area, Pos)> = self
            .house
            .boards()
            .iter()
            .flat_map(|board| board.rooms().map(|(pos, _)| (board.area(), pos)))
            .collect();
        for (area, pos) in placed {
            self.add_rules(area, pos);
        }
    }

    /// Gives a room that has just come into play its printed rules.
    pub fn add_rules(&mut self, area: Area, pos: Pos) {
        let Some(placed) = self.house.board(area).and_then(|board| board.room(pos)) else {
            return;
        };
        let Some(room) = self
            .data
            .rooms
            .iter()
            .find(|room| room.id == placed.tile.room)
        else {
            return;
        };
        let (name, text) = (room.name.clone(), room.text.clone().unwrap_or_default());
        let mut rules = room.rules.clone();
        // A barrier room's crossing roll is a rule of leaving it by another side.
        if let Some(barrier) = &room.barrier {
            rules.push(barrier_rule(barrier.check, barrier.at_least));
        }
        for rule in rules {
            self.next_id += 1;
            let lasting = Lasting {
                id: self.next_id,
                name: name.clone(),
                text: text.clone(),
                icon: None,
                printed: true,
                token: None,
                attempts: 0,
                rule,
            };
            self.fixtures.entry((area, pos)).or_default().push(lasting);
        }
    }

    /// Whether a rule of a room works for `member` now: the room it needs is there, and
    /// they have not already used it up.
    pub fn in_force(&self, fixture: &Lasting<Fixture>, member: usize) -> bool {
        let needed = fixture.rule.requires.as_deref();
        let rides = fixture.rule.outcomes.iter().any(|outcome| {
            outcome
                .effects
                .iter()
                .any(|effect| matches!(effect, Effect::MoveRoom { .. }))
        });
        let ignored = fixture.printed && {
            let holds = |each: &Lasting<Fixture>| each.id == fixture.id;
            self.fixtures
                .iter()
                .find(|(_, here)| here.iter().any(holds))
                .is_some_and(|(&(area, pos), _)| {
                    self.haunt_ignores_room(member, &self.room_name(area, pos))
                })
        };
        !ignored
            && needed.is_none_or(|room| self.house.find(room).is_some())
            && !(rides && (self.effects_of(member).no_elevator || !self.haunt_elevator_works()))
            && !(fixture.rule.limit == Some(Limit::OncePerCharacter)
                && self.spent.contains(&(fixture.id, member)))
    }

    /// The fixtures of the room at `at` whose trigger `wanted` accepts and that work for
    /// `member`, as cards for them. Those that can only be had once are used up.
    pub fn sources_at(
        &mut self,
        at: (Area, Pos),
        member: usize,
        wanted: impl Fn(Option<Trigger>) -> bool,
    ) -> Vec<Source> {
        let Some(fixtures) = self.fixtures.get(&at) else {
            return Vec::new();
        };
        // Those who are immune to a room (the Medallion) are not touched by what it does.
        let immune = self
            .party
            .get(member)
            .is_some_and(|member| member.inventory.immune_in(&self.room_name(at.0, at.1)));
        let room = self.room_name(at.0, at.1);
        let only_first = self
            .data
            .rooms
            .iter()
            .any(|each| each.id == room && each.first_discoverer_only);
        let discoverer = self.discoverers.get(&at).copied();
        let crossing = crate::movement::crossing_key(&room);
        let chosen: Vec<&Lasting<Fixture>> = fixtures
            .iter()
            .filter(|fixture| {
                let barrier = fixture.printed
                    && fixture.rule.trigger == Some(Trigger::Cross)
                    && fixture.rule.check.is_some();
                // A crossing is attempted once a turn; after that the way is clear.
                let tried = barrier && self.attempts.made(&crossing);
                // Only the one who discovered the room is rolled for.
                let not_first = only_first
                    && fixture.printed
                    && fixture.rule.trigger == Some(Trigger::Enter)
                    && discoverer.is_some_and(|first| first != member);
                !(immune && fixture.printed)
                    && !tried
                    && !not_first
                    && !self.ignores(member, fixture.rule.harmful, fixture.printed)
                    && wanted(fixture.rule.trigger)
                    && self.in_force(fixture, member)
            })
            .collect();
        let sources: Vec<(u32, bool, Source)> = chosen
            .into_iter()
            .map(|fixture| {
                let face = fixture_face(&fixture.name, &fixture.text, &fixture.rule);
                let once = fixture.rule.limit == Some(Limit::OncePerCharacter);
                let source = Source::Face {
                    face: Box::new(face),
                    member,
                    origin: Origin::Fixture { at, id: fixture.id },
                };
                (fixture.id, once, source)
            })
            .collect();
        for &(id, once, _) in &sources {
            if once {
                self.spent.insert((id, member));
            }
        }
        if !sources.is_empty()
            && self.fixtures.get(&at).is_some_and(|all| {
                all.iter().any(|fixture| {
                    fixture.printed
                        && fixture.rule.trigger == Some(Trigger::Cross)
                        && fixture.rule.check.is_some()
                        && sources.iter().any(|(id, _, _)| *id == fixture.id)
                })
            })
        {
            self.attempts.attempt(&crossing);
        }
        sources.into_iter().map(|(_, _, source)| source).collect()
    }

    /// What the active character's room does to them as their turn ends.
    pub fn end_turn_sources(&mut self) -> Vec<Source> {
        let member = self.active;
        let alive = self.party.get(member).is_some_and(|member| !member.dead);
        match self.room_of(member).filter(|_| alive) {
            Some(at) => self.sources_at(at, member, |trigger| trigger == Some(Trigger::EndTurn)),
            None => Vec::new(),
        }
    }

    /// The fixtures of the active character's room that they can use now, in the order
    /// their buttons go in.
    pub fn usable_fixtures(&self) -> Vec<&Lasting<Fixture>> {
        if !self.idle() || self.everyone_dead() || self.prevented_from_acting(self.active) {
            return Vec::new();
        }
        let Some(fixtures) = self
            .room_of(self.active)
            .and_then(|at| self.fixtures.get(&at))
        else {
            return Vec::new();
        };
        fixtures
            .iter()
            .filter(|fixture| fixture.rule.trigger == Some(Trigger::Use))
            .filter(|fixture| !self.used_fixtures.contains(&fixture.id))
            .filter(|fixture| self.in_force(fixture, self.active))
            .collect()
    }

    /// Whether the fixture was already used this turn.
    pub fn used_this_turn(&self, id: u32) -> bool {
        self.used_fixtures.contains(&id)
    }

    /// Sets off a fixture of the active character's room that they can use.
    pub fn use_fixture(&mut self, id: u32, rng: &mut fastrand::Rng) {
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
        if !self.in_force(fixture, self.active) || self.prevented_from_acting(self.active) {
            return;
        }
        // A roll to do something in the room is the turn's one task roll.
        let rolls = fixture.rule.check.is_some() || fixture.rule.roll.is_some();
        if rolls && self.attempts.made(super::help::TASK) {
            self.events.push(Event::Notice(
                "Only one task roll can be attempted in a turn.".to_owned(),
            ));
            return;
        }
        if rolls {
            self.attempts.attempt(super::help::TASK);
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
}
