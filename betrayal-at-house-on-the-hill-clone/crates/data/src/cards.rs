//! Helpers on cards and stats, and the checks of them that a schema cannot express.

use crate::{Card, Effect, GameData, Icon, Invalid, Outcome, Stat};

impl Stat {
    /// In the order they are shown.
    pub const ALL: [Self; 4] = [Self::Might, Self::Speed, Self::Sanity, Self::Knowledge];

    pub fn name(self) -> &'static str {
        match self {
            Self::Might => "Might",
            Self::Speed => "Speed",
            Self::Sanity => "Sanity",
            Self::Knowledge => "Knowledge",
        }
    }
}

impl Card {
    pub fn id(&self) -> &str {
        match self {
            Self::Event { id, .. } | Self::Item { id, .. } => id,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Event { name, .. } | Self::Item { name, .. } => name,
        }
    }

    pub fn text(&self) -> &str {
        match self {
            Self::Event { text, .. } | Self::Item { text, .. } => text,
        }
    }
}

impl GameData {
    pub fn card(&self, id: &str) -> Option<&Card> {
        self.cards.iter().find(|card| card.id() == id)
    }

    /// Every one-tile picture: the interface's symbols, then the cards'.
    pub fn all_icons(&self) -> Vec<Icon> {
        let cards = self.cards.iter().map(|card| {
            let (Card::Event { id, name, icon, .. } | Card::Item { id, name, icon, .. }) = card;
            Icon {
                id: id.clone(),
                name: name.clone(),
                description: icon.clone(),
            }
        });
        self.icons.iter().cloned().chain(cards).collect()
    }

    pub(crate) fn validate_cards(&self) -> Result<(), Invalid> {
        for (index, card) in self.cards.iter().enumerate() {
            let id = card.id();
            let bad = |problem: &'static str| Invalid::Card {
                card: id.to_owned(),
                problem,
            };
            if self.cards[..index].iter().any(|other| other.id() == id) {
                return Err(bad("the id is used twice"));
            }
            if self.things.iter().any(|thing| thing.id == id)
                || self.icons.iter().any(|icon| icon.id == id)
            {
                return Err(bad("a thing or icon has this id"));
            }
            let (check, roll, outcomes, effects) = match card {
                Card::Event {
                    check,
                    roll,
                    outcomes,
                    effects,
                    fixture,
                    condition,
                    ..
                } => {
                    if let Some(fixture) = fixture {
                        let rolled = fixture.check.is_some();
                        chart(rolled, &fixture.outcomes).map_err(bad)?;
                        damage(&fixture.effects, &fixture.outcomes).map_err(bad)?;
                    }
                    if let Some(condition) = condition {
                        damage(&condition.each_turn, &[]).map_err(bad)?;
                    }
                    (check, roll, outcomes, effects)
                }
                Card::Item {
                    check,
                    roll,
                    outcomes,
                    effects,
                    each_turn,
                    ..
                } => {
                    damage(each_turn, &[]).map_err(bad)?;
                    (check, roll, outcomes, effects)
                }
            };
            if !check.is_empty() && roll.is_some() {
                return Err(bad("has both a check and a roll"));
            }
            chart(!check.is_empty() || roll.is_some(), outcomes).map_err(bad)?;
            damage(effects, outcomes).map_err(bad)?;
        }
        Ok(())
    }
}

/// A chart goes with a roll, runs downwards and covers every total.
fn chart(rolled: bool, outcomes: &[Outcome]) -> Result<(), &'static str> {
    if rolled != !outcomes.is_empty() {
        return Err("a roll and outcomes go together");
    }
    if !outcomes.windows(2).all(|p| p[0].at_least > p[1].at_least) {
        return Err("outcomes must run from the highest down");
    }
    if outcomes.last().is_some_and(|last| last.at_least != 0) {
        return Err("the last outcome must be at_least 0");
    }
    Ok(())
}

fn damage(effects: &[Effect], outcomes: &[Outcome]) -> Result<(), &'static str> {
    let all = effects
        .iter()
        .chain(outcomes.iter().flat_map(|outcome| &outcome.effects));
    for effect in all {
        if let Effect::Damage { amount, dice, .. } = effect
            && amount.is_some() == dice.is_some()
        {
            return Err("damage needs an amount or dice, not both");
        }
    }
    Ok(())
}
