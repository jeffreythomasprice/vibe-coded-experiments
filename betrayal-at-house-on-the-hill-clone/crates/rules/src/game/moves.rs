//! People and rooms being moved about: to a room, down a floor, along with a room that
//! is moved, or out of a wall after one is made again.

use data::{Area, Destination, Trigger};
use house::{Location, Pos};

use super::{Event, Game, Origin};

impl Game {
    /// Moves the member at once, or walking, as the card has it.
    pub(super) fn move_member(&mut self, index: usize, to: Destination, rng: &mut fastrand::Rng) {
        let Some(here) = self.room_of(index) else {
            return;
        };
        let area = match to {
            Destination::Basement => Area::Basement,
            Destination::RandomRoom
            | Destination::Choose
            | Destination::AnyRoom
            | Destination::Below => here.0,
        };
        if !self.haunt_area_open(area) {
            return;
        }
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
            self.events.push(Event::Moved(index));
            self.arrive(index, area, pos);
        }
    }

    /// A random cell of a room for the member, one that nobody else is on or heading for
    /// if there is such a cell.
    pub fn cell_in(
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
    pub fn arrive(&mut self, index: usize, area: Area, pos: Pos) {
        if index == self.active {
            self.refresh_reach();
        }
        self.claim_companions(index, (area, pos));
        let cards = self.sources_at((area, pos), index, |trigger| {
            trigger == Some(Trigger::Enter)
        });
        self.queue.extend(cards);
        // An open Music Box in the room plays for whoever comes in.
        let music = self.mesmerize_sources(index);
        self.queue.extend(music);
    }

    /// Takes the member to the room with this id, if it is in the house.
    pub(super) fn move_to_room(&mut self, member: usize, room: &str, rng: &mut fastrand::Rng) {
        let Some((area, pos)) = self.house.find(room) else {
            return;
        };
        self.drop_into(member, area, pos, rng);
    }

    /// Puts the member in a random cell of the room at once.
    pub(super) fn drop_into(
        &mut self,
        member: usize,
        area: Area,
        pos: Pos,
        rng: &mut fastrand::Rng,
    ) {
        if !self.haunt_area_open(area) {
            return;
        }
        // Landing in the Vault, you arrive outside its locked door.
        let name = self.room_name(area, pos);
        let (area, pos) = if self.room_flag(&name, |room| room.lands_outside) {
            let outside = self
                .house
                .board(area)
                .and_then(|board| board.adjacent(pos, false).into_iter().next());
            outside.map_or((area, pos), |outside| (area, outside))
        } else {
            (area, pos)
        };
        if let Some(target) = self.cell_in(member, area, pos, rng)
            && let Some(who) = self.party.get_mut(member)
        {
            who.mob.teleport(target);
            who.entered_by = None;
            who.part = None;
            self.events.push(Event::Moved(member));
            if self.is_barrier(area, pos) {
                self.part_due = Some(member);
            }
            self.arrive(member, area, pos);
        }
    }

    /// The member has fallen into the new room just put down at `pos`.
    pub(super) fn landed(
        &mut self,
        member: usize,
        area: Area,
        pos: Pos,
        changed: &[(Area, Pos)],
        rng: &mut fastrand::Rng,
    ) {
        // The first to fall from the Collapsed Room marks where they came out.
        let marks = self.in_the_collapsed_room(member)
            && self.token_room(super::play::BELOW_COLLAPSED_ROOM).is_none();
        self.made_again(changed, rng);
        self.add_rules(area, pos);
        self.discoverers.insert((area, pos), member);
        if marks {
            self.place_token((area, pos), super::play::BELOW_COLLAPSED_ROOM);
        }
        // The room's symbol is drawn for before its text is read.
        self.discover(member, area, pos);
        self.drop_into(member, area, pos, rng);
        if member == self.active && self.room_has_card(&self.room_name(area, pos)) {
            self.moves_left = 0;
            self.lingering = true;
        }
    }

    /// Whether the member is in the Collapsed Room.
    pub(super) fn in_the_collapsed_room(&self, member: usize) -> bool {
        self.room_of(member)
            .is_some_and(|(area, pos)| self.room_name(area, pos) == "collapsed_room")
    }

    /// The room that has a token with this id, if one does.
    pub(super) fn token_room(&self, id: &str) -> Option<(Area, Pos)> {
        self.tokens
            .iter()
            .find(|(_, tokens)| tokens.iter().any(|token| token == id))
            .map(|(&at, _)| at)
    }

    /// Whether the room with this id has a flag set in the data.
    pub(super) fn room_flag(&self, room: &str, flag: impl Fn(&data::Room) -> bool) -> bool {
        self.data
            .rooms
            .iter()
            .any(|each| each.id == room && flag(each))
    }

    /// The id of the room at a place, or nothing.
    pub fn room_name(&self, area: Area, pos: Pos) -> String {
        self.house
            .board(area)
            .and_then(|board| board.room(pos))
            .map(|room| room.tile.room.clone())
            .unwrap_or_default()
    }

    /// Tells the screen that rooms were made again, and stands anyone in them where there
    /// is room.
    pub(super) fn made_again(&mut self, changed: &[(Area, Pos)], rng: &mut fastrand::Rng) {
        if !changed.is_empty() {
            self.events.push(Event::RoomsChanged(changed.to_vec()));
        }
        for &room in changed {
            self.resettle(room, rng);
        }
    }

    /// What entering a room costs beyond the one, from what has been left in it.
    pub fn extra_cost(&self, area: Area, pos: Pos) -> u32 {
        self.fixtures.get(&(area, pos)).map_or(0, |fixtures| {
            fixtures.iter().map(|fixture| fixture.rule.extra_cost).sum()
        })
    }

    /// What follows a room being moved from one place to another: what is in it goes
    /// with it, and so does everyone in it.
    pub(super) fn moved_room(
        &mut self,
        from: (Area, Pos),
        to: (Area, Pos),
        changed: &[(Area, Pos)],
        rng: &mut fastrand::Rng,
    ) {
        self.events.push(Event::RoomsChanged(vec![from, to]));
        for link in &mut self.links {
            if link.a == from {
                link.a = to;
            }
            if link.b == from {
                link.b = to;
            }
        }
        self.floors.move_room(&from, &to);
        // It takes whoever is in it along, monsters too.
        for monster in self.monsters.iter_mut().filter(|each| each.at == from) {
            monster.at = to;
            monster.mob = None;
        }
        self.events.push(Event::MonstersChanged);
        if let Some(tokens) = self.tokens.remove(&from) {
            self.tokens.entry(to).or_default().extend(tokens);
        }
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
                self.events.push(Event::MovedWith(index));
            }
        }
        self.made_again(changed, rng);
        self.refresh_reach();
    }

    /// Stands anyone left inside a wall or a thing, after a room has been made again.
    pub(super) fn resettle(&mut self, room: (Area, Pos), rng: &mut fastrand::Rng) {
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
