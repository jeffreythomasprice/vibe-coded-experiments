//! The house torn apart and put back together (haunt 32): every room that is neither a
//! starting one nor occupied goes back to the stack, and the occupied ones move next to
//! the starting rooms of their floors.

use data::Area;
use house::{Placement, Pos, Tile};

use super::{Event, Game};

/// A room being carried to its new place.
struct Carried {
    tile: Tile,
    /// Where it was.
    from: (Area, Pos),
    /// Where what belongs to it is kept in the meantime, out of the way of the rest.
    held: (Area, Pos),
    members: Vec<usize>,
}

impl Game {
    /// The starting rooms that are in the house.
    pub fn starting_rooms(&self) -> Vec<(Area, Pos)> {
        self.data
            .rooms
            .iter()
            .filter(|room| room.start.is_some())
            .filter_map(|room| self.house.find(&room.id))
            .collect()
    }

    /// Sends every room but the starting ones back to the stack, keeping those with
    /// somebody in them, which are put beside the starting rooms. Passages and stairs
    /// to rooms that leave are gone; what lay in them ends up in the Entrance Hall.
    pub fn scatter_house(&mut self, rng: &mut fastrand::Rng) {
        let start = self.starting_rooms();
        let placed: Vec<(Area, Pos)> = self
            .open_rooms()
            .into_iter()
            .map(|(_, area, pos)| (area, pos))
            .filter(|room| !start.contains(room))
            .collect();
        let occupants = |game: &Self, at| -> Vec<usize> {
            (0..game.party.len())
                .filter(|&each| !game.party[each].dead && game.room_of(each) == Some(at))
                .collect()
        };
        let mut carried = Vec::new();
        let mut leaving = Vec::new();
        for (number, &at) in (0..).zip(&placed) {
            let members = occupants(self, at);
            let haunted = self.monsters.iter().any(|each| each.at == at);
            let Some(tile) = self.house.lift(at.0, at.1) else {
                continue;
            };
            if members.is_empty() && !haunted {
                leaving.push((at, tile));
            } else {
                let held = (
                    at.0,
                    Pos {
                        x: 1000 + number,
                        y: 0,
                    },
                );
                self.shift_contents(at, held);
                carried.push(Carried {
                    tile,
                    from: at,
                    held,
                    members,
                });
            }
        }
        let hall = self.house.find("entrance_hall");
        for (at, tile) in leaving {
            self.fixtures.remove(&at);
            self.tokens.remove(&at);
            self.discoverers.remove(&at);
            self.closed.remove(&at);
            if let Some(hall) = hall {
                self.floors.move_room(&at, &hall);
            }
            let ends: Vec<_> = self
                .links
                .iter()
                .filter_map(|link| {
                    Some((link.other(at)?, super::Link::token(link.kind).to_owned()))
                })
                .collect();
            self.links.retain(|link| link.other(at).is_none());
            for (other, token) in ends {
                self.remove_token(other, &token);
            }
            self.house.return_tile(tile);
        }
        let mut changed = placed;
        for room in carried {
            changed.push(self.set_down(room, rng));
        }
        self.events.push(Event::RoomsChanged(changed));
        self.events.push(Event::MonstersChanged);
        self.refresh_reach();
    }

    /// Puts a carried room as near to the starting rooms of its floor as it will go.
    fn set_down(&mut self, room: Carried, rng: &mut fastrand::Rng) -> (Area, Pos) {
        let area = room.from.0;
        let anchors: Vec<Pos> = self
            .starting_rooms()
            .into_iter()
            .filter(|at| at.0 == area)
            .map(|at| at.1)
            .collect();
        let spot = self
            .house
            .spots_in(&room.tile, area)
            .into_iter()
            .min_by_key(|&(pos, _)| {
                let near = anchors.iter().map(|anchor| anchor.distance(pos)).min();
                (near, pos)
            });
        let to = spot.and_then(|(pos, turns)| {
            let placement = Placement { area, pos, turns };
            match self.house.place_in(&self.data, &room.tile, placement, rng) {
                Ok(changed) => {
                    self.made_again(&changed, rng);
                    Some((area, pos))
                }
                Err(error) => {
                    tracing::warn!(%error, "cannot put the room back");
                    None
                }
            }
        });
        let to = match to {
            Some(to) => to,
            None => {
                self.house.return_tile(room.tile);
                self.house.find("entrance_hall").unwrap_or(room.from)
            }
        };
        self.shift_contents(room.held, to);
        for member in room.members {
            if let Some(target) = self.cell_in(member, to.0, to.1, rng)
                && let Some(who) = self.party.get_mut(member)
            {
                who.mob.teleport(target);
                who.entered_by = None;
                who.part = None;
                self.events.push(Event::Moved(member));
            }
        }
        to
    }

    /// Moves what is kept by a room's place from one place to another.
    fn shift_contents(&mut self, from: (Area, Pos), to: (Area, Pos)) {
        if let Some(tokens) = self.tokens.remove(&from) {
            self.tokens.entry(to).or_default().extend(tokens);
        }
        if let Some(fixtures) = self.fixtures.remove(&from) {
            self.fixtures.entry(to).or_default().extend(fixtures);
        }
        if let Some(discoverer) = self.discoverers.remove(&from) {
            self.discoverers.insert(to, discoverer);
        }
        self.floors.move_room(&from, &to);
        for monster in self.monsters.iter_mut().filter(|each| each.at == from) {
            monster.at = to;
            monster.mob = None;
        }
        for link in &mut self.links {
            if link.a == from {
                link.a = to;
            }
            if link.b == from {
                link.b = to;
            }
        }
    }
}
