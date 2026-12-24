//! Helpers on cards and stats, and the checks of them that a schema cannot express.

use crate::{Card, CardKind, Effect, Fixture, GameData, Icon, Invalid, Outcome, Stat, Test};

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

    /// Might and Speed are the physical traits, Sanity and Knowledge the mental ones.
    pub fn is_physical(self) -> bool {
        matches!(self, Self::Might | Self::Speed)
    }
}

impl Card {
    pub fn id(&self) -> &str {
        match self {
            Self::Event { id, .. } | Self::Item { id, .. } | Self::Omen { id, .. } => id,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Event { name, .. } | Self::Item { name, .. } | Self::Omen { name, .. } => name,
        }
    }

    pub fn text(&self) -> &str {
        match self {
            Self::Event { text, .. } | Self::Item { text, .. } | Self::Omen { text, .. } => text,
        }
    }

    pub fn icon(&self) -> &str {
        match self {
            Self::Event { icon, .. } | Self::Item { icon, .. } | Self::Omen { icon, .. } => icon,
        }
    }

    /// Which deck it belongs to.
    pub fn kind(&self) -> CardKind {
        match self {
            Self::Event { .. } => CardKind::Event,
            Self::Item { .. } => CardKind::Item,
            Self::Omen { .. } => CardKind::Omen,
        }
    }
}

/// Every effect inside these, however deeply `for`, `either`, `if` and charts nest them.
pub fn all_effects<'a>(effects: &'a [Effect], out: &mut Vec<&'a Effect>) {
    for effect in effects {
        out.push(effect);
        match effect {
            Effect::For { effects, .. } => all_effects(effects, out),
            Effect::Either { options } => {
                for option in options {
                    all_effects(&option.effects, out);
                }
            }
            Effect::If { then, else_, .. } => {
                all_effects(then, out);
                all_effects(else_, out);
            }
            Effect::RollEachTrait { fail, all_pass, .. } => {
                all_effects(fail, out);
                all_effects(all_pass, out);
            }
            Effect::RollChart { outcomes, .. } => {
                for outcome in outcomes {
                    all_effects(&outcome.effects, out);
                }
            }
            _ => {}
        }
    }
}

/// The pieces of a card's definition that hold effects, whatever its kind.
struct Parts<'a> {
    check: &'a [Stat],
    roll: Option<u32>,
    outcomes: &'a [Outcome],
    effects: &'a [Effect],
    /// Effects kept elsewhere on the card, which are not part of its chart.
    extra: Vec<&'a [Effect]>,
    fixtures: Vec<&'a Fixture>,
}

impl Card {
    fn parts(&self) -> Parts<'_> {
        match self {
            Self::Event {
                check,
                roll,
                outcomes,
                effects,
                fixture,
                condition,
                ..
            } => Parts {
                check,
                roll: *roll,
                outcomes,
                effects,
                extra: condition
                    .iter()
                    .map(|condition| &condition.each_turn[..])
                    .collect(),
                fixtures: fixture.iter().collect(),
            },
            Self::Item {
                check,
                roll,
                outcomes,
                effects,
                each_turn,
                on_gain,
                on_lose,
                steal_penalty,
                weapon,
                ..
            }
            | Self::Omen {
                check,
                roll,
                outcomes,
                effects,
                each_turn,
                on_gain,
                on_lose,
                steal_penalty,
                weapon,
                ..
            } => Parts {
                check,
                roll: *roll,
                outcomes,
                effects,
                extra: [each_turn, on_gain, on_lose, steal_penalty]
                    .into_iter()
                    .map(|list| &list[..])
                    .chain(weapon.iter().map(|weapon| &weapon.cost[..]))
                    .collect(),
                fixtures: Vec::new(),
            },
        }
    }
}

impl GameData {
    pub fn card(&self, id: &str) -> Option<&Card> {
        self.cards.iter().find(|card| card.id() == id)
    }

    pub fn token(&self, id: &str) -> Option<&crate::Token> {
        self.tokens.iter().find(|token| token.id == id)
    }

    /// Every one-tile picture: the interface's symbols, then the cards' and the tokens'.
    pub fn all_icons(&self) -> Vec<Icon> {
        let cards = self.cards.iter().map(|card| Icon {
            id: card.id().to_owned(),
            name: card.name().to_owned(),
            description: card.icon().to_owned(),
        });
        let tokens = self.tokens.iter().map(|token| Icon {
            id: token.id.clone(),
            name: token.name.clone(),
            description: token.icon.clone(),
        });
        // What haunts bring with them. Haunts that share a thing share its picture.
        let haunted = self.haunt_defs.iter().flat_map(|def| {
            let tokens = def.tokens.iter().map(|token| Icon {
                id: token.id.clone(),
                name: token.name.clone(),
                description: token.icon.clone(),
            });
            // An item with no description has no picture of its own.
            let items = def.items.iter().filter_map(|item| {
                Some(Icon {
                    id: item.id.clone(),
                    name: item.name.clone(),
                    description: item.icon.clone()?,
                })
            });
            tokens.chain(items)
        });
        let mut icons: Vec<Icon> = self
            .icons
            .iter()
            .cloned()
            .chain(cards)
            .chain(tokens)
            .collect();
        for icon in haunted {
            if !icons.iter().any(|other| other.id == icon.id) {
                icons.push(icon);
            }
        }
        icons
    }

    pub(crate) fn validate_cards(&self) -> Result<(), Invalid> {
        let unused = |id: &str| {
            !(self.things.iter().any(|thing| thing.id == id)
                || self.icons.iter().any(|icon| icon.id == id)
                || self.rooms.iter().any(|room| room.id == id))
        };
        for (index, token) in self.tokens.iter().enumerate() {
            let bad = |problem: &'static str| Invalid::Card {
                card: token.id.clone(),
                problem,
            };
            if self.tokens[..index]
                .iter()
                .any(|other| other.id == token.id)
            {
                return Err(bad("the token id is used twice"));
            }
            if !unused(&token.id) || self.card(&token.id).is_some() {
                return Err(bad("a thing, icon, room or card has this id"));
            }
            if let Some(fixture) = &token.use_ {
                self.validate_fixture(fixture).map_err(bad)?;
            }
            self.check_figure(token).map_err(bad)?;
        }
        for (index, card) in self.cards.iter().enumerate() {
            let id = card.id();
            let bad = |problem: &'static str| Invalid::Card {
                card: id.to_owned(),
                problem,
            };
            if self.cards[..index].iter().any(|other| other.id() == id) {
                return Err(bad("the id is used twice"));
            }
            if !unused(id) {
                return Err(bad("a thing, icon or room has this id"));
            }
            let parts = card.parts();
            if !parts.check.is_empty() && parts.roll.is_some() {
                return Err(bad("has both a check and a roll"));
            }
            chart(
                !parts.check.is_empty() || parts.roll.is_some(),
                parts.outcomes,
            )
            .map_err(bad)?;
            for fixture in &parts.fixtures {
                self.validate_fixture(fixture).map_err(bad)?;
            }
            let mut all = Vec::new();
            all_effects(parts.effects, &mut all);
            for outcome in parts.outcomes {
                all_effects(&outcome.effects, &mut all);
            }
            for list in &parts.extra {
                all_effects(list, &mut all);
            }
            if let Card::Event {
                condition: Some(condition),
                ..
            } = card
                && condition.check.is_some() != condition.at_least.is_some()
            {
                return Err(bad("a condition's check and at_least go together"));
            }
            self.validate_effects(&all).map_err(bad)?;
        }
        Ok(())
    }

    /// A fixture's chart and effects.
    pub(crate) fn validate_fixture(&self, fixture: &Fixture) -> Result<(), &'static str> {
        let rolled = fixture.check.is_some() || fixture.roll.is_some();
        chart(rolled, &fixture.outcomes)?;
        let mut all = Vec::new();
        all_effects(&fixture.effects, &mut all);
        for outcome in &fixture.outcomes {
            all_effects(&outcome.effects, &mut all);
        }
        self.validate_effects(&all)
    }

    /// The checks of effects that need the rest of the data.
    fn validate_effects(&self, effects: &[&Effect]) -> Result<(), &'static str> {
        let room = |id: &String| self.rooms.iter().any(|room| &room.id == id);
        let token = |id: &String| self.token(id).is_some();
        let card = |id: &String| self.card(id).is_some();
        for effect in effects {
            let ok = match effect {
                Effect::Damage { amount, dice, .. } => amount.is_some() != dice.is_some(),
                Effect::PlaceToken { token: id }
                | Effect::RemoveToken { token: id }
                | Effect::UseToken { token: id } => token(id),
                Effect::MoveToRoom { room: id }
                | Effect::PlaceRoom { room: id }
                | Effect::DropItemIn { room: id } => room(id),
                Effect::MoveToAnyOf { rooms } => rooms.iter().all(room),
                Effect::ReplaceItem { item } => card(item),
                Effect::If { test, .. } => match test {
                    Test::RoomInHouse { room: id } => room(id),
                    Test::HoldsItem { item } | Test::AnyoneHolds { item } => card(item),
                    Test::InRooms { rooms } => rooms.iter().all(room),
                    _ => true,
                },
                Effect::RollChart { outcomes, .. } => chart(true, outcomes).is_ok(),
                Effect::Either { options } => options.len() >= 2,
                _ => true,
            };
            if !ok {
                return Err(match effect {
                    Effect::Damage { .. } => "damage needs an amount or dice, not both",
                    Effect::RollChart { .. } => "a chart must run down to 0",
                    _ => "an effect names something that does not exist",
                });
            }
        }
        Ok(())
    }
}

/// A chart goes with a roll, runs downwards and covers every total.
pub(crate) fn chart(rolled: bool, outcomes: &[Outcome]) -> Result<(), &'static str> {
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
