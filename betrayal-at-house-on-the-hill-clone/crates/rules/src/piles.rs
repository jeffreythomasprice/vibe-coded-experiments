//! Items changing hands: trading, dropping into piles, picking up, stealing, and what is
//! left when an explorer dies (rulebook pages 11–12, 19).

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

/// What a card says about what can be done to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Handling {
    pub tradable: bool,
    pub droppable: bool,
    pub stealable: bool,
}

impl Default for Handling {
    fn default() -> Self {
        Self {
            tradable: true,
            droppable: true,
            stealable: true,
        }
    }
}

impl Handling {
    /// The Dog, Girl, Madman and Bite: not items, so never dropped, stolen or traded.
    pub const BOUND: Self = Self {
        tradable: false,
        droppable: false,
        stealable: false,
    };

    /// Whether a theft by an attack can take it ("tradable item or omen"). Not by a
    /// distance attack.
    pub fn can_be_stolen(self, by_distance: bool) -> bool {
        self.tradable && self.stealable && !by_distance
    }
}

/// What is done with an item on a turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Deserialize, serde::Serialize)]
pub enum Act {
    Use,
    Trade,
    Drop,
    Steal,
    PickUp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refused {
    #[error("that has already been done this turn")]
    OncePerTurn,
    #[error("an item can only be used, traded, dropped, stolen or picked up once a turn")]
    ItemBusy,
    #[error("the item cannot be handled that way")]
    Handling,
}

/// What has been done with items this turn.
///
/// Once a turn an explorer can trade an item, drop any number, and pick up from a pile.
/// And each item can have only one thing done with it in a turn, so an explorer could not
/// attack with the Spear and then trade it.
#[derive(Debug, Clone, Default, serde::Deserialize, serde::Serialize)]
pub struct ItemLedger {
    acts: HashSet<Act>,
    items: HashSet<u32>,
}

impl ItemLedger {
    /// Whether `act` can be done with the items (by serial).
    pub fn allows(&self, act: Act, serials: &[u32]) -> Result<(), Refused> {
        // Using and stealing are not limited as acts: each item has its own limit.
        // Any number of items can be dropped, each only once.
        let limited = matches!(act, Act::Trade | Act::PickUp);
        if limited && self.acts.contains(&act) {
            return Err(Refused::OncePerTurn);
        }
        if serials.iter().any(|serial| self.items.contains(serial)) {
            return Err(Refused::ItemBusy);
        }
        Ok(())
    }

    /// Notes that it was done.
    pub fn record(&mut self, act: Act, serials: &[u32]) {
        self.acts.insert(act);
        self.items.extend(serials.iter().copied());
    }

    pub fn new_turn(&mut self) {
        self.acts.clear();
        self.items.clear();
    }
}

/// Whether `handling` allows `act`.
pub fn permits(handling: Handling, act: Act) -> Result<(), Refused> {
    let allowed = match act {
        Act::Trade => handling.tradable,
        Act::Drop => handling.droppable,
        Act::Steal => handling.stealable && handling.tradable,
        Act::Use | Act::PickUp => true,
    };
    allowed.then_some(()).ok_or(Refused::Handling)
}

/// What is on the floor of each room: the item piles (a pentagonal Item Pile token marks
/// each), and companions left behind by their dead holders.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
#[serde(bound(
    serialize = "R: serde::Serialize, T: serde::Serialize",
    deserialize = "R: Hash + Eq + serde::Deserialize<'de>, T: serde::Deserialize<'de>"
))]
pub struct Floors<R, T> {
    #[serde(with = "data::pairs")]
    piles: HashMap<R, Vec<T>>,
    #[serde(with = "data::pairs")]
    companions: HashMap<R, Vec<T>>,
}

impl<R, T> Default for Floors<R, T> {
    fn default() -> Self {
        Self {
            piles: HashMap::new(),
            companions: HashMap::new(),
        }
    }
}

impl<R: Hash + Eq + Clone, T> Floors<R, T> {
    /// Items put down in a room.
    pub fn drop_items(&mut self, room: &R, items: impl IntoIterator<Item = T>) {
        let mut items = items.into_iter().peekable();
        if items.peek().is_some() {
            self.piles.entry(room.clone()).or_default().extend(items);
        }
    }

    /// What lies in a room goes with it when the room is moved.
    pub fn move_room(&mut self, from: &R, to: &R) {
        if let Some(items) = self.piles.remove(from) {
            self.drop_items(to, items);
        }
        if let Some(companions) = self.companions.remove(from) {
            self.companions
                .entry(to.clone())
                .or_default()
                .extend(companions);
        }
    }

    /// The pile in a room, if there is one.
    pub fn pile(&self, room: &R) -> &[T] {
        self.piles.get(room).map_or(&[], Vec::as_slice)
    }

    pub fn has_pile(&self, room: &R) -> bool {
        !self.pile(room).is_empty()
    }

    /// Takes some of the pile, by place. The token goes when all is taken.
    pub fn pick_up(&mut self, room: &R, places: &[usize]) -> Vec<T> {
        let Some(pile) = self.piles.get_mut(room) else {
            return Vec::new();
        };
        let places: HashSet<usize> = places.iter().copied().collect();
        let mut taken = Vec::new();
        let mut left = Vec::new();
        for (place, item) in std::mem::take(pile).into_iter().enumerate() {
            if places.contains(&place) {
                taken.push(item);
            } else {
                left.push(item);
            }
        }
        if left.is_empty() {
            self.piles.remove(room);
        } else {
            *pile = left;
        }
        taken
    }

    /// An explorer died here, or a monster that carried items was stunned: what they
    /// held goes into a pile, except companions, which stay in the room by themselves.
    pub fn leave_behind(
        &mut self,
        room: &R,
        items: impl IntoIterator<Item = T>,
        is_companion: impl Fn(&T) -> bool,
    ) {
        let (companions, others): (Vec<T>, Vec<T>) = items.into_iter().partition(&is_companion);
        if !companions.is_empty() {
            self.companions
                .entry(room.clone())
                .or_default()
                .extend(companions);
        }
        self.drop_items(room, others);
    }

    /// Whoever enters a room gains custody of the companions in it, and takes their cards.
    pub fn claim_companions(&mut self, room: &R) -> Vec<T> {
        self.companions.remove(room).unwrap_or_default()
    }

    pub fn companions(&self, room: &R) -> &[T] {
        self.companions.get(room).map_or(&[], Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bound_cards_can_be_neither_traded_dropped_nor_stolen() {
        assert_eq!(permits(Handling::BOUND, Act::Trade), Err(Refused::Handling));
        assert_eq!(permits(Handling::BOUND, Act::Drop), Err(Refused::Handling));
        assert_eq!(permits(Handling::BOUND, Act::Steal), Err(Refused::Handling));
        assert_eq!(permits(Handling::default(), Act::Steal), Ok(()));
    }

    #[test]
    fn a_distance_attack_steals_nothing() {
        assert!(Handling::default().can_be_stolen(false));
        assert!(!Handling::default().can_be_stolen(true));
        let armor = Handling {
            stealable: false,
            ..Handling::default()
        };
        assert!(!armor.can_be_stolen(false));
    }

    #[test]
    fn the_blood_dagger_can_be_dropped_only_never_traded() {
        let dagger = Handling {
            tradable: false,
            droppable: false,
            stealable: true,
        };
        assert_eq!(permits(dagger, Act::Trade), Err(Refused::Handling));
        // Not tradable means it cannot be stolen by the rulebook's wording either.
        assert!(!dagger.can_be_stolen(false));
    }

    #[test]
    fn one_trade_and_one_pick_up_a_turn_and_any_number_of_drops() {
        let mut ledger = ItemLedger::default();
        assert_eq!(ledger.allows(Act::Trade, &[1]), Ok(()));
        ledger.record(Act::Trade, &[1]);
        assert_eq!(ledger.allows(Act::Trade, &[2]), Err(Refused::OncePerTurn));
        // The others are separate allowances.
        assert_eq!(ledger.allows(Act::Drop, &[2, 3]), Ok(()));
        ledger.record(Act::Drop, &[2]);
        assert_eq!(ledger.allows(Act::Drop, &[3]), Ok(()));
        assert_eq!(ledger.allows(Act::PickUp, &[9]), Ok(()));
    }

    #[test]
    fn an_item_has_only_one_thing_done_with_it_in_a_turn() {
        let mut ledger = ItemLedger::default();
        ledger.record(Act::Use, &[7]);
        // The Spear was used to attack, so it cannot also be traded.
        assert_eq!(ledger.allows(Act::Trade, &[7]), Err(Refused::ItemBusy));
        assert_eq!(ledger.allows(Act::Drop, &[7]), Err(Refused::ItemBusy));
        assert_eq!(ledger.allows(Act::Trade, &[8]), Ok(()));
        ledger.new_turn();
        assert_eq!(ledger.allows(Act::Trade, &[7]), Ok(()));
    }

    #[test]
    fn dropped_items_make_a_pile_that_can_be_picked_over() {
        let mut floors: Floors<u32, &str> = Floors::default();
        assert!(!floors.has_pile(&1));
        floors.drop_items(&1, ["axe", "bell", "candle"]);
        assert_eq!(floors.pile(&1), ["axe", "bell", "candle"]);
        assert_eq!(floors.pick_up(&1, &[0, 2]), vec!["axe", "candle"]);
        assert_eq!(floors.pile(&1), ["bell"]);
        assert_eq!(floors.pick_up(&1, &[0]), vec!["bell"]);
        assert!(!floors.has_pile(&1), "the token goes with the last item");
    }

    #[test]
    fn dropping_nothing_leaves_no_pile() {
        let mut floors: Floors<u32, &str> = Floors::default();
        floors.drop_items(&1, []);
        assert!(!floors.has_pile(&1));
    }

    #[test]
    fn on_death_companions_stay_and_the_rest_drops_in_a_pile() {
        let mut floors: Floors<u32, &str> = Floors::default();
        floors.leave_behind(&4, ["dog", "axe", "girl", "bell"], |card| {
            matches!(*card, "dog" | "girl" | "madman")
        });
        assert_eq!(floors.pile(&4), ["axe", "bell"]);
        assert_eq!(floors.companions(&4), ["dog", "girl"]);
        // The next explorer to enter takes custody of them.
        assert_eq!(floors.claim_companions(&4), vec!["dog", "girl"]);
        assert!(floors.companions(&4).is_empty());
        assert!(
            floors.has_pile(&4),
            "the items stay in the pile for anyone to pick up"
        );
    }
}
