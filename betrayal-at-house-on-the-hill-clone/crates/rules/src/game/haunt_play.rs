//! A haunt in play: the counters, the turn track and the secrets it keeps, the steps of its
//! setup, its monsters, the hooks of its script, and how it ends.
//!
//! A haunt written as data (`data::HauntDef`) is run by a [`DataScript`]; one with code
//! registered for its number by that. Haunts with neither only have what every haunt has.

use std::collections::{HashMap, HashSet};

use data::{
    Amount, Area, Defeat, Group, HauntDef, Immunity, MonsterDef, Place, RoleName, SetupStep, Stat,
    Winner,
};
use house::{Placement, Pos};

use super::script::{AttackInfo, AttackMods, DataScript, DefeatResult, Hit, Outcome};
use super::{Event, Foe, Game, HauntScript};
use crate::framework::{self, Context, Counters, Secrets, Snapshot, Track};
use crate::haunt::Role;
use crate::monsters::Kind;

/// What a haunt has refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum HauntError {
    #[error("the haunt has not begun")]
    NoHaunt,
    #[error("this haunt has no hidden traitor")]
    NotHidden,
    #[error("this explorer is not the hidden traitor")]
    NotTheTraitor,
    #[error("the hidden traitor cannot turn the token over just now")]
    CannotReveal,
    #[error("tokens are not exchanged in this haunt")]
    NoExchange,
    #[error("tokens are exchanged once a turn, with someone in the room")]
    NobodyToExchangeWith,
}

/// A step that has to wait until a room is in the house.
#[derive(Debug, Clone)]
pub struct Waiting {
    pub room: String,
    pub step: SetupStep,
}

/// What a haunt in play keeps besides the roles in [`super::HauntState`] and the tokens in
/// rooms (`Game::tokens`).
pub struct HauntRuntime {
    /// What the haunt does, if it is written.
    pub def: Option<HauntDef>,
    pub counters: Counters,
    pub track: Option<Track>,
    /// The hidden traitor's tokens, if the traitor is hidden.
    pub secrets: Option<Secrets>,
    pub players: usize,
    pub heroes_at_start: usize,
    /// Full rounds played since the haunt began.
    pub rounds: u32,
    /// Heroes who left the house.
    pub escaped: HashSet<usize>,
    /// Heroes who turned into monsters.
    pub converted: HashSet<usize>,
    pub destroyed: HashSet<String>,
    /// Steps waiting for a room to be discovered.
    pub pending: Vec<Waiting>,
    /// The explorer who has a free attack this turn on top of the usual one.
    pub free_attack: Option<usize>,
    pub outcome: Option<Outcome>,
    known_rooms: HashSet<String>,
    last_rooms: Vec<Option<(Area, Pos)>>,
    last_items: Vec<Vec<String>>,
    script: Option<Box<dyn HauntScript>>,
    watching: bool,
}

/// How a haunt is fitted out when it begins.
pub(super) struct Beginning {
    pub def: Option<HauntDef>,
    pub secrets: Option<Secrets>,
}

impl Game {
    /// Puts code in the place of the data for the haunt with this number. It is used the
    /// next time that haunt begins.
    pub fn register_script(&mut self, number: u32, script: Box<dyn HauntScript>) {
        self.scripts.insert(number, script);
    }

    /// How the haunt ended, if it has.
    pub fn outcome(&self) -> Option<&Outcome> {
        self.rt.as_ref().and_then(|rt| rt.outcome.as_ref())
    }

    /// Whether the haunt has been won.
    pub fn is_over(&self) -> bool {
        self.outcome().is_some()
    }

    /// What the haunt does, if it is written as data.
    pub fn haunt_def(&self) -> Option<&HauntDef> {
        self.rt.as_ref().and_then(|rt| rt.def.as_ref())
    }

    /// What the haunt tells a side, if it says.
    pub fn haunt_text(&self, side: Winner) -> Option<String> {
        let text = self.haunt_def()?.text.as_ref()?;
        let said = match side {
            Winner::Heroes => &text.heroes,
            Winner::Traitor => &text.traitor,
        };
        Some(said.clone()).filter(|said| !said.is_empty())
    }

    /// The value of a counter.
    pub fn counter(&self, id: &str) -> i64 {
        self.rt.as_ref().map_or(0, |rt| rt.counters.get(id))
    }

    /// Sets a counter, and sees whether that ends the haunt.
    pub fn set_counter(&mut self, id: &str, value: i64) -> i64 {
        let Some(rt) = &mut self.rt else {
            return 0;
        };
        let now = rt.counters.set(id, value);
        self.check_outcome();
        now
    }

    /// Adds to a counter, and sees whether that ends the haunt.
    pub fn change_counter(&mut self, id: &str, by: i64) -> i64 {
        let Some(rt) = &mut self.rt else {
            return 0;
        };
        let now = rt.counters.change(id, by);
        self.check_outcome();
        now
    }

    /// Where the turn track is, if the haunt has one.
    pub fn track_position(&self) -> Option<i64> {
        self.rt
            .as_ref()
            .and_then(|rt| rt.track.as_ref())
            .map(Track::position)
    }

    /// Full rounds played since the haunt began.
    pub fn rounds(&self) -> u32 {
        self.rt.as_ref().map_or(0, |rt| rt.rounds)
    }

    /// Counters and the track as a line for the status area, if the haunt has any.
    pub fn haunt_hud(&self) -> Option<String> {
        let rt = self.rt.as_ref()?;
        let mut parts: Vec<String> = rt.track.iter().map(Track::shown).collect();
        parts.extend(rt.counters.shown());
        (!parts.is_empty()).then(|| parts.join("  "))
    }

    /// What numbers in the haunt may depend on, as they are now.
    pub fn amount_context(&self) -> Context<'_> {
        static NONE: std::sync::OnceLock<Counters> = std::sync::OnceLock::new();
        let rt = self.rt.as_ref();
        Context {
            players: self.party.len(),
            heroes_at_start: rt.map_or(self.party.len(), |rt| rt.heroes_at_start),
            heroes_alive: self.living_heroes().len(),
            track: rt.and_then(|rt| rt.track.as_ref()).map(Track::position),
            counters: rt.map_or_else(|| NONE.get_or_init(Counters::default), |rt| &rt.counters),
        }
    }

    /// The value of an amount now.
    pub fn amount(&self, amount: &Amount) -> i64 {
        framework::evaluate(amount, &self.amount_context())
    }

    /// The heroes alive and in the house.
    fn living_heroes(&self) -> Vec<usize> {
        (0..self.party.len())
            .filter(|&member| !self.party[member].dead && self.role(member) == Role::Hero)
            .collect()
    }

    /// The living explorers a group names.
    pub fn members_of(&self, group: Group) -> Vec<usize> {
        let alive = |member: &usize| self.party.get(*member).is_some_and(|m| !m.dead);
        match group {
            Group::Heroes => self.living_heroes(),
            Group::Traitor => (0..self.party.len())
                .filter(alive)
                .filter(|&member| self.role(member) != Role::Hero)
                .collect(),
            Group::Everyone => (0..self.party.len()).filter(alive).collect(),
            Group::Revealer => self
                .haunt
                .as_ref()
                .map(|haunt| haunt.revealer)
                .filter(alive)
                .into_iter()
                .collect(),
            Group::Active => Some(self.active).filter(alive).into_iter().collect(),
        }
    }

    /// What the goals are checked against.
    pub fn snapshot(&self) -> Snapshot {
        let Some(rt) = &self.rt else {
            return Snapshot::default();
        };
        let heroes = self.living_heroes();
        let others: Vec<usize> = (0..self.party.len())
            .filter(|&member| self.role(member) != Role::Hero && !rt.converted.contains(&member))
            .collect();
        let mut monsters_alive: HashMap<String, usize> = HashMap::new();
        for each in self.monsters.iter().filter(|each| !each.monster.dead) {
            let key = each
                .kind
                .def
                .clone()
                .unwrap_or_else(|| each.kind.name.clone());
            *monsters_alive.entry(key).or_default() += 1;
        }
        Snapshot {
            heroes_alive: heroes.len(),
            heroes_escaped: rt.escaped.len(),
            // With no traitor at all there is none to kill.
            traitor_alive: others.is_empty() || others.iter().any(|&m| !self.party[m].dead),
            monsters_alive,
            heroes: heroes
                .iter()
                .filter_map(|&member| {
                    let (area, pos) = self.room_of(member)?;
                    let held = self.party[member].inventory.ids().map(str::to_owned);
                    Some((self.room_name(area, pos), held.collect()))
                })
                .collect(),
            rounds: rt.rounds,
            track_at_end: rt.track.as_ref().is_some_and(Track::at_end),
            destroyed: rt.destroyed.clone(),
        }
    }

    // ------------------------------------------------------------------ scripts

    /// Runs `f` with the haunt's script, which is out of the game meanwhile.
    fn with_script<R>(
        &mut self,
        f: impl FnOnce(&mut dyn HauntScript, &mut Game) -> R,
    ) -> Option<R> {
        let mut script = self.rt.as_mut()?.script.take()?;
        let result = f(script.as_mut(), self);
        if let Some(rt) = &mut self.rt {
            rt.script = Some(script);
        }
        Some(result)
    }

    /// As [`Self::with_script`], for hooks that only look at the game.
    fn with_script_ref<R>(
        &mut self,
        f: impl FnOnce(&mut dyn HauntScript, &Game) -> R,
    ) -> Option<R> {
        let mut script = self.rt.as_mut()?.script.take()?;
        let result = f(script.as_mut(), self);
        if let Some(rt) = &mut self.rt {
            rt.script = Some(script);
        }
        Some(result)
    }

    /// Fits out the game for the haunt that has just been made the game's, and runs its
    /// setup.
    pub(super) fn begin_runtime(&mut self, beginning: Beginning, rng: &mut fastrand::Rng) {
        let Beginning { def, secrets } = beginning;
        let number = self.haunt.as_ref().map_or(0, |haunt| haunt.number);
        let heroes_at_start = self.living_heroes().len();
        let mut counters = Counters::default();
        let mut track = None;
        if let Some(def) = &def {
            counters = Counters::new(&def.counters);
            track = def.track.as_ref().map(Track::new);
            for token in &def.tokens {
                if self.data.token(&token.id).is_none() {
                    self.data.tokens.push(token.clone());
                }
            }
        }
        let script: Option<Box<dyn HauntScript>> = self
            .scripts
            .remove(&number)
            .or_else(|| def.clone().map(|def| Box::new(DataScript::new(def)) as _));
        let mut rt = HauntRuntime {
            def: def.clone(),
            counters,
            track,
            secrets,
            players: self.party.len(),
            heroes_at_start,
            rounds: 0,
            escaped: HashSet::new(),
            converted: HashSet::new(),
            destroyed: HashSet::new(),
            pending: Vec::new(),
            free_attack: None,
            outcome: None,
            known_rooms: HashSet::new(),
            last_rooms: Vec::new(),
            last_items: Vec::new(),
            script,
            watching: false,
        };
        // Counters that start somewhere other than 0.
        if let Some(def) = &def {
            for counter in &def.counters {
                if let Some(start) = &counter.start {
                    let value = {
                        let ctx = Context {
                            players: rt.players,
                            heroes_at_start,
                            heroes_alive: heroes_at_start,
                            track: rt.track.as_ref().map(Track::position),
                            counters: &rt.counters,
                        };
                        framework::evaluate(start, &ctx)
                    };
                    rt.counters.set(&counter.id, value);
                }
            }
        }
        self.rt = Some(rt);
        self.with_script(|script, game| script.setup(game, rng));
        self.sync_watch();
        self.bury();
        self.check_outcome();
    }

    /// Takes note of where everyone is and what they hold, so that only what changes from
    /// here on is a change.
    fn sync_watch(&mut self) {
        let rooms: HashSet<String> = self.placed_rooms().into_iter().map(|(id, ..)| id).collect();
        let places: Vec<Option<(Area, Pos)>> = (0..self.party.len())
            .map(|member| self.room_of(member))
            .collect();
        let items: Vec<Vec<String>> = self
            .party
            .iter()
            .map(|member| member.inventory.ids().map(str::to_owned).collect())
            .collect();
        if let Some(rt) = &mut self.rt {
            rt.known_rooms = rooms;
            rt.last_rooms = places;
            rt.last_items = items;
        }
    }

    /// Every room in the house with its place, in a fixed order.
    fn placed_rooms(&self) -> Vec<(String, Area, Pos)> {
        let mut rooms: Vec<(String, Area, Pos)> = self
            .house
            .boards()
            .iter()
            .flat_map(|board| {
                board
                    .rooms()
                    .map(|(pos, room)| (room.tile.room.clone(), board.area(), pos))
            })
            .collect();
        rooms.sort_by_key(|(id, area, pos)| (*area, pos.x, pos.y, id.clone()));
        rooms
    }

    /// Takes the haunt's hooks to where the game has got to: new rooms, explorers who are
    /// in other rooms, items gained and lost, steps that were waiting, and an end to the
    /// haunt. Called after every action.
    pub(super) fn haunt_watch(&mut self, rng: &mut fastrand::Rng) {
        let Some(rt) = &mut self.rt else {
            return;
        };
        if rt.watching || rt.outcome.is_some() {
            return;
        }
        rt.watching = true;
        self.watch_rooms(rng);
        self.watch_moves(rng);
        self.watch_items();
        self.check_outcome();
        if let Some(rt) = &mut self.rt {
            rt.watching = false;
        }
    }

    fn watch_rooms(&mut self, rng: &mut fastrand::Rng) {
        let rooms = self.placed_rooms();
        let new: Vec<(String, Area, Pos)> = {
            let Some(rt) = &mut self.rt else {
                return;
            };
            let new: Vec<_> = rooms
                .iter()
                .filter(|(id, ..)| !rt.known_rooms.contains(id))
                .cloned()
                .collect();
            rt.known_rooms.extend(new.iter().map(|(id, ..)| id.clone()));
            new
        };
        for (id, area, pos) in new {
            let waiting: Vec<Waiting> = self.rt.as_mut().map_or_else(Vec::new, |rt| {
                let (now, later) = std::mem::take(&mut rt.pending)
                    .into_iter()
                    .partition(|waiting| waiting.room == id);
                rt.pending = later;
                now
            });
            for waiting in waiting {
                self.run_step(&waiting.step, rng);
            }
            self.with_script(|script, game| script.on_room_discovered(game, area, pos, rng));
        }
    }

    fn watch_moves(&mut self, rng: &mut fastrand::Rng) {
        let now: Vec<Option<(Area, Pos)>> = (0..self.party.len())
            .map(|member| self.room_of(member))
            .collect();
        let before = self
            .rt
            .as_mut()
            .map(|rt| std::mem::replace(&mut rt.last_rooms, now.clone()))
            .unwrap_or_default();
        for (member, place) in now.into_iter().enumerate() {
            if before.get(member).copied().flatten() == place || self.party[member].dead {
                continue;
            }
            if let Some((area, pos)) = place {
                self.with_script(|script, game| script.on_enter_room(game, member, area, pos, rng));
            }
        }
    }

    fn watch_items(&mut self) {
        let now: Vec<Vec<String>> = self
            .party
            .iter()
            .map(|member| member.inventory.ids().map(str::to_owned).collect())
            .collect();
        let before = self
            .rt
            .as_mut()
            .map(|rt| std::mem::replace(&mut rt.last_items, now.clone()))
            .unwrap_or_default();
        for (member, held) in now.into_iter().enumerate() {
            let old = before.get(member).cloned().unwrap_or_default();
            let (gained, lost) = difference(&old, &held);
            for item in lost {
                self.with_script(|script, game| script.on_item_lost(game, member, &item));
            }
            for item in gained {
                self.with_script(|script, game| script.on_item_gained(game, member, &item));
            }
        }
    }

    // ------------------------------------------------------------------ the end

    /// Asks whether the haunt is over, as the script says and by the rule that goes for
    /// every haunt: when every hero is gone and there is a traitor, the traitor wins.
    pub fn check_outcome(&mut self) {
        let Some(rt) = &self.rt else {
            return;
        };
        if rt.outcome.is_some() {
            return;
        }
        if let Some(Some(outcome)) = self.with_script_ref(|script, game| script.check_win(game)) {
            self.finish(outcome);
            return;
        }
        let has_traitor = self
            .haunt
            .as_ref()
            .is_some_and(|haunt| haunt.traitor.is_some());
        let snapshot = self.snapshot();
        if has_traitor && snapshot.heroes_alive == 0 && snapshot.heroes_escaped == 0 {
            self.finish(Outcome::new(Winner::Traitor, "every hero is dead"));
        }
    }

    /// Ends the haunt, and the play.
    pub fn finish(&mut self, outcome: Outcome) {
        let Some(rt) = &mut self.rt else {
            return;
        };
        if rt.outcome.is_some() {
            return;
        }
        let text = outcome.text();
        tracing::info!(winners = ?outcome.winners, reason = %outcome.reason, "the haunt is over");
        rt.outcome = Some(outcome.clone());
        if let Some(haunt) = &mut self.haunt {
            haunt.over = Some(text.clone());
        }
        self.moves_left = 0;
        self.walk = None;
        self.attacking = None;
        self.events.push(Event::HauntOutcome {
            winners: outcome.winners,
            reason: outcome.reason,
        });
        self.events.push(Event::Notice(text));
        self.refresh_reach();
    }

    // ------------------------------------------------------------------ turns

    /// A turn is beginning for the active character.
    pub(super) fn haunt_turn_start(&mut self, rng: &mut fastrand::Rng) {
        if self.rt.is_none() || self.is_over() {
            return;
        }
        let member = self.active;
        let role = self.role(member);
        if let Some(secrets) = self.rt.as_mut().and_then(|rt| rt.secrets.as_mut()) {
            secrets.new_turn();
        }
        // A free attack is for the turn after the one it was won in.
        if let Some(rt) = &mut self.rt
            && rt.free_attack.is_some_and(|seat| seat != member)
        {
            rt.free_attack = None;
        }
        let advances = self
            .rt
            .as_ref()
            .and_then(|rt| rt.track.as_ref())
            .map(|track| track.advance);
        let moves_on = match advances {
            Some(data::TrackAdvance::TraitorTurn) => role != Role::Hero,
            Some(data::TrackAdvance::HeroTurn) => role == Role::Hero,
            _ => false,
        };
        if moves_on {
            self.advance_track(rng);
        }
        self.with_script(|script, game| script.turn_start(game, member, role, rng));
        self.check_outcome();
    }

    /// The active character's turn is over.
    pub(super) fn haunt_turn_end(&mut self, rng: &mut fastrand::Rng) {
        if self.rt.is_none() || self.is_over() {
            return;
        }
        let member = self.active;
        let role = self.role(member);
        self.with_script(|script, game| script.turn_end(game, member, role, rng));
        self.check_outcome();
    }

    /// Every hero, the traitor and the monsters have had a turn.
    pub(super) fn round_ended(&mut self, rng: &mut fastrand::Rng) {
        let Some(rt) = &mut self.rt else {
            return;
        };
        rt.rounds += 1;
        if rt
            .track
            .as_ref()
            .is_some_and(|track| track.advance == data::TrackAdvance::Round)
        {
            self.advance_track(rng);
        }
        self.check_outcome();
    }

    /// Moves the turn track on one space, and sets off what is there.
    pub fn advance_track(&mut self, rng: &mut fastrand::Rng) {
        let Some(track) = self.rt.as_mut().and_then(|rt| rt.track.as_mut()) else {
            return;
        };
        let from = track.position();
        let events = track.advance_once();
        let to = track.position();
        if from == to {
            return;
        }
        self.with_script(|script, game| script.track_advanced(game, from, to, &events, rng));
        self.check_outcome();
    }

    /// The monster with this token is about to move.
    pub(super) fn haunt_monster_turn(&mut self, token: u32, rng: &mut fastrand::Rng) {
        self.with_script(|script, game| script.monster_turn(game, token, rng));
    }

    /// The member has died.
    pub(super) fn haunt_death(&mut self, member: usize) {
        if self.rt.is_none() {
            return;
        }
        let name = self.party[member].name.clone();
        let hidden = self.rt.as_mut().and_then(|rt| rt.secrets.as_mut());
        if let Some(secrets) = hidden {
            // Whoever dies turns their token over.
            secrets.reveal(member);
            let tokens = secrets.held(member).to_vec();
            let was = if self.role(member) == Role::Hero {
                "was not the traitor"
            } else {
                "was the traitor"
            };
            self.events.push(Event::Notice(format!(
                "{name}'s token was {}: {name} {was}",
                tokens
                    .iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            )));
        }
        self.with_script(|script, game| script.on_death(game, member));
    }

    /// Dice a haunt adds to or takes from an attack.
    pub(super) fn haunt_attack_mods(&mut self, info: &AttackInfo) -> AttackMods {
        self.with_script_ref(|script, game| script.attack_modifiers(game, info))
            .unwrap_or_default()
    }

    // ------------------------------------------------------------------ steps

    /// Does what the steps say, in order.
    pub fn run_steps(&mut self, steps: &[SetupStep], rng: &mut fastrand::Rng) {
        for step in steps {
            self.run_step(step, rng);
        }
    }

    /// Does what a step says.
    pub fn run_step(&mut self, step: &SetupStep, rng: &mut fastrand::Rng) {
        match step {
            SetupStep::PlaceToken { token, at, count } => {
                let Some(places) = self.places_or_wait(at, step, rng) else {
                    return;
                };
                let count = count.as_ref().map_or(1, |count| self.amount(count)).max(0);
                for place in places {
                    for _ in 0..count {
                        self.place_token(place, token);
                    }
                }
            }
            SetupStep::RemoveToken { token, at } => {
                let Some(places) = self.places_or_wait(at, step, rng) else {
                    return;
                };
                for place in places {
                    self.remove_token(place, token);
                }
            }
            SetupStep::Spawn { monster, at, count } => {
                let Some(def) = self.def_monster(monster).cloned() else {
                    tracing::warn!(monster, "the haunt has no such monster");
                    return;
                };
                let place = at.clone().or_else(|| def.spawn.clone());
                let place = place.unwrap_or(Place::RevealerRoom);
                let Some(places) = self.places_or_wait(&place, step, rng) else {
                    return;
                };
                let count = count
                    .as_ref()
                    .or(def.count.as_ref())
                    .map_or(1, |count| self.amount(count))
                    .max(0);
                for (area, pos) in places {
                    for _ in 0..count {
                        self.spawn_def_monster(&def, area, pos);
                    }
                }
            }
            SetupStep::MoveExplorers { who, to } => {
                let Some(places) = self.places_or_wait(to, step, rng) else {
                    return;
                };
                let Some(&(area, pos)) = places.first() else {
                    return;
                };
                for member in self.members_of(*who) {
                    if let Some(cell) = self.cell_in(member, area, pos, rng) {
                        self.party[member].mob.teleport(cell);
                        self.events.push(Event::Moved(member));
                        self.arrive(member, area, pos);
                    }
                }
            }
            SetupStep::SetCounter { counter, value } => {
                let value = self.amount(value);
                if let Some(rt) = &mut self.rt {
                    rt.counters.set(counter, value);
                }
            }
            SetupStep::ChangeCounter { counter, by } => {
                let by = self.amount(by);
                if let Some(rt) = &mut self.rt {
                    rt.counters.change(counter, by);
                }
            }
            SetupStep::SetTrack { value } => {
                if let Some(track) = self.rt.as_mut().and_then(|rt| rt.track.as_mut()) {
                    track.set(*value);
                }
            }
            SetupStep::TraitChange { who, stat, delta } => {
                for member in self.members_of(*who) {
                    let delta = i32::try_from(*delta).unwrap_or(0);
                    self.party[member].stats.get_mut(*stat).adjust(delta);
                }
                self.bury();
            }
            SetupStep::DropItems { who } => {
                for member in self.members_of(*who) {
                    self.leave_belongings(member);
                }
            }
            SetupStep::SearchAndPlaceTile {
                room,
                area,
                far_from_revealer,
            } => self.search_and_place(room, *area, *far_from_revealer, rng),
            SetupStep::GiveItem { who, item } => {
                let item = self.data.card(item).and_then(cards::Item::from_card);
                let Some(item) = item else {
                    tracing::warn!("a haunt gives an item that is not one");
                    return;
                };
                for member in self.members_of(*who) {
                    let member = &mut self.party[member];
                    member.inventory.add(item.clone(), &mut member.stats);
                }
            }
            SetupStep::SetRole { who, role } => {
                for member in self.members_of(*who) {
                    match role {
                        RoleName::Traitor => self.become_traitor(member),
                        RoleName::Hero => self.set_role(member, Role::Hero),
                    }
                }
            }
            SetupStep::BecomeMonster { who, monster } => {
                let Some(def) = self.def_monster(monster).cloned() else {
                    return;
                };
                for member in self.members_of(*who) {
                    self.become_monster(member, &def);
                }
            }
            SetupStep::RevealText { text, .. } => {
                self.events.push(Event::Notice(text.clone()));
            }
            SetupStep::RevealTraitor => {
                if let Some(traitor) = self.hidden_traitor() {
                    self.reveal(traitor);
                }
            }
            SetupStep::EndHaunt { winner, reason } => {
                self.finish(Outcome::new(*winner, reason));
            }
        }
    }

    /// The rooms a place names. If it names one that is not in the house, the step waits for
    /// it to be discovered.
    fn places_or_wait(
        &mut self,
        place: &Place,
        step: &SetupStep,
        rng: &mut fastrand::Rng,
    ) -> Option<Vec<(Area, Pos)>> {
        match self.resolve_place(place, rng) {
            Ok(places) => Some(places),
            Err(room) => {
                if let Some(rt) = &mut self.rt {
                    rt.pending.push(Waiting {
                        room,
                        step: step.clone(),
                    });
                }
                None
            }
        }
    }

    /// The rooms a place names now; `Err` with the room's id if it is not in the house.
    pub fn resolve_place(
        &self,
        place: &Place,
        rng: &mut fastrand::Rng,
    ) -> Result<Vec<(Area, Pos)>, String> {
        let rooms = self.placed_rooms();
        let of_symbol = |id: &str, symbol: data::CardKind| {
            self.room_cards.get(id).copied().flatten() == Some(symbol)
        };
        let member_room = |member: Option<usize>| member.and_then(|member| self.room_of(member));
        Ok(match place {
            Place::Room { room } => vec![self.house.find(room).ok_or_else(|| room.clone())?],
            Place::Random { area, symbol } => {
                let choices: Vec<(Area, Pos)> = rooms
                    .iter()
                    .filter(|(id, room_area, _)| {
                        area.is_none_or(|area| area == *room_area)
                            && symbol.is_none_or(|symbol| of_symbol(id, symbol))
                    })
                    .map(|&(_, area, pos)| (area, pos))
                    .collect();
                rng.choice(choices).into_iter().collect()
            }
            Place::RevealerRoom => member_room(self.haunt.as_ref().map(|haunt| haunt.revealer))
                .into_iter()
                .collect(),
            Place::TraitorRoom => member_room(self.haunt.as_ref().and_then(|haunt| haunt.traitor))
                .into_iter()
                .collect(),
            Place::EachRoomWith { symbol } => rooms
                .iter()
                .filter(|(id, ..)| of_symbol(id, *symbol))
                .map(|&(_, area, pos)| (area, pos))
                .collect(),
            Place::EveryRoom { area } => rooms
                .iter()
                .filter(|(_, room_area, _)| area.is_none_or(|area| area == *room_area))
                .map(|&(_, area, pos)| (area, pos))
                .collect(),
            Place::FarthestFromExplorers { area } => {
                let revealer = self.haunt.as_ref().map(|haunt| haunt.revealer);
                let area = area.or_else(|| member_room(revealer).map(|at| at.0));
                let heroes: Vec<(Area, Pos)> = self
                    .living_heroes()
                    .into_iter()
                    .filter_map(|member| self.room_of(member))
                    .collect();
                let far = |at: (Area, Pos)| {
                    heroes
                        .iter()
                        .filter(|hero| hero.0 == at.0)
                        .map(|hero| hero.1.distance(at.1))
                        .min()
                        .unwrap_or(u32::MAX)
                };
                let choices: Vec<(Area, Pos)> = rooms
                    .iter()
                    .filter(|(_, room_area, _)| area.is_none_or(|area| area == *room_area))
                    .map(|&(_, area, pos)| (area, pos))
                    .collect();
                let best = choices.iter().map(|&at| far(at)).max();
                let best: Vec<(Area, Pos)> = choices
                    .into_iter()
                    .filter(|&at| Some(far(at)) == best)
                    .collect();
                rng.choice(best).into_iter().collect()
            }
        })
    }

    /// Searches the stack for a room and puts it down where it fits, unless it is in the
    /// house already.
    fn search_and_place(
        &mut self,
        room: &str,
        area: Option<Area>,
        far_from_revealer: bool,
        rng: &mut fastrand::Rng,
    ) {
        if self.house.find(room).is_some() {
            return;
        }
        let Some(tile) = self.house.take_tile(room, rng) else {
            tracing::warn!(room, "the room is nowhere to be found");
            return;
        };
        let area = area
            .or_else(|| tile.areas.first().copied())
            .unwrap_or(Area::GroundFloor);
        let spots = self.house.spots_in(&tile, area);
        let from = self
            .haunt
            .as_ref()
            .and_then(|haunt| self.room_of(haunt.revealer));
        let distance = |pos: Pos| match from {
            Some((from_area, at)) if from_area == area => at.distance(pos),
            _ => 0,
        };
        let chosen = if far_from_revealer {
            spots.iter().copied().max_by_key(|&(pos, _)| distance(pos))
        } else {
            spots.first().copied()
        };
        let Some((pos, turns)) = chosen else {
            self.house.return_tile(tile);
            return;
        };
        match self
            .house
            .place_in(&self.data, &tile, Placement { area, pos, turns }, rng)
        {
            Ok(changed) => {
                self.made_again(&changed, rng);
                self.add_rules(area, pos);
                self.events.push(Event::RoomPlaced { area, pos });
                self.refresh_reach();
            }
            Err(error) => {
                tracing::warn!(%error, room, "cannot put the room there");
                self.house.return_tile(tile);
            }
        }
    }

    // ------------------------------------------------------------------ monsters

    fn def_monster(&self, id: &str) -> Option<&MonsterDef> {
        self.haunt_def()?
            .monsters
            .iter()
            .find(|monster| monster.id == id)
    }

    /// What monsters of this definition are, with their numbers as the game stands.
    pub fn monster_kind(&self, def: &MonsterDef) -> Kind {
        let ctx = self.amount_context();
        let value = |amount: &Amount| framework::evaluate(amount, &ctx).max(0) as u32;
        let stats = def
            .stats
            .iter()
            .map(|each| (each.stat, value(&each.value)))
            .collect();
        let mut kind = Kind::new(&def.name, stats);
        match &def.defeat {
            Some(Defeat::Kill) => kind.dies_when_defeated = true,
            Some(Defeat::Hp(hp)) => kind.hp = Some(value(hp).max(1)),
            Some(Defeat::Stun) | None => {}
        }
        kind.slows = def.slows;
        kind.carries_items = def.carries;
        kind.explores = def.explores;
        kind.passes_walls = def.passes_walls;
        kind.group_moves = def.group_moves;
        kind.fixed_moves = def.fixed_moves.as_ref().map(value);
        for immunity in &def.immune_to {
            match immunity {
                Immunity::Stat { stat } => kind.immune_stats.push(*stat),
                Immunity::Item { item } => kind.immune_items.push(item.clone()),
            }
        }
        kind.def = Some(def.id.clone());
        kind
    }

    /// Puts a monster of this definition in the room, and says its token.
    pub fn spawn_def_monster(&mut self, def: &MonsterDef, area: Area, pos: Pos) -> u32 {
        let kind = self.monster_kind(def);
        self.spawn_monster(kind, area, pos)
    }

    /// Puts monsters of the haunt's monster with this id in the room.
    pub fn spawn_haunt_monster(&mut self, id: &str, area: Area, pos: Pos, count: u32) -> Vec<u32> {
        let Some(def) = self.def_monster(id).cloned() else {
            return Vec::new();
        };
        (0..count)
            .map(|_| self.spawn_def_monster(&def, area, pos))
            .collect()
    }

    /// What losing a fight does to a monster, as its kind says.
    fn default_defeat(kind: &Kind, hit: &Hit) -> DefeatResult {
        let immune_stat = hit
            .stat
            .is_some_and(|stat| kind.immune_stats.contains(&stat));
        let immune_weapon = hit
            .weapon
            .as_ref()
            .is_some_and(|weapon| kind.immune_items.contains(weapon));
        if immune_stat || immune_weapon {
            DefeatResult::NoEffect
        } else if kind.hp.is_some() {
            DefeatResult::Damage(hit.margin)
        } else if kind.dies_when_defeated {
            DefeatResult::Kill
        } else {
            DefeatResult::Stun
        }
    }

    /// A monster that is stunned or dead lets go of what it carries, into the pile in its
    /// room.
    pub(super) fn drop_carried(&mut self, token: u32) {
        let Some(each) = self
            .monsters
            .iter_mut()
            .find(|each| each.monster.token == token)
        else {
            return;
        };
        if each.carried.is_empty() || !(each.monster.stunned || each.monster.dead) {
            return;
        }
        let at = each.at;
        let items = std::mem::take(&mut each.carried);
        self.floors.drop_items(&at, items);
    }

    /// A monster lost a fight to an explorer.
    pub fn defeat_monster(
        &mut self,
        token: u32,
        stat: Option<Stat>,
        weapon: Option<String>,
        margin: u32,
    ) {
        let Some(each) = self
            .monsters
            .iter()
            .find(|each| each.monster.token == token)
        else {
            return;
        };
        let kind = each.kind.clone();
        let hit = Hit {
            token,
            stat,
            weapon,
            margin,
        };
        let result = self
            .with_script_ref(|script, game| script.defeat_result(game, &hit))
            .flatten()
            .unwrap_or_else(|| Self::default_defeat(&kind, &hit));
        let name = self.foe_name(Foe::Monster(token));
        let Some(each) = self
            .monsters
            .iter_mut()
            .find(|each| each.monster.token == token)
        else {
            return;
        };
        let said = match result {
            DefeatResult::NoEffect => format!("{name} is unharmed"),
            DefeatResult::Stun => {
                each.monster.stun();
                format!("{name} is stunned")
            }
            DefeatResult::Kill => {
                each.monster.dead = true;
                format!("{name} is killed")
            }
            DefeatResult::Damage(points) => {
                if each.monster.hp.is_none() {
                    each.monster.hp = Some(0);
                }
                if each.monster.wound(points) {
                    format!("{name} is killed")
                } else {
                    let left = each.monster.hp.unwrap_or(0);
                    format!("{name} loses {points}: {left} left")
                }
            }
        };
        self.events.push(Event::Notice(said));
        self.drop_carried(token);
        self.events.push(Event::MonstersChanged);
        self.check_outcome();
    }

    // ------------------------------------------------------------------ roles

    pub(super) fn set_role(&mut self, member: usize, role: Role) {
        if let Some(haunt) = &mut self.haunt
            && let Some(slot) = haunt.roles.get_mut(member)
        {
            *slot = role;
        }
        self.refresh_reach();
    }

    /// A hero turns on the others: from now on they are a traitor.
    pub fn become_traitor(&mut self, member: usize) {
        if self.role(member) != Role::Hero {
            return;
        }
        let hidden = self.haunt.as_ref().is_some_and(|haunt| haunt.hidden);
        self.set_role(
            member,
            if hidden {
                Role::HiddenTraitor
            } else {
                Role::Traitor
            },
        );
        if let Some(haunt) = &mut self.haunt
            && haunt.traitor.is_none()
        {
            haunt.traitor = Some(member);
        }
        let name = self.party[member].name.clone();
        if !hidden {
            self.events
                .push(Event::Notice(format!("{name} is now a traitor")));
        }
    }

    /// A hero turns into a monster: they leave the board and the turn order, and a monster
    /// takes their place in the room.
    pub fn become_monster(&mut self, member: usize, def: &MonsterDef) {
        let Some((area, pos)) = self.room_of(member) else {
            return;
        };
        let name = self.party[member].name.clone();
        self.leave_belongings(member);
        let party = &mut self.party[member];
        party.dead = true;
        party.conditions.clear();
        self.turn_over |= member == self.active;
        self.queue.retain(|source| match source {
            super::Source::Draw { member: m, .. } | super::Source::Face { member: m, .. } => {
                *m != member
            }
        });
        if let Some(rt) = &mut self.rt {
            rt.converted.insert(member);
        }
        self.spawn_def_monster(def, area, pos);
        self.events
            .push(Event::Notice(format!("{name} becomes a {}", def.name)));
    }

    /// The hero leaves the house.
    pub fn escape(&mut self, member: usize) {
        let name = self.party[member].name.clone();
        let party = &mut self.party[member];
        party.dead = true;
        party.conditions.clear();
        self.turn_over |= member == self.active;
        if let Some(rt) = &mut self.rt {
            rt.escaped.insert(member);
        }
        self.events
            .push(Event::Notice(format!("{name} escapes from the house")));
    }

    /// Destroys an item the member holds, for a haunt that asks for it.
    pub fn destroy_item(&mut self, member: usize, serial: u32) -> bool {
        let Some(party) = self.party.get_mut(member) else {
            return false;
        };
        let Some(item) = party.inventory.remove(serial, &mut party.stats) else {
            return false;
        };
        let name = item.name.clone();
        if let Some(rt) = &mut self.rt {
            rt.destroyed.insert(item.id);
        }
        self.events
            .push(Event::Notice(format!("The {name} is destroyed")));
        self.check_outcome();
        true
    }

    // ------------------------------------------------------------------ hidden traitor

    /// Whoever holds the token 1 in a hidden traitor haunt, whether they are known or not.
    pub fn hidden_traitor(&self) -> Option<usize> {
        self.haunt.as_ref().filter(|haunt| haunt.hidden)?.traitor
    }

    /// The tokens a member holds face down, for those who may look at them.
    pub fn secret_tokens(&self, member: usize) -> Vec<u32> {
        self.rt
            .as_ref()
            .and_then(|rt| rt.secrets.as_ref())
            .map_or_else(Vec::new, |secrets| secrets.held(member).to_vec())
    }

    fn hidden_rules(&self) -> data::HiddenTraitor {
        self.haunt_def()
            .and_then(|def| def.hidden_traitor)
            .unwrap_or(data::HiddenTraitor {
                can_reveal: true,
                free_attack: true,
                exchange_tokens: false,
            })
    }

    /// Whether the member may turn the hidden traitor's token over.
    pub fn can_reveal_traitor(&self, member: usize) -> bool {
        !self.is_over()
            && self.role(member) == Role::HiddenTraitor
            && self.party.get(member).is_some_and(|party| !party.dead)
            && self.hidden_rules().can_reveal
    }

    /// The hidden traitor turns their token over and fights in the open. They get an
    /// attack on their turn beyond the usual one, if the haunt gives that.
    pub fn reveal_traitor(&mut self, member: usize) -> Result<(), HauntError> {
        if self.haunt.is_none() {
            return Err(HauntError::NoHaunt);
        }
        if self.role(member) != Role::HiddenTraitor {
            return Err(HauntError::NotTheTraitor);
        }
        if !self.can_reveal_traitor(member) {
            return Err(HauntError::CannotReveal);
        }
        self.reveal(member);
        Ok(())
    }

    /// Turns the hidden traitor's token face up, whether they like it or not.
    fn reveal(&mut self, member: usize) {
        if self.role(member) != Role::HiddenTraitor {
            return;
        }
        self.set_role(member, Role::Traitor);
        let free = self.hidden_rules().free_attack;
        if let Some(haunt) = &mut self.haunt {
            haunt.hidden = false;
            haunt.traitor = Some(member);
        }
        if let Some(rt) = &mut self.rt {
            if let Some(secrets) = &mut rt.secrets {
                secrets.reveal(member);
            }
            if free {
                rt.free_attack = Some(member);
            }
        }
        let name = self.party[member].name.clone();
        self.events
            .push(Event::Notice(format!("{name} is the traitor!")));
        self.check_outcome();
    }

    /// Whether the member has a free attack to make.
    pub fn has_free_attack(&self, member: usize) -> bool {
        self.rt
            .as_ref()
            .is_some_and(|rt| rt.free_attack == Some(member))
    }

    /// Those in the room the active character may exchange a token with now.
    pub fn exchange_partners(&self) -> Vec<usize> {
        if !self.hidden_rules().exchange_tokens || self.is_over() || !self.idle() {
            return Vec::new();
        }
        let Some(secrets) = self.rt.as_ref().and_then(|rt| rt.secrets.as_ref()) else {
            return Vec::new();
        };
        let here = self.people_here();
        secrets.partners(self.active, &here)
    }

    /// The active character and the one in their room each give the other a token chosen at
    /// random. Whoever gets the token 1 is a traitor for good.
    pub fn exchange_tokens(
        &mut self,
        with: usize,
        rng: &mut fastrand::Rng,
    ) -> Result<(), HauntError> {
        if self.haunt.is_none() {
            return Err(HauntError::NoHaunt);
        }
        if !self.hidden_rules().exchange_tokens {
            return Err(HauntError::NoExchange);
        }
        if !self.exchange_partners().contains(&with) {
            return Err(HauntError::NobodyToExchangeWith);
        }
        let active = self.active;
        let Some(secrets) = self.rt.as_mut().and_then(|rt| rt.secrets.as_mut()) else {
            return Err(HauntError::NotHidden);
        };
        secrets
            .exchange(active, with, rng)
            .ok_or(HauntError::NobodyToExchangeWith)?;
        let holders: Vec<usize> = [active, with]
            .into_iter()
            .filter(|&seat| secrets.held(seat).contains(&1))
            .collect();
        let names = format!("{} and {}", self.party[active].name, self.party[with].name);
        self.events
            .push(Event::Notice(format!("{names} exchange tokens")));
        for seat in holders {
            self.become_traitor(seat);
        }
        self.check_outcome();
        Ok(())
    }

    // ------------------------------------------------------------------ the elevator

    /// Who chooses where the mystic elevator goes when the member moves it: the traitor, once
    /// they are known, if the member is a hero. `None` when the member chooses.
    pub fn elevator_chooser(&self, mover: usize) -> Option<usize> {
        let haunt = self.haunt.as_ref()?;
        let traitor = haunt.traitor?;
        let known = self.role(traitor).powers().chooses_elevator && !haunt.hidden;
        (self.role(mover) == Role::Hero
            && known
            && traitor != mover
            && self.party.get(traitor).is_some_and(|party| !party.dead))
        .then_some(traitor)
    }

    /// Who is to make the pick that the open card waits for, if it is not the one whose card
    /// it is.
    pub fn who_picks(&self) -> Option<usize> {
        let member = self.card.as_ref()?.resolution.member()?;
        match self.targeting()? {
            cards::Target::Spot(_) => self.elevator_chooser(member),
            _ => None,
        }
    }
}

/// What is in `new` and not in `old`, and what is in `old` and not in `new`, counting
/// duplicates.
fn difference(old: &[String], new: &[String]) -> (Vec<String>, Vec<String>) {
    let mut left = old.to_vec();
    let mut gained = Vec::new();
    for item in new {
        match left.iter().position(|other| other == item) {
            Some(place) => {
                left.swap_remove(place);
            }
            None => gained.push(item.clone()),
        }
    }
    (gained, left)
}
