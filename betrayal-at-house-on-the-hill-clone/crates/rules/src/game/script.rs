//! What a haunt does that the rules of the book do not: the hooks a haunt can fill in, and
//! the haunt written as data (`data::HauntDef`) that fills them in by default.
//!
//! A haunt whose number has a script registered with [`Game::register_script`] uses it in
//! place of the data-driven one. A script that wants some of the data-driven behaviour can
//! hold a [`DataScript`] and pass the hooks on to it.

use data::{Area, CardKind, DamageKind, Goal, HauntDef, Stat, Winner};
use house::Pos;

use super::{Foe, Game};
use crate::framework::{self, Snapshot};
use crate::haunt::Role;

/// How a haunt ended.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Outcome {
    pub winners: Winner,
    /// Who won, when the haunt has winners of its own rather than a side.
    pub names: Vec<String>,
    /// Said to the players.
    pub reason: String,
}

impl Outcome {
    pub fn new(winners: Winner, reason: &str) -> Self {
        Self {
            winners,
            names: Vec::new(),
            reason: reason.to_owned(),
        }
    }

    /// Who won: `the heroes win`.
    pub fn side(&self) -> String {
        match (&self.names[..], self.winners) {
            ([], Winner::Heroes) => "the heroes win".to_owned(),
            ([], Winner::Traitor) => "the traitor wins".to_owned(),
            ([one], _) => format!("{one} wins"),
            (names, _) => format!("{} win", names.join(" and ")),
        }
    }

    /// Why it ended, as a sentence start: `Every hero is dead`.
    pub fn reason(&self) -> String {
        let mut reason = self.reason.chars();
        reason
            .next()
            .map(|first| first.to_uppercase().chain(reason).collect())
            .unwrap_or_default()
    }

    /// The line to show: `Every hero is dead: the traitor wins.`
    pub fn text(&self) -> String {
        format!("{}: {}.", self.reason(), self.side())
    }
}

/// An attack about to be rolled.
#[derive(Debug, Clone)]
pub struct AttackInfo {
    pub attacker: Foe,
    pub defender: Foe,
    pub stat: Stat,
    /// The id of the weapon used, if one is.
    pub weapon: Option<String>,
}

/// Something a haunt's code offers the active character, as a button. Picking it runs the
/// [`HauntScript::step`] with its id.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HauntOption {
    pub id: String,
    pub label: String,
}

impl HauntOption {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
        }
    }
}

/// A fight whose dice are settled and have a winner.
#[derive(Debug, Clone)]
pub struct FightReport {
    pub attacker: Foe,
    pub defender: Foe,
    pub stat: Stat,
    pub weapon: Option<String>,
    /// Who came out ahead.
    pub winner: Foe,
    pub loser: Foe,
    pub margin: u32,
}

/// Dice a haunt adds to or takes from the two sides of an attack.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AttackMods {
    pub attacker_dice: i32,
    pub defender_dice: i32,
    /// Added to what the dice come to.
    pub attacker_total: i32,
    pub defender_total: i32,
}

/// A monster that lost a fight.
#[derive(Debug, Clone)]
pub struct Hit {
    pub token: u32,
    /// The trait the fight was over, or none for something that simply hurts, such as a
    /// blast.
    pub stat: Option<Stat>,
    /// The id of the weapon the explorer used, if one.
    pub weapon: Option<String>,
    /// By how much the explorer won.
    pub margin: u32,
}

/// What losing a fight does to a monster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DefeatResult {
    /// It is immune.
    NoEffect,
    Stun,
    Kill,
    /// It loses this many hit points.
    Damage(u32),
}

/// Copying a script behind a `Box<dyn HauntScript>`: every script that is `Clone` has it,
/// so that a game, with the state its haunt's code keeps, can be saved and brought back.
pub trait ScriptClone {
    fn clone_script(&self) -> Box<dyn HauntScript>;
}

impl<T: HauntScript + Clone + 'static> ScriptClone for T {
    fn clone_script(&self) -> Box<dyn HauntScript> {
        Box::new(self.clone())
    }
}

/// What a script keeps, as JSON, so that a snapshot of a game can hold it. Every script that
/// is `Serialize` and `Deserialize` has it, so one that keeps state cannot be left out.
pub trait ScriptState {
    fn save_state(&self) -> Result<serde_json::Value, serde_json::Error>;
    fn load_state(&mut self, state: serde_json::Value) -> Result<(), serde_json::Error>;
}

impl<T: serde::Serialize + serde::de::DeserializeOwned> ScriptState for T {
    fn save_state(&self) -> Result<serde_json::Value, serde_json::Error> {
        serde_json::to_value(self)
    }

    fn load_state(&mut self, state: serde_json::Value) -> Result<(), serde_json::Error> {
        *self = serde_json::from_value(state)?;
        Ok(())
    }
}

impl Clone for Box<dyn HauntScript> {
    fn clone(&self) -> Self {
        self.clone_script()
    }
}

/// The hooks of a haunt. Each does nothing unless a haunt fills it in. They are called with
/// the whole game, so that a haunt can change anything the rules can.
///
/// While a hook runs the script is out of the game: what the hook does to the game does
/// not call the hooks again.
pub trait HauntScript: ScriptClone + ScriptState {
    /// The haunt begins, after roles are settled.
    fn setup(&mut self, _game: &mut Game, _rng: &mut fastrand::Rng) {}
    /// A turn begins for the member, who has this role.
    fn turn_start(
        &mut self,
        _game: &mut Game,
        _member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
    }
    /// Whether the dead member still has something to do where their turn would come:
    /// `turn_start` and `turn_end` are then called for them.
    fn plays_when_dead(&self, _game: &Game, _member: usize) -> bool {
        false
    }
    /// The member's turn is over.
    fn turn_end(
        &mut self,
        _game: &mut Game,
        _member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
    }
    /// The monster with this token is about to take its turn.
    fn monster_turn(&mut self, _game: &mut Game, _token: u32, _rng: &mut fastrand::Rng) {}
    /// The member has died.
    fn on_death(&mut self, _game: &mut Game, _member: usize) {}
    /// A room was put in the house.
    fn on_room_discovered(
        &mut self,
        _game: &mut Game,
        _area: Area,
        _pos: Pos,
        _rng: &mut fastrand::Rng,
    ) {
    }
    /// The member came to hold the item.
    fn on_item_gained(&mut self, _game: &mut Game, _member: usize, _item: &str) {}
    /// The member no longer holds the item.
    fn on_item_lost(&mut self, _game: &mut Game, _member: usize, _item: &str) {}
    /// The member is in another room than they were.
    fn on_enter_room(
        &mut self,
        _game: &mut Game,
        _member: usize,
        _area: Area,
        _pos: Pos,
        _rng: &mut fastrand::Rng,
    ) {
    }
    /// The turn track moved from one number to another, reaching the events at these places
    /// in its definition.
    fn track_advanced(
        &mut self,
        _game: &mut Game,
        _from: i64,
        _to: i64,
        _events: &[usize],
        _rng: &mut fastrand::Rng,
    ) {
    }
    /// Dice added to or taken from an attack.
    fn attack_modifiers(&mut self, _game: &Game, _attack: &AttackInfo) -> AttackMods {
        AttackMods::default()
    }
    /// An attack's dice are settled: `winner` is `None` for a tie. Told before [`Self::fought`].
    fn settled(
        &mut self,
        _game: &mut Game,
        _attacker: Foe,
        _defender: Foe,
        _winner: Option<Foe>,
        _rng: &mut fastrand::Rng,
    ) {
    }
    /// A contest begun by [`Game::start_contest`] is settled, with the totals of its first
    /// and second side once roll aids are done with.
    fn contested(
        &mut self,
        _game: &mut Game,
        _key: &str,
        _args: &[u32],
        _first: u32,
        _second: u32,
        _rng: &mut fastrand::Rng,
    ) {
    }
    /// The damage an explorer takes from a lost attack, given what they would.
    fn reduce_attack(&self, _game: &Game, _victim: usize, _kind: DamageKind, amount: u32) -> u32 {
        amount
    }
    /// Who moves this monster by hand, if not as its kind says.
    fn monster_controller(&self, _game: &Game, _token: u32) -> Option<usize> {
        None
    }
    /// Narrows the rooms a monster moved by hand may go to. `true` if it must go on to one
    /// of them.
    fn monster_rooms(&self, _game: &Game, _token: u32, _rooms: &mut Vec<(Area, Pos)>) -> bool {
        false
    }
    /// Whether the monster, with this many moves, may go to any room in the house instead.
    fn passage(&self, _game: &Game, _token: u32, _moves: u32) -> bool {
        false
    }
    /// What a lost fight does to a monster, if not what its kind says.
    fn defeat_result(&mut self, _game: &Game, _hit: &Hit) -> Option<DefeatResult> {
        None
    }
    /// Whether the haunt is over. Asked after every action.
    fn check_win(&mut self, _game: &Game) -> Option<Outcome> {
        None
    }
    /// What the member can do on their turn besides what the data lists.
    fn actions(&self, _game: &Game, _member: usize) -> Vec<HauntOption> {
        Vec::new()
    }
    /// Does a part of the haunt that only code can: a `script` step, or one of
    /// [`Self::actions`], for this member (whoever's turn it is when no one else is meant).
    fn step(&mut self, _game: &mut Game, _id: &str, _member: usize, _rng: &mut fastrand::Rng) {}
    /// An answer to a question put with [`Game::ask`].
    fn chose(
        &mut self,
        _game: &mut Game,
        _key: &str,
        _option: usize,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
    }
    /// A roll put with [`Game::roll_card`] came out: `row` is the row of the chart that
    /// came up and `total` what was rolled. Keys that are not the script's are ignored.
    fn rolled(
        &mut self,
        _game: &mut Game,
        _key: &str,
        _row: usize,
        _total: u32,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
    }
    /// A room picked for a question put with [`Game::ask_room`].
    fn picked(
        &mut self,
        _game: &mut Game,
        _key: &str,
        _at: (Area, Pos),
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
    }
    /// Whether the attack may be made. `stat` is not given when only the target is asked
    /// about.
    fn may_attack(
        &self,
        _game: &Game,
        _attacker: Foe,
        _defender: Foe,
        _stat: Option<Stat>,
        _weapon: Option<&str>,
    ) -> bool {
        true
    }
    /// A fight has a winner. `true` if the haunt has dealt with what it comes to.
    fn fought(&mut self, _game: &mut Game, _fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        false
    }
    /// The moves the member has this turn, given what they would have.
    fn speed(&self, _game: &Game, _member: usize, speed: u32) -> u32 {
        speed
    }
    /// A trait of the member is at the skull. `true` if the haunt keeps them in play (they
    /// must then be left with no trait at the skull).
    fn on_skull(&mut self, _game: &mut Game, _member: usize, _rng: &mut fastrand::Rng) -> bool {
        false
    }
    /// The rooms the monster goes for when the game moves it, if not the nearest
    /// explorers.
    fn monster_targets(&self, _game: &Game, _token: u32) -> Option<Vec<(Area, Pos)>> {
        None
    }
    /// The member would draw a card. `true` if the haunt gives them something else.
    fn before_draw(
        &mut self,
        _game: &mut Game,
        _member: usize,
        _kind: CardKind,
        _rng: &mut fastrand::Rng,
    ) -> bool {
        false
    }
    /// Whether an explorer, or a monster when `member` is `None`, may go into the room.
    fn may_enter(&self, _game: &Game, _member: Option<usize>, _room: (Area, Pos)) -> bool {
        true
    }
    /// Whether the member may take the action of the haunt's data, beyond what it says.
    fn may_use(&self, _game: &Game, _member: usize, _action: &str) -> bool {
        true
    }
    /// The monster with this token has moved a room.
    fn monster_moved(&mut self, _game: &mut Game, _token: u32, _rng: &mut fastrand::Rng) {}
    /// The monsters are about to have their turn. Questions asked here are answered
    /// before any of them moves.
    fn monster_phase(&mut self, _game: &mut Game, _rng: &mut fastrand::Rng) {}
    /// The moves this monster has this turn, given what it would have.
    fn monster_steps(&self, _game: &Game, _token: u32, steps: u32) -> u32 {
        steps
    }
    /// Moves it costs the member to leave the room at `at`, over what it would.
    fn step_surcharge(&self, _game: &Game, _member: usize, _at: (Area, Pos)) -> u32 {
        0
    }
    /// Whether the member may come to hold another of this item.
    fn may_take(&self, _game: &Game, _member: usize, _item: &str) -> bool {
        true
    }
    /// Whether rooms can still be moved to, or put on, this floor.
    fn area_open(&self, _game: &Game, _area: Area) -> bool {
        true
    }
    /// Whether what the room with this id prints leaves the member alone.
    fn ignores_room(&self, _game: &Game, _member: usize, _room: &str) -> bool {
        false
    }
    /// Whether a stunned monster holds on to what it carries.
    fn keeps_carried(&self, _game: &Game, _token: u32) -> bool {
        false
    }
    /// Whether a monster that can carry things picks up what lies in its room.
    fn monster_takes(&self, _game: &Game, _token: u32) -> bool {
        true
    }
    /// The roll the member must make to go by stairs, and what it takes, if any.
    fn stairs_roll(&self, _game: &Game, _member: usize) -> Option<(Stat, u32)> {
        None
    }
    /// Whether the active explorer may attack the foe with this weapon, or bare hands.
    fn weapon_allowed(&self, _game: &Game, _foe: Foe, _weapon: Option<&str>) -> bool {
        true
    }
    /// The monster the game is moving may make an attack of its own kind. `true` if it
    /// has, in place of its usual one.
    fn monster_strike(&mut self, _game: &mut Game, _token: u32, _rng: &mut fastrand::Rng) -> bool {
        false
    }
    /// What else the player moving this monster can have it do, in place of attacking.
    fn monster_options(&self, _game: &Game, _token: u32) -> Vec<HauntOption> {
        Vec::new()
    }
    /// Does one of [`Self::monster_options`].
    fn monster_option(
        &mut self,
        _game: &mut Game,
        _token: u32,
        _id: &str,
        _rng: &mut fastrand::Rng,
    ) {
    }
    /// Whether the monster cannot go from one room to the other, though they are joined.
    fn monster_blocked(
        &self,
        _game: &Game,
        _token: u32,
        _from: (Area, Pos),
        _to: (Area, Pos),
    ) -> bool {
        false
    }
    /// Whether damage from attacks on the member stops short of the skull.
    fn spares(&self, _game: &Game, _victim: usize) -> bool {
        false
    }
    /// Something blew up in these rooms.
    fn blast(&mut self, _game: &mut Game, _rooms: &[(Area, Pos)]) {}
    /// A monster has lost a fight, or been hurt by a blast, and lived through it.
    fn monster_defeated(&mut self, _game: &mut Game, _token: u32) {}
    /// Whether the elevator can be moved just now.
    fn elevator_works(&self, _game: &Game) -> bool {
        true
    }
    /// Whether the monster may work the elevator it is in.
    fn monster_rides(&self, _game: &Game, _token: u32) -> bool {
        false
    }
    /// Whether a card is drawn only for the room a turn's moving ends in, not for every
    /// room found on the way.
    fn draws_at_end(&self, _game: &Game) -> bool {
        false
    }
    /// Something may have happened: told after every action, with the dice to hand.
    fn watch(&mut self, _game: &mut Game, _rng: &mut fastrand::Rng) {}
    /// A round of the haunt is over: every explorer and the monsters have had a turn.
    fn round_end(&mut self, _game: &mut Game, _rng: &mut fastrand::Rng) {}
}

/// A script with nothing to say: every hook does what the trait does.
#[derive(Debug, Default, Clone, Copy, serde::Serialize, serde::Deserialize)]
pub struct NoScript;

impl HauntScript for NoScript {}

/// A haunt as its data says it: setup steps, track events, goals and what the escape room
/// does.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct DataScript {
    def: HauntDef,
}

impl DataScript {
    pub fn new(def: HauntDef) -> Self {
        Self { def }
    }

    pub fn def(&self) -> &HauntDef {
        &self.def
    }

    /// The escape rooms among the heroes' goals.
    fn escape_rooms(&self) -> Vec<&str> {
        fn collect<'a>(goal: &'a Goal, out: &mut Vec<&'a str>) {
            match goal {
                Goal::Escape { via } => out.push(via),
                Goal::AllOf { goals } | Goal::AnyOf { goals } => {
                    goals.iter().for_each(|goal| collect(goal, out));
                }
                _ => {}
            }
        }
        let mut rooms = Vec::new();
        if let Some(goal) = self
            .def
            .goals
            .as_ref()
            .and_then(|goals| goals.heroes.as_ref())
        {
            collect(goal, &mut rooms);
        }
        rooms
    }

    /// Whether a side's goal has been done.
    fn done(&self, goal: &Goal, snapshot: &Snapshot, game: &Game) -> bool {
        framework::goal_met(goal, snapshot, &game.amount_context())
    }
}

impl HauntScript for DataScript {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        game.run_steps(&self.def.setup, rng);
    }

    fn track_advanced(
        &mut self,
        game: &mut Game,
        _from: i64,
        _to: i64,
        events: &[usize],
        rng: &mut fastrand::Rng,
    ) {
        let Some(track) = &self.def.track else {
            return;
        };
        for &event in events {
            if let Some(event) = track.events.get(event) {
                game.run_steps(&event.steps, rng);
            }
        }
    }

    fn on_enter_room(
        &mut self,
        game: &mut Game,
        member: usize,
        area: Area,
        pos: Pos,
        _rng: &mut fastrand::Rng,
    ) {
        if game.role(member) != Role::Hero {
            return;
        }
        let room = game.room_name(area, pos);
        if self.escape_rooms().contains(&room.as_str()) {
            game.escape(member);
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        let goals = self.def.goals.as_ref()?;
        let snapshot = game.snapshot();
        if let Some(goal) = &goals.heroes
            && self.done(goal, &snapshot, game)
            && snapshot.heroes_alive + snapshot.heroes_escaped > 0
        {
            return Some(Outcome::new(Winner::Heroes, &framework::describe(goal)));
        }
        if let Some(goal) = &goals.traitor
            && self.done(goal, &snapshot, game)
        {
            return Some(Outcome::new(Winner::Traitor, &framework::describe(goal)));
        }
        None
    }
}
