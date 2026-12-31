//! Where the game keeps its save: the browser's IndexedDB, so that closing the tab and
//! coming back is the same game. Off the web there is nowhere to keep one, and the saves
//! are held in memory.
//!
//! What is kept is the server's: see `server::save`. The header is one key, and the entries
//! are in pieces of [`CHUNK`] each, so that a move rewrites only the last piece. Each
//! snapshot of the game is a key of its own.
//!
//! IndexedDB is asynchronous and a [`SaveStore`] is not, so on the web the whole save is
//! read once at startup ([`open`]) into a copy in memory, which loads answer from. A write
//! changes the copy and sends the changed keys to the database in one transaction without
//! waiting for it; transactions on a store run in the order they were made.

use server::save::{Entry, SaveError, SaveHeader, SaveStamp, SaveStore, Saved, Snapshot};

#[cfg(target_arch = "wasm32")]
pub(crate) use web::open;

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
    use std::cell::RefCell;

    use js_sys::{Array, Function, Promise};
    use server::save::{CHUNK, MemorySaves};
    use wasm_bindgen::prelude::*;
    use wasm_bindgen_futures::JsFuture;
    use web_sys::{
        Event, IdbDatabase, IdbObjectStore, IdbOpenDbRequest, IdbRequest, IdbTransaction,
        IdbTransactionMode,
    };

    use super::{Entry, SaveError, SaveHeader, SaveStore, Saved, Saves, Snapshot};

    const DATABASE: &str = "betrayal";
    const STORE: &str = "save";
    const HEADER: &str = "header";
    const CHUNKS: &str = "chunk/";
    const SNAPSHOTS: &str = "snapshot/";

    fn chunk_key(place: usize) -> String {
        format!("{CHUNKS}{place}")
    }

    fn snapshot_key(place: usize) -> String {
        format!("{SNAPSHOTS}{place}")
    }

    fn failed(error: JsValue) -> SaveError {
        SaveError::Storage(format!("{error:?}"))
    }

    /// The save as the browser has it: a copy in memory, and the database it is kept in, if
    /// there is one.
    struct Web {
        memory: MemorySaves,
        db: Option<IdbDatabase>,
        /// Why what was in the database could not be read, until it is said.
        damaged: Option<String>,
        /// Says why a write was given up on.
        on_abort: Closure<dyn FnMut(Event)>,
    }

    impl Web {
        fn new(db: Option<IdbDatabase>) -> Self {
            Self {
                memory: MemorySaves::new(),
                db,
                damaged: None,
                on_abort: Closure::new(|event: Event| {
                    let why = event
                        .target()
                        .and_then(|target| target.dyn_into::<IdbTransaction>().ok())
                        .and_then(|transaction| transaction.error())
                        .map_or_else(|| "unknown".to_owned(), |error| error.name());
                    tracing::warn!(%why, "the browser did not keep the save");
                }),
            }
        }

        /// A transaction to change the store, which says if it is given up on.
        fn changes(&self) -> Result<Option<IdbObjectStore>, SaveError> {
            let Some(db) = &self.db else {
                return Ok(None);
            };
            let transaction = db
                .transaction_with_str_and_mode(STORE, IdbTransactionMode::Readwrite)
                .map_err(failed)?;
            transaction.set_onabort(Some(self.on_abort.as_ref().unchecked_ref()));
            transaction.object_store(STORE).map(Some).map_err(failed)
        }
    }

    thread_local! {
        static WEB: RefCell<Option<Web>> = const { RefCell::new(None) };
    }

    /// Runs `with` on the save, which is empty and kept nowhere if [`open`] was not run.
    fn with<T>(with: impl FnOnce(&mut Web) -> T) -> T {
        WEB.with(|cell| with(cell.borrow_mut().get_or_insert_with(|| Web::new(None))))
    }

    /// Waits for a request to be done and gives what it came to.
    async fn done(request: &IdbRequest) -> Result<JsValue, SaveError> {
        let promise = Promise::new(&mut |resolve: Function, reject: Function| {
            let found = request.clone();
            let on_success = Closure::once_into_js(move |_: Event| {
                let result = found.result().unwrap_or(JsValue::UNDEFINED);
                let _ = resolve.call1(&JsValue::NULL, &result);
            });
            let lost = request.clone();
            let on_error = Closure::once_into_js(move |_: Event| {
                let error = lost
                    .error()
                    .ok()
                    .flatten()
                    .map_or(JsValue::NULL, JsValue::from);
                let _ = reject.call1(&JsValue::NULL, &error);
            });
            request.set_onsuccess(Some(on_success.unchecked_ref()));
            request.set_onerror(Some(on_error.unchecked_ref()));
        });
        JsFuture::from(promise).await.map_err(failed)
    }

    /// Opens the database, making it the first time, and reads the save in it into memory.
    /// If it cannot be had the game goes on, and is just not kept.
    pub(crate) async fn open() {
        let web = match connect().await {
            Ok(db) => {
                let mut web = Web::new(Some(db.clone()));
                if let Err(error) = read(&db, &web.memory).await {
                    tracing::warn!(%error, "the saved game could not be read");
                    web.damaged = Some(error.to_string());
                }
                web
            }
            Err(error) => {
                tracing::warn!(%error, "no IndexedDB, so the game will not be kept");
                Web::new(None)
            }
        };
        WEB.with(|cell| *cell.borrow_mut() = Some(web));
    }

    async fn connect() -> Result<IdbDatabase, SaveError> {
        let factory = web_sys::window()
            .ok_or_else(|| SaveError::Storage("there is no window".to_owned()))?
            .indexed_db()
            .map_err(failed)?
            .ok_or_else(|| SaveError::Storage("IndexedDB is not there".to_owned()))?;
        let request: IdbOpenDbRequest = factory.open_with_u32(DATABASE, 1).map_err(failed)?;
        let opening = request.clone();
        let upgrade = Closure::once_into_js(move |_: Event| {
            if let Some(db) = opening
                .result()
                .ok()
                .and_then(|result| result.dyn_into::<IdbDatabase>().ok())
            {
                let _ = db.create_object_store(STORE);
            }
        });
        request.set_onupgradeneeded(Some(upgrade.unchecked_ref()));
        done(&request)
            .await?
            .dyn_into::<IdbDatabase>()
            .map_err(|_| SaveError::Storage("it did not give a database".to_owned()))
    }

    /// Reads everything in the store into `memory`.
    async fn read(db: &IdbDatabase, memory: &MemorySaves) -> Result<(), SaveError> {
        let transaction = db.transaction_with_str(STORE).map_err(failed)?;
        let store = transaction.object_store(STORE).map_err(failed)?;
        // Both asked at once, as a transaction does not wait for what is not asked yet.
        let keys = store.get_all_keys().map_err(failed)?;
        let values = store.get_all().map_err(failed)?;
        let keys = Array::from(&done(&keys).await?);
        let values = Array::from(&done(&values).await?);

        let mut header = None;
        let mut chunks = Vec::new();
        let mut snapshots = Vec::new();
        for (key, value) in keys.iter().zip(values.iter()) {
            let (Some(key), Some(value)) = (key.as_string(), value.as_string()) else {
                continue;
            };
            if key == HEADER {
                header = Some(value);
            } else if let Some(place) = key.strip_prefix(CHUNKS).and_then(|n| n.parse().ok()) {
                chunks.push((place, value));
            } else if let Some(place) = key.strip_prefix(SNAPSHOTS).and_then(|n| n.parse().ok()) {
                snapshots.push((place, value));
            }
        }
        let Some(text) = header else {
            return Ok(());
        };
        let header: SaveHeader =
            serde_json::from_str(&text).map_err(|error| SaveError::Corrupt(error.to_string()))?;
        chunks.sort_by_key(|&(place, _): &(usize, String)| place);
        snapshots.sort_by_key(|&(place, _): &(usize, String)| place);
        let pieces = header.entries.div_ceil(CHUNK);
        if chunks.len() != pieces || chunks.iter().enumerate().any(|(n, (place, _))| n != *place) {
            return Err(SaveError::Corrupt("a piece of it is missing".to_owned()));
        }
        if snapshots.len() != header.snapshots.len()
            || snapshots
                .iter()
                .enumerate()
                .any(|(n, (place, _))| n != *place)
        {
            return Err(SaveError::Corrupt("a snapshot is missing".to_owned()));
        }
        let mut entries = Vec::with_capacity(header.entries);
        for (_, chunk) in &chunks {
            entries.extend(server::save::unpack(chunk)?);
        }
        let snapshots: Vec<Snapshot> = snapshots
            .into_iter()
            .zip(&header.snapshots)
            .map(|((_, packed), &at)| Snapshot { at, packed })
            .collect();
        memory.clone().write(&header, &entries, &snapshots, 0)
    }

    /// Puts a string in the store, which is only asked and not waited for.
    fn put(store: &IdbObjectStore, key: &str, value: &str) -> Result<(), SaveError> {
        store
            .put_with_key(&JsValue::from_str(value), &JsValue::from_str(key))
            .map(drop)
            .map_err(failed)
    }

    fn remove(store: &IdbObjectStore, key: &str) -> Result<(), SaveError> {
        store
            .delete(&JsValue::from_str(key))
            .map(drop)
            .map_err(failed)
    }

    impl Saves {
        /// Whether a game is kept.
        pub fn present(&self) -> bool {
            with(|web| web.damaged.is_some() || web.memory.look(|kept| kept.header.is_some()))
        }
    }

    impl SaveStore for Saves {
        fn load(&mut self) -> Result<Option<Saved>, SaveError> {
            with(|web| {
                if let Some(why) = web.damaged.take() {
                    return Err(SaveError::Corrupt(why));
                }
                web.memory.clone().load()
            })
        }

        fn write(
            &mut self,
            header: &SaveHeader,
            entries: &[Entry],
            snapshots: &[Snapshot],
            from: usize,
        ) -> Result<(), SaveError> {
            with(|web| {
                let (before_entries, before_snapshots) = web
                    .memory
                    .look(|kept| (kept.entries.len(), kept.snapshots.len()));
                web.memory.clone().write(header, entries, snapshots, from)?;
                let Some(store) = web.changes()? else {
                    return Ok(());
                };
                let pieces = entries.len().div_ceil(CHUNK);
                for place in from / CHUNK..pieces {
                    let end = ((place + 1) * CHUNK).min(entries.len());
                    let chunk = server::save::pack(&entries[place * CHUNK..end])?;
                    put(&store, &chunk_key(place), &chunk)?;
                }
                // Pieces from a longer game, from before play was taken back.
                for place in pieces..before_entries.div_ceil(CHUNK) {
                    remove(&store, &chunk_key(place))?;
                }
                // Snapshots of the game as it was after more entries than `from` are new or
                // changed; the rest are as they were.
                let first = snapshots.partition_point(|snapshot| snapshot.at <= from);
                for (place, snapshot) in snapshots.iter().enumerate().skip(first) {
                    put(&store, &snapshot_key(place), &snapshot.packed)?;
                }
                for place in snapshots.len()..before_snapshots {
                    remove(&store, &snapshot_key(place))?;
                }
                // The header last. The transaction is all or nothing either way.
                let text = serde_json::to_string(header)
                    .map_err(|error| SaveError::Corrupt(error.to_string()))?;
                put(&store, HEADER, &text)
            })
        }

        fn clear(&mut self) -> Result<(), SaveError> {
            with(|web| {
                web.damaged = None;
                web.memory.clone().clear()?;
                match web.changes()? {
                    Some(store) => store.clear().map(drop).map_err(failed),
                    None => Ok(()),
                }
            })
        }
    }
}
