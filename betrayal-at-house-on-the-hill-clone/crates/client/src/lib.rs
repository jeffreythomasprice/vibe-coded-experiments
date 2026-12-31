//! The client's side of a connection: it sends commands and keeps a read-only copy of the
//! game, made of the last state the server sent and nothing else. Whatever draws the game
//! asks the copy its questions (`targeting`, `reachable_rooms`, ...) and never the server.

use std::sync::Arc;

use data::GameData;
use protocol::{CheatState, Command, Connection, SeatId, SeatInfo, ServerMessage};
use rules::game::{Event, Game, GameView, LogEntry, StateSummary};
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
    /// What the last state logged said, so that one is only logged when it says
    /// something else: they come every frame.
    logged: Option<StateSummary>,
    /// Everything the server has logged so far, oldest first.
    log: Vec<LogEntry>,
    /// Whether the cheats are on, and the timeline they go back along.
    cheat_state: CheatState,
}

impl Client {
    /// `data` is the game data the server was made with, which the client has too.
    pub fn new(mut connection: Box<dyn Connection>, data: &GameData) -> Result<Self, ClientError> {
        let mut state = None;
        let mut others = Vec::new();
        for message in connection.poll() {
            match message {
                ServerMessage::State(view) => state = Some(*view),
                other => others.push(other),
            }
        }
        let view = state.ok_or(ClientError::NoState)?;
        let summary = view.summary();
        tracing::debug!(state = ?summary, "received state");
        let mut client = Self {
            connection,
            copy: Game::from_view(&Arc::new(data.clone()), view),
            pending: Vec::new(),
            me: None,
            seats: Vec::new(),
            logged: Some(summary),
            log: Vec::new(),
            cheat_state: CheatState::default(),
        };
        for message in others {
            client.accept(message);
        }
        client.take_welcome();
        Ok(client)
    }

    /// The game's log so far: what happened, in order.
    pub fn log(&self) -> &[LogEntry] {
        &self.log
    }

    /// Who this client is, once the server has said.
    /// Whether the cheats are on, and the points on their timeline.
    pub fn cheats(&self) -> &CheatState {
        &self.cheat_state
    }

    pub fn seat(&self) -> Option<SeatId> {
        self.me
    }

    /// Whether this client plays the character. With no seat known, as when a game is
    /// only being watched, none.
    pub fn controls(&self, member: usize) -> bool {
        self.me
            .and_then(|me| self.seats.iter().find(|seat| seat.id == me))
            .is_some_and(|seat| seat.members.contains(&member))
    }

    pub fn seats(&self) -> &[SeatInfo] {
        &self.seats
    }

    /// Asks the server for something. If it refuses, a message says so.
    pub fn send(&mut self, command: Command) {
        tracing::info!(?command, "sent command");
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
            self.accept(message);
        }
        self.take_welcome();
    }

    /// Logs a message and puts it where it goes.
    fn accept(&mut self, mut message: ServerMessage) {
        match message {
            ServerMessage::State(view) => {
                self.note_state(&view);
                self.copy = Game::from_view(&self.copy.data, *view);
                return;
            }
            ServerMessage::Welcome { you, ref seats } => {
                tracing::info!(seat = %you, seats = seats.len(), "connected");
            }
            ServerMessage::Events(ref mut events) => {
                // The log is kept here, and each entry is the console's account of the game.
                for event in std::mem::take(events) {
                    if let Event::Logged(entries) = event {
                        for entry in entries {
                            tracing::info!(turn = entry.turn, "{}", entry.text());
                            self.log.push(entry);
                        }
                    } else {
                        events.push(event);
                    }
                }
                tracing::debug!(?events, "received events");
            }
            ServerMessage::Rejected { ref reason } => {
                tracing::warn!(%reason, "command refused");
            }
            ServerMessage::Cheats(state) => {
                tracing::debug!(enabled = state.enabled, "the cheats changed");
                self.cheat_state = state;
                return;
            }
            // The log as it stood, in place of the one kept: the screen is told, to put
            // away what belonged to the present that was taken back.
            ServerMessage::Rewound { ref log, .. } => {
                tracing::warn!(entries = log.len(), "play was taken back or forward");
                self.log.clone_from(log);
            }
            // A game brought back from a save: the log is all there is to take in.
            ServerMessage::Resumed { ref log } => {
                tracing::info!(entries = log.len(), "game resumed");
                self.log.clone_from(log);
                return;
            }
        }
        self.pending.push(message);
    }

    fn note_state(&mut self, view: &GameView) {
        let summary = view.summary();
        if self.logged.as_ref() != Some(&summary) {
            tracing::debug!(state = ?summary, "received state");
            self.logged = Some(summary);
        }
    }

    /// The game data the copy is made with, for a test to change.
    /// Makes this client play only these characters, as if other seats played the rest.
    #[cfg(feature = "tamper")]
    pub fn play_only(&mut self, members: Vec<usize>) {
        if let Some(me) = self.me
            && let Some(seat) = self.seats.iter_mut().find(|seat| seat.id == me)
        {
            seat.members = members;
        }
    }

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
