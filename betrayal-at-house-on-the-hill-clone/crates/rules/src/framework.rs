//! The parts of a written haunt (`data::HauntDef`) that are plain values: the counters and
//! the turn track, the numbers that depend on the game, goals checked against a snapshot of
//! the game, and the secret tokens of a hidden traitor.
//!
//! `rules::game` is what applies them to a game in progress.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use data::{Amount, CounterDef, Goal, GoalTarget, TrackAdvance, TrackDef};

/// The named numbers of a haunt, each held between its limits.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Counters {
    values: BTreeMap<String, i64>,
    /// The lowest and the highest each may be.
    limits: HashMap<String, (i64, Option<i64>)>,
    /// The order they were written in, and whether each is shown.
    order: Vec<(String, String, bool)>,
}

/// One counter as it stands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CounterEntry {
    pub id: String,
    pub name: String,
    pub value: i64,
    pub max: Option<i64>,
}

impl Counters {
    /// The counters a haunt has, all at 0 until [`Self::set`].
    pub fn new(defs: &[CounterDef]) -> Self {
        let mut counters = Self::default();
        for def in defs {
            let low = def.min.unwrap_or(0);
            counters.values.insert(def.id.clone(), low.max(0));
            counters.limits.insert(def.id.clone(), (low, def.max));
            let name = if def.name.is_empty() {
                def.id.clone()
            } else {
                def.name.clone()
            };
            counters.order.push((def.id.clone(), name, def.show));
        }
        counters
    }

    pub fn get(&self, id: &str) -> i64 {
        self.values.get(id).copied().unwrap_or(0)
    }

    pub fn has(&self, id: &str) -> bool {
        self.values.contains_key(id)
    }

    /// Sets a counter, held between its limits. Returns what it is now.
    pub fn set(&mut self, id: &str, value: i64) -> i64 {
        let (low, high) = self.limits.get(id).copied().unwrap_or((i64::MIN, None));
        let value = value.max(low).min(high.unwrap_or(i64::MAX));
        if let Some(slot) = self.values.get_mut(id) {
            *slot = value;
        }
        value
    }

    /// Adds to a counter. Returns what it is now.
    pub fn change(&mut self, id: &str, by: i64) -> i64 {
        let now = self.get(id);
        self.set(id, now.saturating_add(by))
    }

    /// Every counter, in the order the haunt wrote them.
    pub fn entries(&self) -> Vec<CounterEntry> {
        self.order
            .iter()
            .map(|(id, name, _)| CounterEntry {
                id: id.clone(),
                name: name.clone(),
                value: self.get(id),
                max: self.limits.get(id).and_then(|(_, high)| *high),
            })
            .collect()
    }

    /// The shown ones as `Name 2`, for the status line.
    pub fn shown(&self) -> Vec<String> {
        self.order
            .iter()
            .filter(|(_, _, shown)| *shown)
            .map(|(id, name, _)| format!("{name} {}", self.get(id)))
            .collect()
    }
}

/// The turn track: a number that moves on as turns pass, with events at numbers.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Track {
    pub name: String,
    position: i64,
    step: i64,
    end: i64,
    pub advance: TrackAdvance,
    /// The numbers with events, each with the index of its event in the definition.
    events: Vec<(i64, usize)>,
}

impl Track {
    pub fn new(def: &TrackDef) -> Self {
        Self {
            name: def.name.clone(),
            position: def.start,
            step: def.step,
            end: def.end,
            advance: def.advance.unwrap_or(TrackAdvance::Round),
            events: def
                .events
                .iter()
                .enumerate()
                .map(|(index, event)| (event.at, index))
                .collect(),
        }
    }

    pub fn position(&self) -> i64 {
        self.position
    }

    pub fn end(&self) -> i64 {
        self.end
    }

    /// Whether the track is on its last space or past it.
    pub fn at_end(&self) -> bool {
        if self.step >= 0 {
            self.position >= self.end
        } else {
            self.position <= self.end
        }
    }

    /// Puts the track on a number, without any events.
    pub fn set(&mut self, position: i64) {
        self.position = position;
    }

    /// Moves it on one step, never past the last space, and says which events it reached
    /// (by their place in the definition), in order.
    pub fn advance_once(&mut self) -> Vec<usize> {
        if self.at_end() {
            return Vec::new();
        }
        let from = self.position;
        let mut to = from.saturating_add(self.step);
        to = if self.step > 0 {
            to.min(self.end)
        } else {
            to.max(self.end)
        };
        self.position = to;
        let reached = |at: i64| {
            if self.step > 0 {
                at > from && at <= to
            } else {
                at < from && at >= to
            }
        };
        let mut hit: Vec<(i64, usize)> = self
            .events
            .iter()
            .copied()
            .filter(|&(at, _)| reached(at))
            .collect();
        hit.sort_by_key(|&(at, _)| if self.step > 0 { at } else { -at });
        hit.into_iter().map(|(_, index)| index).collect()
    }

    /// `Name 3/12` for the status line.
    pub fn shown(&self) -> String {
        format!("{} {}/{}", self.name, self.position, self.end)
    }
}

/// What the numbers of a haunt may depend on.
#[derive(Debug, Clone, Copy)]
pub struct Context<'a> {
    pub players: usize,
    pub heroes_at_start: usize,
    pub heroes_alive: usize,
    pub track: Option<i64>,
    pub counters: &'a Counters,
}

/// The value of an amount in this game.
pub fn evaluate(amount: &Amount, ctx: &Context) -> i64 {
    let players = ctx.players as i64;
    match amount {
        Amount::Fixed { value } => *value,
        Amount::Players { per, plus } => players * per + plus,
        Amount::HalfPlayers { round_up } => {
            if *round_up {
                (players + 1) / 2
            } else {
                players / 2
            }
        }
        Amount::HeroesAtStart { plus } => ctx.heroes_at_start as i64 + plus,
        Amount::HeroesAlive { plus } => ctx.heroes_alive as i64 + plus,
        Amount::ByPlayers { table } => by_players(table, ctx.players),
        Amount::Track { per, plus } => ctx.track.unwrap_or(0) * per + plus,
        Amount::Counter { counter } => ctx.counters.get(counter),
    }
}

/// The value for this many players: that key if there is one, else the nearest lower key,
/// else the lowest key.
pub fn by_players(table: &HashMap<String, i64>, players: usize) -> i64 {
    let keyed: BTreeMap<usize, i64> = table
        .iter()
        .filter_map(|(key, &value)| Some((key.parse::<usize>().ok()?, value)))
        .collect();
    keyed
        .range(..=players)
        .next_back()
        .or_else(|| keyed.iter().next())
        .map_or(0, |(_, &value)| value)
}

/// What a goal is checked against.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    /// Heroes alive and still in the house.
    pub heroes_alive: usize,
    /// Heroes who have left through the escape room.
    pub heroes_escaped: usize,
    /// There is a traitor, and they are alive.
    pub traitor_alive: bool,
    /// Monsters that are not dead, by their kind's id.
    pub monsters_alive: HashMap<String, usize>,
    /// Each living hero's room id and the ids of the items they hold.
    pub heroes: Vec<(String, Vec<String>)>,
    /// Rounds played since the haunt began.
    pub rounds: u32,
    pub track_at_end: bool,
    pub destroyed: HashSet<String>,
}

/// Whether the goal has been done.
pub fn goal_met(goal: &Goal, snapshot: &Snapshot, ctx: &Context) -> bool {
    match goal {
        Goal::KillAll { target, monster } => match (target, monster) {
            (GoalTarget::Heroes, _) => snapshot.heroes_alive == 0 && snapshot.heroes_escaped == 0,
            (GoalTarget::Traitor, _) => !snapshot.traitor_alive,
            (GoalTarget::Monsters, Some(kind)) => {
                snapshot.monsters_alive.get(kind).copied().unwrap_or(0) == 0
            }
            (GoalTarget::Monsters, None) => snapshot.monsters_alive.values().all(|&n| n == 0),
        },
        Goal::Escape { .. } => snapshot.heroes_alive == 0 && snapshot.heroes_escaped > 0,
        Goal::BringItemToRoom { item, room } => snapshot
            .heroes
            .iter()
            .any(|(at, held)| at == room && held.contains(item)),
        Goal::CounterAtLeast { counter, target } => {
            ctx.counters.get(counter) >= evaluate(target, ctx)
        }
        Goal::SurviveTurns { n } => snapshot.rounds >= *n,
        Goal::TrackEnd => snapshot.track_at_end,
        Goal::DestroyItem { item } => snapshot.destroyed.contains(item),
        Goal::AllOf { goals } => goals.iter().all(|goal| goal_met(goal, snapshot, ctx)),
        Goal::AnyOf { goals } => goals.iter().any(|goal| goal_met(goal, snapshot, ctx)),
    }
}

/// A goal in words, for what is said when it is done.
pub fn describe(goal: &Goal) -> String {
    match goal {
        Goal::KillAll { target, monster } => match (target, monster) {
            (GoalTarget::Heroes, _) => "every hero is dead".to_owned(),
            (GoalTarget::Traitor, _) => "the traitor is dead".to_owned(),
            (GoalTarget::Monsters, Some(kind)) => format!("every {kind} is dead"),
            (GoalTarget::Monsters, None) => "every monster is dead".to_owned(),
        },
        Goal::Escape { via } => format!("everyone who is left escaped through the {via}"),
        Goal::BringItemToRoom { item, room } => format!("the {item} was brought to the {room}"),
        Goal::CounterAtLeast { counter, .. } => format!("the {counter} count was reached"),
        Goal::SurviveTurns { n } => format!("{n} rounds were survived"),
        Goal::TrackEnd => "the track ran out".to_owned(),
        Goal::DestroyItem { item } => format!("the {item} was destroyed"),
        Goal::AllOf { goals } => goals.iter().map(describe).collect::<Vec<_>>().join(" and "),
        Goal::AnyOf { goals } => goals.iter().map(describe).collect::<Vec<_>>().join(" or "),
    }
}

/// A hidden traitor's face-down numbered tokens (rulebook p. 17): one for each player,
/// and 1 is the traitor's.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Secrets {
    /// The tokens each seat holds, face down.
    held: Vec<Vec<u32>>,
    /// The seats whose tokens are face up.
    revealed: BTreeSet<usize>,
    /// Whom each seat has exchanged with already.
    exchanged: Vec<BTreeSet<usize>>,
    /// The seat that exchanged this turn.
    exchanged_this_turn: Option<usize>,
}

impl Secrets {
    /// Deals one token to each of `players`.
    pub fn deal(players: usize, rng: &mut fastrand::Rng) -> Self {
        Self::from_tokens(&crate::haunt::deal_hidden(players, rng))
    }

    /// The tokens each seat holds, for a haunt that deals more than one.
    pub fn from_hands(hands: Vec<Vec<u32>>) -> Self {
        Self {
            revealed: BTreeSet::new(),
            exchanged: vec![BTreeSet::new(); hands.len()],
            exchanged_this_turn: None,
            held: hands,
        }
    }

    /// One token for each seat, as dealt.
    pub fn from_tokens(tokens: &[u32]) -> Self {
        Self {
            held: tokens.iter().map(|&token| vec![token]).collect(),
            revealed: BTreeSet::new(),
            exchanged: vec![BTreeSet::new(); tokens.len()],
            exchanged_this_turn: None,
        }
    }

    /// Takes away the tokens that these seats may not see: all but their own, and those
    /// turned face up.
    pub fn hide_from_all_but(&mut self, own: &[usize]) {
        for (seat, tokens) in self.held.iter_mut().enumerate() {
            if !own.contains(&seat) && !self.revealed.contains(&seat) {
                tokens.clear();
            }
        }
    }

    pub fn held(&self, seat: usize) -> &[u32] {
        self.held.get(seat).map_or(&[], Vec::as_slice)
    }

    /// The seat holding the token 1.
    pub fn holder_of_one(&self) -> Option<usize> {
        self.held.iter().position(|tokens| tokens.contains(&1))
    }

    pub fn is_revealed(&self, seat: usize) -> bool {
        self.revealed.contains(&seat)
    }

    /// Turns the seat's tokens face up.
    pub fn reveal(&mut self, seat: usize) {
        self.revealed.insert(seat);
    }

    /// A new turn begins for this seat.
    pub fn new_turn(&mut self) {
        self.exchanged_this_turn = None;
    }

    /// Whether the seat may still exchange this turn, and with whom of these (those they
    /// have not exchanged with first, if any of them is such).
    pub fn partners(&self, seat: usize, here: &[usize]) -> Vec<usize> {
        if self.exchanged_this_turn == Some(seat) {
            return Vec::new();
        }
        let fresh: Vec<usize> = here
            .iter()
            .copied()
            .filter(|other| {
                self.exchanged
                    .get(seat)
                    .is_some_and(|met| !met.contains(other))
            })
            .collect();
        if fresh.is_empty() {
            here.to_vec()
        } else {
            fresh
        }
    }

    /// The two seats each give the other one token chosen at random. Says the tokens that
    /// went each way: `(given by a, given by b)`.
    pub fn exchange(&mut self, a: usize, b: usize, rng: &mut fastrand::Rng) -> Option<(u32, u32)> {
        let from_a = *rng.choice(self.held.get(a)?)?;
        let from_b = *rng.choice(self.held.get(b)?)?;
        for (seat, give, take) in [(a, from_a, from_b), (b, from_b, from_a)] {
            let tokens = self.held.get_mut(seat)?;
            let place = tokens.iter().position(|&token| token == give)?;
            tokens.swap_remove(place);
            tokens.push(take);
        }
        self.exchanged.get_mut(a)?.insert(b);
        self.exchanged.get_mut(b)?.insert(a);
        self.exchanged_this_turn = Some(a);
        Some((from_a, from_b))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counters() -> Counters {
        Counters::new(&[
            CounterDef {
                id: "task".into(),
                name: "Task".into(),
                start: None,
                min: None,
                max: Some(3),
                show: true,
            },
            CounterDef {
                id: "debt".into(),
                name: String::new(),
                start: None,
                min: Some(-2),
                max: None,
                show: false,
            },
        ])
    }

    #[test]
    fn a_counter_stays_between_its_limits() {
        let mut counters = counters();
        assert_eq!(counters.change("task", 5), 3);
        assert_eq!(counters.change("task", -9), 0);
        assert_eq!(counters.change("debt", -9), -2);
        assert_eq!(counters.shown(), vec!["Task 0".to_owned()]);
    }

    #[test]
    fn amounts_depend_on_the_game() {
        let mut counters = counters();
        counters.set("task", 2);
        let ctx = Context {
            players: 5,
            heroes_at_start: 4,
            heroes_alive: 3,
            track: Some(7),
            counters: &counters,
        };
        assert_eq!(evaluate(&Amount::Fixed { value: 3 }, &ctx), 3);
        assert_eq!(evaluate(&Amount::Players { per: 2, plus: 1 }, &ctx), 11);
        assert_eq!(evaluate(&Amount::HalfPlayers { round_up: false }, &ctx), 2);
        assert_eq!(evaluate(&Amount::HalfPlayers { round_up: true }, &ctx), 3);
        assert_eq!(evaluate(&Amount::HeroesAtStart { plus: 1 }, &ctx), 5);
        assert_eq!(evaluate(&Amount::HeroesAlive { plus: 0 }, &ctx), 3);
        assert_eq!(evaluate(&Amount::Track { per: 2, plus: 0 }, &ctx), 14);
        assert_eq!(
            evaluate(
                &Amount::Counter {
                    counter: "task".into()
                },
                &ctx
            ),
            2
        );
    }

    #[test]
    fn a_table_by_players_takes_the_nearest_lower_key() {
        let table: HashMap<String, i64> = [("3", 10), ("5", 20)]
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect();
        assert_eq!(by_players(&table, 2), 10);
        assert_eq!(by_players(&table, 3), 10);
        assert_eq!(by_players(&table, 4), 10);
        assert_eq!(by_players(&table, 6), 20);
    }

    #[test]
    fn the_track_reaches_its_events_and_stops_at_its_end() {
        let def = TrackDef {
            name: "Turn".into(),
            start: 0,
            step: 1,
            end: 3,
            advance: None,
            events: vec![
                data::TrackEvent {
                    at: 2,
                    steps: Vec::new(),
                },
                data::TrackEvent {
                    at: 1,
                    steps: Vec::new(),
                },
            ],
        };
        let mut track = Track::new(&def);
        assert_eq!(track.advance_once(), vec![1]);
        assert_eq!(track.advance_once(), vec![0]);
        assert!(!track.at_end());
        assert!(track.advance_once().is_empty());
        assert!(track.at_end());
        assert!(track.advance_once().is_empty());
        assert_eq!(track.position(), 3);
        assert_eq!(track.shown(), "Turn 3/3");
    }

    #[test]
    fn a_track_can_count_down() {
        let def = TrackDef {
            name: "Fuse".into(),
            start: 3,
            step: -1,
            end: 1,
            advance: None,
            events: Vec::new(),
        };
        let mut track = Track::new(&def);
        track.advance_once();
        track.advance_once();
        assert!(track.at_end());
    }

    #[test]
    fn goals_are_checked_against_the_snapshot() {
        let counters = counters();
        let ctx = Context {
            players: 4,
            heroes_at_start: 3,
            heroes_alive: 2,
            track: None,
            counters: &counters,
        };
        let snapshot = Snapshot {
            heroes_alive: 2,
            traitor_alive: true,
            heroes: vec![("cellar".into(), vec!["amulet".into()])],
            rounds: 4,
            ..Snapshot::default()
        };
        let item = |item: &str, room: &str| Goal::BringItemToRoom {
            item: item.into(),
            room: room.into(),
        };
        assert!(goal_met(&item("amulet", "cellar"), &snapshot, &ctx));
        assert!(!goal_met(&item("amulet", "attic"), &snapshot, &ctx));
        assert!(goal_met(&Goal::SurviveTurns { n: 4 }, &snapshot, &ctx));
        assert!(!goal_met(&Goal::SurviveTurns { n: 5 }, &snapshot, &ctx));
        let either = Goal::AnyOf {
            goals: vec![item("amulet", "attic"), Goal::SurviveTurns { n: 1 }],
        };
        assert!(goal_met(&either, &snapshot, &ctx));
        let both = Goal::AllOf {
            goals: vec![item("amulet", "attic"), Goal::SurviveTurns { n: 1 }],
        };
        assert!(!goal_met(&both, &snapshot, &ctx));
    }

    #[test]
    fn tokens_are_exchanged_once_a_turn_with_those_not_yet_met_first() {
        let mut secrets = Secrets::from_tokens(&[3, 1, 2]);
        assert_eq!(secrets.holder_of_one(), Some(1));
        let mut rng = fastrand::Rng::with_seed(1);
        assert_eq!(secrets.partners(0, &[1, 2]), vec![1, 2]);
        assert_eq!(secrets.exchange(0, 1, &mut rng), Some((3, 1)));
        assert_eq!(secrets.held(0), &[1]);
        assert_eq!(secrets.holder_of_one(), Some(0));
        assert!(secrets.partners(0, &[1, 2]).is_empty(), "once a turn");
        secrets.new_turn();
        assert_eq!(secrets.partners(0, &[1, 2]), vec![2], "the new one first");
        assert_eq!(secrets.partners(0, &[1]), vec![1], "else the old one");
    }
}
