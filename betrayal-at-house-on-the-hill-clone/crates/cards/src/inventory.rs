//! What a character holds.

use data::{Bonus, Card, Effect, ExtraDice, ItemUse, Outcome, Stat};
use stats::Stats;

#[derive(Debug, Clone)]
pub struct Item {
    /// The card's id.
    pub id: String,
    pub name: String,
    pub text: String,
    pub use_: ItemUse,
    pub bonus: Vec<Bonus>,
    pub check: Vec<Stat>,
    pub roll: Option<u32>,
    pub outcomes: Vec<Outcome>,
    pub effects: Vec<Effect>,
    pub extra_dice: Option<ExtraDice>,
    pub reroll: Vec<Stat>,
    pub moves: u32,
    pub each_turn: Vec<Effect>,
    pub cursed: bool,
    /// The steps its bonus really moved each stat, to be undone when it goes.
    applied: Vec<(Stat, i32)>,
    /// Told apart from any other item ever held.
    serial: u32,
    used: bool,
    rerolled: bool,
}

impl Item {
    /// `None` for an event card.
    pub fn from_card(card: &Card) -> Option<Self> {
        let Card::Item {
            id,
            name,
            text,
            use_,
            bonus,
            check,
            roll,
            outcomes,
            effects,
            extra_dice,
            reroll,
            moves,
            each_turn,
            cursed,
            ..
        } = card
        else {
            return None;
        };
        Some(Self {
            id: id.clone(),
            name: name.clone(),
            text: text.clone(),
            use_: *use_,
            bonus: bonus.clone(),
            check: check.clone(),
            roll: *roll,
            outcomes: outcomes.clone(),
            effects: effects.clone(),
            extra_dice: extra_dice.clone(),
            reroll: reroll.clone(),
            moves: *moves,
            each_turn: each_turn.clone(),
            cursed: *cursed,
            applied: Vec::new(),
            serial: 0,
            used: false,
            rerolled: false,
        })
    }

    pub fn serial(&self) -> u32 {
        self.serial
    }

    /// Whether its holder can set it off now, on their turn.
    pub fn is_usable(&self) -> bool {
        match self.use_ {
            ItemUse::OnDemand => true,
            ItemUse::Reusable => !self.used,
            ItemUse::Passive | ItemUse::Pickup => false,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Inventory {
    /// In the order they were found.
    items: Vec<Item>,
    next_serial: u32,
}

impl Inventory {
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn get(&self, serial: u32) -> Option<&Item> {
        self.items.iter().find(|item| item.serial == serial)
    }

    fn get_mut(&mut self, serial: u32) -> Option<&mut Item> {
        self.items.iter_mut().find(|item| item.serial == serial)
    }

    /// Takes the item, with its bonus to the holder's stats, which never kills.
    pub fn add(&mut self, mut item: Item, stats: &mut Stats) {
        item.applied = item
            .bonus
            .iter()
            .map(|bonus| {
                let track = stats.get_mut(bonus.stat);
                (bonus.stat, track.adjust_alive(bonus.amount))
            })
            .collect();
        item.serial = self.next_serial;
        self.next_serial += 1;
        self.items.push(item);
    }

    /// Takes the item away, undoing its bonus as far as that does not kill. This is for
    /// items used up; [`Self::lose`] is for those given up.
    pub fn remove(&mut self, serial: u32, stats: &mut Stats) -> Option<Item> {
        let index = self.items.iter().position(|item| item.serial == serial)?;
        let item = self.items.remove(index);
        for &(stat, steps) in &item.applied {
            stats.get_mut(stat).adjust_alive(-steps);
        }
        Some(item)
    }

    /// Like [`Self::remove`], but a cursed item stays.
    pub fn lose(&mut self, serial: u32, stats: &mut Stats) -> Option<Item> {
        if self.get(serial)?.cursed {
            return None;
        }
        self.remove(serial, stats)
    }

    /// Loses one of the items that can be lost.
    pub fn lose_random(&mut self, stats: &mut Stats, rng: &mut fastrand::Rng) -> Option<Item> {
        let losable = self.items.iter().filter(|item| !item.cursed);
        let serials: Vec<u32> = losable.map(Item::serial).collect();
        let serial = rng.choice(serials)?;
        self.remove(serial, stats)
    }

    /// Everything, as when the holder dies. Their stats are left as they are.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.items.iter().map(|item| item.id.as_str())
    }

    pub fn mark_used(&mut self, serial: u32) {
        if let Some(item) = self.get_mut(serial) {
            item.used = true;
        }
    }

    /// Readies what can be used once a turn.
    pub fn new_turn(&mut self) {
        for item in &mut self.items {
            item.used = false;
            item.rerolled = false;
        }
    }

    /// More dice for a check of this stat.
    pub fn extra_dice(&self, stat: Stat) -> u32 {
        self.items
            .iter()
            .filter_map(|item| item.extra_dice.as_ref())
            .filter(|extra| extra.stats.contains(&stat))
            .map(|extra| extra.count)
            .sum()
    }

    /// The item that would let a check of this stat be rolled again.
    pub fn reroller(&self, stat: Stat) -> Option<&Item> {
        self.items
            .iter()
            .find(|item| !item.rerolled && item.reroll.contains(&stat))
    }

    /// Uses up an item's reroll for this turn.
    pub fn use_reroll(&mut self, stat: Stat) -> bool {
        let Some(serial) = self.reroller(stat).map(Item::serial) else {
            return false;
        };
        if let Some(item) = self.get_mut(serial) {
            item.rerolled = true;
        }
        true
    }

    /// More rooms that can be entered each turn.
    pub fn extra_moves(&self) -> u32 {
        self.items.iter().map(|item| item.moves).sum()
    }
}
