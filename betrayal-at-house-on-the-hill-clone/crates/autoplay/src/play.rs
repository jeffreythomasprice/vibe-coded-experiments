//! A game being played through a server, as a screen would: moves are sent as commands and
//! what the player knows is read off the copy of the game the server sent. A scenario can
//! also arrange things as the director, which no player could.

use client::Client;
use protocol::Command;
use rules::game::{Event, Game};
use server::{LocalHost, Server, ServerError};

/// A server, a client connected to it, and the one source of chance that the players and
/// the game share, so that a seed always plays out the same way.
pub struct Play {
    pub client: Client,
    pub(crate) host: LocalHost,
    pub rng: fastrand::Rng,
    /// What the game has said, not yet written down.
    pub events: Vec<Event>,
    /// Why the server refused the last command, if it did.
    refused: Option<String>,
}

impl Play {
    /// A game, set up already, to be played through a server.
    pub fn new(game: Game, rng: fastrand::Rng) -> Result<Self, PlayError> {
        let data = (*game.data).clone();
        let (server, seat) = Server::around(game, fastrand::Rng::with_seed(0));
        let host = LocalHost::new(server);
        let client = Client::new(Box::new(host.connect(seat)), &data)?;
        Ok(Self {
            client,
            host,
            rng,
            events: Vec::new(),
            refused: None,
        })
    }

    /// Asks the server for something, as a player does. The server's dice are the ones the
    /// players use too, for as long as it takes.
    pub fn send(&mut self, command: Command) -> Result<(), String> {
        let Self {
            client, host, rng, ..
        } = self;
        self.refused = None;
        host.with_dice(rng, || client.send(command));
        self.refresh();
        self.refused.take().map_or(Ok(()), Err)
    }

    /// Lets time pass.
    pub fn tick(&mut self, dt: f32) {
        let Self {
            client, host, rng, ..
        } = self;
        host.with_dice(rng, || client.pump(dt));
        self.refresh();
    }

    /// Checks that playing the server's journal over the beginning of the game comes to
    /// the game as it stands.
    pub fn verify_journal(&self) -> Result<usize, String> {
        self.host.verify_journal()
    }

    /// Checks that the journal, written out as a save and read back, plays over the
    /// beginning of the game to the game as it stands.
    pub fn verify_save(&self) -> Result<usize, String> {
        self.host.verify_save()
    }

    /// Arranges the game as no player could, with the dice that everyone shares.
    pub fn director<T>(&mut self, change: impl FnOnce(&mut Game, &mut fastrand::Rng) -> T) -> T {
        let rng = &mut self.rng;
        let result = self.host.director(|game, _| change(game, rng));
        self.refresh();
        result
    }

    /// Brings the player's copy up to date with the game, and keeps what the game said.
    pub fn refresh(&mut self) {
        for message in self.client.poll() {
            match message {
                protocol::ServerMessage::Events(more) => self.events.extend(more),
                protocol::ServerMessage::Rejected { reason } => self.refused = Some(reason),
                protocol::ServerMessage::Welcome { .. }
                | protocol::ServerMessage::State(_)
                | protocol::ServerMessage::Cheats(_)
                | protocol::ServerMessage::Rewound { .. }
                | protocol::ServerMessage::Resumed { .. } => {}
            }
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PlayError {
    #[error(transparent)]
    Server(#[from] ServerError),
    #[error(transparent)]
    Client(#[from] client::ClientError),
}
