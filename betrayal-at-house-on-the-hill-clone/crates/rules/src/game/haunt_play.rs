//! A haunt in play: the counters, the turn track and the secrets it keeps, the steps of its
//! setup, its monsters, the hooks of its script, and how it ends.
//!
//! A haunt written as data (`data::HauntDef`) is run by a [`DataScript`]; one with code
//! registered for its number by that. Haunts with neither only have what every haunt has.

use super::asks::{FAR_ENOUGH, PLACE_TILE};
use std::collections::{HashMap, HashSet};

use data::{
    Amount, Area, CardKind, Defeat, Group, HauntDef, Immunity, MonsterDef, Place, RoleName,
    SetupStep, Stat, Winner,
};
use house::{Placement, Pos};

use super::script::{AttackInfo, AttackMods, DataScript, DefeatResult, FightReport, Hit, Outcome};
use super::{Event, Foe, Game, HauntOption, HauntScript};
use crate::framework::{self, Context, Counters, Secrets, Snapshot, Track};
use crate::haunt::Role;
use crate::monsters::{Kind, Mover};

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
#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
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
    /// The actions done this turn, those done for good, and those done in a room.
    pub acted_this_turn: HashSet<String>,
    pub done_actions: HashSet<String>,
    pub done_rooms: HashSet<(String, (Area, Pos))>,
    /// Whom the steps now running are about, when it is not whoever's turn it is.
    actor: Option<usize>,
    /// The front door is open.
    pub exit_open: bool,
    known_rooms: HashSet<String>,
    last_rooms: Vec<Option<(Area, Pos)>>,
    last_items: Vec<Vec<String>>,
    pub(super) script: Option<Box<dyn HauntScript>>,
    /// The haunt's own code, run besides its data.
    pub(super) extra: Option<Box<dyn HauntScript>>,
    watching: bool,
}

/// What of a [`HauntRuntime`] can be copied and sent: everything but its code, which is
/// made again from the haunt's number.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct RuntimeView {
    pub def: Option<HauntDef>,
    pub counters: Counters,
    pub track: Option<Track>,
    pub secrets: Option<Secrets>,
    pub players: usize,
    pub heroes_at_start: usize,
    pub rounds: u32,
    pub escaped: HashSet<usize>,
    pub converted: HashSet<usize>,
    pub destroyed: HashSet<String>,
    pub pending: Vec<Waiting>,
    pub free_attack: Option<usize>,
    pub outcome: Option<Outcome>,
    pub acted_this_turn: HashSet<String>,
    pub done_actions: HashSet<String>,
    pub done_rooms: HashSet<(String, (Area, Pos))>,
    actor: Option<usize>,
    pub exit_open: bool,
    known_rooms: HashSet<String>,
    last_rooms: Vec<Option<(Area, Pos)>>,
    last_items: Vec<Vec<String>>,
    watching: bool,
}

impl HauntRuntime {
    /// A copy that can be sent.
    pub fn view(&self) -> RuntimeView {
        RuntimeView {
            def: self.def.clone(),
            counters: self.counters.clone(),
            track: self.track.clone(),
            secrets: self.secrets.clone(),
            players: self.players,
            heroes_at_start: self.heroes_at_start,
            rounds: self.rounds,
            escaped: self.escaped.clone(),
            converted: self.converted.clone(),
            destroyed: self.destroyed.clone(),
            pending: self.pending.clone(),
            free_attack: self.free_attack,
            outcome: self.outcome.clone(),
            acted_this_turn: self.acted_this_turn.clone(),
            done_actions: self.done_actions.clone(),
            done_rooms: self.done_rooms.clone(),
            actor: self.actor,
            exit_open: self.exit_open,
            known_rooms: self.known_rooms.clone(),
            last_rooms: self.last_rooms.clone(),
            last_items: self.last_items.clone(),
            watching: self.watching,
        }
    }
}

impl RuntimeView {
    /// The runtime again, with the code of haunt `number` made anew.
    pub fn restore(self, number: Option<u32>) -> HauntRuntime {
        let script: Option<Box<dyn HauntScript>> = self
            .def
            .clone()
            .map(|def| Box::new(DataScript::new(def)) as _);
        let extra = number
            .filter(|_| self.def.as_ref().is_some_and(|def| def.script))
            .and_then(crate::haunts::script_for);
        HauntRuntime {
            def: self.def,
            counters: self.counters,
            track: self.track,
            secrets: self.secrets,
            players: self.players,
            heroes_at_start: self.heroes_at_start,
            rounds: self.rounds,
            escaped: self.escaped,
            converted: self.converted,
            destroyed: self.destroyed,
            pending: self.pending,
            free_attack: self.free_attack,
            outcome: self.outcome,
            acted_this_turn: self.acted_this_turn,
            done_actions: self.done_actions,
            done_rooms: self.done_rooms,
            actor: self.actor,
            exit_open: self.exit_open,
            known_rooms: self.known_rooms,
            last_rooms: self.last_rooms,
            last_items: self.last_items,
            script,
            extra,
            watching: self.watching,
        }
    }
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
    /// Whether the action has been done this turn.
    pub fn acted(&self, id: &str) -> bool {
        self.rt
            .as_ref()
            .is_some_and(|rt| rt.acted_this_turn.contains(id))
    }

    /// The next turn is this member's, whoever's it would be.
    pub fn take_next_turn(&mut self, member: usize) {
        self.extra_turn = Some(member);
    }

    /// Ends the active character's turn once what is open is done with.
    pub fn end_turn_soon(&mut self) {
        self.turn_over = true;
        self.moves_left = 0;
    }

    /// Draws a card for the member, once what is open is done with.
    pub fn draw_soon(&mut self, member: usize, kind: CardKind) {
        self.queue.push_back(super::Source::Draw {
            kind,
            member,
            room: None,
        });
    }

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
            heroes_alive: self.heroes().len(),
            track: rt.and_then(|rt| rt.track.as_ref()).map(Track::position),
            counters: rt.map_or_else(|| NONE.get_or_init(Counters::default), |rt| &rt.counters),
        }
    }

    /// The value of an amount now.
    pub fn amount(&self, amount: &Amount) -> i64 {
        framework::evaluate(amount, &self.amount_context())
    }

    /// The living explorers a group names.
    pub fn members_of(&self, group: Group) -> Vec<usize> {
        let alive = |member: &usize| self.party.get(*member).is_some_and(|m| !m.dead);
        match group {
            Group::Heroes => self.heroes(),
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
            Group::Active => Some(self.actor()).filter(alive).into_iter().collect(),
        }
    }

    /// What the goals are checked against.
    pub fn snapshot(&self) -> Snapshot {
        let Some(rt) = &self.rt else {
            return Snapshot::default();
        };
        let heroes = self.heroes();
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

    /// Runs `f` with each of the haunt's scripts in turn: the one for its data (or the one
    /// registered for it), then its own code. A script is out of the game while it runs.
    pub(super) fn with_scripts(&mut self, mut f: impl FnMut(&mut dyn HauntScript, &mut Game)) {
        for own in [false, true] {
            let Some(rt) = &mut self.rt else {
                return;
            };
            let slot = if own { &mut rt.extra } else { &mut rt.script };
            let Some(mut script) = slot.take() else {
                continue;
            };
            f(script.as_mut(), self);
            if let Some(rt) = &mut self.rt {
                let slot = if own { &mut rt.extra } else { &mut rt.script };
                *slot = Some(script);
            }
        }
    }

    /// The haunt's scripts, for the hooks that only look at the game.
    fn scripts_now(&self) -> impl Iterator<Item = &dyn HauntScript> {
        self.rt
            .iter()
            .flat_map(|rt| [&rt.script, &rt.extra])
            .filter_map(|script| script.as_deref())
    }

    /// Whether the haunt lets the attack be made.
    pub(super) fn attack_allowed(
        &self,
        attacker: Foe,
        defender: Foe,
        stat: Option<Stat>,
        weapon: Option<&str>,
    ) -> bool {
        self.scripts_now()
            .all(|script| script.may_attack(self, attacker, defender, stat, weapon))
    }

    pub(super) fn haunt_fought(&mut self, fight: &FightReport, rng: &mut fastrand::Rng) -> bool {
        let mut handled = false;
        self.with_scripts(|script, game| handled |= script.fought(game, fight, rng));
        handled
    }

    pub(super) fn haunt_settled(
        &mut self,
        attacker: Foe,
        defender: Foe,
        winner: Option<Foe>,
        rng: &mut fastrand::Rng,
    ) {
        self.with_scripts(|script, game| script.settled(game, attacker, defender, winner, rng));
    }

    pub(super) fn haunt_reduce_attack(
        &self,
        victim: usize,
        kind: data::DamageKind,
        amount: u32,
    ) -> u32 {
        self.scripts_now().fold(amount, |amount, script| {
            script.reduce_attack(self, victim, kind, amount)
        })
    }

    pub(super) fn haunt_controller(&self, token: u32) -> Option<usize> {
        self.scripts_now()
            .find_map(|script| script.monster_controller(self, token))
    }

    pub(super) fn haunt_monster_rooms(&self, token: u32, rooms: &mut Vec<(Area, Pos)>) -> bool {
        let mut must = false;
        for script in self.scripts_now() {
            must |= script.monster_rooms(self, token, rooms);
        }
        must
    }

    pub(super) fn haunt_passage(&self, token: u32, moves: u32) -> bool {
        self.scripts_now()
            .any(|script| script.passage(self, token, moves))
    }

    pub(super) fn haunt_monster_phase(&mut self, rng: &mut fastrand::Rng) {
        self.with_scripts(|script, game| script.monster_phase(game, rng));
    }

    pub(super) fn haunt_monster_steps(&self, token: u32, steps: u32) -> u32 {
        self.scripts_now().fold(steps, |steps, script| {
            script.monster_steps(self, token, steps)
        })
    }

    pub(super) fn haunt_surcharge(&self, member: usize, at: (Area, Pos)) -> u32 {
        self.scripts_now()
            .map(|script| script.step_surcharge(self, member, at))
            .sum()
    }

    pub(super) fn haunt_monster_blocked(
        &self,
        token: u32,
        from: (Area, Pos),
        to: (Area, Pos),
    ) -> bool {
        self.scripts_now()
            .any(|script| script.monster_blocked(self, token, from, to))
    }

    pub(super) fn haunt_spares(&self, victim: usize) -> bool {
        self.scripts_now().any(|script| script.spares(self, victim))
    }

    pub(super) fn haunt_may_take(&self, member: usize, item: &str) -> bool {
        self.scripts_now()
            .all(|script| script.may_take(self, member, item))
    }

    pub(super) fn haunt_area_open(&self, area: Area) -> bool {
        self.scripts_now()
            .all(|script| script.area_open(self, area))
    }

    pub(super) fn haunt_ignores_room(&self, member: usize, room: &str) -> bool {
        self.scripts_now()
            .any(|script| script.ignores_room(self, member, room))
    }

    pub(super) fn haunt_monster_takes(&self, token: u32) -> bool {
        self.scripts_now()
            .all(|script| script.monster_takes(self, token))
    }

    pub(super) fn haunt_stairs_roll(&self, member: usize) -> Option<(Stat, u32)> {
        self.scripts_now()
            .find_map(|script| script.stairs_roll(self, member))
    }

    pub(super) fn haunt_weapon_allowed(&self, foe: Foe, weapon: Option<&str>) -> bool {
        self.scripts_now()
            .all(|script| script.weapon_allowed(self, foe, weapon))
    }

    pub(super) fn haunt_monster_strike(&mut self, token: u32, rng: &mut fastrand::Rng) -> bool {
        let mut struck = false;
        self.with_scripts(|script, game| struck |= script.monster_strike(game, token, rng));
        struck
    }

    pub(super) fn haunt_monster_options(&self, token: u32) -> Vec<HauntOption> {
        self.scripts_now()
            .flat_map(|script| script.monster_options(self, token))
            .collect()
    }

    pub(super) fn haunt_monster_option(&mut self, token: u32, id: &str, rng: &mut fastrand::Rng) {
        self.with_scripts(|script, game| script.monster_option(game, token, id, rng));
        self.check_outcome();
    }

    pub(super) fn haunt_blast(&mut self, rooms: &[(Area, Pos)]) {
        self.with_scripts(|script, game| script.blast(game, rooms));
    }

    pub(super) fn haunt_elevator_works(&self) -> bool {
        self.scripts_now().all(|script| script.elevator_works(self))
    }

    pub(super) fn haunt_monster_rides(&self, token: u32) -> bool {
        self.scripts_now()
            .any(|script| script.monster_rides(self, token))
    }

    pub(super) fn haunt_draws_at_end(&self) -> bool {
        self.scripts_now().any(|script| script.draws_at_end(self))
    }

    pub(super) fn haunt_speed(&self, member: usize, speed: u32) -> u32 {
        self.scripts_now()
            .fold(speed, |speed, script| script.speed(self, member, speed))
    }

    pub(super) fn haunt_before_draw(
        &mut self,
        member: usize,
        kind: CardKind,
        rng: &mut fastrand::Rng,
    ) -> bool {
        let mut handled = false;
        self.with_scripts(|script, game| {
            handled |= !handled && script.before_draw(game, member, kind, rng);
        });
        handled
    }

    pub(super) fn haunt_monster_targets(&self, token: u32) -> Option<Vec<(Area, Pos)>> {
        self.scripts_now()
            .find_map(|script| script.monster_targets(self, token))
    }

    pub(super) fn haunt_may_use(&self, member: usize, action: &str) -> bool {
        self.scripts_now()
            .all(|script| script.may_use(self, member, action))
    }

    /// Whether the haunt lets an explorer, or a monster, into the room.
    pub fn may_enter(&self, member: Option<usize>, room: (Area, Pos)) -> bool {
        self.scripts_now()
            .all(|script| script.may_enter(self, member, room))
    }

    pub(super) fn haunt_monster_moved(&mut self, token: u32, rng: &mut fastrand::Rng) {
        self.with_scripts(|script, game| script.monster_moved(game, token, rng));
    }

    /// Lets the haunt keep anyone whose trait has run out in play.
    pub(super) fn haunt_rescue(&mut self) {
        if self.rt.is_none() {
            return;
        }
        let mut rng = fastrand::Rng::with_seed(u64::from(self.next_id));
        for member in 0..self.party.len() {
            let explorer = &self.party[member];
            if explorer.dead || !explorer.stats.is_dead() {
                continue;
            }
            let mut kept = false;
            self.with_scripts(|script, game| {
                kept |= !kept && script.on_skull(game, member, &mut rng);
            });
            if kept {
                for stat in Stat::ALL {
                    let track = self.party[member].stats.get_mut(stat);
                    if track.is_dead() {
                        track.adjust(1);
                    }
                }
            }
        }
    }

    /// Fits out the game for the haunt that has just been made the game's, and runs its
    /// setup.
    pub(super) fn begin_runtime(&mut self, beginning: Beginning, rng: &mut fastrand::Rng) {
        let Beginning { def, secrets } = beginning;
        let number = self.haunt.as_ref().map_or(0, |haunt| haunt.number);
        let heroes_at_start = self.heroes().len();
        let mut counters = Counters::default();
        let mut track = None;
        if let Some(def) = &def {
            counters = Counters::new(&def.counters);
            track = def.track.as_ref().map(Track::new);
            for token in &def.tokens {
                if self.data.token(&token.id).is_none() {
                    std::sync::Arc::make_mut(&mut self.data)
                        .tokens
                        .push(token.clone());
                }
            }
        }
        let script: Option<Box<dyn HauntScript>> = self
            .scripts
            .remove(&number)
            .or_else(|| def.clone().map(|def| Box::new(DataScript::new(def)) as _));
        let extra = def
            .as_ref()
            .filter(|def| def.script)
            .and_then(|_| crate::haunts::script_for(number));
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
            acted_this_turn: HashSet::new(),
            done_actions: HashSet::new(),
            done_rooms: HashSet::new(),
            actor: None,
            exit_open: false,
            known_rooms: HashSet::new(),
            last_rooms: Vec::new(),
            last_items: Vec::new(),
            script,
            extra,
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
        self.with_scripts(|script, game| script.setup(game, rng));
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
        self.with_scripts(|script, game| script.watch(game, rng));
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
            self.with_scripts(|script, game| script.on_room_discovered(game, area, pos, rng));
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
                self.with_scripts(|script, game| {
                    script.on_enter_room(game, member, area, pos, rng)
                });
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
                self.with_scripts(|script, game| script.on_item_lost(game, member, &item));
            }
            for item in gained {
                self.with_scripts(|script, game| script.on_item_gained(game, member, &item));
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
        let mut outcome = None;
        self.with_scripts(|script, game| {
            if outcome.is_none() {
                outcome = script.check_win(game);
            }
        });
        if let Some(outcome) = outcome {
            self.finish(outcome);
            return;
        }
        // With or without a traitor, there is nothing left to play with no hero.
        let snapshot = self.snapshot();
        if snapshot.heroes_alive == 0 && snapshot.heroes_escaped == 0 {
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
        self.asking = None;
        self.asks.clear();
        self.phase = None;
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
        if let Some(rt) = &mut self.rt {
            rt.acted_this_turn.clear();
        }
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
        self.with_scripts(|script, game| script.turn_start(game, member, role, rng));
        self.check_outcome();
    }

    /// The active character's turn is over.
    pub(super) fn haunt_turn_end(&mut self, rng: &mut fastrand::Rng) {
        if self.rt.is_none() || self.is_over() {
            return;
        }
        let member = self.active;
        let role = self.role(member);
        self.with_scripts(|script, game| script.turn_end(game, member, role, rng));
        let advances = self
            .rt
            .as_ref()
            .and_then(|rt| rt.track.as_ref())
            .map(|track| track.advance);
        let revealer = self.haunt.as_ref().map(|haunt| haunt.revealer);
        let moves_on = match advances {
            Some(data::TrackAdvance::TraitorTurnEnd) => role != Role::Hero,
            Some(data::TrackAdvance::RevealerTurnEnd) => revealer == Some(member),
            _ => false,
        };
        if moves_on {
            self.advance_track(rng);
        }
        self.check_outcome();
    }

    /// Where a dead explorer's turn would have come: the clock a traitor or revealer
    /// keeps goes on, and a script is asked whether there is more they must still do.
    pub(super) fn haunt_dead_turn(&mut self, seat: usize, rng: &mut fastrand::Rng) {
        if self.rt.is_none() || self.is_over() {
            return;
        }
        let was = std::mem::replace(&mut self.active, seat);
        let role = self.role(seat);
        let revealer = self.haunt.as_ref().map(|haunt| haunt.revealer);
        let advances = self
            .rt
            .as_ref()
            .and_then(|rt| rt.track.as_ref())
            .map(|track| track.advance);
        let plays = self
            .scripts_now()
            .any(|script| script.plays_when_dead(self, seat));
        if advances == Some(data::TrackAdvance::TraitorTurn) && role != Role::Hero {
            self.advance_track(rng);
        }
        if plays {
            self.with_scripts(|script, game| script.turn_start(game, seat, role, rng));
            self.with_scripts(|script, game| script.turn_end(game, seat, role, rng));
        }
        let moves_on = match advances {
            Some(data::TrackAdvance::TraitorTurnEnd) => role != Role::Hero,
            Some(data::TrackAdvance::RevealerTurnEnd) => revealer == Some(seat),
            _ => false,
        };
        if moves_on {
            self.advance_track(rng);
        }
        self.check_outcome();
        self.active = was;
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
        self.with_scripts(|script, game| script.round_end(game, rng));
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
        self.with_scripts(|script, game| script.track_advanced(game, from, to, &events, rng));
        self.check_outcome();
    }

    /// The monster with this token is about to move.
    pub(super) fn haunt_monster_turn(&mut self, token: u32, rng: &mut fastrand::Rng) {
        self.with_scripts(|script, game| script.monster_turn(game, token, rng));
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
        self.with_scripts(|script, game| script.on_death(game, member));
    }

    /// Dice a haunt adds to or takes from an attack.
    pub(super) fn haunt_attack_mods(&mut self, info: &AttackInfo) -> AttackMods {
        let mut mods = AttackMods::default();
        self.with_scripts(|script, game| {
            let more = script.attack_modifiers(game, info);
            mods.attacker_dice += more.attacker_dice;
            mods.defender_dice += more.defender_dice;
            mods.attacker_total += more.attacker_total;
            mods.defender_total += more.defender_total;
        });
        mods
    }

    // ------------------------------------------------------------------ steps

    /// Does what the steps say, in order.
    pub fn run_steps(&mut self, steps: &[SetupStep], rng: &mut fastrand::Rng) {
        for step in steps {
            self.run_step(step, rng);
        }
    }

    /// Does what the steps say, about this member.
    pub fn run_steps_for(&mut self, steps: &[SetupStep], member: usize, rng: &mut fastrand::Rng) {
        let before = self.rt.as_mut().and_then(|rt| rt.actor.replace(member));
        self.run_steps(steps, rng);
        if let Some(rt) = &mut self.rt {
            rt.actor = before;
        }
    }

    /// Whom the steps now running are about.
    pub fn actor(&self) -> usize {
        self.rt
            .as_ref()
            .and_then(|rt| rt.actor)
            .unwrap_or(self.active)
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
                    self.change_trait(member, *stat, delta);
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
                chooser,
            } => self.search_and_place(room, *area, *far_from_revealer, *chooser, rng),
            SetupStep::GiveItem { who, item } => {
                for member in self.members_of(*who) {
                    self.grant(member, item);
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
            SetupStep::Script { id } => {
                let member = self.actor();
                self.with_scripts(|script, game| script.step(game, id, member, rng));
            }
            SetupStep::Escape { who } => {
                for member in self.members_of(*who) {
                    self.escape(member);
                }
            }
            SetupStep::AddState { who, state } => {
                for member in self.members_of(*who) {
                    self.add_state(member, state);
                }
            }
            SetupStep::RemoveState { who, state } => {
                for member in self.members_of(*who) {
                    self.remove_state(member, state);
                }
            }
            SetupStep::Damage {
                who,
                kind,
                amount,
                dice,
            } => {
                for member in self.members_of(*who) {
                    let amount = match (amount, dice) {
                        (Some(amount), _) => self.amount(amount).max(0) as u32,
                        (None, Some(dice)) => {
                            // Rolled on a card by the one who takes the damage.
                            let dice = self.amount(dice).max(0) as u32;
                            let kind_name = match kind {
                                data::DamageKind::Physical => "physical",
                                data::DamageKind::Mental => "mental",
                            };
                            self.roll_card(
                                super::RollCard::new(
                                    format!("{}damage:{member}:{kind_name}", super::ENGINE),
                                    member,
                                    "Damage",
                                    super::RollDice::Fixed(dice),
                                )
                                .text(format!("The total is {kind_name} damage to you."))
                                .total(),
                            );
                            continue;
                        }
                        (None, None) => 0,
                    };
                    self.damage(member, *kind, amount);
                }
            }
            SetupStep::Kill { who } => {
                for member in self.members_of(*who) {
                    self.kill(member);
                }
            }
            SetupStep::RemoveItem { who, item } => {
                for member in self.members_of(*who) {
                    self.take_item(member, item);
                }
            }
            SetupStep::StunMonsters { monster, at } => {
                for token in self.monsters_of(monster, at.as_ref(), rng) {
                    self.stun_monster(token);
                }
            }
            SetupStep::KillMonsters { monster, at } => {
                for token in self.monsters_of(monster, at.as_ref(), rng) {
                    self.kill_monster(token);
                }
            }
            SetupStep::DropItem { item, at, count } => {
                let Some(places) = self.places_or_wait(at, step, rng) else {
                    return;
                };
                let count = count.as_ref().map_or(1, |count| self.amount(count)).max(0);
                for place in places {
                    for _ in 0..count {
                        self.drop_at(place, item);
                    }
                }
            }
            SetupStep::OpenExit => {
                if let Some(rt) = &mut self.rt {
                    rt.exit_open = true;
                }
                self.notice("The front door is open");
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
        if let Place::EachOf { rooms } = place {
            let missing: Vec<String> = rooms
                .iter()
                .filter(|room| self.house.find(room).is_none())
                .cloned()
                .collect();
            for room in missing {
                let step = step_at(step, &room);
                if let Some(rt) = &mut self.rt {
                    rt.pending.push(Waiting { room, step });
                }
            }
        }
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
        let rooms: Vec<(String, Area, Pos)> = self
            .placed_rooms()
            .into_iter()
            .filter(|&(_, area, pos)| !self.is_closed((area, pos)))
            .collect();
        let of_symbol = |id: &str, symbol: data::CardKind| {
            self.room_cards.get(id).copied().flatten() == Some(symbol)
        };
        let member_room = |member: Option<usize>| member.and_then(|member| self.room_of(member));
        Ok(match place {
            Place::Room { room } => vec![self.house.find(room).ok_or_else(|| room.clone())?],
            Place::AnyOf { rooms: wanted } => {
                let found: Vec<(Area, Pos)> = wanted
                    .iter()
                    .filter_map(|room| self.house.find(room))
                    .collect();
                match rng.choice(found) {
                    Some(at) => vec![at],
                    None => return Err(wanted.first().cloned().unwrap_or_default()),
                }
            }
            // Those not in the house are waited for one by one, in `places_or_wait`.
            Place::EachOf { rooms: wanted } => wanted
                .iter()
                .filter_map(|room| self.house.find(room))
                .collect(),
            Place::ActiveRoom => member_room(Some(self.actor())).into_iter().collect(),
            Place::RandomDistinct {
                count,
                symbol,
                area,
            } => {
                let mut choices: Vec<(Area, Pos)> = rooms
                    .iter()
                    .filter(|(id, room_area, _)| {
                        area.is_none_or(|area| area == *room_area)
                            && symbol.is_none_or(|symbol| of_symbol(id, symbol))
                    })
                    .map(|&(_, area, pos)| (area, pos))
                    .collect();
                rng.shuffle(&mut choices);
                choices.truncate(self.amount(count).max(0) as usize);
                choices
            }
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
                    .heroes()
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
        chooser: Option<data::TileChooser>,
        rng: &mut fastrand::Rng,
    ) {
        if self.house.find(room).is_some() {
            return;
        }
        if let Some(chooser) = chooser
            && self.ask_where_tile_goes(room, area, far_from_revealer, chooser, rng)
        {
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

    /// Asks a player where the room searched out of the stack goes, and which way round, from
    /// the places that fit (those at least 5 rooms from the revealer, or else the farthest,
    /// when it is to be far from them). The room is built when the answer comes
    /// ([`Game::room_picked`]). `false` if there is nowhere to ask about, or no one to ask.
    fn ask_where_tile_goes(
        &mut self,
        room: &str,
        area: Option<Area>,
        far_from_revealer: bool,
        chooser: data::TileChooser,
        rng: &mut fastrand::Rng,
    ) -> bool {
        let Some(haunt) = &self.haunt else {
            return false;
        };
        let revealer = haunt.revealer;
        let seat = match chooser {
            data::TileChooser::Traitor => haunt.traitor.unwrap_or(revealer),
            data::TileChooser::Revealer => revealer,
            data::TileChooser::LeftOfRevealer => {
                let count = self.party.len().max(1);
                (1..=count)
                    .map(|step| (revealer + step) % count)
                    .find(|&seat| !self.party[seat].dead)
                    .unwrap_or(revealer)
            }
            data::TileChooser::Hero => self.hero_chooser(),
        };
        let from = self.room_of(revealer);
        let mut places = self.places_for_room(room, rng);
        places.retain(|at| area.is_none_or(|area| at.0 == area));
        if far_from_revealer {
            let distance = |at: &(Area, Pos)| match from {
                Some((from_area, pos)) if from_area == at.0 => pos.distance(at.1),
                _ => 0,
            };
            let farthest = places.iter().map(distance).max().unwrap_or(0);
            let wanted = farthest.min(FAR_ENOUGH);
            places.retain(|at| distance(at) >= wanted);
        }
        let name = room.replace('_', " ");
        let prompt = format!("Where does the {name} go?");
        let key = format!("{PLACE_TILE}{room}");
        self.ask_build(seat, &key, &prompt, room, Some(places), rng)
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
        kind.unslowed = def.unslowed;
        kind.carries_items = def.carries;
        kind.explores = def.explores;
        kind.must_attack = def.must_attack;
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
        kind.mover = match def.moves {
            data::MonsterDefMoves::Traitor => Mover::Traitor,
            data::MonsterDefMoves::Auto => Mover::Game,
            data::MonsterDefMoves::None => Mover::Nobody,
        };
        kind.attacks = def.attacks;
        kind.attackable = def.attackable;
        kind.attacked_with = def.attacked_with.clone();
        kind.attacks_with = def.attacks_with.clone();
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
        let living = self
            .monsters
            .iter()
            .any(|each| each.monster.token == token && !each.monster.dead);
        if living
            && self
                .scripts_now()
                .any(|script| script.keeps_carried(self, token))
        {
            return;
        }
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
        let mut result = None;
        self.with_scripts(|script, game| {
            result = script.defeat_result(game, &hit).or(result);
        });
        let result = result.unwrap_or_else(|| Self::default_defeat(&kind, &hit));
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
        if matches!(result, DefeatResult::Stun | DefeatResult::Damage(_)) {
            self.with_scripts(|script, game| script.monster_defeated(game, token));
        }
        self.events.push(Event::MonstersChanged);
        self.check_outcome();
    }

    // ------------------------------------------------------------------ roles

    pub(crate) fn set_role(&mut self, member: usize, role: Role) {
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
        if self.party.get(member).is_none_or(|member| member.dead) {
            return;
        }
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

    /// Brings someone who had got out back into the room.
    pub fn unescape(&mut self, member: usize, at: (Area, Pos), rng: &mut fastrand::Rng) {
        let gone = self
            .rt
            .as_mut()
            .is_some_and(|rt| rt.escaped.remove(&member));
        if let Some(party) = self.party.get_mut(member).filter(|_| gone) {
            party.dead = false;
            let name = party.name.clone();
            self.place_explorer(member, at, rng);
            self.notice(format!("{name} is pulled back into the house"));
        }
    }

    /// Those who have got out of the house.
    pub fn escaped(&self) -> Vec<usize> {
        (0..self.party.len())
            .filter(|&member| self.has_escaped(member))
            .collect()
    }

    /// Whether the member has got out of the house.
    pub fn has_escaped(&self, member: usize) -> bool {
        self.rt
            .as_ref()
            .is_some_and(|rt| rt.escaped.contains(&member))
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

    // ------------------------------------------------------------------ what haunts do

    /// Damage the member takes, and splits as they choose.
    pub fn damage(&mut self, member: usize, kind: data::DamageKind, amount: u32) {
        if amount == 0 || self.party.get(member).is_none_or(|member| member.dead) {
            return;
        }
        let face = cards::combat_face(
            "The haunt",
            &format!("{amount} points of {kind:?} damage."),
            vec![data::Effect::Damage {
                amount: Some(amount),
                dice: None,
                kind,
            }],
        );
        self.queue.push_back(super::Source::Face {
            face: Box::new(face),
            member,
            origin: super::Origin::Other,
        });
    }

    /// Moves a trait of the member along its track, as far as they are not shielded.
    pub fn change_trait(&mut self, member: usize, stat: Stat, delta: i32) {
        let lethal = self.haunt_started();
        let Some(explorer) = self.party.get_mut(member) else {
            return;
        };
        let track = explorer.stats.get_mut(stat);
        if delta >= 0 || (lethal && !explorer.guard.floor) {
            track.adjust(delta);
        } else {
            track.adjust_alive(delta);
        }
        self.bury();
    }

    /// The member dies, whatever their traits say.
    pub fn kill(&mut self, member: usize) {
        if self.party.get(member).is_none_or(|member| member.dead) {
            return;
        }
        let name = self.party[member].name.clone();
        self.leave_belongings(member);
        let explorer = &mut self.party[member];
        explorer.dead = true;
        explorer.conditions.clear();
        self.turn_over |= member == self.active;
        self.queue.retain(|source| match source {
            super::Source::Draw { member: m, .. } | super::Source::Face { member: m, .. } => {
                *m != member
            }
        });
        self.events
            .push(Event::Died(vec![format!("{name} has died")]));
        self.haunt_death(member);
        self.check_outcome();
    }

    /// Whether a token stands for the monster on the map, so that it is not drawn itself.
    pub fn monster_unmarked(&self, token: u32) -> bool {
        let id = self
            .monsters
            .iter()
            .find(|each| each.monster.token == token)
            .and_then(|each| each.kind.def.as_deref());
        id.and_then(|id| self.def_monster(id))
            .is_some_and(|def| def.unmarked)
    }

    /// The living monsters of a kind, or those of them where the place says.
    fn monsters_of(&self, kind: &str, at: Option<&Place>, rng: &mut fastrand::Rng) -> Vec<u32> {
        let places = at.map(|at| self.resolve_place(at, rng).unwrap_or_default());
        self.monsters
            .iter()
            .filter(|each| !each.monster.dead && each.kind.def.as_deref() == Some(kind))
            .filter(|each| {
                places
                    .as_ref()
                    .is_none_or(|places| places.contains(&each.at))
            })
            .map(|each| each.monster.token)
            .collect()
    }

    /// The tokens of the living monsters of the haunt's kind.
    pub fn living_monsters(&self, kind: &str) -> Vec<u32> {
        self.monsters
            .iter()
            .filter(|each| !each.monster.dead && each.kind.def.as_deref() == Some(kind))
            .map(|each| each.monster.token)
            .collect()
    }

    /// The room the monster with this token is in.
    pub fn monster_room(&self, token: u32) -> Option<(Area, Pos)> {
        self.monster(token).map(|each| each.at)
    }

    pub fn stun_monster(&mut self, token: u32) {
        if let Some(index) = self.monster_index(token) {
            self.monsters[index].monster.stun();
            self.drop_carried(token);
            self.events.push(Event::MonstersChanged);
        }
    }

    pub fn kill_monster(&mut self, token: u32) {
        if let Some(index) = self.monster_index(token) {
            self.monsters[index].monster.dead = true;
            self.drop_carried(token);
            self.events.push(Event::MonstersChanged);
            self.check_outcome();
        }
    }

    /// Puts the monster in the room.
    pub fn move_monster(&mut self, token: u32, to: (Area, Pos)) {
        if let Some(index) = self.monster_index(token) {
            self.monsters[index].at = to;
            self.events.push(Event::MonstersChanged);
        }
    }

    /// Puts the member in the room at once.
    pub fn place_explorer(&mut self, member: usize, to: (Area, Pos), rng: &mut fastrand::Rng) {
        if let Some(cell) = self.cell_in(member, to.0, to.1, rng) {
            self.party[member].mob.teleport(cell);
            self.events.push(Event::Moved(member));
            self.arrive(member, to.0, to.1);
            self.refresh_reach();
        }
    }

    /// Leaves a haunt item or card in the pile of a room.
    pub fn drop_at(&mut self, at: (Area, Pos), item: &str) {
        match self.make_item(item) {
            Some(item) => self.floors.drop_items(&at, [item]),
            None => tracing::warn!(item, "no such item"),
        }
    }

    /// Closes a room for good: nobody can go into it, and whoever is in it dies. `what` is
    /// the word for what happened to it.
    pub fn close_room(&mut self, at: (Area, Pos), what: &str) {
        if self.is_closed(at) || self.house.board(at.0).and_then(|b| b.room(at.1)).is_none() {
            return;
        }
        self.closed.insert(at, what.to_owned());
        let name = self.room_name(at.0, at.1);
        self.notice(format!("The {} {what}", self.room_title(at.0, at.1)));
        tracing::info!(%name, what, "a room closes");
        for member in 0..self.party.len() {
            if self.room_of(member) == Some(at) {
                self.kill(member);
            }
        }
        let caught: Vec<u32> = self
            .monsters
            .iter()
            .filter(|each| each.at == at)
            .map(|each| each.monster.token)
            .collect();
        for token in caught {
            self.kill_monster(token);
        }
        self.refresh_reach();
        self.events.push(Event::MonstersChanged);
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

    /// The face-down tokens this member holds, in a haunt that deals them. Only their own
    /// player should be shown them.
    pub fn tokens_held(&self, member: usize) -> &[u32] {
        self.rt
            .as_ref()
            .and_then(|rt| rt.secrets.as_ref())
            .map_or(&[], |secrets| secrets.held(member))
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
        self.swap_tokens(self.active, with, rng)
    }

    /// The two swap a token each, whatever the haunt says about asking to.
    pub(crate) fn swap_tokens(
        &mut self,
        active: usize,
        with: usize,
        rng: &mut fastrand::Rng,
    ) -> Result<(), HauntError> {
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
    /// Whose card is open: whoever it is being resolved for, or, once it is only waiting
    /// to be put away, whoever rolled on it. Only they act on it.
    pub fn card_owner(&self) -> Option<usize> {
        let resolution = &self.card.as_ref()?.resolution;
        resolution
            .member()
            .or_else(|| resolution.rolled().map(|rolled| rolled.member))
    }

    pub fn who_picks(&self) -> Option<usize> {
        let member = self.card.as_ref()?.resolution.member()?;
        match self.targeting()? {
            cards::Target::Spot(_) => self.elevator_chooser(member),
            _ => None,
        }
    }
}

/// The same step, for one of the rooms of an `each_of` place.
fn step_at(step: &SetupStep, room: &str) -> SetupStep {
    let at = Place::Room {
        room: room.to_owned(),
    };
    let mut step = step.clone();
    match &mut step {
        SetupStep::PlaceToken { at: place, .. }
        | SetupStep::RemoveToken { at: place, .. }
        | SetupStep::DropItem { at: place, .. } => *place = at,
        SetupStep::Spawn { at: place, .. } => *place = Some(at),
        _ => {}
    }
    step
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
