//! The shuffled piles cards are drawn from.

use data::{Card, CardKind, GameData};

#[derive(Debug, Clone, Default, serde::Deserialize, serde::Serialize)]
struct Pile {
    /// Drawn from the end; places in [`Decks::cards`].
    draw: Vec<usize>,
    discard: Vec<usize>,
}

/// The event, item and omen decks.
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct Decks {
    cards: Vec<Card>,
    events: Pile,
    items: Pile,
    omens: Pile,
}

/// What of the decks changes as a game goes on: the piles, whose places are in
/// [`Decks::cards`] (the cards themselves are the game data's, and are not repeated).
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct Piles {
    events: Pile,
    items: Pile,
    omens: Pile,
}

impl Decks {
    /// The piles alone, to be saved.
    pub fn piles(&self) -> Piles {
        Piles {
            events: self.events.clone(),
            items: self.items.clone(),
            omens: self.omens.clone(),
        }
    }

    /// The decks as they were when [`Decks::piles`] was taken, with `cards` the data's.
    pub fn from_piles(cards: &[Card], piles: Piles) -> Self {
        Self {
            cards: cards.to_vec(),
            events: piles.events,
            items: piles.items,
            omens: piles.omens,
        }
    }

    /// The same decks with no telling what comes next: how many cards each pile holds
    /// stays, but not which.
    pub fn hidden(&self) -> Self {
        let blank = |pile: &Pile| Pile {
            draw: vec![0; pile.draw.len()],
            discard: pile.discard.clone(),
        };
        Self {
            cards: self.cards.clone(),
            events: blank(&self.events),
            items: blank(&self.items),
            omens: blank(&self.omens),
        }
    }

    pub fn new(data: &GameData, rng: &mut fastrand::Rng) -> Self {
        let mut events = Pile::default();
        let mut items = Pile::default();
        let mut omens = Pile::default();
        for (index, card) in data.cards.iter().enumerate() {
            match card {
                Card::Event { .. } => events.draw.push(index),
                Card::Item { .. } => items.draw.push(index),
                Card::Omen { .. } => omens.draw.push(index),
            }
        }
        rng.shuffle(&mut events.draw);
        rng.shuffle(&mut items.draw);
        rng.shuffle(&mut omens.draw);
        Self {
            cards: data.cards.clone(),
            events,
            items,
            omens,
        }
    }

    fn pile(&mut self, kind: CardKind) -> &mut Pile {
        match kind {
            CardKind::Event => &mut self.events,
            CardKind::Item => &mut self.items,
            CardKind::Omen => &mut self.omens,
        }
    }

    /// The next card, shuffling the discards back in if the pile has run out. `None` if
    /// every card of this kind is in play.
    pub fn draw(&mut self, kind: CardKind, rng: &mut fastrand::Rng) -> Option<Card> {
        let pile = self.pile(kind);
        if pile.draw.is_empty() {
            pile.draw.append(&mut pile.discard);
            rng.shuffle(&mut pile.draw);
        }
        let index = pile.draw.pop()?;
        self.cards.get(index).cloned()
    }

    /// Puts a drawn card that is done with on its discard pile.
    pub fn discard(&mut self, id: &str) {
        let Some(index) = self.cards.iter().position(|card| card.id() == id) else {
            return;
        };
        let kind = self.cards[index].kind();
        self.pile(kind).discard.push(index);
    }

    /// Puts a drawn card under its pile, to be drawn last.
    pub fn bury(&mut self, id: &str) {
        let Some(index) = self.cards.iter().position(|card| card.id() == id) else {
            return;
        };
        let kind = self.cards[index].kind();
        self.pile(kind).draw.insert(0, index);
    }

    /// Puts this card on top of its pile, to be drawn next. For tests.
    pub fn stack(&mut self, id: &str) -> bool {
        let Some(index) = self.cards.iter().position(|card| card.id() == id) else {
            return false;
        };
        let kind = self.cards[index].kind();
        let pile = self.pile(kind);
        pile.draw.retain(|&other| other != index);
        pile.draw.push(index);
        true
    }

    /// Takes every card of this kind out of play, so that none can be drawn. For tests that
    /// do not want the cards in the way.
    pub fn remove_all(&mut self, kind: CardKind) {
        let pile = self.pile(kind);
        pile.draw.clear();
        pile.discard.clear();
    }

    /// How many cards are left to draw before a reshuffle.
    pub fn len(&self, kind: CardKind) -> usize {
        match kind {
            CardKind::Event => self.events.draw.len(),
            CardKind::Item => self.items.draw.len(),
            CardKind::Omen => self.omens.draw.len(),
        }
    }

    /// How many cards of this kind have been discarded or are held.
    pub fn discarded(&self, kind: CardKind) -> usize {
        match kind {
            CardKind::Event => self.events.discard.len(),
            CardKind::Item => self.items.discard.len(),
            CardKind::Omen => self.omens.discard.len(),
        }
    }

    /// Puts a card back on its pile, shuffled in among the rest, as when an explorer gives
    /// one to the stack.
    pub fn put_back(&mut self, id: &str, rng: &mut fastrand::Rng) {
        let Some(index) = self.cards.iter().position(|card| card.id() == id) else {
            return;
        };
        let kind = self.cards[index].kind();
        let pile = self.pile(kind);
        pile.discard.retain(|&other| other != index);
        pile.draw.push(index);
        rng.shuffle(&mut pile.draw);
    }

    /// Finds the card with this id in its pile (or its discards), takes it out and puts it
    /// on top, shuffling the rest. Returns whether it was there to find.
    pub fn search(&mut self, id: &str, rng: &mut fastrand::Rng) -> bool {
        let Some(index) = self.cards.iter().position(|card| card.id() == id) else {
            return false;
        };
        let kind = self.cards[index].kind();
        let pile = self.pile(kind);
        let found = pile.draw.contains(&index) || pile.discard.contains(&index);
        if found {
            pile.draw.retain(|&other| other != index);
            pile.discard.retain(|&other| other != index);
            rng.shuffle(&mut pile.draw);
            pile.draw.push(index);
        }
        found
    }

    /// Whether the card with this id is on its discard pile.
    pub fn is_discarded(&self, id: &str) -> bool {
        [&self.events, &self.items, &self.omens]
            .into_iter()
            .flat_map(|pile| &pile.discard)
            .any(|&index| self.cards.get(index).is_some_and(|card| card.id() == id))
    }

    /// Whether the card with this id is still to be drawn.
    pub fn is_undrawn(&self, id: &str) -> bool {
        [&self.events, &self.items, &self.omens]
            .into_iter()
            .flat_map(|pile| &pile.draw)
            .any(|&index| self.cards.get(index).is_some_and(|card| card.id() == id))
    }

    /// The ids of the cards still to be drawn from a pile, the next first.
    pub fn undrawn(&self, kind: CardKind) -> Vec<&str> {
        self.peek(kind, usize::MAX)
    }

    /// Puts these cards of a pile on its top in this order, the first to be drawn next.
    /// Ids that are not in the pile are ignored.
    pub fn arrange(&mut self, kind: CardKind, order: &[String]) {
        let places: Vec<usize> = order
            .iter()
            .filter_map(|id| self.cards.iter().position(|card| card.id() == id))
            .collect();
        let pile = self.pile(kind);
        let places: Vec<usize> = places
            .into_iter()
            .filter(|place| pile.draw.contains(place))
            .collect();
        pile.draw.retain(|place| !places.contains(place));
        pile.draw.extend(places.into_iter().rev());
    }

    /// The ids of the top cards of a pile, the next to be drawn first.
    pub fn peek(&self, kind: CardKind, count: usize) -> Vec<&str> {
        let pile = match kind {
            CardKind::Event => &self.events,
            CardKind::Item => &self.items,
            CardKind::Omen => &self.omens,
        };
        pile.draw
            .iter()
            .rev()
            .take(count)
            .filter_map(|&index| self.cards.get(index))
            .map(Card::id)
            .collect()
    }
}
