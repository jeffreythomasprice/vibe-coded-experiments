//! A face is what gets resolved: the chart and effects of a card, or of something a card
//! left behind.

use data::{Card, Condition, Effect, Fixture, ItemUse, Outcome, Stat, Who};

use crate::Item;

/// What sort of thing is being resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Banner {
    Event,
    Item,
    /// Something in the room.
    Fixture,
    /// Something on the character, at the start of their turn.
    Condition,
}

impl Banner {
    pub fn title(self) -> &'static str {
        match self {
            Self::Event => "Event",
            Self::Item => "Item",
            Self::Fixture => "In this room",
            Self::Condition => "Your turn",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Face {
    pub banner: Banner,
    pub name: String,
    pub text: String,
    /// The id of the card pictured.
    pub icon: Option<String>,
    /// Set if the card can be left alone.
    pub prompt: Option<String>,
    pub check: Vec<Stat>,
    pub roll: Option<u32>,
    pub who: Who,
    pub outcomes: Vec<Outcome>,
    pub effects: Vec<Effect>,
    /// Left in the room.
    pub fixture: Option<Fixture>,
    /// Left on the character.
    pub condition: Option<Condition>,
    /// Goes into the inventory.
    pub item: Option<Item>,
}

impl Face {
    fn blank(banner: Banner, name: &str, text: &str) -> Self {
        Self {
            banner,
            name: name.to_owned(),
            text: text.to_owned(),
            icon: None,
            prompt: None,
            check: Vec::new(),
            roll: None,
            who: Who::You,
            outcomes: Vec::new(),
            effects: Vec::new(),
            fixture: None,
            condition: None,
            item: None,
        }
    }

    /// A card as it is drawn.
    pub fn drawn(card: &Card) -> Self {
        match card {
            Card::Event {
                id,
                name,
                text,
                who,
                prompt,
                check,
                roll,
                outcomes,
                effects,
                fixture,
                condition,
                ..
            } => Self {
                icon: Some(id.clone()),
                prompt: prompt.clone(),
                check: check.clone(),
                roll: *roll,
                who: who.unwrap_or(Who::You),
                outcomes: outcomes.clone(),
                effects: effects.clone(),
                fixture: fixture.clone(),
                condition: condition.clone(),
                ..Self::blank(Banner::Event, name, text)
            },
            Card::Item {
                id,
                name,
                text,
                use_,
                check,
                roll,
                outcomes,
                effects,
                ..
            } => {
                let face = Self {
                    icon: Some(id.clone()),
                    ..Self::blank(Banner::Item, name, text)
                };
                if *use_ == ItemUse::Pickup {
                    Self {
                        check: check.clone(),
                        roll: *roll,
                        outcomes: outcomes.clone(),
                        effects: effects.clone(),
                        ..face
                    }
                } else {
                    Self {
                        item: Item::from_card(card),
                        ..face
                    }
                }
            }
        }
    }

    /// A held item being used.
    pub fn using(item: &Item) -> Self {
        Self {
            icon: Some(item.id.clone()),
            check: item.check.clone(),
            roll: item.roll,
            outcomes: item.outcomes.clone(),
            effects: item.effects.clone(),
            ..Self::blank(Banner::Item, &item.name, &item.text)
        }
    }
}

/// The face of something left in a room, called `name`.
pub fn fixture_face(name: &str, text: &str, fixture: &Fixture) -> Face {
    Face {
        check: fixture.check.into_iter().collect(),
        roll: fixture.roll,
        outcomes: fixture.outcomes.clone(),
        effects: fixture.effects.clone(),
        ..Face::blank(Banner::Fixture, name, text)
    }
}

/// The check to shake off a condition.
pub fn condition_face(name: &str, text: &str, condition: &Condition) -> Face {
    Face {
        check: vec![condition.check],
        outcomes: vec![
            Outcome {
                at_least: condition.at_least,
                effects: vec![Effect::Cure],
                text: None,
            },
            Outcome {
                at_least: 0,
                effects: condition.each_turn.clone(),
                text: None,
            },
        ],
        ..Face::blank(Banner::Condition, name, text)
    }
}

/// What a held item does at the start of its holder's turn.
pub fn upkeep_face(item: &Item) -> Face {
    Face {
        icon: Some(item.id.clone()),
        effects: item.each_turn.clone(),
        ..Face::blank(Banner::Condition, &item.name, &item.text)
    }
}
