//! Where the game keeps its save: the browser's local storage, so that closing the tab and
//! coming back is the same game. Off the web there is nowhere to keep one, and the saves
//! are held in memory.
//!
//! What is kept is the server's: see `server::save`. The header is one key, and the entries
//! are in pieces of [`CHUNK`] each, so that a move rewrites only the last piece. Each
//! snapshot of the game is a key of its own.

use server::save::{Entry, SaveError, SaveHeader, SaveStamp, SaveStore, Saved, Snapshot};

/// The text of the game's data, which the stamp of a save says it was made with.
const GAME_DATA: &str = include_str!("../../../data.toml");

/// What a save must have been made with to be brought back.
pub(crate) fn stamp() -> SaveStamp {
    SaveStamp::of_data(GAME_DATA)
}

/// A handle on the save. Handles are cheap, and all of them are the one save.
#[derive(Clone, Default)]
pub(crate) struct Saves {
    #[cfg(not(target_arch = "wasm32"))]
    memory: server::save::MemorySaves,
}

/// Forgets the game that was kept, as it is over or has been left.
pub(crate) fn forget() {
    if let Err(error) = Saves::default().clear() {
        tracing::warn!(%error, "the saved game could not be forgotten");
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Saves {
    /// Whether a game is kept.
    pub fn present(&self) -> bool {
        false
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl SaveStore for Saves {
    fn load(&mut self) -> Result<Option<Saved>, SaveError> {
        self.memory.load()
    }

    fn write(
        &mut self,
        header: &SaveHeader,
        entries: &[Entry],
        snapshots: &[Snapshot],
        from: usize,
    ) -> Result<(), SaveError> {
        self.memory.write(header, entries, snapshots, from)
    }

    fn clear(&mut self) -> Result<(), SaveError> {
        self.memory.clear()
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use server::save::CHUNK;

    use super::{Entry, SaveError, SaveHeader, SaveStore, Saved, Saves, Snapshot};

    const HEADER: &str = "betrayal/save/header";

    fn chunk_key(place: usize) -> String {
        format!("betrayal/save/chunk/{place}")
    }

    fn snapshot_key(place: usize) -> String {
        format!("betrayal/save/snapshot/{place}")
    }

    fn storage() -> Result<web_sys::Storage, SaveError> {
        web_sys::window()
            .ok_or_else(|| SaveError::Storage("there is no window".to_owned()))?
            .local_storage()
            .map_err(|error| SaveError::Storage(format!("{error:?}")))?
            .ok_or_else(|| SaveError::Storage("local storage is not there".to_owned()))
    }

    fn read(storage: &web_sys::Storage, key: &str) -> Result<Option<String>, SaveError> {
        storage
            .get_item(key)
            .map_err(|error| SaveError::Storage(format!("{error:?}")))
    }

    fn put(storage: &web_sys::Storage, key: &str, value: &str) -> Result<(), SaveError> {
        storage
            .set_item(key, value)
            .map_err(|error| SaveError::Storage(format!("{error:?}")))
    }

    fn remove(storage: &web_sys::Storage, key: &str) -> Result<(), SaveError> {
        storage
            .remove_item(key)
            .map_err(|error| SaveError::Storage(format!("{error:?}")))
    }

    impl Saves {
        /// Whether a game is kept.
        pub fn present(&self) -> bool {
            storage()
                .and_then(|storage| read(&storage, HEADER))
                .is_ok_and(|header| header.is_some())
        }
    }

    impl SaveStore for Saves {
        fn load(&mut self) -> Result<Option<Saved>, SaveError> {
            let storage = storage()?;
            let Some(text) = read(&storage, HEADER)? else {
                return Ok(None);
            };
            let header: SaveHeader = serde_json::from_str(&text)
                .map_err(|error| SaveError::Corrupt(error.to_string()))?;
            let mut entries = Vec::with_capacity(header.entries);
            for place in 0..header.entries.div_ceil(CHUNK) {
                let chunk = read(&storage, &chunk_key(place))?
                    .ok_or_else(|| SaveError::Corrupt(format!("piece {place} is missing")))?;
                entries.extend(server::save::unpack(&chunk)?);
            }
            let mut snapshots = Vec::with_capacity(header.snapshots.len());
            for (place, &at) in header.snapshots.iter().enumerate() {
                let packed = read(&storage, &snapshot_key(place))?
                    .ok_or_else(|| SaveError::Corrupt(format!("snapshot {place} is missing")))?;
                snapshots.push(Snapshot { at, packed });
            }
            Ok(Some(Saved {
                header,
                entries,
                snapshots,
            }))
        }

        fn write(
            &mut self,
            header: &SaveHeader,
            entries: &[Entry],
            snapshots: &[Snapshot],
            from: usize,
        ) -> Result<(), SaveError> {
            let storage = storage()?;
            let pieces = entries.len().div_ceil(CHUNK);
            for place in from / CHUNK..pieces {
                let end = ((place + 1) * CHUNK).min(entries.len());
                let chunk = server::save::pack(&entries[place * CHUNK..end])?;
                put(&storage, &chunk_key(place), &chunk)?;
            }
            // Pieces from a longer game, from before play was taken back.
            let mut place = pieces;
            while read(&storage, &chunk_key(place))?.is_some() {
                remove(&storage, &chunk_key(place))?;
                place += 1;
            }
            // Snapshots of the game as it was after more entries than `from` are new or
            // changed; the rest are as they were.
            let first = snapshots.partition_point(|snapshot| snapshot.at <= from);
            for (place, snapshot) in snapshots.iter().enumerate().skip(first) {
                put(&storage, &snapshot_key(place), &snapshot.packed)?;
            }
            let mut place = snapshots.len();
            while read(&storage, &snapshot_key(place))?.is_some() {
                remove(&storage, &snapshot_key(place))?;
                place += 1;
            }
            // The header last, so that it only ever describes what is all there.
            let text = serde_json::to_string(header)
                .map_err(|error| SaveError::Corrupt(error.to_string()))?;
            put(&storage, HEADER, &text)
        }

        fn clear(&mut self) -> Result<(), SaveError> {
            let storage = storage()?;
            remove(&storage, HEADER)?;
            let mut place = 0;
            while read(&storage, &chunk_key(place))?.is_some() {
                remove(&storage, &chunk_key(place))?;
                place += 1;
            }
            let mut place = 0;
            while read(&storage, &snapshot_key(place))?.is_some() {
                remove(&storage, &snapshot_key(place))?;
                place += 1;
            }
            Ok(())
        }
    }
}
