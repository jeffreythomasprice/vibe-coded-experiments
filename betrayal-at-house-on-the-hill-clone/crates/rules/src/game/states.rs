//! What a haunt does to an explorer until it is lifted (`data::StateDef`), and what that
//! comes to.

use cards::{Guard, Item};
use data::{Area, CardKind, RollKind, Stat, StateDef};
use house::Pos;

use super::{Event, Game};
use crate::haunt::Role;

/// Everything the states of one explorer come to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Effects {
    pub no_move: bool,
    pub no_attack: bool,
    pub no_act: bool,
    pub no_items: bool,
    pub no_give: bool,
    pub items_die: bool,
    pub no_draw: bool,
    pub no_discover: bool,
    pub no_elevator: bool,
    pub unslowed: bool,
    /// Hidden from the others, and slowing nobody.
    pub unseen: bool,
    /// Moves each turn in place of Speed.
    pub speed: Option<u32>,
    pub speed_less: u32,
}

impl Game {
    /// The haunt's state with this id.
    pub fn state_def(&self, id: &str) -> Option<&StateDef> {
        self.haunt_def()?.states.iter().find(|state| state.id == id)
    }

    pub fn has_state(&self, member: usize, id: &str) -> bool {
        self.party
            .get(member)
            .is_some_and(|member| member.states.iter().any(|state| state == id))
    }

    /// Everyone living in this state.
    pub fn in_state(&self, id: &str) -> Vec<usize> {
        (0..self.party.len())
            .filter(|&member| !self.party[member].dead && self.has_state(member, id))
            .collect()
    }

    /// Puts the member in a state. Nothing happens if they are in it already.
    pub fn add_state(&mut self, member: usize, id: &str) {
        if self.has_state(member, id) {
            return;
        }
        let name = self.state_def(id).map(|state| state.name.clone());
        let Some(explorer) = self.party.get_mut(member) else {
            return;
        };
        explorer.states.push(id.to_owned());
        if let Some(state) = name {
            let who = self.party[member].name.clone();
            self.notice(format!("{who}: {state}"));
        }
        self.apply_states(member);
    }

    pub fn remove_state(&mut self, member: usize, id: &str) {
        let Some(explorer) = self.party.get_mut(member) else {
            return;
        };
        let before = explorer.states.len();
        explorer.states.retain(|state| state != id);
        if explorer.states.len() != before {
            self.apply_states(member);
        }
    }

    /// Works out what the member's states shield them from, after they change.
    fn apply_states(&mut self, member: usize) {
        let mut guard = Guard::default();
        let mut frozen = false;
        if let (Some(explorer), Some(def)) = (self.party.get(member), self.haunt_def()) {
            for state in def
                .states
                .iter()
                .filter(|state| explorer.states.contains(&state.id))
            {
                guard.no_physical |= state.no_physical;
                guard.no_mental |= state.no_mental;
                guard.floor |= state.floor;
                guard.halved |= state.halved;
                guard.keeps_items |= state.keeps_items;
                guard.physical_as_mental |= state.physical_as_mental;
                frozen |= state.frozen;
            }
        }
        if let Some(explorer) = self.party.get_mut(member) {
            explorer.guard = guard;
            for stat in data::Stat::ALL {
                explorer.stats.get_mut(stat).freeze(frozen);
            }
        }
        self.refresh_reach();
    }

    /// What the member's states come to for what they may do.
    pub fn effects_of(&self, member: usize) -> Effects {
        let mut effects = Effects::default();
        let Some(explorer) = self.party.get(member) else {
            return effects;
        };
        if explorer.states.is_empty() {
            return effects;
        }
        let Some(def) = self.haunt_def() else {
            return effects;
        };
        for state in def
            .states
            .iter()
            .filter(|state| explorer.states.contains(&state.id))
        {
            effects.no_move |= state.no_move;
            effects.no_attack |= state.no_attack;
            effects.no_act |= state.no_act;
            effects.no_items |= state.no_items;
            effects.no_give |= state.no_give;
            effects.items_die |= state.items_die;
            effects.no_draw |= state.no_draw;
            effects.no_discover |= state.no_discover;
            effects.no_elevator |= state.no_elevator;
            effects.unslowed |= state.unslowed;
            effects.unseen |= state.unseen;
            effects.speed_less += state.speed_less;
            if let Some(speed) = &state.speed {
                effects.speed = Some(self.amount(speed).max(0) as u32);
            }
        }
        effects
    }

    /// The haunt items with this id that the member holds.
    pub fn held(&self, member: usize, id: &str) -> usize {
        self.party.get(member).map_or(0, |member| {
            member.inventory.ids().filter(|&held| held == id).count()
        })
    }

    /// Who holds the card or haunt item, if a living explorer does.
    pub fn holder_of(&self, id: &str) -> Option<usize> {
        (0..self.party.len()).find(|&member| !self.party[member].dead && self.held(member, id) > 0)
    }

    /// The moves the haunt items the member carries cost them each turn.
    pub(super) fn burden(&self, member: usize) -> u32 {
        let Some(def) = self.haunt_def() else {
            return 0;
        };
        def.items
            .iter()
            .map(|item| item.slows * self.held(member, &item.id) as u32)
            .sum()
    }

    /// A haunt item or item or omen card with this id, ready to be held.
    pub fn make_item(&self, id: &str) -> Option<Item> {
        self.haunt_def()
            .and_then(|def| def.items.iter().find(|item| item.id == id))
            .map(Item::haunt)
            .or_else(|| self.data.card(id).and_then(Item::from_card))
    }

    /// Gives the member a haunt item or card.
    pub fn grant(&mut self, member: usize, id: &str) -> bool {
        let Some(item) = self.make_item(id) else {
            tracing::warn!(id, "no such item");
            return false;
        };
        let Some(explorer) = self.party.get_mut(member) else {
            return false;
        };
        explorer.inventory.add(item, &mut explorer.stats);
        true
    }

    /// Takes one of these from the member, out of the game. `false` if they had none.
    pub fn take_item(&mut self, member: usize, id: &str) -> bool {
        let Some(explorer) = self.party.get_mut(member) else {
            return false;
        };
        let serial = explorer
            .inventory
            .items()
            .iter()
            .find(|item| item.id == id)
            .map(Item::serial);
        let Some(serial) = serial else {
            return false;
        };
        explorer
            .inventory
            .remove(serial, &mut explorer.stats)
            .is_some()
    }
}

impl Game {
    /// Rolls the member's trait, with what adds to it and `extra` dice, and shows the dice.
    pub fn trait_roll(
        &mut self,
        member: usize,
        stat: Stat,
        extra: i32,
        rng: &mut fastrand::Rng,
    ) -> u32 {
        let pool = self
            .explorer_pool(member, stat, 0, RollKind::Trait)
            .with(extra);
        let faces = cards::dice::roll(pool.dice(), rng);
        let total = cards::dice::total(&faces);
        self.events.push(Event::Thrown(faces));
        let who = self
            .party
            .get(member)
            .map_or_else(String::new, |member| member.name.clone());
        self.notice(format!("{who} rolls {}: {total}", stat.name()));
        total
    }

    /// Rolls this many dice and shows them.
    pub fn dice_roll(&mut self, dice: u32, rng: &mut fastrand::Rng) -> u32 {
        let faces = cards::dice::roll(dice, rng);
        let total = cards::dice::total(&faces);
        self.events.push(Event::Thrown(faces));
        total
    }

    /// The heroes alive and in the house.
    pub fn heroes(&self) -> Vec<usize> {
        (0..self.party.len())
            .filter(|&member| !self.party[member].dead && self.role(member) == Role::Hero)
            .collect()
    }

    /// The traitor, if there is one that is known.
    pub fn traitor(&self) -> Option<usize> {
        self.haunt.as_ref().and_then(|haunt| haunt.traitor)
    }

    /// The id of the room the member is in.
    pub fn room_id_of(&self, member: usize) -> String {
        self.room_of(member)
            .map_or_else(String::new, |(area, pos)| self.room_name(area, pos))
    }

    pub fn name_of(&self, member: usize) -> String {
        self.party
            .get(member)
            .map_or_else(String::new, |member| member.name.clone())
    }

    /// Every room in the house that can still be entered, with its id.
    pub fn open_rooms(&self) -> Vec<(String, Area, Pos)> {
        let mut rooms: Vec<(String, Area, Pos)> = self
            .house
            .boards()
            .iter()
            .flat_map(|board| {
                board
                    .rooms()
                    .map(|(pos, room)| (room.tile.room.clone(), board.area(), pos))
            })
            .filter(|&(_, area, pos)| !self.is_closed((area, pos)))
            .collect();
        rooms.sort_by_key(|(id, area, pos)| (*area, pos.x, pos.y, id.clone()));
        rooms
    }

    /// Those of these rooms that are in the house.
    pub fn found(&self, ids: &[&str]) -> Vec<(Area, Pos)> {
        ids.iter().filter_map(|id| self.house.find(id)).collect()
    }

    /// The fewest rooms walked from one room to another, by doors and stairs.
    pub fn rooms_between(&self, from: (Area, Pos), to: (Area, Pos)) -> Option<u32> {
        let mut seen = vec![from];
        let mut edge = vec![from];
        for steps in 0..64 {
            if edge.contains(&to) {
                return Some(steps);
            }
            let next: Vec<(Area, Pos)> = edge
                .iter()
                .flat_map(|&room| self.rooms_beside(room, false))
                .filter(|room| !seen.contains(room))
                .collect();
            if next.is_empty() {
                break;
            }
            edge = Vec::new();
            for room in next {
                if !seen.contains(&room) {
                    seen.push(room);
                    edge.push(room);
                }
            }
        }
        None
    }
}

impl Game {
    /// Whether the card or haunt item with this id is anywhere in the house.
    pub fn in_play(&self, id: &str) -> bool {
        self.holder_of(id).is_some()
            || self
                .monsters
                .iter()
                .any(|each| each.carried.iter().any(|item| item.id == id))
            || self
                .open_rooms()
                .iter()
                .any(|&(_, area, pos)| self.pile_at(area, pos).iter().any(|item| item.id == id))
    }

    /// Takes the card out of its stack and gives it to the member, unless it is in play
    /// already or has gone.
    pub fn take_card(&mut self, member: usize, id: &str, rng: &mut fastrand::Rng) -> bool {
        let Some(kind) = self.data.card(id).map(data::Card::kind) else {
            return false;
        };
        if self.in_play(id) || !self.decks.search(id, rng) {
            return false;
        }
        self.decks.draw(kind, rng);
        self.grant(member, id)
    }
}

impl Game {
    /// Takes up to `count` item cards off their stack, to choose one of.
    pub fn draw_items(&mut self, count: usize, rng: &mut fastrand::Rng) -> Vec<String> {
        (0..count)
            .filter_map(|_| self.decks.draw(CardKind::Item, rng))
            .map(|card| card.id().to_owned())
            .collect()
    }

    /// The member keeps one of the items drawn, and the others go under the stack.
    pub fn keep_item(&mut self, member: usize, drawn: &[String], kept: usize) {
        for (place, id) in drawn.iter().enumerate() {
            if place == kept {
                self.record_draw(id, CardKind::Item, member, None);
                self.grant(member, id);
                self.drew_card |= member == self.active;
                let name = self.data.card(id).map(|card| card.name().to_owned());
                if let Some(name) = name {
                    self.notice(format!("{} takes the {name}", self.name_of(member)));
                }
            } else {
                self.decks.bury(id);
            }
        }
    }

    /// Where a room that is still in the stack could go, on any of its floors.
    pub fn places_for_room(&mut self, id: &str, rng: &mut fastrand::Rng) -> Vec<(Area, Pos)> {
        let Some(tile) = self.house.take_tile(id, rng) else {
            return Vec::new();
        };
        let places = tile
            .areas
            .iter()
            .flat_map(|&area| {
                let spots = self.house.spots_in(&tile, area);
                spots.into_iter().map(move |(pos, _)| (area, pos))
            })
            .collect();
        self.house.return_tile(tile);
        places
    }

    /// Takes the room from the stack and puts it at this place, one of
    /// [`Self::places_for_room`]. `false` if it cannot go there.
    pub fn build_room_at(
        &mut self,
        id: &str,
        (area, pos): (Area, Pos),
        rng: &mut fastrand::Rng,
    ) -> bool {
        let Some(tile) = self.house.take_tile(id, rng) else {
            return false;
        };
        let spots = self.house.spots_in(&tile, area);
        let Some(&(_, first)) = spots.iter().find(|&&(at, _)| at == pos) else {
            self.house.return_tile(tile);
            return false;
        };
        let turns = self
            .chosen_turn
            .take()
            .filter(|turns| self.house.fitting_turns(&tile, area, pos).contains(turns))
            .unwrap_or(first);
        let placement = house::Placement { area, pos, turns };
        match self.house.place_in(&self.data, &tile, placement, rng) {
            Ok(changed) => {
                self.made_again(&changed, rng);
                self.add_rules(area, pos);
                self.events.push(Event::RoomPlaced { area, pos });
                self.refresh_reach();
                true
            }
            Err(error) => {
                tracing::warn!(%error, id, "cannot put the room there");
                self.house.return_tile(tile);
                false
            }
        }
    }

    /// Builds the room into the house, wherever it first fits, unless it is there already:
    /// for trying a haunt out, and for tests.
    pub fn build_room(&mut self, id: &str, rng: &mut fastrand::Rng) -> Option<(Area, Pos)> {
        if let Some(at) = self.house.find(id) {
            return Some(at);
        }
        let tile = self.house.take_tile(id, rng)?;
        for &area in &tile.areas {
            let Some(&(pos, turns)) = self.house.spots_in(&tile, area).first() else {
                continue;
            };
            let placement = house::Placement { area, pos, turns };
            if self
                .house
                .place_in(&self.data, &tile, placement, rng)
                .is_ok()
            {
                self.add_rules(area, pos);
                self.refresh_reach();
                return Some((area, pos));
            }
        }
        self.house.return_tile(tile);
        None
    }
}

impl Game {
    /// Puts everything the member carries down where they are.
    pub fn drop_everything(&mut self, member: usize) {
        self.leave_belongings(member);
    }

    /// The member goes over to the traitor's side.
    pub fn join_villains(&mut self, member: usize) {
        self.set_role(member, Role::Traitor);
    }
}
