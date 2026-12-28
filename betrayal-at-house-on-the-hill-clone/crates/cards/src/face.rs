//! A face is what gets resolved: the chart and effects of a card, or of something a card
//! left behind.

use data::{Card, Condition, Effect, Fixture, ItemUse, Outcome, Redirect, Stat, Who};

use crate::Item;

/// What sort of thing is being resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub enum Banner {
    Event,
    Item,
    Omen,
    /// Something in the room.
    Fixture,
    /// Something on the character, at the start of their turn.
    Condition,
    /// What an attack did to the one who lost it.
    Attack,
}

impl Banner {
    pub fn title(self) -> &'static str {
        match self {
            Self::Event => "Event",
            Self::Item => "Item",
            Self::Omen => "Omen",
            Self::Fixture => "In this room",
            Self::Condition => "Your turn",
            Self::Attack => "Attack",
        }
    }
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct Face {
    pub banner: Banner,
    pub name: String,
    /// The story lines under the name; empty for what is not a card.
    pub flavor: String,
    pub text: String,
    /// The id of the card pictured.
    pub icon: Option<String>,
    /// Set if the card can be left alone.
    pub prompt: Option<String>,
    pub check: Vec<Stat>,
    pub roll: Option<u32>,
    /// The roll is not the roller's own, such as a monster's: their roll aids are not offered.
    pub aidless: bool,
    pub who: Who,
    /// For `Who::Exposed`: the rooms that count besides those with outside-facing windows.
    pub who_rooms: Vec<String>,
    /// Dice added or taken away in these rooms.
    pub dice_modifiers: Vec<(String, i32)>,
    pub redirect: Option<Redirect>,
    pub outcomes: Vec<Outcome>,
    pub effects: Vec<Effect>,
    /// Left in the room.
    pub fixture: Option<Fixture>,
    /// Left on the character.
    pub condition: Option<Condition>,
    /// Goes into the inventory.
    /// Its damage cannot take a trait to the skull.
    pub spares: bool,
    pub item: Option<Item>,
}

impl Face {
    fn blank(banner: Banner, name: &str, text: &str) -> Self {
        Self {
            banner,
            name: name.to_owned(),
            flavor: String::new(),
            text: text.to_owned(),
            icon: None,
            prompt: None,
            check: Vec::new(),
            roll: None,
            aidless: false,
            who: Who::You,
            who_rooms: Vec::new(),
            dice_modifiers: Vec::new(),
            redirect: None,
            outcomes: Vec::new(),
            effects: Vec::new(),
            fixture: None,
            condition: None,
            item: None,
            spares: false,
        }
    }

    /// A card as it is drawn.
    pub fn drawn(card: &Card) -> Self {
        match card {
            Card::Event {
                id,
                name,
                flavor,
                text,
                who,
                who_rooms,
                dice_modifiers,
                redirect,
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
                flavor: flavor.clone().unwrap_or_default(),
                prompt: prompt.clone(),
                check: check.clone(),
                roll: *roll,
                who: who.unwrap_or(Who::You),
                who_rooms: who_rooms.clone(),
                dice_modifiers: dice_modifiers
                    .iter()
                    .map(|modifier| (modifier.room.clone(), modifier.dice))
                    .collect(),
                redirect: *redirect,
                outcomes: outcomes.clone(),
                effects: effects.clone(),
                fixture: fixture.clone(),
                condition: condition.clone(),
                ..Self::blank(Banner::Event, name, text)
            },
            Card::Item {
                id,
                name,
                flavor,
                text,
                use_,
                check,
                roll,
                outcomes,
                effects,
                ..
            }
            | Card::Omen {
                id,
                name,
                flavor,
                text,
                use_,
                check,
                roll,
                outcomes,
                effects,
                ..
            } => {
                let banner = if matches!(card, Card::Omen { .. }) {
                    Banner::Omen
                } else {
                    Banner::Item
                };
                let face = Self {
                    icon: Some(id.clone()),
                    flavor: flavor.clone().unwrap_or_default(),
                    ..Self::blank(banner, name, text)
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
            flavor: item.flavor.clone(),
            check: item.check.clone(),
            roll: item.roll,
            outcomes: item.outcomes.clone(),
            effects: item.effects.clone(),
            ..Self::blank(
                if item.omen {
                    Banner::Omen
                } else {
                    Banner::Item
                },
                &item.name,
                &item.text,
            )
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

/// What an attack comes to for the one hurt by it: a face that takes `effects`.
pub fn combat_face(name: &str, text: &str, effects: Vec<Effect>) -> Face {
    Face {
        effects,
        ..Face::blank(Banner::Attack, name, text)
    }
}

/// A roll of one stat for the one it is made for, with what each total comes to.
pub fn check_face(name: &str, text: &str, stat: Stat, outcomes: Vec<Outcome>) -> Face {
    Face {
        check: vec![stat],
        outcomes,
        ..Face::blank(Banner::Attack, name, text)
    }
}

/// The haunt roll that follows a turn in which `omen` was drawn: `omens` have been drawn
/// in all, and the haunt starts on a total below that. It is the chart alone; the caller
/// starts the haunt.
pub fn haunt_roll_face(omen: &str, omens: u32, dice: u32) -> Face {
    let have = if omens == 1 { "omen has" } else { "omens have" };
    let row = |at_least, text: &str| Outcome {
        at_least,
        effects: Vec::new(),
        text: Some(text.to_owned()),
    };
    let text =
        format!("{omens} {have} been revealed so far. Roll {omens} or more to hold off the haunt.");
    Face {
        icon: Some(omen.to_owned()),
        roll: Some(dice),
        outcomes: vec![
            row(omens, "The house stays quiet, for now"),
            row(0, "The haunt begins!"),
        ],
        ..Face::blank(Banner::Omen, "Haunt Roll", &text)
    }
}

/// The check to shake off a condition.
pub fn condition_face(name: &str, text: &str, condition: &Condition) -> Face {
    // A condition others can free the holder from is shaken off by the holder's own try
    // at the same roll.
    let rolled = condition.check.zip(condition.at_least).or_else(|| {
        let freeing = condition.freeable_by_others.as_ref()?;
        Some((freeing.check, freeing.at_least))
    });
    match rolled {
        Some((check, at_least)) => Face {
            check: vec![check],
            outcomes: vec![
                Outcome {
                    at_least,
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
        },
        None => Face {
            effects: condition.each_turn.clone(),
            ..Face::blank(Banner::Condition, name, text)
        },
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
