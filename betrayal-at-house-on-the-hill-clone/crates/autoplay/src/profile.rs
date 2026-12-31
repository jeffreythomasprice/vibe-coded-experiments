//! What a saved game would cost if the journal also kept a full snapshot of the game every
//! so many turns: how big the save is, and how long loading it takes. A finished game is
//! played over once, and at the start of every turn a sample is taken; [`summarize`] then
//! works out, for any interval, what a save would have been at each turn.

use std::time::{Duration, Instant};

use rules::game::Game;
use server::save::{CHUNK, Entry, pack};

use crate::play::Play;

/// What it would cost to have a save at the start of one turn of a game.
#[derive(Debug, Clone)]
pub struct TurnSample {
    pub seed: u64,
    /// How many turns had begun.
    pub turn: u32,
    /// How many entries of the journal come before it.
    pub entries: usize,
    /// What the journal's entries up to here take, packed as the browser stores them.
    pub entries_bytes: usize,
    /// A snapshot of the game here, deflated and with a character per byte.
    pub snapshot_bytes: usize,
    /// The same, with the game's log left out (kept once, on its own).
    pub snapshot_bytes_no_log: usize,
    /// The log on its own, deflated.
    pub log_bytes: usize,
    /// Time to play the entries since the turn before.
    pub replay: Duration,
    /// Time to unpack and read the snapshot.
    pub restore: Duration,
}

fn deflate(bytes: &[u8]) -> usize {
    miniz_oxide::deflate::compress_to_vec(bytes, 6).len()
}

/// How long the browser's store takes to keep entries `0..count`.
fn packed_size(entries: &[Entry], full_chunks: &[usize], count: usize) -> usize {
    let whole = count / CHUNK;
    let kept: usize = full_chunks.iter().take(whole).sum();
    let rest = &entries[whole * CHUNK..count];
    kept + if rest.is_empty() {
        0
    } else {
        pack(rest).map_or(0, |text| text.chars().count())
    }
}

fn sample(
    seed: u64,
    game: &Game,
    entries: usize,
    packed: usize,
    replay: Duration,
) -> Option<TurnSample> {
    let snapshot = game.save_whole().ok()?;
    let compressed = miniz_oxide::deflate::compress_to_vec(&snapshot, 6);
    let started = Instant::now();
    let inflated = miniz_oxide::inflate::decompress_to_vec(&compressed).ok()?;
    Game::from_saved(&game.data, &inflated).ok()?;
    let restore = started.elapsed();
    let mut bare = game.clone();
    bare.log.clear();
    Some(TurnSample {
        seed,
        turn: game.turns_begun(),
        entries,
        entries_bytes: packed,
        snapshot_bytes: compressed.len(),
        snapshot_bytes_no_log: deflate(&bare.save_whole().ok()?),
        log_bytes: deflate(&serde_json::to_vec(&game.log).ok()?),
        replay,
        restore,
    })
}

impl Play {
    /// Plays the game's journal over its beginning and takes a sample at the start of
    /// every turn.
    pub fn profile(&self, seed: u64) -> Vec<TurnSample> {
        let entries = self.host.journal_entries();
        let full_chunks: Vec<usize> = entries
            .chunks(CHUNK)
            .filter(|chunk| chunk.len() == CHUNK)
            .map(|chunk| pack(chunk).map_or(0, |text| text.chars().count()))
            .collect();
        let mut samples = Vec::new();
        let mut turn = None;
        let mut since = Instant::now();
        self.host.replay_each(|count, game| {
            let now = game.turns_begun();
            if turn == Some(now) {
                return;
            }
            let replay = since.elapsed();
            turn = Some(now);
            let packed = packed_size(&entries, &full_chunks, count);
            samples.extend(sample(seed, game, count, packed, replay));
            since = Instant::now();
        });
        samples
    }
}

/// What an interval comes to over a set of games, for a policy of what is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Policy {
    /// Every snapshot taken, each with its log.
    All,
    /// Only the newest snapshot.
    Newest,
    /// Every snapshot without its log, which is kept once on its own.
    AllSharedLog,
}

impl Policy {
    pub const EVERY: [Self; 3] = [Self::All, Self::Newest, Self::AllSharedLog];

    pub fn name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Newest => "newest",
            Self::AllSharedLog => "all-shared-log",
        }
    }
}

/// The size of a save at each turn of a game, and the longest wait to load it.
#[derive(Debug, Clone)]
pub struct Cost {
    pub turn: u32,
    pub bytes: usize,
    /// Reading the newest snapshot at or before the turn and playing what is after it.
    pub load: Duration,
}

/// What the saves of one game would have been, turn by turn, if a snapshot were taken at
/// every `every` turns (`None`: never, as it is now).
pub fn costs(game: &[TurnSample], every: Option<u32>, policy: Policy) -> Vec<Cost> {
    let mut out = Vec::new();
    let mut snapshots: Vec<&TurnSample> = Vec::new();
    for (place, here) in game.iter().enumerate() {
        if let Some(every) = every
            && here.turn > 0
            && here.turn.is_multiple_of(every)
        {
            snapshots.push(here);
        }
        let last = snapshots.last().copied();
        let held = match policy {
            Policy::All => snapshots.iter().map(|each| each.snapshot_bytes).sum(),
            Policy::Newest => last.map_or(0, |each| each.snapshot_bytes),
            Policy::AllSharedLog => {
                snapshots
                    .iter()
                    .map(|each| each.snapshot_bytes_no_log)
                    .sum::<usize>()
                    + last.map_or(0, |_| here.log_bytes)
            }
        };
        let from = last.map_or(0, |each| {
            game.iter().position(|s| std::ptr::eq(s, each)).unwrap_or(0)
        });
        let replay: Duration = game[from + usize::from(last.is_some())..=place]
            .iter()
            .map(|each| each.replay)
            .sum();
        out.push(Cost {
            turn: here.turn,
            bytes: here.entries_bytes + held,
            load: replay + last.map_or(Duration::ZERO, |each| each.restore),
        });
    }
    out
}
