//! A server in the same program as its clients.

use std::cell::RefCell;
use std::rc::Rc;

use protocol::{Command, Connection, SeatId, ServerMessage};

use crate::Server;

/// A server that clients in this program connect to. Cloning gives another way to the same
/// server.
#[derive(Clone)]
pub struct LocalHost {
    server: Rc<RefCell<Server>>,
}

impl LocalHost {
    pub fn new(server: Server) -> Self {
        Self {
            server: Rc::new(RefCell::new(server)),
        }
    }

    /// A connection for a seat.
    pub fn connect(&self, seat: SeatId) -> LocalConnection {
        tracing::debug!(%seat, "seat connected");
        LocalConnection {
            server: Rc::clone(&self.server),
            seat,
        }
    }

    /// For a scenario or a test to arrange what no player could, straight on the game.
    #[cfg(feature = "tamper")]
    pub fn director<T>(
        &self,
        change: impl FnOnce(&mut rules::game::Game, &mut fastrand::Rng) -> T,
    ) -> T {
        let mut server = self.server.borrow_mut();
        let (game, rng) = server.director();
        change(game, rng)
    }

    /// Checks that the journal, played over the beginning, comes to the game as it is.
    #[cfg(feature = "inspect")]
    pub fn verify_journal(&self) -> Result<usize, String> {
        self.server.borrow_mut().verify_journal()
    }

    /// Checks that the journal, written out as a save and read back, comes to the game as
    /// it is.
    #[cfg(feature = "inspect")]
    pub fn verify_save(&self) -> Result<usize, String> {
        self.server.borrow_mut().verify_save()
    }

    /// What the journal holds so far, copied.
    #[cfg(feature = "inspect")]
    pub fn journal_entries(&self) -> Vec<crate::journal::Entry> {
        self.server.borrow().journal_entries()
    }

    /// Plays the journal over the beginning, calling `each` with the entries done and the
    /// game, from none to all.
    #[cfg(feature = "inspect")]
    pub fn replay_each(&self, each: impl FnMut(usize, &rules::game::Game)) {
        self.server.borrow().replay_each(each);
    }

    /// Looks at the whole game, which no client may.
    #[cfg(feature = "inspect")]
    pub fn inspect<T>(&self, look: impl FnOnce(&rules::game::Game) -> T) -> T {
        look(self.server.borrow().game())
    }

    /// Runs `f` with the server's dice, for a scenario that shares one source of chance
    /// between itself and the game.
    #[cfg(feature = "tamper")]
    pub fn with_dice<T>(&self, rng: &mut fastrand::Rng, f: impl FnOnce() -> T) -> T {
        std::mem::swap(self.server.borrow_mut().rng_mut(), rng);
        let result = f();
        std::mem::swap(self.server.borrow_mut().rng_mut(), rng);
        result
    }
}

/// A seat's line to a [`LocalHost`]. In debug builds every command is written out as JSON
/// and read back, and so is every message that comes with something that happened, to
/// prove that it could cross a wire.
pub struct LocalConnection {
    server: Rc<RefCell<Server>>,
    seat: SeatId,
}

impl Connection for LocalConnection {
    fn send(&mut self, command: Command) {
        #[cfg(debug_assertions)]
        let command = round_trip(command);
        // A refusal is logged by the server and said in a message, so the error is not
        // needed here.
        let _ = self.server.borrow_mut().handle(self.seat, command);
    }

    fn poll(&mut self) -> Vec<ServerMessage> {
        let messages = self.server.borrow_mut().poll(self.seat);
        // Writing the whole game out as JSON every frame would be slow, so in debug
        // builds it is only done when something happened.
        #[cfg(debug_assertions)]
        let messages = {
            let happened = messages
                .iter()
                .any(|message| matches!(message, ServerMessage::Events(_)));
            messages
                .into_iter()
                .map(|message| match message {
                    ServerMessage::State(_) if !happened => message,
                    other => round_trip(other),
                })
                .collect()
        };
        messages
    }

    fn pump(&mut self, dt: f32) {
        self.server.borrow_mut().tick(dt);
    }
}

/// Writes a message as JSON and reads it back.
#[cfg(debug_assertions)]
fn round_trip<T>(message: T) -> T
where
    T: serde::Serialize + serde::de::DeserializeOwned + std::fmt::Debug,
{
    let sent = match serde_json::to_string(&message) {
        Ok(text) => text,
        Err(error) => panic!("{message:?} cannot be written as JSON: {error}"),
    };
    match serde_json::from_str::<T>(&sent) {
        Ok(read) => read,
        Err(error) => panic!("{sent} cannot be read back: {error}"),
    }
}
