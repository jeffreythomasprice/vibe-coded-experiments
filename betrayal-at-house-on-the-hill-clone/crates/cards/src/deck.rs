//! The shuffled piles cards are drawn from.

use data::{Card, CardKind, GameData};

#[derive(Debug, Clone, Default)]
struct Pile {
    /// Drawn from the end; places in [`Decks::cards`].
    draw: Vec<usize>,
    discard: Vec<usize>,
}

/// The event deck and the item deck.
#[derive(Debug, Clone)]
pub struct Decks {
    cards: Vec<Card>,
    events: Pile,
    items: Pile,
}

impl Decks {
    pub fn new(data: &GameData, rng: &mut fastrand::Rng) -> Self {
        let mut events = Pile::default();
        let mut items = Pile::default();
        for (index, card) in data.cards.iter().enumerate() {
            match card {
                Card::Event { .. } => events.draw.push(index),
                Card::Item { .. } => items.draw.push(index),
            }
        }
        rng.shuffle(&mut events.draw);
        rng.shuffle(&mut items.draw);
        Self {
            cards: data.cards.clone(),
            events,
            items,
        }
    }

    /// The pile of a kind of card. There is none for omens, which are not dealt yet.
    fn pile(&mut self, kind: CardKind) -> Option<&mut Pile> {
        match kind {
            CardKind::Event => Some(&mut self.events),
            CardKind::Item => Some(&mut self.items),
            CardKind::Omen => None,
        }
    }

    /// The next card, shuffling the discards back in if the pile has run out. `None` if
    /// every card of this kind is in play.
    pub fn draw(&mut self, kind: CardKind, rng: &mut fastrand::Rng) -> Option<Card> {
        let pile = self.pile(kind)?;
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
        let kind = match &self.cards[index] {
            Card::Event { .. } => CardKind::Event,
            Card::Item { .. } => CardKind::Item,
        };
        if let Some(pile) = self.pile(kind) {
            pile.discard.push(index);
        }
    }

    /// Puts this card on top of its pile, to be drawn next. For tests.
    pub fn stack(&mut self, id: &str) -> bool {
        let Some(index) = self.cards.iter().position(|card| card.id() == id) else {
            return false;
        };
        let pile = match &self.cards[index] {
            Card::Event { .. } => &mut self.events,
            Card::Item { .. } => &mut self.items,
        };
        pile.draw.retain(|&other| other != index);
        pile.draw.push(index);
        true
    }

    /// How many cards are left to draw before a reshuffle.
    pub fn len(&self, kind: CardKind) -> usize {
        match kind {
            CardKind::Event => self.events.draw.len(),
            CardKind::Item => self.items.draw.len(),
            CardKind::Omen => 0,
        }
    }
}
