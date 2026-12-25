//! The client's side of a connection: it sends commands and keeps a read-only copy of the
//! game, made of the last state the server sent and nothing else. Whatever draws the game
//! asks the copy its questions (`targeting`, `reachable_rooms`, ...) and never the server.

use std::sync::Arc;

use data::GameData;
use protocol::{Command, Connection, SeatId, SeatInfo, ServerMessage};
use rules::game::Game;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ClientError {
    #[error("the server has not said how the game stands")]
    NoState,
}

pub struct Client {
    connection: Box<dyn Connection>,
    /// The game as the last state the server sent shows it.
    copy: Game,
    /// What the server has said, apart from states, that `poll` has yet to give.
    pending: Vec<ServerMessage>,
    me: Option<SeatId>,
    seats: Vec<SeatInfo>,
}

impl Client {
    /// `data` is the game data the server was made with, which the client has too.
    pub fn new(mut connection: Box<dyn Connection>, data: &GameData) -> Result<Self, ClientError> {
        let mut state = None;
        let mut pending = Vec::new();
        for message in connection.poll() {
            match message {
                ServerMessage::State(view) => state = Some(*view),
                other => pending.push(other),
            }
        }
        let view = state.ok_or(ClientError::NoState)?;
        let mut client = Self {
            connection,
            copy: Game::from_view(&Arc::new(data.clone()), view),
            pending: Vec::new(),
            me: None,
            seats: Vec::new(),
        };
        client.pending = pending;
        client.take_welcome();
        Ok(client)
    }

    /// Who this client is, once the server has said.
    pub fn seat(&self) -> Option<SeatId> {
        self.me
    }

    pub fn seats(&self) -> &[SeatInfo] {
        &self.seats
    }

    /// Asks the server for something. If it refuses, a message says so.
    pub fn send(&mut self, command: Command) {
        self.connection.send(command);
        // A server in this program answers at once; across a network this finds nothing.
        self.receive();
    }

    /// Gives the server time to run, `dt` seconds' worth.
    pub fn pump(&mut self, dt: f32) {
        self.connection.pump(dt);
        self.receive();
    }

    /// What the server has said since the last call, apart from the state, which has gone
    /// into the copy of the game by the time this returns.
    pub fn poll(&mut self) -> Vec<ServerMessage> {
        self.receive();
        std::mem::take(&mut self.pending)
    }

    /// Takes what the server has said: a state goes into the copy of the game, the rest
    /// waits for `poll`.
    pub fn receive(&mut self) {
        for message in self.connection.poll() {
            match message {
                ServerMessage::State(view) => {
                    self.copy = Game::from_view(&self.copy.data, *view);
                }
                other => self.pending.push(other),
            }
        }
        self.take_welcome();
    }

    /// The game data the copy is made with, for a test to change.
    #[cfg(feature = "tamper")]
    pub fn data_mut(&mut self) -> &mut data::GameData {
        Arc::make_mut(&mut self.copy.data)
    }

    fn take_welcome(&mut self) {
        for message in &self.pending {
            if let ServerMessage::Welcome { you, seats } = message {
                self.me = Some(*you);
                self.seats.clone_from(seats);
            }
        }
    }
}

/// The copy of the game, which is all a client has to go on.
impl std::ops::Deref for Client {
    type Target = Game;

    fn deref(&self) -> &Self::Target {
        &self.copy
    }
}
