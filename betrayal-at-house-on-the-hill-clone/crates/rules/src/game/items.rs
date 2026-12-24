//! Items changing hands: given to someone in the room, dropped into a pile, picked up
//! again, and the companions that go with whoever holds them.

use cards::Item;
use house::Pos;

use super::{Event, Game};
use crate::piles::{self, Act, Handling};

/// Why an item could not change hands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error(transparent)]
    Piles(#[from] piles::Refused),
    #[error("nobody there to give it to")]
    NobodyThere,
    #[error("nothing like that to handle")]
    NoSuchItem,
    #[error("only on your own turn")]
    NotYourTurn,
    #[error("they can have no more of those")]
    Barred,
}

impl Game {
    fn handling_of(item: &Item) -> Handling {
        Handling {
            tradable: item.tradable,
            droppable: item.droppable,
            stealable: item.stealable,
        }
    }

    /// The explorers in the active character's room, whom an item can be given to.
    pub fn people_here(&self) -> Vec<usize> {
        let here = self.room_of(self.active);
        (0..self.party.len())
            .filter(|&other| other != self.active && !self.party[other].dead)
            .filter(|&other| self.room_of(other) == here)
            .filter(|&other| self.can_interact(self.active, other))
            .collect()
    }

    /// Whether the active character may give this item away now.
    pub fn can_give(&self, serial: u32) -> Result<(), Refused> {
        let item = self
            .party
            .get(self.active)
            .and_then(|member| member.inventory.get(serial))
            .ok_or(Refused::NoSuchItem)?;
        let effects = self.effects_of(self.active);
        if self.prevented_from_acting(self.active) || effects.no_items || effects.no_give {
            return Err(Refused::NotYourTurn);
        }
        piles::permits(Self::handling_of(item), Act::Trade)?;
        self.ledger.allows(Act::Trade, &[serial])?;
        if self.people_here().is_empty() {
            return Err(Refused::NobodyThere);
        }
        Ok(())
    }

    /// Gives an item of the active character's to another explorer in the room, once a
    /// turn. A companion goes with it, and a bonus is the new holder's.
    pub fn give_item(&mut self, serial: u32, to: usize) -> Result<(), Refused> {
        self.can_give(serial)?;
        if !self.people_here().contains(&to) {
            return Err(Refused::NobodyThere);
        }
        let from = self.active;
        let barred = self
            .party
            .get(from)
            .and_then(|member| member.inventory.get(serial))
            .is_some_and(|item| !self.haunt_may_take(to, &item.id));
        if barred {
            return Err(Refused::Barred);
        }
        let Some(item) = self
            .party
            .get_mut(from)
            .and_then(|member| member.inventory.remove(serial, &mut member.stats))
        else {
            return Err(Refused::NoSuchItem);
        };
        let name = item.name.clone();
        let new_serial = item.serial();
        if let Some(member) = self.party.get_mut(to) {
            member.inventory.add(item, &mut member.stats);
        }
        self.ledger.record(Act::Trade, &[serial, new_serial]);
        self.events.push(Event::Notice(format!(
            "{} gave the {name} to {}",
            self.party[from].name, self.party[to].name
        )));
        self.refresh_reach();
        self.bury();
        Ok(())
    }

    /// The items lying in the active character's room.
    pub fn pile_here(&self) -> &[Item] {
        self.room_of(self.active)
            .map_or(&[], |at| self.floors.pile(&at))
    }

    /// The items lying in a room.
    pub fn pile_at(&self, area: data::Area, pos: Pos) -> &[Item] {
        self.floors.pile(&(area, pos))
    }

    /// Drops an item of the active character's into a pile in their room.
    pub fn drop_item(&mut self, serial: u32) -> Result<(), Refused> {
        let at = self.room_of(self.active).ok_or(Refused::NoSuchItem)?;
        let item = self
            .party
            .get(self.active)
            .and_then(|member| member.inventory.get(serial))
            .ok_or(Refused::NoSuchItem)?;
        piles::permits(Self::handling_of(item), Act::Drop)?;
        self.ledger.allows(Act::Drop, &[serial])?;
        let Some(member) = self.party.get_mut(self.active) else {
            return Err(Refused::NoSuchItem);
        };
        let Some(item) = member.inventory.lose(serial, &mut member.stats) else {
            return Err(Refused::NoSuchItem);
        };
        self.ledger.record(Act::Drop, &[serial]);
        self.floors.drop_items(&at, [item]);
        self.events.push(Event::MonstersChanged);
        self.refresh_reach();
        self.bury();
        Ok(())
    }

    /// Whether the active character can pick something up from the pile in their room.
    pub fn can_pick_up(&self) -> bool {
        self.idle()
            && !self.effects_of(self.active).no_items
            && !self.pile_here().is_empty()
            && self.ledger.allows(Act::PickUp, &[]).is_ok()
    }

    /// Takes these places of the pile in the active character's room, once a turn.
    pub fn pick_up(&mut self, places: &[usize]) -> Result<(), Refused> {
        let at = self.room_of(self.active).ok_or(Refused::NoSuchItem)?;
        if self.effects_of(self.active).no_items {
            return Err(Refused::NotYourTurn);
        }
        self.ledger.allows(Act::PickUp, &[])?;
        let pile = self.floors.pile(&at);
        for item in places.iter().filter_map(|&place| pile.get(place)) {
            if !self.haunt_may_take(self.active, &item.id) {
                return Err(Refused::Barred);
            }
        }
        let taken = self.floors.pick_up(&at, places);
        if taken.is_empty() {
            return Err(Refused::NoSuchItem);
        }
        let mut serials = Vec::new();
        if let Some(member) = self.party.get_mut(self.active) {
            for item in taken {
                serials.push(item.serial());
                member.inventory.add(item, &mut member.stats);
            }
        }
        self.ledger.record(Act::PickUp, &[]);
        self.events.push(Event::MonstersChanged);
        self.refresh_reach();
        Ok(())
    }

    /// Whoever walks in takes the companions waiting in the room into their care.
    pub(super) fn claim_companions(&mut self, index: usize, at: (data::Area, Pos)) {
        let waiting = self.floors.claim_companions(&at);
        if waiting.is_empty() {
            return;
        }
        let Some(member) = self.party.get_mut(index) else {
            return;
        };
        for item in waiting {
            self.events.push(Event::Notice(format!(
                "{} takes in the {}",
                member.name, item.name
            )));
            member.inventory.add(item, &mut member.stats);
        }
    }
}
