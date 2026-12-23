//! The rules printed on rooms, which are fixtures that come with the room: they are set
//! off by entering, leaving or crossing it, by ending a turn in it, or by someone in it
//! who asks.

use cards::fixture_face;
use data::{Area, Fixture, Limit, Trigger};
use house::Pos;

use super::Map;
use super::flow::{Lasting, Origin, Source};

impl Map {
    /// Gives every room already down its printed rules.
    pub(super) fn add_all_rules(&mut self) {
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
    pub(super) fn add_rules(&mut self, area: Area, pos: Pos) {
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
        let rules = room.rules.clone();
        for rule in rules {
            self.next_id += 1;
            let lasting = Lasting {
                id: self.next_id,
                name: name.clone(),
                text: text.clone(),
                icon: None,
                printed: true,
                rule,
            };
            self.fixtures.entry((area, pos)).or_default().push(lasting);
        }
    }

    /// Whether a rule of a room works for `member` now: the room it needs is there, and
    /// they have not already used it up.
    pub(super) fn in_force(&self, fixture: &Lasting<Fixture>, member: usize) -> bool {
        let needed = fixture.rule.requires.as_deref();
        needed.is_none_or(|room| self.house.find(room).is_some())
            && !(fixture.rule.limit == Some(Limit::OncePerCharacter)
                && self.spent.contains(&(fixture.id, member)))
    }

    /// The fixtures of the room at `at` whose trigger `wanted` accepts and that work for
    /// `member`, as cards for them. Those that can only be had once are used up.
    pub(super) fn sources_at(
        &mut self,
        at: (Area, Pos),
        member: usize,
        wanted: impl Fn(Option<Trigger>) -> bool,
    ) -> Vec<Source> {
        let Some(fixtures) = self.fixtures.get(&at) else {
            return Vec::new();
        };
        let chosen: Vec<&Lasting<Fixture>> = fixtures
            .iter()
            .filter(|fixture| wanted(fixture.rule.trigger) && self.in_force(fixture, member))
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
        sources.into_iter().map(|(_, _, source)| source).collect()
    }

    /// What the active character's room does to them as their turn ends.
    pub(super) fn end_turn_sources(&mut self) -> Vec<Source> {
        let member = self.active;
        let alive = self.party.get(member).is_some_and(|member| !member.dead);
        match self.room_of(member).filter(|_| alive) {
            Some(at) => self.sources_at(at, member, |trigger| trigger == Some(Trigger::EndTurn)),
            None => Vec::new(),
        }
    }
}
