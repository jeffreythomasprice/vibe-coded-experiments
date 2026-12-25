//! What a character holds.

use data::{
    Bonus, Card, DamageKind, DamageReduction, Effect, ExtraDice, ItemUse, Outcome, RollAid,
    RollKind, SetBonus, Stat, Weapon,
};
use stats::Stats;

/// Dice never go above this by adding to them.
pub const MOST_DICE: u32 = 8;

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct Item {
    /// The card's id.
    pub id: String,
    pub name: String,
    pub flavor: String,
    pub text: String,
    pub use_: ItemUse,
    /// Whether it is an omen card rather than an item card.
    pub omen: bool,
    pub bonus: Vec<Bonus>,
    pub check: Vec<Stat>,
    pub roll: Option<u32>,
    pub outcomes: Vec<Outcome>,
    pub effects: Vec<Effect>,
    pub extra_dice: Option<ExtraDice>,
    pub moves: u32,
    pub each_turn: Vec<Effect>,
    pub tradable: bool,
    pub droppable: bool,
    pub stealable: bool,
    pub steal_penalty: Vec<Effect>,
    pub companion: bool,
    pub weapon: Option<Weapon>,
    pub roll_aids: Vec<RollAid>,
    pub once_per_turn: bool,
    pub after_haunt_only: bool,
    pub on_gain: Vec<Effect>,
    pub on_lose: Vec<Effect>,
    pub immune_in: Vec<String>,
    pub set_bonus: Option<SetBonus>,
    pub damage_reduction: Option<DamageReduction>,
    pub mental_as_physical: bool,
    /// Whether it is switched on: the Mask worn, the Music Box open. It stays so as the
    /// item changes hands or is dropped.
    pub toggled: bool,
    /// The steps its bonus really moved each stat, to be undone when it goes.
    applied: Vec<(Stat, i32)>,
    /// Told apart from any other item ever held.
    serial: u32,
    used: bool,
    /// Which of its roll aids were used this turn.
    aid_used: Vec<bool>,
}

/// What an aid does, for the one that offers it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct AidOffer {
    pub serial: u32,
    /// Its place in the item's `roll_aids`.
    pub index: usize,
    pub name: String,
    pub aid: RollAid,
}

impl AidOffer {
    /// Whether it works before a roll (adding to it) rather than after.
    pub fn before(&self) -> bool {
        matches!(
            self.aid,
            RollAid::AddToResult { .. } | RollAid::AddDice { .. }
        )
    }

    /// What its button says.
    pub fn label(&self) -> String {
        let what = match &self.aid {
            RollAid::AddToResult { amount, .. } => format!("add {amount} to the result"),
            RollAid::CallNumber { .. } => "call a number from 0 to 8".to_owned(),
            RollAid::Reroll {
                dice: data::RollAidDice::One,
                ..
            } => "reroll 1 die".to_owned(),
            RollAid::Reroll { .. } => "reroll the dice that showed 0".to_owned(),
            RollAid::AddDice { count, cost, .. } => {
                let cost = if cost.is_empty() {
                    String::new()
                } else {
                    format!(" (cost: {})", crate::describe_all(cost).to_lowercase())
                };
                format!("add {count} dice{cost}")
            }
        };
        format!("{}: {what}", self.name)
    }
}

fn aid_kinds(aid: &RollAid) -> &[RollKind] {
    match aid {
        RollAid::AddToResult { kinds, .. }
        | RollAid::CallNumber { kinds, .. }
        | RollAid::Reroll { kinds, .. }
        | RollAid::AddDice { kinds, .. } => kinds,
    }
}

fn aid_once(aid: &RollAid) -> bool {
    match aid {
        RollAid::AddToResult { once_per_turn, .. }
        | RollAid::CallNumber { once_per_turn, .. }
        | RollAid::Reroll { once_per_turn, .. }
        | RollAid::AddDice { once_per_turn, .. } => *once_per_turn,
    }
}

fn aid_discards(aid: &RollAid) -> bool {
    match aid {
        RollAid::AddToResult {
            discard_after_use, ..
        }
        | RollAid::CallNumber {
            discard_after_use, ..
        }
        | RollAid::Reroll {
            discard_after_use, ..
        }
        | RollAid::AddDice {
            discard_after_use, ..
        } => *discard_after_use,
    }
}

impl Item {
    /// `None` for an event card.
    /// A thing a haunt adds: carried, handed over, dropped and stolen like an item.
    pub fn haunt(item: &data::HauntItem) -> Self {
        Self {
            id: item.id.clone(),
            name: item.name.clone(),
            flavor: String::new(),
            text: item.text.clone(),
            use_: ItemUse::Passive,
            omen: false,
            bonus: Vec::new(),
            check: Vec::new(),
            roll: None,
            outcomes: Vec::new(),
            effects: Vec::new(),
            extra_dice: None,
            moves: 0,
            each_turn: Vec::new(),
            tradable: item.tradable,
            droppable: item.droppable,
            stealable: item.stealable,
            steal_penalty: Vec::new(),
            companion: item.companion,
            weapon: None,
            roll_aids: Vec::new(),
            once_per_turn: false,
            after_haunt_only: false,
            on_gain: Vec::new(),
            on_lose: Vec::new(),
            immune_in: item.immune_in.clone(),
            set_bonus: None,
            damage_reduction: None,
            mental_as_physical: false,
            toggled: false,
            applied: Vec::new(),
            serial: 0,
            used: false,
            aid_used: Vec::new(),
        }
    }

    pub fn from_card(card: &Card) -> Option<Self> {
        let omen = matches!(card, Card::Omen { .. });
        let (Card::Item {
            id,
            name,
            flavor,
            text,
            use_,
            bonus,
            check,
            roll,
            outcomes,
            effects,
            extra_dice,
            moves,
            each_turn,
            tradable,
            droppable,
            stealable,
            steal_penalty,
            companion,
            weapon,
            roll_aids,
            once_per_turn,
            after_haunt_only,
            on_gain,
            on_lose,
            immune_in,
            set_bonus,
            damage_reduction,
            mental_as_physical,
            ..
        }
        | Card::Omen {
            id,
            name,
            flavor,
            text,
            use_,
            bonus,
            check,
            roll,
            outcomes,
            effects,
            extra_dice,
            moves,
            each_turn,
            tradable,
            droppable,
            stealable,
            steal_penalty,
            companion,
            weapon,
            roll_aids,
            once_per_turn,
            after_haunt_only,
            on_gain,
            on_lose,
            immune_in,
            set_bonus,
            damage_reduction,
            mental_as_physical,
            ..
        }) = card
        else {
            return None;
        };
        Some(Self {
            id: id.clone(),
            name: name.clone(),
            flavor: flavor.clone().unwrap_or_default(),
            text: text.clone(),
            use_: *use_,
            omen,
            bonus: bonus.clone(),
            check: check.clone(),
            roll: *roll,
            outcomes: outcomes.clone(),
            effects: effects.clone(),
            extra_dice: extra_dice.clone(),
            moves: *moves,
            each_turn: each_turn.clone(),
            tradable: *tradable,
            droppable: *droppable,
            stealable: *stealable,
            steal_penalty: steal_penalty.clone(),
            companion: *companion,
            weapon: weapon.clone(),
            roll_aids: roll_aids.clone(),
            once_per_turn: *once_per_turn,
            after_haunt_only: *after_haunt_only,
            on_gain: on_gain.clone(),
            on_lose: on_lose.clone(),
            immune_in: immune_in.clone(),
            set_bonus: set_bonus.clone(),
            damage_reduction: *damage_reduction,
            mental_as_physical: *mental_as_physical,
            toggled: false,
            applied: Vec::new(),
            serial: 0,
            used: false,
            aid_used: vec![false; roll_aids.len()],
        })
    }

    pub fn serial(&self) -> u32 {
        self.serial
    }

    /// Whether its holder can set it off now, on their turn, with the haunt not yet
    /// started.
    pub fn is_usable(&self) -> bool {
        self.can_use_now(false)
    }

    /// Whether its holder can set it off now, given whether the haunt has been revealed.
    pub fn can_use_now(&self, haunt_started: bool) -> bool {
        if self.after_haunt_only && !haunt_started {
            return false;
        }
        match self.use_ {
            ItemUse::OnDemand => true,
            ItemUse::Reusable => !self.used,
            ItemUse::Passive | ItemUse::Pickup => false,
        }
    }

    /// Whether it can be dropped, discarded or lost by choice.
    pub fn can_drop(&self) -> bool {
        self.droppable
    }
}

#[derive(Debug, Clone, Default, serde::Deserialize, serde::Serialize)]
pub struct Inventory {
    /// In the order they were found.
    items: Vec<Item>,
    next_serial: u32,
    /// A number written down by an event, to use in place of dice for one roll.
    stored: Option<u32>,
    /// The bonus for holding a set of items is in force.
    set_active: bool,
    /// The set bonus has been lost once and does not come back.
    set_done: bool,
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

    /// Switches an item on or off, and says which it is now.
    pub fn toggle(&mut self, serial: u32) -> Option<bool> {
        let item = self.get_mut(serial)?;
        item.toggled = !item.toggled;
        Some(item.toggled)
    }

    /// Whether the card with this id is held.
    pub fn holds(&self, id: &str) -> bool {
        self.items.iter().any(|item| item.id == id)
    }

    pub fn has_companion(&self) -> bool {
        self.items.iter().any(|item| item.companion)
    }

    /// Item cards held, not counting omens.
    pub fn item_cards(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|item| !item.omen)
    }

    /// Takes the item, with its bonus to the holder's stats, which never kills. The effects
    /// in its `on_gain` are the caller's to carry out.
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
        self.check_set(stats);
    }

    /// Gives the bonus for holding every item of a set, if it is complete.
    fn check_set(&mut self, stats: &mut Stats) {
        if self.set_active || self.set_done {
            return;
        }
        let complete = self.items.iter().find_map(|item| {
            let set = item.set_bonus.as_ref()?;
            set.items
                .iter()
                .all(|id| self.holds(id))
                .then_some(set.amount)
        });
        if let Some(amount) = complete {
            self.set_active = true;
            for stat in Stat::ALL {
                stats.get_mut(stat).adjust_alive(amount as i32);
            }
        }
    }

    /// Takes the item away, undoing its bonus as far as that does not kill, and doing what
    /// it says on losing it. This is for items used up and for those given up.
    pub fn remove(&mut self, serial: u32, stats: &mut Stats) -> Option<Item> {
        let index = self.items.iter().position(|item| item.serial == serial)?;
        let item = self.items.remove(index);
        for &(stat, steps) in &item.applied {
            stats.get_mut(stat).adjust_alive(-steps);
        }
        for effect in &item.on_lose {
            match effect {
                Effect::Gain { stat, amount } => {
                    stats.get_mut(*stat).adjust_alive(*amount as i32);
                }
                Effect::Lose { stat, amount } => {
                    stats.get_mut(*stat).adjust_alive(-(*amount as i32));
                }
                _ => {}
            }
        }
        if self.set_active
            && let Some(set) = &item.set_bonus
            && set.items.contains(&item.id)
        {
            self.set_active = false;
            self.set_done = true;
            for stat in Stat::ALL {
                stats.get_mut(stat).adjust_alive(-(set.amount as i32));
            }
        }
        Some(item)
    }

    /// Like [`Self::remove`], but an item that cannot be dropped stays.
    pub fn lose(&mut self, serial: u32, stats: &mut Stats) -> Option<Item> {
        if !self.get(serial)?.droppable {
            return None;
        }
        self.remove(serial, stats)
    }

    /// Takes an item that someone steals, if it can be stolen.
    pub fn steal(&mut self, serial: u32, stats: &mut Stats) -> Option<Item> {
        if !self.get(serial)?.stealable {
            return None;
        }
        self.remove(serial, stats)
    }

    /// Loses one of the items that can be lost.
    pub fn lose_random(&mut self, stats: &mut Stats, rng: &mut fastrand::Rng) -> Option<Item> {
        let losable = self.items.iter().filter(|item| item.droppable);
        let serials: Vec<u32> = losable.map(Item::serial).collect();
        let serial = rng.choice(serials)?;
        self.remove(serial, stats)
    }

    /// Discards one of the item cards (not omens) at random, whatever can be dropped.
    pub fn discard_random_item(
        &mut self,
        stats: &mut Stats,
        rng: &mut fastrand::Rng,
    ) -> Option<Item> {
        let serials: Vec<u32> = self.item_cards().map(Item::serial).collect();
        let serial = rng.choice(serials)?;
        self.remove(serial, stats)
    }

    /// The ids of everything held.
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
            item.aid_used.iter_mut().for_each(|used| *used = false);
        }
    }

    /// More dice for a check of this stat, in a roll of this kind.
    pub fn extra_dice(&self, stat: Stat, kind: RollKind) -> u32 {
        self.items
            .iter()
            .filter_map(|item| item.extra_dice.as_ref())
            .filter(|extra| extra.stats.contains(&stat))
            .filter(|extra| extra.only.is_none_or(|only| only == kind))
            .map(|extra| extra.count)
            .sum()
    }

    /// The roll aids that work on a roll with these kinds, before it or after it.
    pub fn aids(&self, kinds: &[RollKind], before: bool) -> Vec<AidOffer> {
        let mut offers = Vec::new();
        for item in &self.items {
            for (index, aid) in item.roll_aids.iter().enumerate() {
                let listed = aid_kinds(aid);
                let fits = listed.is_empty() || listed.iter().any(|kind| kinds.contains(kind));
                let spent = aid_once(aid) && item.aid_used.get(index).copied().unwrap_or(false);
                let offer = AidOffer {
                    serial: item.serial,
                    index,
                    name: item.name.clone(),
                    aid: aid.clone(),
                };
                if fits && !spent && offer.before() == before {
                    offers.push(offer);
                }
            }
        }
        offers
    }

    /// Marks an aid as used. Returns whether its item is to be discarded.
    pub fn use_aid(&mut self, serial: u32, index: usize) -> bool {
        let Some(item) = self.get_mut(serial) else {
            return false;
        };
        if let Some(used) = item.aid_used.get_mut(index) {
            *used = true;
        }
        item.roll_aids.get(index).is_some_and(aid_discards)
    }

    /// Takes off this much of damage of this kind taken.
    pub fn damage_reduction(&self, kind: DamageKind) -> u32 {
        self.items
            .iter()
            .filter_map(|item| item.damage_reduction.as_ref())
            .filter(|reduction| reduction.kind == kind)
            .map(|reduction| reduction.amount)
            .sum()
    }

    /// Whether mental damage may be taken as physical.
    pub fn mental_as_physical(&self) -> bool {
        self.items.iter().any(|item| item.mental_as_physical)
    }

    /// Whether the holder is immune to what this room does.
    pub fn immune_in(&self, room: &str) -> bool {
        self.items
            .iter()
            .any(|item| item.immune_in.iter().any(|id| id == room))
    }

    /// More rooms that can be entered each turn.
    pub fn extra_moves(&self) -> u32 {
        self.items.iter().map(|item| item.moves).sum()
    }

    /// The number written down for a later roll, if any.
    pub fn stored(&self) -> Option<u32> {
        self.stored
    }

    pub fn store(&mut self, total: u32) {
        self.stored = Some(total);
    }

    /// Uses up the number written down.
    pub fn take_stored(&mut self) -> Option<u32> {
        self.stored.take()
    }

    /// The weapon with the most to give on an attack with this stat.
    pub fn weapons(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|item| item.weapon.is_some())
    }
}
