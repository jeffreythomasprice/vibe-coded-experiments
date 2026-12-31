//! Saved games. A save is how a game was set up plus the journal of everything done to it
//! since (see [`crate::journal`]): loading plays the journal over the setup again, which
//! makes the same game, its log and its dice.
//!
//! Where a save goes is a [`SaveStore`]. The browser keeps them in local storage; a server
//! could keep them on a disk or send them over a network.

use std::cell::RefCell;
use std::rc::Rc;

use protocol::Mark;
use rules::game::MobSet;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use crate::journal::{Entry, Kind, SNAPSHOT_EVERY_TURNS, Snapshot};

/// Bumped when the layout of a save changes.
pub const SAVE_FORMAT: u32 = 2;

/// What a save was made with. A save is refused unless it matches what is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaveStamp {
    pub format: u32,
    /// A hash of the game's data file, which every room, card and haunt comes from.
    pub data: u64,
}

impl SaveStamp {
    /// The stamp for a game made from this text of the data file. The hash is FNV-1a, which
    /// is written out here because nothing in `std` promises to hash the same way twice.
    pub fn of_data(text: &str) -> Self {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in text.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        Self {
            format: SAVE_FORMAT,
            data: hash,
        }
    }
}

/// What a game was made from, to make its beginning again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setup {
    /// Places in the data's characters, in the order they sit.
    pub chosen: Vec<usize>,
    /// The day of the year, which decides who goes first.
    pub today: u32,
    /// The seed of the dice the game began with.
    pub seed: u64,
    /// The haunt a debug build began with already under way.
    pub forced_haunt: Option<u32>,
}

/// Everything in a save but the entries.
#[derive(Clone, Serialize, Deserialize)]
pub struct SaveHeader {
    pub stamp: SaveStamp,
    pub setup: Setup,
    /// How many entries the save has.
    pub entries: usize,
    /// How many of them the game had had done to it: fewer after going back.
    pub at: usize,
    /// The newest point on the timeline.
    pub end: Mark,
    /// How many entries had been done at each snapshot kept with the save, oldest first.
    pub snapshots: Vec<usize>,
    /// The dice now.
    pub rng: u64,
    /// Where everyone stood last.
    pub mobs: MobSet,
    pub cheats: bool,
    pub cheats_used: bool,
}

/// Why a game could not be saved or brought back.
#[derive(Debug, Error)]
pub enum SaveError {
    #[error("It was saved by another version of the game's save format.")]
    Format,
    #[error("The game's rooms, cards or haunts have changed since it was saved.")]
    DataChanged,
    #[error(
        "Playing it again came out differently at move {} of {}: the rules have changed since it was saved.",
        entry + 1,
        total
    )]
    Diverged { entry: usize, total: usize },
    #[error("The rules no longer accept move {} of it: {reason}", entry + 1)]
    Refused { entry: usize, reason: String },
    #[error("It could not be set up again: {0}")]
    Setup(String),
    #[error("It is damaged: {0}")]
    Corrupt(String),
    #[error("The browser would not give it up: {0}")]
    Storage(String),
}

/// How many entries a store that keeps text may put in one piece.
pub const CHUNK: usize = 64;

/// Bytes as text for a store that keeps strings: deflated, and each byte put in a character
/// of its own, which such stores take whole.
pub(crate) fn to_text(bytes: &[u8]) -> String {
    let packed = miniz_oxide::deflate::compress_to_vec(bytes, 6);
    packed.into_iter().map(char::from).collect()
}

/// What [`to_text`] made, as the bytes.
pub(crate) fn from_text(text: &str) -> Result<Vec<u8>, SaveError> {
    let bytes = text
        .chars()
        .map(|each| u8::try_from(u32::from(each)))
        .collect::<Result<Vec<u8>, _>>()
        .map_err(|_| SaveError::Corrupt("a piece of it is not what was written".to_owned()))?;
    miniz_oxide::inflate::decompress_to_vec(&bytes)
        .map_err(|error| SaveError::Corrupt(format!("a piece of it will not unpack ({error:?})")))
}

/// Entries as text for a store that keeps strings: written out as JSON, then [`to_text`].
pub fn pack(entries: &[Entry]) -> Result<String, SaveError> {
    let json =
        serde_json::to_vec(entries).map_err(|error| SaveError::Corrupt(error.to_string()))?;
    Ok(to_text(&json))
}

/// What [`pack`] made, as the entries.
pub fn unpack(text: &str) -> Result<Vec<Entry>, SaveError> {
    serde_json::from_slice(&from_text(text)?).map_err(|error| SaveError::Corrupt(error.to_string()))
}

/// A place saves are kept. One game at a time.
pub trait SaveStore {
    /// The game that was kept, if there was one: its entries and its snapshots.
    fn load(&mut self) -> Result<Option<Saved>, SaveError>;

    /// Keeps the game. The entries before `from` are as they were when last written, so
    /// only the rest need be: `entries` is all of them, and there may be fewer than there
    /// were. Likewise the snapshots taken after `from` entries or fewer: `snapshots` is
    /// all of them, oldest first.
    fn write(
        &mut self,
        header: &SaveHeader,
        entries: &[Entry],
        snapshots: &[Snapshot],
        from: usize,
    ) -> Result<(), SaveError>;

    /// Forgets the game.
    fn clear(&mut self) -> Result<(), SaveError>;
}

/// A game as a store gives it back.
pub struct Saved {
    pub header: SaveHeader,
    pub entries: Vec<Entry>,
    pub snapshots: Vec<Snapshot>,
}

/// What a [`MemorySaves`] holds, for a test to look at.
#[derive(Default, Clone)]
pub struct Kept {
    pub header: Option<SaveHeader>,
    pub entries: Vec<Entry>,
    pub snapshots: Vec<Snapshot>,
    /// The `from` of every write, oldest first.
    pub writes: Vec<usize>,
}

/// Saves kept in this program. Cloning gives another handle on the same save.
#[derive(Clone, Default)]
pub struct MemorySaves(Rc<RefCell<Kept>>);

impl MemorySaves {
    pub fn new() -> Self {
        Self::default()
    }

    /// Looks at what is kept.
    pub fn look<T>(&self, look: impl FnOnce(&Kept) -> T) -> T {
        look(&self.0.borrow())
    }
}

impl SaveStore for MemorySaves {
    fn load(&mut self) -> Result<Option<Saved>, SaveError> {
        let kept = self.0.borrow();
        Ok(kept.header.clone().map(|header| Saved {
            header,
            entries: kept.entries.clone(),
            snapshots: kept.snapshots.clone(),
        }))
    }

    fn write(
        &mut self,
        header: &SaveHeader,
        entries: &[Entry],
        snapshots: &[Snapshot],
        from: usize,
    ) -> Result<(), SaveError> {
        let mut kept = self.0.borrow_mut();
        kept.entries.truncate(from);
        kept.entries
            .extend_from_slice(&entries[from.min(entries.len())..]);
        kept.snapshots.retain(|snapshot| snapshot.at <= from);
        let have = kept.snapshots.len();
        kept.snapshots
            .extend_from_slice(&snapshots[have.min(snapshots.len())..]);
        kept.header = Some(header.clone());
        kept.writes.push(from);
        Ok(())
    }

    fn clear(&mut self) -> Result<(), SaveError> {
        *self.0.borrow_mut() = Kept::default();
        Ok(())
    }
}

/// Saves go nowhere. For a game that is not worth keeping, and for what has no storage.
pub struct NoSaves;

impl SaveStore for NoSaves {
    fn load(&mut self) -> Result<Option<Saved>, SaveError> {
        Ok(None)
    }

    fn write(
        &mut self,
        _: &SaveHeader,
        _: &[Entry],
        _: &[Snapshot],
        _: usize,
    ) -> Result<(), SaveError> {
        Ok(())
    }

    fn clear(&mut self) -> Result<(), SaveError> {
        Ok(())
    }
}
