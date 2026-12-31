//! A game saved whole and brought back: every field of [`Game`], the state its haunt's own
//! code keeps included. It is what the journal starts from part of the way along, so that a
//! game is not played over from its beginning (see `server::journal`).
//!
//! `Game` derives `Serialize` and `Deserialize` itself, so a new field cannot be forgotten:
//! it will not compile until it can be saved, or is marked `skip` here with a reason. Left
//! out: `data`, which the caller has (apart from the tokens a haunt adds to it), `events`,
//! which the server takes after every change, and `scripts`, which are only registered by
//! tests.

use std::cell::RefCell;
use std::sync::Arc;

use data::{GameData, Token};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use super::Game;

#[derive(Debug, Error)]
pub enum SnapshotError {
    #[error("a game could not be written down: {0}")]
    Write(serde_json::Error),
    #[error("a saved game could not be read: {0}")]
    Read(serde_json::Error),
}

#[derive(Serialize)]
struct Whole<'a> {
    game: &'a Game,
    /// The tokens of the data as the haunt left them, if one is under way.
    tokens: Option<&'a [Token]>,
}

#[derive(Deserialize)]
struct WholeBack {
    game: Game,
    tokens: Option<Vec<Token>>,
}

thread_local! {
    /// The data a game being read is to have, since a snapshot does not hold it.
    static DATA: RefCell<Option<Arc<GameData>>> = const { RefCell::new(None) };
}

/// The `data` of a game read back: only ever called while [`Game::from_saved`] reads.
pub(super) fn data_now() -> Arc<GameData> {
    DATA.with(|data| data.borrow().clone())
        .expect("a game is only read back through Game::from_saved")
}

impl Game {
    /// The whole game as JSON, to be read again with [`Game::from_saved`].
    pub fn save_whole(&self) -> Result<Vec<u8>, SnapshotError> {
        let whole = Whole {
            game: self,
            tokens: self.rt.is_some().then_some(self.data.tokens.as_slice()),
        };
        serde_json::to_vec(&whole).map_err(SnapshotError::Write)
    }

    /// The game a [`Game::save_whole`] was made of. `data` is the game data it was made with.
    pub fn from_saved(data: &Arc<GameData>, bytes: &[u8]) -> Result<Self, SnapshotError> {
        DATA.with(|slot| *slot.borrow_mut() = Some(Arc::clone(data)));
        let read = serde_json::from_slice::<WholeBack>(bytes).map_err(SnapshotError::Read);
        DATA.with(|slot| *slot.borrow_mut() = None);
        let WholeBack { mut game, tokens } = read?;
        if let Some(tokens) = tokens {
            Arc::make_mut(&mut game.data).tokens = tokens;
        }
        Ok(game)
    }
}

/// A haunt's runtime, for `Game::rt`: what [`super::haunt_play::RuntimeView`] has, with the
/// state of the haunt's own code besides.
pub(super) mod runtime {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    use super::super::haunt_play::{HauntRuntime, RuntimeView};

    #[derive(Serialize, Deserialize)]
    struct Saved {
        view: RuntimeView,
        /// What the haunt's own code keeps, and the haunt it is the code of.
        own: Option<(u32, serde_json::Value)>,
    }

    pub fn serialize<S: Serializer>(rt: &Option<HauntRuntime>, out: S) -> Result<S::Ok, S::Error> {
        let saved = rt
            .as_ref()
            .map(|rt| {
                let own = match (&rt.extra, rt.def.as_ref()) {
                    (Some(script), Some(def)) => Some((
                        def.number,
                        script.save_state().map_err(serde::ser::Error::custom)?,
                    )),
                    _ => None,
                };
                Ok(Saved {
                    view: rt.view(),
                    own,
                })
            })
            .transpose()?;
        saved.serialize(out)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        from: D,
    ) -> Result<Option<HauntRuntime>, D::Error> {
        Option::<Saved>::deserialize(from)?
            .map(|saved| {
                let number = saved.own.as_ref().map(|(number, _)| *number);
                let mut rt = saved.view.restore(number);
                if let (Some(script), Some((_, state))) = (rt.extra.as_mut(), saved.own) {
                    script.load_state(state).map_err(serde::de::Error::custom)?;
                }
                Ok(rt)
            })
            .transpose()
    }
}

/// The decks, for `Game::decks`: the piles only. The cards in them are the data's, which
/// is most of what a game's decks weigh.
pub(super) mod decks {
    use cards::{Decks, Piles};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(decks: &Decks, out: S) -> Result<S::Ok, S::Error> {
        decks.piles().serialize(out)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Decks, D::Error> {
        let piles = Piles::deserialize(from)?;
        Ok(Decks::from_piles(&super::data_now().cards, piles))
    }
}
