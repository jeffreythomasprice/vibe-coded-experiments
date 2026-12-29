//! The Dog's errand: once a turn it runs to an explored room up to six spaces away, by
//! doors and stairs, carries one item there or brings one back, and returns.

use data::{Area, Trigger};
use house::Pos;

use super::combat::{Attacking, Choice};
use super::{Event, Game};
use crate::piles::Act;

/// How far the Dog goes, in rooms.
const REACH: u32 = 6;

impl Game {
    /// The rooms the Dog of this member can run to: explored, within six spaces, and not
    /// by a one-way passage or through a room that wants a roll.
    pub fn dog_rooms(&self, member: usize) -> Vec<(Area, Pos)> {
        let Some(each) = self.party.get(member) else {
            return Vec::new();
        };
        let from = each.mob.destination();
        let start = (from.area, from.pos);
        let mut rooms: Vec<(u32, (Area, Pos))> = self
            .house
            .room_hops(from)
            .into_iter()
            .filter(|&(room, hops)| (1..=REACH).contains(&hops) && room != start)
            .filter(|&(room, _)| self.dog_can_reach(from, room))
            .map(|(room, hops)| (hops, room))
            .collect();
        rooms.sort_by_key(|&(hops, (area, pos))| (hops, area as u8, pos.x, pos.y));
        rooms.into_iter().map(|(_, room)| room).collect()
    }

    /// Whether the Dog's way to the room takes it through nothing it cannot pass.
    fn dog_can_reach(&self, from: house::Location, room: (Area, Pos)) -> bool {
        let Some(to) = self.house.standable_cells(room.0, room.1).next() else {
            return false;
        };
        let Some(path) = self.house.path(from, to) else {
            return false;
        };
        let mut here = (from.area, from.pos);
        for step in path {
            let cell = step.to();
            let next = (cell.area, cell.pos);
            if next == here {
                continue;
            }
            if self.one_way_between(here, next) || self.wants_a_roll(next) {
                return false;
            }
            here = next;
        }
        true
    }

    /// Whether a one-way link, such as the Coal Chute, is the way from one room to the other.
    fn one_way_between(&self, from: (Area, Pos), to: (Area, Pos)) -> bool {
        self.house.links().iter().any(|link| {
            link.one_way
                && self.house.find(&link.from) == Some(from)
                && self.house.find(&link.to) == Some(to)
        })
    }

    /// Whether getting into the room takes a roll: a barrier, or a printed check on entry.
    fn wants_a_roll(&self, at: (Area, Pos)) -> bool {
        let name = self.room_name(at.0, at.1);
        self.room_flag(&name, |room| {
            room.barrier.is_some()
                || room.rules.iter().any(|rule| {
                    rule.check.is_some()
                        && matches!(
                            rule.trigger,
                            Some(Trigger::Enter | Trigger::Cross | Trigger::Exit)
                        )
                })
        })
    }

    /// The printed name of the room at a place.
    pub fn room_title(&self, area: Area, pos: Pos) -> String {
        let id = self.room_name(area, pos);
        self.data
            .rooms
            .iter()
            .find(|room| room.id == id)
            .map_or(id, |room| room.name.clone())
    }

    /// Asks the active character where the Dog is to go.
    pub(super) fn start_errand(&mut self, member: usize) {
        if member != self.active {
            return;
        }
        let rooms = self.dog_rooms(member);
        if rooms.is_empty() {
            self.emit(Event::Notice(
                "The Dog has nowhere it can run to".to_owned(),
            ));
            return;
        }
        let mut options: Vec<(Choice, String)> = rooms
            .into_iter()
            .map(|(area, pos)| {
                let name = self.room_title(area, pos);
                (Choice::ErrandRoom(area, pos), name)
            })
            .collect();
        options.push((Choice::Cancel, "Stay".to_owned()));
        let mut prompt = Attacking::blank();
        prompt.ask("Where does the Dog run?", options);
        self.attacking = Some(prompt);
    }

    /// An answer to the Dog's errand.
    pub(super) fn errand_choose(&mut self, mut next: Attacking, choice: Choice) {
        let owner = self.active;
        match choice {
            Choice::ErrandRoom(area, pos) => {
                let mut options: Vec<(Choice, String)> = Vec::new();
                if let Some(each) = self.party.get(owner) {
                    for item in each.inventory.items() {
                        if item.droppable && !item.companion {
                            options.push((
                                Choice::ErrandLeave(item.serial()),
                                format!("Leave the {}", item.name),
                            ));
                        }
                    }
                }
                for (place, item) in self.floors.pile(&(area, pos)).iter().enumerate() {
                    if !item.companion {
                        options.push((
                            Choice::ErrandFetch(place),
                            format!("Bring back the {}", item.name),
                        ));
                    }
                }
                options.push((Choice::ErrandNothing, "Just run and return".to_owned()));
                next.errand = Some((area, pos));
                let there = self.room_title(area, pos);
                next.ask(
                    &format!("The Dog is at the {there}. It can carry:"),
                    options,
                );
                self.attacking = Some(next);
            }
            Choice::ErrandLeave(serial) => {
                let Some(at) = next.errand else {
                    return;
                };
                self.attacking = None;
                if let Some(each) = self.party.get_mut(owner)
                    && let Some(item) = each.inventory.lose(serial, &mut each.stats)
                {
                    let name = item.name.clone();
                    self.floors.drop_items(&at, [item]);
                    self.ledger.record(Act::Drop, &[serial]);
                    self.emit(Event::Notice(format!("The Dog leaves the {name} there")));
                    self.emit(Event::MonstersChanged);
                }
                self.refresh_reach();
            }
            Choice::ErrandFetch(place) => {
                let Some(at) = next.errand else {
                    return;
                };
                self.attacking = None;
                let taken = self.floors.pick_up(&at, &[place]);
                let mut brought = Vec::new();
                if let Some(each) = self.party.get_mut(owner) {
                    for item in taken {
                        brought.push(item.name.clone());
                        each.inventory.add(item, &mut each.stats);
                    }
                }
                for name in brought {
                    self.emit(Event::Notice(format!("The Dog brings back the {name}")));
                }
                self.emit(Event::MonstersChanged);
                self.refresh_reach();
            }
            _ => {
                self.attacking = None;
            }
        }
    }
}
