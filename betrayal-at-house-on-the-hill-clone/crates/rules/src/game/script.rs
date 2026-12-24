//! What a haunt does that the rules of the book do not: the hooks a haunt can fill in, and
//! the haunt written as data (`data::HauntDef`) that fills them in by default.
//!
//! A haunt whose number has a script registered with [`Game::register_script`] uses it in
//! place of the data-driven one. A script that wants some of the data-driven behaviour can
//! hold a [`DataScript`] and pass the hooks on to it.

use data::{Area, Goal, HauntDef, Stat, Winner};
use house::Pos;

use super::{Foe, Game};
use crate::framework::{self, Snapshot};
use crate::haunt::Role;

/// How a haunt ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub winners: Winner,
    /// Said to the players.
    pub reason: String,
}

impl Outcome {
    pub fn new(winners: Winner, reason: &str) -> Self {
        Self {
            winners,
            reason: reason.to_owned(),
        }
    }

    /// The line to show: `Every hero is dead: the traitor wins.`
    pub fn text(&self) -> String {
        let side = match self.winners {
            Winner::Heroes => "the heroes win",
            Winner::Traitor => "the traitor wins",
        };
        let mut reason = self.reason.chars();
        let reason: String = reason
            .next()
            .map(|first| first.to_uppercase().chain(reason).collect())
            .unwrap_or_default();
        format!("{reason}: {side}.")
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

/// Dice a haunt adds to or takes from the two sides of an attack.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AttackMods {
    pub attacker_dice: i32,
    pub defender_dice: i32,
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

/// The hooks of a haunt. Each does nothing unless a haunt fills it in. They are called with
/// the whole game, so that a haunt can change anything the rules can.
///
/// While a hook runs the script is out of the game: what the hook does to the game does
/// not call the hooks again.
pub trait HauntScript {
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
    /// What a lost fight does to a monster, if not what its kind says.
    fn defeat_result(&mut self, _game: &Game, _hit: &Hit) -> Option<DefeatResult> {
        None
    }
    /// Whether the haunt is over. Asked after every action.
    fn check_win(&mut self, _game: &Game) -> Option<Outcome> {
        None
    }
}

/// A script with nothing to say: every hook does what the trait does.
#[derive(Debug, Default, Clone, Copy)]
pub struct NoScript;

impl HauntScript for NoScript {}

/// A haunt as its data says it: setup steps, track events, goals and what the escape room
/// does.
#[derive(Debug, Clone)]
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
