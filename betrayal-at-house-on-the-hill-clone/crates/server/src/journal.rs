//! What the debug cheats go back along: the game as it began, and a journal of what was
//! done to it since. Any earlier point is made again by playing the journal over a copy of
//! the beginning, so the only copy of the game kept is that one.
//!
//! What a game depends on besides the commands is the dice and the time. Each entry keeps
//! the state of the dice it was done with. Time is not played again: a step of it is
//! written in only when it came to something (a walk ended, a room was drawn), as an entry
//! of its own, with where everyone stood. The drift of figures about their rooms is not
//! kept, so a point comes back with everyone where the entry that follows it had them, and
//! no more exactly than that.

use protocol::{CheatState, Command, Mark};
use rules::game::{Game, MobSet, Progress};
use serde::{Deserialize, Serialize};

use crate::save::SaveError;

/// What an entry did.
#[derive(Clone, Serialize, Deserialize)]
pub enum Kind {
    /// A command, by the character it was done for.
    Command { actor: usize, command: Command },
    /// A step of time that came to something.
    Step,
    /// A line for the log about the cheats.
    Note(String),
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub kind: Kind,
    /// The dice, as they were when it began.
    #[serde(with = "dice")]
    pub rng: fastrand::Rng,
    /// Everyone's place, as it was when it began.
    pub mobs: MobSet,
    /// A point worth going back to, which is the game just before this entry.
    pub mark: Option<Mark>,
    /// How far the game had got once it was done, to check a replay against.
    pub after: Progress,
}

/// The dice are written as their seed, which is all there is to them.
mod dice {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(rng: &fastrand::Rng, out: S) -> Result<S::Ok, S::Error> {
        out.serialize_u64(rng.get_seed())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<fastrand::Rng, D::Error> {
        Ok(fastrand::Rng::with_seed(u64::deserialize(from)?))
    }
}

/// How many entries are between the copies of the game that make going back quick.
const KEYFRAME_EVERY: usize = 64;

pub struct Journal {
    base: Game,
    /// The game after this many entries: only a way to start part of the way along, with
    /// nothing in it that the entries before do not make again.
    keyframes: Vec<(usize, Game)>,
    entries: Vec<Entry>,
    /// How many entries the game has had done to it: fewer than there are after going back.
    at: usize,
    /// The newest point, which stands in for the present once it is left.
    end: Mark,
    /// The first entry that is not as it was when last taken by [`Journal::take_dirty`].
    dirty: Option<usize>,
}

impl Journal {
    pub fn new(game: &Game) -> Self {
        Self {
            base: game.clone(),
            keyframes: Vec::new(),
            entries: Vec::new(),
            at: 0,
            end: Self::mark(game),
            dirty: None,
        }
    }

    /// Plays saved entries over `base`, the game as it began, strictly: an entry that is
    /// refused or comes to another place than it did is an error. The journal as it was,
    /// with the game at its end.
    pub fn restored(
        base: Game,
        entries: Vec<Entry>,
        end: Mark,
        replay: impl Fn(&mut Game, &mut fastrand::Rng, &Kind) -> Result<(), String>,
    ) -> Result<(Self, Game), SaveError> {
        let mut journal = Self::new(&base);
        let mut game = base;
        let total = entries.len();
        for (place, entry) in entries.into_iter().enumerate() {
            game.put_mobs(&entry.mobs);
            let mut rng = entry.rng.clone();
            replay(&mut game, &mut rng, &entry.kind).map_err(|reason| SaveError::Refused {
                entry: place,
                reason,
            })?;
            if !game.progress().same_as(&entry.after) {
                return Err(SaveError::Diverged {
                    entry: place,
                    total,
                });
            }
            drop(game.take_events());
            drop(game.take_log());
            journal.push(entry, &game);
        }
        journal.end = end;
        journal.dirty = None;
        Ok((journal, game))
    }

    /// The entries so far.
    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// How many entries the game has had done to it.
    pub fn at(&self) -> usize {
        self.at
    }

    pub fn end(&self) -> &Mark {
        &self.end
    }

    /// The game as it began.
    #[cfg(any(test, feature = "inspect"))]
    pub fn base(&self) -> &Game {
        &self.base
    }

    /// The first entry changed since last asked, if any was.
    pub fn take_dirty(&mut self) -> Option<usize> {
        self.dirty.take()
    }

    /// What a game is marked with now.
    pub fn mark(game: &Game) -> Mark {
        Mark {
            log_len: game.log.len(),
            turn: game.turns_begun(),
            label: game.moment(),
        }
    }

    /// Whether play has been taken back from the newest point.
    pub fn rewound(&self) -> bool {
        self.at < self.entries.len()
    }

    /// Adds an entry, cutting off any that play was taken back from.
    pub fn push(&mut self, entry: Entry, game: &Game) {
        self.entries.truncate(self.at);
        self.keyframes.retain(|(count, _)| *count <= self.at);
        self.entries.push(entry);
        self.at = self.entries.len();
        let changed = self.at - 1;
        self.dirty = Some(self.dirty.map_or(changed, |first| first.min(changed)));
        if self.at.is_multiple_of(KEYFRAME_EVERY) {
            let mut copy = game.clone();
            // As the server leaves a game once it has said what happened.
            drop(copy.take_events());
            drop(copy.take_log());
            self.keyframes.push((self.at, copy));
        }
    }

    /// The places among the entries that are points, then the end.
    fn points(&self) -> Vec<usize> {
        let marked = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.mark.is_some())
            .map(|(place, _)| place);
        marked.chain([self.entries.len()]).collect()
    }

    fn mark_at(&self, point: usize) -> Mark {
        self.entries
            .get(point)
            .and_then(|entry| entry.mark.clone())
            .unwrap_or_else(|| self.end.clone())
    }

    /// Where the present is among the points.
    fn here(&self, points: &[usize]) -> usize {
        points
            .iter()
            .position(|&point| point == self.at)
            .unwrap_or(points.len() - 1)
    }

    /// The points before the present and those after it, for the seats to be shown.
    pub fn state(&self, enabled: bool, ever_enabled: bool) -> CheatState {
        let points = self.points();
        let here = self.here(&points);
        CheatState {
            enabled,
            ever_enabled,
            past: points[..here].iter().map(|&p| self.mark_at(p)).collect(),
            future: points[here + 1..]
                .iter()
                .map(|&p| self.mark_at(p))
                .collect(),
        }
    }

    /// Which entry count is the place `to` in what [`Journal::state`] lists: the points
    /// before the present, then those after it.
    pub fn point_for(&self, to: usize) -> Option<usize> {
        let points = self.points();
        let here = self.here(&points);
        let place = if to < here { to } else { to + 1 };
        points.get(place).copied()
    }

    /// The place just before the present, if there is one.
    pub fn previous(&self) -> Option<usize> {
        self.point_for(self.state(true, true).past.len().checked_sub(1)?)
    }

    /// The place just after the present, if there is one.
    pub fn next(&self) -> Option<usize> {
        let state = self.state(true, true);
        (!state.future.is_empty()).then(|| self.point_for(state.past.len()))?
    }

    /// Notes the present as the newest point, on leaving it.
    pub fn leave(&mut self, game: &Game) {
        if !self.rewound() {
            self.end = Self::mark(game);
        }
    }

    /// The game as it stood after `to` entries, and the dice it had then are not given
    /// back: those go on from where they are.
    pub fn rebuild(
        &self,
        to: usize,
        from_start: bool,
        replay: impl Fn(&mut Game, &mut fastrand::Rng, &Kind),
    ) -> (Game, Vec<usize>) {
        let keyframe = self
            .keyframes
            .iter()
            .rev()
            .find(|(count, _)| *count <= to && !from_start);
        let (first, mut game) = match keyframe {
            Some((count, game)) => (*count, game.clone()),
            None => (0, self.base.clone()),
        };
        let mut differed = Vec::new();
        for (place, entry) in self.entries.iter().enumerate().take(to).skip(first) {
            game.put_mobs(&entry.mobs);
            let mut rng = entry.rng.clone();
            replay(&mut game, &mut rng, &entry.kind);
            if !game.progress().same_as(&entry.after) {
                tracing::warn!(
                    entry = place,
                    replayed = ?game.progress(),
                    live = ?entry.after,
                    "a replay came out differently from the game"
                );
                differed.push(place);
            }
            // What the server does after each: it says what happened.
            drop(game.take_events());
            drop(game.take_log());
        }
        if let Some(entry) = self.entries.get(to) {
            game.put_mobs(&entry.mobs);
        }
        game.brought_back();
        (game, differed)
    }

    /// How many entries there are.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn go(&mut self, to: usize) {
        self.at = to;
    }
}
