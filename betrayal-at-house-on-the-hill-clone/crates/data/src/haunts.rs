//! The haunt chart and the haunts' traitor rules, and the checks of them.

use crate::{
    ActionDef, Amount, GameData, Goal, HauntDef, Invalid, MonsterDef, Place, SetupStep, TraitorRule,
};

impl TraitorRule {
    /// The ids of the characters this rule (and the rule it falls back on) names.
    pub fn characters<'a>(&'a self, out: &mut Vec<&'a str>) {
        if let Self::Character { id, otherwise } = self {
            out.push(id);
            otherwise.characters(out);
        }
    }
}

impl GameData {
    /// The haunt with this number.
    pub fn haunt(&self, number: u32) -> Option<&crate::Haunt> {
        self.haunts.iter().find(|haunt| haunt.number == number)
    }

    /// What the haunt with this number does, if it is written.
    pub fn haunt_def(&self, number: u32) -> Option<&HauntDef> {
        self.haunt_defs.iter().find(|def| def.number == number)
    }

    /// The printed pages of the haunt with this number.
    pub fn haunt_page(&self, number: u32) -> Option<&crate::HauntPage> {
        self.haunt_pages.iter().find(|page| page.number == number)
    }

    pub(crate) fn validate_haunts(&self) -> Result<(), Invalid> {
        let bad = |problem: String| Err(Invalid::Haunts(problem));
        let chart = &self.haunt_chart;
        if chart.cells.len() != chart.rooms.len() {
            return bad(format!(
                "{} rows of cells for {} rooms",
                chart.cells.len(),
                chart.rooms.len()
            ));
        }
        for (room, row) in chart.rooms.iter().zip(&chart.cells) {
            if row.len() != chart.omens.len() {
                return bad(format!(
                    "{room} has {} cells for {} omens",
                    row.len(),
                    chart.omens.len()
                ));
            }
            if let Some(number) = row.iter().find(|&&number| self.haunt(number).is_none()) {
                return bad(format!("{room} names haunt {number}, which is not defined"));
            }
        }
        for omen in &chart.omens {
            let is_omen = self
                .card(omen)
                .is_some_and(|card| card.kind() == crate::CardKind::Omen);
            if !is_omen {
                return bad(format!("{omen} is not an omen card"));
            }
        }
        for room in &chart.rooms {
            if !self.rooms.iter().any(|other| &other.id == room) {
                return bad(format!("{room} is not a room"));
            }
        }
        for (index, haunt) in self.haunts.iter().enumerate() {
            if self.haunts[..index]
                .iter()
                .any(|other| other.number == haunt.number)
            {
                return bad(format!("haunt {} is numbered twice", haunt.number));
            }
            let mut named = Vec::new();
            haunt.traitor.characters(&mut named);
            for id in named {
                if !self.characters.iter().any(|character| character.id == id) {
                    return bad(format!(
                        "haunt {} names unknown character {id}",
                        haunt.number
                    ));
                }
            }
        }
        for (index, page) in self.haunt_pages.iter().enumerate() {
            if self.haunt(page.number).is_none()
                || self.haunt_pages[..index]
                    .iter()
                    .any(|other| other.number == page.number)
            {
                return bad(format!(
                    "the page of haunt {} is wrong or twice",
                    page.number
                ));
            }
        }
        for (index, def) in self.haunt_defs.iter().enumerate() {
            if self.haunt(def.number).is_none() {
                return bad(format!(
                    "haunt {} is written but is not a haunt",
                    def.number
                ));
            }
            if self.haunt_defs[..index]
                .iter()
                .any(|other| other.number == def.number)
            {
                return bad(format!("haunt {} is written twice", def.number));
            }
            self.validate_haunt_def(def)
                .map_err(|problem| Invalid::Haunts(format!("haunt {}: {problem}", def.number)))?;
        }
        Ok(())
    }

    /// Checks that what a written haunt refers to is there.
    pub fn validate_haunt_def(&self, def: &HauntDef) -> Result<(), String> {
        let check = Refs { data: self, def };
        let mut seen: Vec<&str> = Vec::new();
        for counter in &def.counters {
            if seen.contains(&counter.id.as_str()) {
                return Err(format!("counter {} is twice", counter.id));
            }
            seen.push(&counter.id);
            if let (Some(min), Some(max)) = (counter.min, counter.max)
                && min > max
            {
                return Err(format!("counter {} has min above max", counter.id));
            }
            if let Some(start) = &counter.start {
                check.amount(start)?;
            }
        }
        let mut seen: Vec<&str> = Vec::new();
        for monster in &def.monsters {
            if seen.contains(&monster.id.as_str()) {
                return Err(format!("monster {} is twice", monster.id));
            }
            seen.push(&monster.id);
            check.monster(monster)?;
        }
        for token in &def.tokens {
            if self.token(&token.id).is_some() {
                return Err(format!("token {} is a token of the game already", token.id));
            }
            self.check_figure(token)
                .map_err(|problem| format!("token {}: {problem}", token.id))?;
        }
        let mut seen: Vec<&str> = Vec::new();
        for item in &def.items {
            if seen.contains(&item.id.as_str()) || self.card(&item.id).is_some() {
                return Err(format!("item {} is twice or is a card", item.id));
            }
            seen.push(&item.id);
        }
        let mut seen: Vec<&str> = Vec::new();
        for action in &def.actions {
            if seen.contains(&action.id.as_str()) {
                return Err(format!("action {} is twice", action.id));
            }
            seen.push(&action.id);
            check
                .action(action)
                .map_err(|problem| format!("action {}: {problem}", action.id))?;
        }
        for step in &def.setup {
            check.step(step)?;
        }
        if let Some(track) = &def.track {
            if track.step == 0 {
                return Err("the track never moves: its step is 0".to_owned());
            }
            if (track.end - track.start).signum() != track.step.signum() {
                return Err("the track's step goes away from its end".to_owned());
            }
            for event in &track.events {
                for step in &event.steps {
                    check.step(step)?;
                }
            }
        }
        if let Some(goals) = &def.goals {
            for goal in [&goals.heroes, &goals.traitor].into_iter().flatten() {
                check.goal(goal, def.track.is_some())?;
            }
        }
        Ok(())
    }
}

/// What a written haunt may name, checked against the data and the haunt itself.
struct Refs<'a> {
    data: &'a GameData,
    def: &'a HauntDef,
}

impl Refs<'_> {
    fn counter(&self, id: &str) -> Result<(), String> {
        if self.def.counters.iter().any(|counter| counter.id == id) {
            Ok(())
        } else {
            Err(format!("there is no counter {id}"))
        }
    }

    fn room(&self, id: &str) -> Result<(), String> {
        if self.data.rooms.iter().any(|room| room.id == id) {
            Ok(())
        } else {
            Err(format!("there is no room {id}"))
        }
    }

    fn item(&self, id: &str) -> Result<(), String> {
        if self.def.items.iter().any(|item| item.id == id) {
            return Ok(());
        }
        match self.data.card(id) {
            Some(card) if card.kind() != crate::CardKind::Event => Ok(()),
            _ => Err(format!("there is no item or omen card {id}")),
        }
    }

    fn token(&self, id: &str) -> Result<(), String> {
        if self.data.token(id).is_some() || self.def.tokens.iter().any(|token| token.id == id) {
            Ok(())
        } else {
            Err(format!("there is no token {id}"))
        }
    }

    fn known_monster(&self, id: &str) -> Result<(), String> {
        if self.def.monsters.iter().any(|monster| monster.id == id) {
            Ok(())
        } else {
            Err(format!("there is no monster {id}"))
        }
    }

    fn amount(&self, amount: &Amount) -> Result<(), String> {
        match amount {
            Amount::Counter { counter } => self.counter(counter),
            Amount::ByPlayers { table } => {
                if table.is_empty() {
                    return Err("a by_players table is empty".to_owned());
                }
                for key in table.keys() {
                    match key.parse::<u32>() {
                        Ok(players) if (1..=8).contains(&players) => {}
                        _ => return Err(format!("{key} is not a number of players")),
                    }
                }
                Ok(())
            }
            Amount::Track { .. } if self.def.track.is_none() => {
                Err("an amount reads the track, and the haunt has none".to_owned())
            }
            _ => Ok(()),
        }
    }

    fn place(&self, place: &Place) -> Result<(), String> {
        match place {
            Place::Room { room } => self.room(room),
            Place::AnyOf { rooms } | Place::EachOf { rooms } => {
                rooms.iter().try_for_each(|room| self.room(room))
            }
            Place::RandomDistinct { count, .. } => self.amount(count),
            _ => Ok(()),
        }
    }

    fn monster(&self, monster: &MonsterDef) -> Result<(), String> {
        for stat in &monster.stats {
            self.amount(&stat.value)?;
        }
        if let Some(count) = &monster.count {
            self.amount(count)?;
        }
        if let Some(moves) = &monster.fixed_moves {
            self.amount(moves)?;
        }
        if let Some(crate::Defeat::Hp(hp)) = &monster.defeat {
            self.amount(hp)?;
        }
        if let Some(place) = &monster.spawn {
            self.place(place)?;
        }
        for immune in &monster.immune_to {
            if let crate::Immunity::Item { item } = immune {
                self.item(item)?;
            }
        }
        Ok(())
    }

    fn step(&self, step: &SetupStep) -> Result<(), String> {
        match step {
            SetupStep::PlaceToken { token, at, count } => {
                self.token(token)?;
                self.place(at)?;
                count.as_ref().map_or(Ok(()), |count| self.amount(count))
            }
            SetupStep::RemoveToken { token, at } => {
                self.token(token)?;
                self.place(at)
            }
            SetupStep::Spawn { monster, at, count } => {
                self.known_monster(monster)?;
                if let Some(at) = at {
                    self.place(at)?;
                }
                count.as_ref().map_or(Ok(()), |count| self.amount(count))
            }
            SetupStep::MoveExplorers { to, .. } => self.place(to),
            SetupStep::SetCounter { counter, value } => {
                self.counter(counter)?;
                self.amount(value)
            }
            SetupStep::ChangeCounter { counter, by } => {
                self.counter(counter)?;
                self.amount(by)
            }
            SetupStep::SearchAndPlaceTile { room, .. } => self.room(room),
            SetupStep::GiveItem { item, .. } => self.item(item),
            SetupStep::BecomeMonster { monster, .. } => self.known_monster(monster),
            SetupStep::SetTrack { .. } if self.def.track.is_none() => {
                Err("a step sets the track, and the haunt has none".to_owned())
            }
            SetupStep::SetTrack { .. }
            | SetupStep::TraitChange { .. }
            | SetupStep::DropItems { .. }
            | SetupStep::SetRole { .. }
            | SetupStep::RevealText { .. }
            | SetupStep::RevealTraitor
            | SetupStep::EndHaunt { .. }
            | SetupStep::Script { .. }
            | SetupStep::Escape { .. }
            | SetupStep::Kill { .. }
            | SetupStep::OpenExit => Ok(()),
            SetupStep::AddState { state, .. } | SetupStep::RemoveState { state, .. } => {
                self.state(state)
            }
            SetupStep::Damage { amount, dice, .. } => [amount, dice]
                .into_iter()
                .flatten()
                .try_for_each(|amount| self.amount(amount)),
            SetupStep::RemoveItem { item, .. } => self.item(item),
            SetupStep::StunMonsters { monster, at } | SetupStep::KillMonsters { monster, at } => {
                self.known_monster(monster)?;
                at.as_ref().map_or(Ok(()), |at| self.place(at))
            }
            SetupStep::DropItem { item, at, count } => {
                self.item(item)?;
                self.place(at)?;
                count.as_ref().map_or(Ok(()), |count| self.amount(count))
            }
        }
    }

    fn state(&self, id: &str) -> Result<(), String> {
        if self.def.states.iter().any(|state| state.id == id) {
            Ok(())
        } else {
            Err(format!("there is no state {id}"))
        }
    }

    fn action(&self, action: &ActionDef) -> Result<(), String> {
        action.rooms.iter().try_for_each(|room| self.room(room))?;
        action.holds.iter().try_for_each(|item| self.item(item))?;
        if let Some(token) = &action.token {
            self.token(token)?;
        }
        if let Some(monster) = &action.with_monster {
            self.known_monster(monster)?;
        }
        if let Some(state) = &action.state {
            self.state(state)?;
        }
        for test in &action.when {
            self.counter(&test.counter)?;
            [&test.at_least, &test.below]
                .into_iter()
                .flatten()
                .try_for_each(|amount| self.amount(amount))?;
        }
        if let Some(roll) = &action.roll {
            self.amount(&roll.at_least)?;
            if let Some(dice) = &roll.dice {
                self.amount(dice)?;
            }
            if roll.dice.is_none() && roll.stat.is_none() {
                return Err("a roll has neither a trait nor dice".to_owned());
            }
            for bonus in &roll.bonus {
                if let Some(item) = &bonus.holds {
                    self.item(item)?;
                }
                if let Some(room) = &bonus.room {
                    self.room(room)?;
                }
                if let Some(counter) = &bonus.counter {
                    self.counter(counter)?;
                }
            }
        }
        action
            .success
            .iter()
            .chain(&action.failure)
            .try_for_each(|step| self.step(step))
    }

    fn goal(&self, goal: &Goal, has_track: bool) -> Result<(), String> {
        match goal {
            Goal::KillAll { monster, .. } => monster
                .as_ref()
                .map_or(Ok(()), |monster| self.known_monster(monster)),
            Goal::Escape { via } => self.room(via),
            Goal::BringItemToRoom { item, room } => {
                self.item(item)?;
                self.room(room)
            }
            Goal::CounterAtLeast { counter, target } => {
                self.counter(counter)?;
                self.amount(target)
            }
            Goal::TrackEnd if !has_track => {
                Err("a goal is the end of the track, and the haunt has none".to_owned())
            }
            Goal::SurviveTurns { .. } | Goal::TrackEnd | Goal::DestroyItem { .. } => Ok(()),
            Goal::AllOf { goals } | Goal::AnyOf { goals } => {
                goals.iter().try_for_each(|goal| self.goal(goal, has_track))
            }
        }
    }
}

/// A creature the art tool draws frames for, shared by every monster filed under its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonsterArt {
    /// The sprites are `mobs/<id>_…`.
    pub id: String,
    pub appearance: String,
    pub sways: bool,
}

impl crate::MonsterDef {
    /// The id its sprites are filed under.
    pub fn art_id(&self) -> String {
        format!("monster_{}", self.art.as_deref().unwrap_or(&self.id))
    }
}

impl crate::Token {
    /// The id a figure's sprites are filed under.
    pub fn art_id(&self) -> String {
        let name = self.id.strip_suffix("_token").unwrap_or(&self.id);
        format!("monster_{name}")
    }
}

impl crate::GameData {
    /// The cards' tokens, then those of the haunts.
    pub fn every_token(&self) -> impl Iterator<Item = &crate::Token> {
        let haunts = self.haunt_defs.iter().flat_map(|def| &def.tokens);
        self.tokens.iter().chain(haunts)
    }

    /// What is wrong with how a token is to be shown.
    pub(crate) fn check_figure(&self, token: &crate::Token) -> Result<(), &'static str> {
        if token.shown != crate::TokenShown::Figure {
            return Ok(());
        }
        if token.appearance.is_none() {
            return Err("a figure needs an appearance");
        }
        let art = token.art_id();
        let mut monsters = self.haunt_defs.iter().flat_map(|def| &def.monsters);
        if monsters.any(|monster| monster.art_id() == art) {
            return Err("a monster's sprites have the id of this figure's");
        }
        Ok(())
    }

    /// Every creature that has a look, once each: the first description of it wins.
    pub fn monster_art(&self) -> Vec<MonsterArt> {
        let mut art: Vec<MonsterArt> = Vec::new();
        for monster in self.haunt_defs.iter().flat_map(|def| &def.monsters) {
            let id = monster.art_id();
            if let Some(appearance) = &monster.appearance
                && !art.iter().any(|other| other.id == id)
            {
                art.push(MonsterArt {
                    id,
                    appearance: appearance.clone(),
                    sways: monster.sways,
                });
            }
        }
        let figures = self
            .every_token()
            .filter(|token| token.shown == crate::TokenShown::Figure);
        for token in figures {
            let id = token.art_id();
            if let Some(appearance) = &token.appearance
                && !art.iter().any(|other| other.id == id)
            {
                art.push(MonsterArt {
                    id,
                    appearance: appearance.clone(),
                    sways: token.sways,
                });
            }
        }
        art
    }
}
