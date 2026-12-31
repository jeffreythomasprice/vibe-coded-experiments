//! The server: it owns the game and its dice, says who may do what, and tells each seat
//! what happened. Clients only ever send [`Command`]s and read [`ServerMessage`]s.
//!
//! There is no network yet. A [`LocalHost`] runs the server in the same program, and the
//! [`LocalConnection`]s it hands out pass every message through JSON in debug builds, so
//! that anything that could not cross a wire is found now.

mod journal;
mod local;
pub mod save;

use std::collections::VecDeque;

use data::GameData;
use protocol::{Cheat, Command, DEFAULT_SEAT_NAME, SeatId, SeatInfo, ServerMessage};
use rules::game::{Game, GameError, GameView, Viewer};
use thiserror::Error;

use journal::{Entry, Journal, Kind, Snapshot};
pub use local::{LocalConnection, LocalHost};
use save::{SaveError, SaveHeader, SaveStamp, SaveStore, Setup};

/// Why the server would not do what a seat asked.
#[derive(Debug, Error)]
pub enum CommandError {
    #[error("no such seat")]
    NoSuchSeat,
    #[error("{0} is not yours to play")]
    NotYours(String),
    #[error("{0}")]
    Refused(String),
}

/// Why a server could not be made.
#[derive(Debug, Error)]
pub enum ServerError {
    #[error(transparent)]
    Game(#[from] GameError),
    #[error("no such seat")]
    NoSeat,
}

struct Seat {
    info: SeatInfo,
    /// What has been sent to this seat and not yet taken.
    outbox: VecDeque<ServerMessage>,
}

pub struct Server {
    game: Game,
    rng: fastrand::Rng,
    seats: Vec<Seat>,
    /// The debug cheats are on. They never are until a player turns them on.
    cheats: bool,
    /// The cheats were on at some point. Never cleared, and not part of the journal, so
    /// going back in time does not undo it.
    cheats_used: bool,
    /// What was done to the game, to go back along: kept from the first turn.
    journal: Journal,
    /// The game was changed by something that is not in the journal (the director, a forced
    /// haunt): the journal begins again from the game as it now stands.
    rebase: bool,
    /// The seats are to be told how the cheats and the timeline stand.
    cheats_changed: bool,
    /// What the game was made from, if it can be made again: a game arranged by hand cannot
    /// be saved.
    origin: Option<Setup>,
    /// Where the game is kept as it goes on, if anywhere.
    saves: Option<Saver>,
}

/// A place the game is kept, and what the keeping is stamped with.
struct Saver {
    store: Box<dyn SaveStore>,
    stamp: SaveStamp,
    /// The game is to be written out, from this entry on.
    from: Option<usize>,
}

impl Server {
    /// A game of `chosen` (places in `data.characters`, in the order they sit) with one
    /// seat, which plays all of them. `today` is the day of the year.
    pub fn new(
        data: &GameData,
        chosen: &[usize],
        today: u32,
        mut rng: fastrand::Rng,
    ) -> Result<(Self, SeatId), ServerError> {
        let seed = rng.get_seed();
        let mut game = Game::new(data, chosen, today, &mut rng)?;
        // The traitor's player moves the monsters.
        game.manual_monsters = true;
        let (mut server, seat) = Self::around(game, rng);
        server.origin = Some(Setup {
            chosen: chosen.to_vec(),
            today,
            seed,
            forced_haunt: None,
        });
        Ok((server, seat))
    }

    /// A server for a game that is already set up, such as a scenario's.
    pub fn around(game: Game, mut rng: fastrand::Rng) -> (Self, SeatId) {
        let id = SeatId::random(&mut rng);
        let info = SeatInfo {
            id,
            name: DEFAULT_SEAT_NAME.to_owned(),
            members: (0..game.party.len()).collect(),
        };
        let mut seat = Seat {
            info,
            outbox: VecDeque::new(),
        };
        let party: Vec<&str> = game
            .party
            .iter()
            .map(|member| member.name.as_str())
            .collect();
        tracing::info!(seat = %id, ?party, "game ready");
        seat.outbox.push_back(ServerMessage::Welcome {
            you: id,
            seats: vec![seat.info.clone()],
        });
        let journal = Journal::new(&game);
        let mut server = Self {
            game,
            rng,
            seats: vec![seat],
            cheats: false,
            cheats_used: false,
            journal,
            rebase: true,
            cheats_changed: false,
            origin: None,
            saves: None,
        };
        server.collect();
        (server, id)
    }

    /// Starts haunt `number` now, for looking at it: a debugging aid only.
    pub fn force_haunt(&mut self, number: u32) {
        tracing::warn!(number, "the haunt is forced");
        self.game.force_haunt_number(number, 0, &mut self.rng);
        self.rebase = true;
        // Only a haunt forced right at the start can be made again from the setup.
        match &mut self.origin {
            Some(setup) if self.journal.len() == 0 && setup.forced_haunt.is_none() => {
                setup.forced_haunt = Some(number);
            }
            _ => self.origin = None,
        }
        self.collect();
    }

    /// Seats the players in groups, each group playing the characters it is given, as
    /// places in the party, and every group sitting at a seat of its own. The seats there
    /// were are gone.
    pub fn deal_seats(&mut self, groups: &[Vec<usize>]) -> Vec<SeatId> {
        let infos: Vec<SeatInfo> = groups
            .iter()
            .enumerate()
            .map(|(place, members)| SeatInfo {
                id: SeatId::random(&mut self.rng),
                name: if groups.len() == 1 {
                    DEFAULT_SEAT_NAME.to_owned()
                } else {
                    format!("Player {}", place + 1)
                },
                members: members.clone(),
            })
            .collect();
        for info in &infos {
            tracing::info!(seat = %info.id, name = %info.name, members = ?info.members, "seat dealt");
        }
        let ids = infos.iter().map(|info| info.id).collect();
        self.seats = infos
            .iter()
            .map(|info| Seat {
                info: info.clone(),
                outbox: VecDeque::from([ServerMessage::Welcome {
                    you: info.id,
                    seats: infos.clone(),
                }]),
            })
            .collect();
        // The seats are not part of a save.
        self.origin = None;
        self.collect();
        ids
    }

    pub fn seats(&self) -> Vec<SeatInfo> {
        self.seats.iter().map(|seat| seat.info.clone()).collect()
    }

    /// Does what a seat asks, if it may. The result of it comes to the seats as messages.
    pub fn handle(&mut self, seat: SeatId, command: Command) -> Result<(), CommandError> {
        tracing::debug!(%seat, ?command, "received command");
        self.sync();
        let result = match &command {
            Command::Cheat(cheat) => self.cheat(seat, cheat.clone()),
            _ => self.recorded(seat, command.clone()),
        };
        match &result {
            Ok(()) => tracing::debug!(%seat, ?command, "command done"),
            Err(error) => {
                tracing::warn!(%seat, ?command, %error, "command refused");
                if let Some(seat) = self.seat_mut(seat) {
                    seat.outbox.push_back(ServerMessage::Rejected {
                        reason: error.to_string(),
                    });
                }
            }
        }
        self.persist();
        self.collect();
        result
    }

    /// Lets time pass: figures walk and wander, and what waits on them goes on.
    pub fn tick(&mut self, dt: f32) {
        self.sync();
        self.game.tick(dt, &mut self.rng);
        // Once play is taken back, what waits on time waits for the next command, so that
        // there is still something to go forward to.
        if !self.journal.rewound() {
            let (rng, mobs, before) = (self.rng.clone(), self.game.mobs(), self.game.progress());
            self.game.step(&mut self.rng);
            let after = self.game.progress();
            if after != before {
                self.journal.push(
                    Entry {
                        kind: Kind::Step,
                        rng,
                        mobs,
                        mark: None,
                        after,
                    },
                    &self.game,
                );
            }
        }
        self.persist();
        self.collect();
    }

    /// What the server has said to a seat since it last asked.
    pub fn poll(&mut self, seat: SeatId) -> Vec<ServerMessage> {
        self.collect();
        let Some(found) = self.seat_mut(seat) else {
            tracing::warn!(%seat, "asked for the messages of a seat there is not");
            return Vec::new();
        };
        found.outbox.drain(..).collect()
    }

    fn seat_mut(&mut self, id: SeatId) -> Option<&mut Seat> {
        self.seats.iter_mut().find(|seat| seat.info.id == id)
    }

    /// What a seat sees of the game now.
    pub fn view(&self, seat: SeatId) -> Option<GameView> {
        let found = self.seats.iter().find(|each| each.info.id == seat)?;
        Some(self.game.view_for(&Viewer {
            members: found.info.members.clone(),
        }))
    }

    /// Sends the seats what the game has reported, and how the game stands now, each as
    /// that seat may see it.
    fn collect(&mut self) {
        let mut events = self.game.take_events();
        // The log's new entries ride along with the events, as everything in it is public.
        let logged = self.game.take_log();
        if !logged.is_empty() {
            events.push(rules::game::Event::Logged(logged));
        }
        for seat in &mut self.seats {
            if !events.is_empty() {
                tracing::debug!(seat = %seat.info.id, ?events, "sent events");
                seat.outbox.push_back(ServerMessage::Events(events.clone()));
            }
            // Only the latest state matters, so an older one is not kept.
            seat.outbox
                .retain(|message| !matches!(message, ServerMessage::State(_)));
            let viewer = Viewer {
                members: seat.info.members.clone(),
            };
            seat.outbox
                .push_back(ServerMessage::State(Box::new(self.game.view_for(&viewer))));
            if self.cheats_changed {
                seat.outbox
                    .retain(|message| !matches!(message, ServerMessage::Cheats(_)));
                seat.outbox.push_back(ServerMessage::Cheats(
                    self.journal.state(self.cheats, self.cheats_used),
                ));
            }
        }
        self.cheats_changed = false;
    }

    /// Begins the journal again from the game as it stands, if something changed it that
    /// the journal does not hold.
    fn sync(&mut self) {
        if std::mem::take(&mut self.rebase) {
            self.journal = Journal::new(&self.game);
            self.cheats_changed = true;
        }
    }

    /// Does a command for a seat, if it may, and writes it in the journal.
    fn recorded(&mut self, seat: SeatId, command: Command) -> Result<(), CommandError> {
        let actor = actor_of(&self.game, &command);
        let info = &self
            .seats
            .iter()
            .find(|each| each.info.id == seat)
            .ok_or(CommandError::NoSuchSeat)?
            .info;
        if !info.members.contains(&actor) {
            return Err(CommandError::NotYours(self.game.name_of(actor)));
        }
        self.run(actor, command)
    }

    /// Does a command for a character, writing it in the journal first and taking it out
    /// again if the game refused it.
    fn run(&mut self, actor: usize, command: Command) -> Result<(), CommandError> {
        // Turning a room over before it is put down changes nothing worth going back to,
        // but a later command depends on it, so it is kept without a point of its own.
        let mark = (!matches!(command, Command::Turn { .. })).then(|| {
            self.journal.leave(&self.game);
            Journal::mark(&self.game)
        });
        let (rng, mobs) = (self.rng.clone(), self.game.mobs());
        let result = apply(&mut self.game, &mut self.rng, actor, command.clone());
        if result.is_ok() {
            let after = self.game.progress();
            self.journal.push(
                Entry {
                    kind: Kind::Command { actor, command },
                    rng,
                    mobs,
                    mark,
                    after,
                },
                &self.game,
            );
            self.cheats_changed = true;
        }
        result
    }

    /// A cheat: turning them on or off, forcing a roll, or going about the journal.
    fn cheat(&mut self, seat: SeatId, cheat: Cheat) -> Result<(), CommandError> {
        let info = self
            .seats
            .iter()
            .find(|each| each.info.id == seat)
            .ok_or(CommandError::NoSuchSeat)?
            .info
            .clone();
        if let Cheat::Enable(on) = cheat {
            if on != self.cheats {
                self.cheats = on;
                self.cheats_used |= on;
                let text = if on {
                    "Cheats turned on"
                } else {
                    "Cheats turned off"
                };
                let (rng, mobs) = (self.rng.clone(), self.game.mobs());
                self.journal.leave(&self.game);
                self.game.note_cheat(text);
                let after = self.game.progress();
                self.journal.push(
                    Entry {
                        kind: Kind::Note(text.to_owned()),
                        rng,
                        mobs,
                        mark: None,
                        after,
                    },
                    &self.game,
                );
                self.cheats_changed = true;
                tracing::warn!(on, "the cheats were switched");
            }
            return Ok(());
        }
        if !self.cheats {
            return Err(CommandError::Refused("the cheats are off".to_owned()));
        }
        match cheat {
            Cheat::Enable(_) => {}
            Cheat::RollAs { totals } => {
                let roller = self
                    .game
                    .due_roller()
                    .or_else(|| self.game.card_owner())
                    .unwrap_or(self.game.active);
                if !info.members.contains(&roller) {
                    return Err(CommandError::NotYours(self.game.name_of(roller)));
                }
                if !self.game.roll_waits() {
                    return Err(CommandError::Refused("no roll is waiting".to_owned()));
                }
                self.run(roller, Command::Cheat(Cheat::RollAs { totals }))?;
            }
            Cheat::Undo => {
                let to = self
                    .journal
                    .previous()
                    .ok_or_else(|| CommandError::Refused("nothing to undo".to_owned()))?;
                self.go_to(to);
            }
            Cheat::Redo => {
                let to = self
                    .journal
                    .next()
                    .ok_or_else(|| CommandError::Refused("nothing to redo".to_owned()))?;
                self.go_to(to);
            }
            Cheat::Rewind { to } => {
                let to = self.journal.point_for(to).ok_or_else(|| {
                    CommandError::Refused("no such place on the timeline".to_owned())
                })?;
                self.go_to(to);
            }
        }
        Ok(())
    }

    /// Keeps the game in `store` from now on: whenever anything is done to it, what
    /// changed is written. Does nothing, with a warning, for a game that cannot be made
    /// again from how it was set up.
    pub fn keep_saves(&mut self, store: Box<dyn SaveStore>, stamp: SaveStamp) {
        self.keep(store, stamp, Some(0));
    }

    /// Keeps the game in `store` as [`Server::keep_saves`] does, for a game that was
    /// brought back from it: what is there is already as the game stands.
    pub fn resume_saves(&mut self, store: Box<dyn SaveStore>, stamp: SaveStamp) {
        self.keep(store, stamp, None);
    }

    fn keep(&mut self, store: Box<dyn SaveStore>, stamp: SaveStamp, from: Option<usize>) {
        if self.origin.is_none() {
            tracing::warn!("this game was arranged by hand, so it cannot be saved");
            return;
        }
        self.sync();
        self.saves = Some(Saver { store, stamp, from });
        self.persist();
    }

    /// Writes out what has changed since the game was last written, if it is being kept.
    fn persist(&mut self) {
        let from = self.journal.take_dirty();
        let Some(saver) = &mut self.saves else {
            return;
        };
        let Some(setup) = &self.origin else {
            return;
        };
        // The header holds the cheats and where play stands, so they count as a change.
        let header_only = self.cheats_changed.then(|| self.journal.len());
        saver.from = match (saver.from, from.or(header_only)) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        let Some(from) = saver.from else {
            return;
        };
        let header = SaveHeader {
            stamp: saver.stamp,
            setup: setup.clone(),
            entries: self.journal.len(),
            at: self.journal.at(),
            end: self.journal.end().clone(),
            snapshots: self
                .journal
                .snapshots()
                .iter()
                .map(|each| each.at)
                .collect(),
            rng: self.rng.get_seed(),
            mobs: self.game.mobs(),
            cheats: self.cheats,
            cheats_used: self.cheats_used,
        };
        match saver.store.write(
            &header,
            self.journal.entries(),
            self.journal.snapshots(),
            from,
        ) {
            Ok(()) => {
                saver.from = None;
                tracing::debug!(from, entries = header.entries, "game saved");
            }
            // Play goes on, and the next change tries again from the same place.
            Err(error) => tracing::warn!(%error, "the game could not be saved"),
        }
    }

    /// The game a save was made from, as it stood, with a seat to play it. `stamp` is what
    /// is running now: a save made with anything else is refused.
    pub fn restore(
        data: &GameData,
        stamp: SaveStamp,
        header: SaveHeader,
        entries: Vec<Entry>,
        snapshots: Vec<Snapshot>,
    ) -> Result<(Self, SeatId), SaveError> {
        if header.stamp.format != stamp.format {
            return Err(SaveError::Format);
        }
        if header.stamp.data != stamp.data {
            return Err(SaveError::DataChanged);
        }
        if entries.len() != header.entries || header.at > entries.len() {
            return Err(SaveError::Corrupt(format!(
                "it says {} moves but holds {}",
                header.entries,
                entries.len()
            )));
        }
        let marked: Vec<usize> = snapshots.iter().map(|each| each.at).collect();
        if marked != header.snapshots || marked.iter().any(|&at| at > entries.len()) {
            return Err(SaveError::Corrupt(
                "its snapshots are not the ones it says".to_owned(),
            ));
        }
        let setup = header.setup.clone();
        let (mut server, seat) = Self::new(
            data,
            &setup.chosen,
            setup.today,
            fastrand::Rng::with_seed(setup.seed),
        )
        .map_err(|error| SaveError::Setup(error.to_string()))?;
        if let Some(number) = setup.forced_haunt {
            server.force_haunt(number);
        }
        server.sync();
        let count = entries.len();
        let (journal, game) = Journal::restored(
            server.game.clone(),
            entries,
            snapshots,
            header.at,
            header.end.clone(),
            try_replay,
        )?;
        server.journal = journal;
        server.game = game;
        if header.at >= count {
            server.game.put_mobs(&header.mobs);
        }
        server.rng = fastrand::Rng::with_seed(header.rng);
        server.cheats = header.cheats;
        server.cheats_used = header.cheats_used;
        server.rebase = false;
        server.game.brought_back();
        tracing::info!(entries = count, "saved game restored");
        // The seat is told the log as it stands now, as after going back.
        let log = server.game.log.clone();
        for each in &mut server.seats {
            each.outbox
                .retain(|message| matches!(message, ServerMessage::Welcome { .. }));
            each.outbox
                .push_back(ServerMessage::Resumed { log: log.clone() });
        }
        server.cheats_changed = true;
        server.collect();
        Ok((server, seat))
    }

    /// Brings the game to a place in the journal, made again from the beginning, and tells
    /// every seat the whole of the log as it now stands.
    fn go_to(&mut self, point: usize) {
        self.journal.leave(&self.game);
        self.game = self.journal.rebuild(point, false, replay).0;
        self.journal.go(point, &self.game);
        let log = self.game.log.clone();
        let to = Journal::mark(&self.game).label;
        for seat in &mut self.seats {
            // What was on its way belongs to a present that is gone.
            seat.outbox.retain(|message| {
                matches!(
                    message,
                    ServerMessage::Welcome { .. } | ServerMessage::Rejected { .. }
                )
            });
            seat.outbox.push_back(ServerMessage::Rewound {
                log: log.clone(),
                to: to.clone(),
            });
        }
        tracing::warn!(point, %to, "play was taken back or forward");
        self.cheats_changed = true;
    }
}

/// The fields of a game that are hash sets or maps, which are lists of no set order.
#[cfg(any(test, feature = "inspect"))]
const UNORDERED: &[&str] = &[
    "used_fixtures",
    "spent",
    "escaped",
    "converted",
    "destroyed",
    "acted_this_turn",
    "done_actions",
    "done_rooms",
    "discoverers",
    "fixtures",
    "closed",
    "piles",
    "companions",
    "attempts",
];

/// Takes out what a replay does not keep exact: where each figure stands and drifts.
#[cfg(any(test, feature = "inspect"))]
fn strip(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            map.remove("mob");
            map.remove("hops");
            map.remove("reach");
            map.remove("figures");
            map.remove("known_rooms");
            // Sets and maps are written in the order a hash keeps them, which is another
            // for every game made again from text.
            for key in UNORDERED {
                if let Some(serde_json::Value::Array(items)) = map.get_mut(*key) {
                    items.sort_by_cached_key(serde_json::Value::to_string);
                }
            }
            // Everything the ledger holds is a set or a map.
            if let Some(serde_json::Value::Object(ledger)) = map.get_mut("ledger") {
                for items in ledger.values_mut() {
                    if let serde_json::Value::Array(items) = items {
                        items.sort_by_cached_key(serde_json::Value::to_string);
                    }
                }
            }
            map.values_mut().for_each(strip);
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(strip),
        _ => {}
    }
}

/// Where two values first differ, as a path.
#[cfg(any(test, feature = "inspect"))]
fn first_difference(a: &serde_json::Value, b: &serde_json::Value, path: String) -> String {
    use serde_json::Value;
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (key, value) in x {
                let at = format!("{path}.{key}");
                match y.get(key) {
                    Some(other) if other != value => return first_difference(value, other, at),
                    None => return at,
                    _ => {}
                }
            }
            y.keys()
                .find(|key| !x.contains_key(*key))
                .map_or(path.clone(), |key| format!("{path}.{key}"))
        }
        (Value::Array(x), Value::Array(y)) => {
            for (place, (left, right)) in x.iter().zip(y).enumerate() {
                if left != right {
                    return first_difference(left, right, format!("{path}[{place}]"));
                }
            }
            format!("{path} (length {} against {})", x.len(), y.len())
        }
        _ => format!("{path}: {a} against {b}"),
    }
}

/// Does an entry of the journal again.
fn replay(game: &mut Game, rng: &mut fastrand::Rng, kind: &Kind) {
    if let Err(error) = try_replay(game, rng, kind) {
        tracing::warn!(%error, "a command in the journal was refused on replay");
    }
}

/// Does an entry of the journal again, saying if the game would not have it.
fn try_replay(game: &mut Game, rng: &mut fastrand::Rng, kind: &Kind) -> Result<(), String> {
    // Time passes between entries, and what it comes to is written down; but the game also
    // takes notice of how things stand (who is where) on every step, with nothing to show.
    if !matches!(kind, Kind::Step) {
        game.step(&mut rng.clone());
    }
    match kind {
        Kind::Command { actor, command } => {
            apply(game, rng, *actor, command.clone()).map_err(|error| error.to_string())?;
        }
        Kind::Step => game.step(rng),
        Kind::Note(text) => game.note_cheat(text.clone()),
    }
    Ok(())
}

/// The character whose turn it is to do what a command does.
fn actor_of(game: &Game, command: &Command) -> usize {
    let asked = || game.asking().map(|ask| ask.chooser);
    match command {
        // An open card is its owner's, even on someone else's turn.
        Command::Pick(_) | Command::Answer(_) => game
            .who_picks()
            .or_else(|| game.card_owner())
            .unwrap_or(game.active),
        Command::Dismiss | Command::DeclineCard => game.card_owner().unwrap_or(game.active),
        // The dice of a fight wait for the player who rolls them.
        Command::AttackChoose { .. } if game.due_roller().is_some() => {
            game.due_roller().unwrap_or(game.active)
        }
        Command::PickHauntRoom { .. } | Command::AttackChoose { .. } => {
            asked().unwrap_or(game.active)
        }
        // A room put down where a question says is turned by whoever is asked.
        Command::Turn { .. } if game.asking().is_some_and(|ask| ask.placing.is_some()) => {
            asked().unwrap_or(game.active)
        }
        _ => game.active,
    }
}

/// Does what a command asks to a game, for `actor`: live, and again when the journal is
/// played over the beginning.
fn apply(
    game: &mut Game,
    rng: &mut fastrand::Rng,
    actor: usize,
    command: Command,
) -> Result<(), CommandError> {
    let refused = |error: rules::game::Refused| CommandError::Refused(error.to_string());
    match command {
        Command::MoveTo { area, pos } => game.move_to(area, pos, rng),
        Command::BeginReveal(opening) => game.begin_reveal(opening, rng),
        Command::PlaceDrawn => game.place_drawn(),
        Command::Turn {
            quarter_turns,
            hovered,
        } => game.turn(quarter_turns, hovered),
        Command::Pick(pick) => game.pick_by(actor, pick, rng),
        Command::Answer(answer) => game.answer(answer, rng),
        Command::Dismiss => game.dismiss(rng),
        Command::EndTurn => game.end_turn(rng),
        Command::UseItem { serial } => game.use_item(serial, rng),
        Command::DropItem { serial } => game.drop_item(serial).map_err(refused)?,
        Command::GiveItem { serial, to } => game.give_item(serial, to).map_err(refused)?,
        Command::PickUp { place } => game.pick_up(&[place]).map_err(refused)?,
        Command::UseFixture { id } => game.use_fixture(id, rng),
        Command::BeginAttack => game.begin_attack(),
        Command::AttackChoose { place } => game.attack_choose(place, rng),
        Command::CancelAttack => game.cancel_attack(),
        Command::FreeOther { victim, condition } => game.free_other(victim, condition, rng),
        Command::TakeLink { place } => game.take_link(place, rng),
        Command::DeclineCard => game.decline_card(rng),
        Command::PlaceBasementStairs => game.place_basement_stairs(rng),
        Command::RevealTraitor => game
            .reveal_traitor(actor)
            .map_err(|error| CommandError::Refused(error.to_string()))?,
        Command::ExchangeTokens { with } => game
            .exchange_tokens(with, rng)
            .map_err(|error| CommandError::Refused(error.to_string()))?,
        Command::HauntAction { id } => game.do_haunt_action(&id, rng),
        Command::PickHauntRoom { area, pos } => game.pick_haunt_room(area, pos, rng),
        Command::Cheat(Cheat::RollAs { totals }) => {
            game.roll_forced(&totals, rng);
        }
        // The other cheats are done by the server before a command gets here.
        Command::Cheat(_) => {}
    }
    Ok(())
}

/// For tests and tools that need the whole game, which no client ever may have.
#[cfg(any(test, feature = "inspect"))]
impl Server {
    /// Plays the journal over the game's beginning and says how it differs from the game
    /// as it is, by what the rules go by (everyone's exact place left out). The number of
    /// entries when it comes out the same.
    pub fn verify_journal(&mut self) -> Result<usize, String> {
        if self.rebase {
            return Ok(0);
        }
        let (game, differed) = self.journal.rebuild(self.journal.len(), true, replay);
        if !differed.is_empty() {
            return Err(format!("replay differed after entries {differed:?}"));
        }
        let everyone = Viewer {
            members: (0..self.game.party.len()).collect(),
        };
        let json = |game: &Game| {
            let mut value = serde_json::to_value(game.view_for(&everyone)).unwrap_or_default();
            strip(&mut value);
            value
        };
        let (live, again) = (json(&self.game), json(&game));
        if live != again {
            let at = first_difference(&live, &again, String::new());
            return Err(format!(
                "the replayed game differs from the live one at {at}"
            ));
        }
        // Starting from a copy part of the way along must come to the same game.
        let (quick, _) = self.journal.rebuild(self.journal.len(), false, replay);
        let quick = json(&quick);
        if quick != again {
            let at = first_difference(&again, &quick, String::new());
            return Err(format!(
                "replaying from a snapshot differs from replaying from the beginning at {at}"
            ));
        }
        Ok(self.journal.len())
    }

    /// What the journal holds so far, copied.
    pub fn journal_entries(&self) -> Vec<Entry> {
        self.journal.entries().to_vec()
    }

    /// Plays the journal over the game's beginning, calling `each` with how many entries
    /// are done and the game, once for the beginning and again after every entry. For the
    /// experiments that measure what a save costs.
    pub fn replay_each(&self, mut each: impl FnMut(usize, &Game)) {
        let mut game = self.journal.base().clone();
        each(0, &game);
        for (place, entry) in self.journal.entries().iter().enumerate() {
            game.put_mobs(&entry.mobs);
            let mut rng = entry.rng.clone();
            replay(&mut game, &mut rng, &entry.kind);
            drop(game.take_events());
            drop(game.take_log());
            each(place + 1, &game);
        }
    }

    /// Writes the journal out as a save would be, reads it back, plays it over the game's
    /// beginning and says how the result differs from the game as it is. The number of
    /// entries when it comes out the same.
    pub fn verify_save(&mut self) -> Result<usize, String> {
        if self.rebase {
            return Ok(0);
        }
        let text = serde_json::to_string(self.journal.entries()).map_err(|e| e.to_string())?;
        let entries: Vec<Entry> = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let text = serde_json::to_string(self.journal.snapshots()).map_err(|e| e.to_string())?;
        let snapshots: Vec<Snapshot> = serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let count = entries.len();
        let (_, mut game) = Journal::restored(
            self.journal.base().clone(),
            entries,
            snapshots,
            self.journal.at(),
            self.journal.end().clone(),
            try_replay,
        )
        .map_err(|error| error.to_string())?;
        if self.journal.at() >= count {
            game.put_mobs(&self.game.mobs());
        }
        let everyone = Viewer {
            members: (0..self.game.party.len()).collect(),
        };
        let json = |game: &Game| {
            let mut value = serde_json::to_value(game.view_for(&everyone)).unwrap_or_default();
            strip(&mut value);
            value
        };
        let (live, again) = (json(&self.game), json(&game));
        if live != again {
            let at = first_difference(&live, &again, String::new());
            return Err(format!("the saved game differs from the live one at {at}"));
        }
        Ok(count)
    }

    pub fn game(&self) -> &Game {
        &self.game
    }

    pub fn rng_mut(&mut self) -> &mut fastrand::Rng {
        &mut self.rng
    }
}

#[cfg(any(test, feature = "tamper"))]
impl Server {
    pub fn game_mut(&mut self) -> &mut Game {
        self.rebase = true;
        self.origin = None;
        &mut self.game
    }

    /// The game and the dice it uses, for a scenario to arrange what no player could.
    pub fn director(&mut self) -> (&mut Game, &mut fastrand::Rng) {
        self.rebase = true;
        self.origin = None;
        (&mut self.game, &mut self.rng)
    }
}

#[cfg(test)]
mod tests {
    use protocol::Connection;

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn server() -> Result<(Server, SeatId), Box<dyn std::error::Error>> {
        let data: GameData = include_str!("../../../data.toml").parse()?;
        Ok(Server::new(
            &data,
            &[0, 1, 2],
            100,
            fastrand::Rng::with_seed(7),
        )?)
    }

    #[test]
    fn the_one_seat_is_welcomed_with_a_default_name_and_everyone() -> TestResult {
        let (mut server, seat) = server()?;
        let messages = server.poll(seat);
        let Some(ServerMessage::Welcome { you, seats }) = messages.first() else {
            return Err(format!("no welcome in {messages:?}").into());
        };
        assert_eq!(*you, seat);
        assert_eq!(seats.len(), 1);
        assert_eq!(seats[0].name, DEFAULT_SEAT_NAME);
        assert_eq!(seats[0].members, vec![0, 1, 2]);
        Ok(())
    }

    #[test]
    fn a_seat_cannot_act_for_a_character_it_does_not_play() -> TestResult {
        let (mut server, seat) = server()?;
        server.poll(seat);
        // Hand the first two characters to someone else.
        server.seats[0].info.members = vec![2];
        let active = server.game().active;
        assert_ne!(active, 2);
        let result = server.handle(seat, Command::EndTurn);
        assert!(
            matches!(result, Err(CommandError::NotYours(_))),
            "{result:?}"
        );
        assert_eq!(server.game().active, active);
        let told = server.poll(seat);
        assert!(
            told.iter()
                .any(|message| matches!(message, ServerMessage::Rejected { .. })),
            "{told:?}"
        );
        Ok(())
    }

    #[test]
    fn a_roll_card_for_a_hero_is_rolled_and_put_away_by_the_heros_seat() -> TestResult {
        let (mut server, _) = server()?;
        let seats = server.deal_seats(&[vec![0], vec![1, 2]]);
        let (turn, hero) = (seats[0], seats[1]);
        {
            let (game, rng) = server.director();
            game.active = 0;
            game.roll_card(rules::game::RollCard::new(
                "test",
                1,
                "Their roll",
                rules::game::RollDice::Fixed(2),
            ));
            game.advance(rng);
        }
        assert_eq!(server.game().card_owner(), Some(1));
        // It is the turn of the first seat, which cannot touch the card.
        let refused = server.handle(turn, Command::Answer(cards::Answer::Roll));
        assert!(
            matches!(refused, Err(CommandError::NotYours(_))),
            "{refused:?}"
        );
        server.handle(hero, Command::Answer(cards::Answer::Roll))?;
        let refused = server.handle(turn, Command::Dismiss);
        assert!(
            matches!(refused, Err(CommandError::NotYours(_))),
            "{refused:?}"
        );
        assert!(server.game().card.is_some());
        server.handle(hero, Command::Dismiss)?;
        assert!(server.game().card.is_none());
        Ok(())
    }

    #[test]
    fn a_stranger_is_refused() -> TestResult {
        let (mut server, _) = server()?;
        let stranger = SeatId::random(&mut fastrand::Rng::with_seed(1));
        assert!(matches!(
            server.handle(stranger, Command::EndTurn),
            Err(CommandError::NoSuchSeat)
        ));
        Ok(())
    }

    #[test]
    fn the_seat_is_sent_the_new_entries_of_the_log_with_the_events() -> TestResult {
        let (mut server, seat) = server()?;
        server.poll(seat);
        server.handle(seat, Command::EndTurn)?;
        let told = server.poll(seat);
        let logged: Vec<&rules::game::LogEntry> = told
            .iter()
            .filter_map(|message| match message {
                ServerMessage::Events(events) => Some(events),
                _ => None,
            })
            .flatten()
            .filter_map(|event| match event {
                rules::game::Event::Logged(entries) => Some(entries),
                _ => None,
            })
            .flatten()
            .collect();
        assert!(
            logged
                .iter()
                .any(|entry| matches!(entry.kind, rules::game::LogKind::TurnStarted { .. })),
            "{logged:?}"
        );
        Ok(())
    }

    #[test]
    fn ending_a_turn_tells_the_seat_whose_turn_it_is_now() -> TestResult {
        let (mut server, seat) = server()?;
        server.poll(seat);
        let before = server.game().active;
        server.handle(seat, Command::EndTurn)?;
        assert_ne!(server.game().active, before);
        let told = server.poll(seat);
        assert!(
            told.iter().any(|message| matches!(
                message,
                ServerMessage::Events(events)
                    if events.iter().any(|event| matches!(event, rules::game::Event::TurnStarted(_)))
            )),
            "{told:?}"
        );
        Ok(())
    }

    #[test]
    fn every_command_and_message_survives_json() -> TestResult {
        let (server, seat) = server()?;
        let mut connection = LocalHost::new(server).connect(seat);
        // A debug build checks every message on its way through.
        connection.send(Command::EndTurn);
        assert!(!connection.poll().is_empty());
        let command = Command::Pick(rules::game::Pick::Room(
            data::Area::Basement,
            house::Pos::ORIGIN,
        ));
        let text = serde_json::to_string(&command)?;
        assert_eq!(serde_json::from_str::<Command>(&text)?, command);
        Ok(())
    }

    /// The latest state a seat was sent, made into a game.
    fn seen_by(server: &mut Server, seat: SeatId, data: &GameData) -> Option<Game> {
        let view = server
            .poll(seat)
            .into_iter()
            .filter_map(|message| match message {
                ServerMessage::State(view) => Some(*view),
                _ => None,
            })
            .next_back()?;
        Some(Game::from_view(&std::sync::Arc::new(data.clone()), view))
    }

    #[test]
    fn each_seat_is_told_its_own_game_and_only_its_own_refusals() -> TestResult {
        let data: GameData = include_str!("../../../data.toml").parse()?;
        let (mut server, _) = Server::new(&data, &[0, 1, 2], 100, fastrand::Rng::with_seed(7))?;
        let seats = server.deal_seats(&[vec![0, 1], vec![2]]);
        assert_eq!(seats.len(), 2);
        let infos = server.seats();
        assert_eq!(infos[0].name, "Player 1");
        assert_eq!(infos[1].name, "Player 2");
        assert_ne!(infos[0].id, infos[1].id);
        server.poll(seats[0]);
        server.poll(seats[1]);

        // A haunt that deals hidden tokens: each seat has only its own.
        let mut rng = fastrand::Rng::with_seed(2);
        server
            .game_mut()
            .begin_haunt(43, 0, "bite", "entrance_hall", &mut rng);
        server.tick(0.0);
        let first = seen_by(&mut server, seats[0], &data).ok_or("no state")?;
        let second = seen_by(&mut server, seats[1], &data).ok_or("no state")?;
        assert!(!first.tokens_held(0).is_empty() && first.tokens_held(2).is_empty());
        assert!(second.tokens_held(0).is_empty() && !second.tokens_held(2).is_empty());

        // Only the seat that plays whoever's turn it is may end it, and only a seat that
        // asks wrongly is told no.
        let owner = |server: &Server| {
            if server.game().active == 2 {
                seats[1]
            } else {
                seats[0]
            }
        };
        let stranger = |server: &Server| {
            if server.game().active == 2 {
                seats[0]
            } else {
                seats[1]
            }
        };
        let (wrong, bystander) = (stranger(&server), owner(&server));
        server.poll(wrong);
        server.poll(bystander);
        assert!(matches!(
            server.handle(wrong, Command::EndTurn),
            Err(CommandError::NotYours(_))
        ));
        let rejected = |messages: &[ServerMessage]| {
            messages
                .iter()
                .any(|message| matches!(message, ServerMessage::Rejected { .. }))
        };
        assert!(rejected(&server.poll(wrong)));
        assert!(!rejected(&server.poll(bystander)));
        // The one whose turn it is may ask.
        let right = owner(&server);
        server.handle(right, Command::EndTurn)?;
        Ok(())
    }

    fn refused(result: Result<(), CommandError>) -> bool {
        matches!(result, Err(CommandError::Refused(_)))
    }

    #[test]
    fn the_cheats_are_off_until_they_are_turned_on_and_refused_meanwhile() -> TestResult {
        let (mut server, seat) = server()?;
        server.poll(seat);
        for cheat in [
            Cheat::Undo,
            Cheat::Redo,
            Cheat::Rewind { to: 0 },
            Cheat::RollAs { totals: vec![3] },
        ] {
            assert!(refused(server.handle(seat, Command::Cheat(cheat))));
        }
        // Play is written down from the first turn, cheats or not, and what came before is
        // there to go back to once they are turned on.
        server.handle(seat, Command::EndTurn)?;
        server.handle(seat, Command::Cheat(Cheat::Enable(true)))?;
        let told = server.poll(seat);
        assert!(told.iter().any(
            |message| matches!(message, ServerMessage::Cheats(state) if state.enabled && state.past.len() == 1)
        ));
        assert!(server.game().log.iter().any(
            |entry| matches!(&entry.kind, rules::game::LogKind::Cheat(text) if text.contains("on"))
        ));
        Ok(())
    }

    #[test]
    fn the_game_remembers_that_the_cheats_were_ever_on() -> TestResult {
        fn last(told: Vec<ServerMessage>) -> Option<(bool, bool)> {
            told.into_iter()
                .filter_map(|message| match message {
                    ServerMessage::Cheats(state) => Some((state.enabled, state.ever_enabled)),
                    _ => None,
                })
                .next_back()
        }
        let (mut server, seat) = server()?;
        server.handle(seat, Command::EndTurn)?;
        server.handle(seat, Command::Cheat(Cheat::Enable(true)))?;
        assert_eq!(last(server.poll(seat)), Some((true, true)));
        server.handle(seat, Command::EndTurn)?;
        server.handle(seat, Command::Cheat(Cheat::Rewind { to: 0 }))?;
        server.handle(seat, Command::Cheat(Cheat::Enable(false)))?;
        assert_eq!(last(server.poll(seat)), Some((false, true)));
        server.handle(seat, Command::Cheat(Cheat::Enable(true)))?;
        server.handle(seat, Command::Cheat(Cheat::Enable(false)))?;
        assert_eq!(last(server.poll(seat)), Some((false, true)));
        Ok(())
    }

    #[test]
    fn play_can_be_taken_back_and_forward() -> TestResult {
        let (mut server, seat) = server()?;
        server.handle(seat, Command::Cheat(Cheat::Enable(true)))?;
        let first = server.game().active;
        server.handle(seat, Command::EndTurn)?;
        let second = server.game().active;
        server.handle(seat, Command::EndTurn)?;
        let third = server.game().active;
        assert_ne!(first, second);
        server.poll(seat);
        let before = server.game().log.len();

        server.handle(seat, Command::Cheat(Cheat::Undo))?;
        assert_eq!(server.game().active, second);
        let told = server.poll(seat);
        let rewound = told.iter().find_map(|message| match message {
            ServerMessage::Rewound { log, .. } => Some(log),
            _ => None,
        });
        // Every seat is given the log as it was, without what happened after.
        let log = rewound.ok_or("no rewound message")?;
        assert_eq!(log.len(), server.game().log.len());
        assert!(log.len() < before);
        assert!(!told.iter().any(|message| matches!(
            message,
            ServerMessage::Events(events) if events.iter().any(|event| matches!(event, rules::game::Event::TurnStarted(_)))
        )));
        let state = server.journal.state(true, true);
        assert_eq!((state.past.len(), state.future.len()), (1, 1));

        server.handle(seat, Command::Cheat(Cheat::Redo))?;
        assert_eq!(server.game().active, third);
        // A new move cannot be followed by a redo.
        server.handle(seat, Command::Cheat(Cheat::Undo))?;
        server.handle(seat, Command::Cheat(Cheat::Undo))?;
        assert_eq!(server.game().active, first);
        server.handle(seat, Command::EndTurn)?;
        assert!(refused(server.handle(seat, Command::Cheat(Cheat::Redo))));
        Ok(())
    }

    #[test]
    fn a_place_on_the_timeline_can_be_gone_to_whether_before_now_or_after() -> TestResult {
        let (mut server, seat) = server()?;
        server.handle(seat, Command::Cheat(Cheat::Enable(true)))?;
        let mut order = vec![server.game().active];
        for _ in 0..4 {
            server.handle(seat, Command::EndTurn)?;
            order.push(server.game().active);
        }
        // Four places were kept, before each of the first four turns ended.
        assert_eq!(server.journal.state(true, true).past.len(), 4);
        server.handle(seat, Command::Cheat(Cheat::Rewind { to: 1 }))?;
        assert_eq!(server.game().active, order[1]);
        assert_eq!(server.journal.state(true, true).future.len(), 3);
        // Forward again, to the one after the next.
        let places = server.journal.state(true, true).past.len();
        server.handle(seat, Command::Cheat(Cheat::Rewind { to: places + 1 }))?;
        assert_eq!(server.game().active, order[3]);
        server
            .handle(seat, Command::Cheat(Cheat::Rewind { to: 99 }))
            .ok();
        assert_eq!(server.game().active, order[3]);
        Ok(())
    }

    #[test]
    fn a_roll_can_be_forced_to_a_total_and_is_written_in_the_log() -> TestResult {
        let (mut server, seat) = server()?;
        server.handle(seat, Command::Cheat(Cheat::Enable(true)))?;
        {
            let (game, rng) = server.director();
            game.roll_card(rules::game::RollCard::new(
                "test",
                game.active,
                "A roll",
                rules::game::RollDice::Fixed(4),
            ));
            game.advance(rng);
        }
        server.handle(seat, Command::Cheat(Cheat::RollAs { totals: vec![8] }))?;
        let rolled = server
            .game()
            .card
            .as_ref()
            .and_then(|card| card.resolution.rolled())
            .map(|rolled| cards::dice::total(&rolled.faces));
        assert_eq!(rolled, Some(8));
        assert!(server.game().log.iter().any(|entry| matches!(
            &entry.kind,
            rules::game::LogKind::Cheat(text) if text.contains("forced to 8")
        )));
        // With nothing waiting, there is nothing to force.
        server.handle(seat, Command::Dismiss)?;
        assert!(refused(server.handle(
            seat,
            Command::Cheat(Cheat::RollAs { totals: vec![1] })
        )));
        Ok(())
    }

    #[test]
    fn going_back_far_comes_to_the_same_game_with_or_without_the_copies_kept_on_the_way()
    -> TestResult {
        let (mut server, seat) = server()?;
        let mut order = Vec::new();
        for _ in 0..150 {
            order.push(server.game().active);
            server.handle(seat, Command::EndTurn)?;
            server.tick(0.0);
        }
        assert!(server.verify_journal()? >= 150);
        server.handle(seat, Command::Cheat(Cheat::Enable(true)))?;
        // Back to before the hundredth turn ended, and the twentieth, and forward again.
        // (A place after the present is counted from the present: one past it is the next.)
        for (to, place) in [(99, 99), (19, 19), (119, 120)] {
            server.handle(seat, Command::Cheat(Cheat::Rewind { to }))?;
            assert_eq!(server.game().active, order[place], "at {place}");
        }
        server.handle(seat, Command::Cheat(Cheat::Redo))?;
        assert!(server.game().is_over() || server.game().active == order[121]);
        // Going back does not hold up the others: time goes on and play can branch.
        server.handle(seat, Command::Cheat(Cheat::Rewind { to: 5 }))?;
        server.tick(1.0);
        server.handle(seat, Command::EndTurn)?;
        assert!(refused(server.handle(seat, Command::Cheat(Cheat::Redo))));
        assert!(server.verify_journal()? > 0);
        Ok(())
    }

    const DATA: &str = include_str!("../../../data.toml");

    fn saved_server()
    -> Result<(Server, SeatId, save::MemorySaves, SaveStamp), Box<dyn std::error::Error>> {
        let (mut server, seat) = server()?;
        let saves = save::MemorySaves::new();
        let stamp = SaveStamp::of_data(DATA);
        server.keep_saves(Box::new(saves.clone()), stamp);
        Ok((server, seat, saves, stamp))
    }

    /// What every seat of a game would be shown, with figures' places left out.
    fn shown(server: &Server) -> serde_json::Value {
        let everyone = Viewer {
            members: (0..server.game.party.len()).collect(),
        };
        let mut value = serde_json::to_value(server.game.view_for(&everyone)).unwrap_or_default();
        strip(&mut value);
        value
    }

    fn restored(
        saves: &save::MemorySaves,
        stamp: SaveStamp,
    ) -> Result<(Server, SeatId), Box<dyn std::error::Error>> {
        let data: GameData = DATA.parse()?;
        let kept = saves.clone().load()?.ok_or("nothing was saved")?;
        // What is kept must be able to cross a wire or a storage as text.
        let header: SaveHeader = serde_json::from_str(&serde_json::to_string(&kept.header)?)?;
        let entries: Vec<Entry> = serde_json::from_str(&serde_json::to_string(&kept.entries)?)?;
        let snapshots: Vec<Snapshot> =
            serde_json::from_str(&serde_json::to_string(&kept.snapshots)?)?;
        Ok(Server::restore(&data, stamp, header, entries, snapshots)?)
    }

    #[test]
    fn a_game_is_saved_as_it_goes_and_comes_back_the_same() -> TestResult {
        let (mut server, seat, saves, stamp) = saved_server()?;
        // Saved before anything is done to it.
        assert!(saves.look(|kept| kept.header.is_some()));
        for _ in 0..150 {
            server.handle(seat, Command::EndTurn)?;
            server.tick(0.0);
        }
        let (mut again, again_seat) = restored(&saves, stamp)?;
        assert_eq!(shown(&server), shown(&again));
        assert_eq!(again.game().log.len(), server.game().log.len());
        // The dice go on as they would have: the same moves come to the same.
        server.handle(seat, Command::EndTurn)?;
        again.handle(again_seat, Command::EndTurn)?;
        assert_eq!(shown(&server), shown(&again));
        Ok(())
    }

    #[test]
    fn only_what_changed_is_written() -> TestResult {
        let (mut server, seat, saves, _) = saved_server()?;
        for _ in 0..3 {
            server.handle(seat, Command::EndTurn)?;
        }
        server.tick(0.0);
        let writes = saves.look(|kept| kept.writes.clone());
        // The first write is of everything; the rest begin at the entry they added.
        assert_eq!(writes, vec![0, 0, 1, 2]);
        server.tick(0.0);
        assert_eq!(saves.look(|kept| kept.writes.len()), writes.len());
        Ok(())
    }

    #[test]
    fn going_back_is_saved_and_can_be_gone_forward_from_after_coming_back() -> TestResult {
        let (mut server, seat, saves, stamp) = saved_server()?;
        server.handle(seat, Command::Cheat(Cheat::Enable(true)))?;
        for _ in 0..4 {
            server.handle(seat, Command::EndTurn)?;
        }
        server.handle(seat, Command::Cheat(Cheat::Undo))?;
        server.handle(seat, Command::Cheat(Cheat::Undo))?;
        let (mut again, again_seat) = restored(&saves, stamp)?;
        assert_eq!(shown(&server), shown(&again));
        assert_eq!(server.journal.state(true, true).future.len(), 2);
        assert_eq!(again.journal.state(true, true).future.len(), 2);
        server.handle(seat, Command::Cheat(Cheat::Redo))?;
        again.handle(again_seat, Command::Cheat(Cheat::Redo))?;
        assert_eq!(shown(&server), shown(&again));
        // A move after going back cuts the future off, in the save too.
        server.handle(seat, Command::Cheat(Cheat::Undo))?;
        server.handle(seat, Command::EndTurn)?;
        let (third, _) = restored(&saves, stamp)?;
        assert_eq!(shown(&server), shown(&third));
        assert!(third.journal.state(true, true).future.is_empty());
        Ok(())
    }

    #[test]
    fn a_save_holds_a_snapshot_every_few_turns_and_loads_from_the_newest() -> TestResult {
        let (mut server, seat, saves, stamp) = saved_server()?;
        for _ in 0..60 {
            server.handle(seat, Command::EndTurn)?;
            server.tick(0.0);
        }
        let ats = saves.look(|kept| {
            kept.snapshots
                .iter()
                .map(|each| each.at)
                .collect::<Vec<_>>()
        });
        assert!(ats.len() >= 10, "{ats:?}");
        assert!(ats.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(
            saves.look(|kept| kept.header.as_ref().map(|h| h.snapshots.clone())),
            Some(ats)
        );
        let (mut again, again_seat) = restored(&saves, stamp)?;
        assert_eq!(shown(&server), shown(&again));
        // Both go on the same way from the snapshot.
        for _ in 0..8 {
            server.handle(seat, Command::EndTurn)?;
            again.handle(again_seat, Command::EndTurn)?;
        }
        assert_eq!(shown(&server), shown(&again));
        assert!(again.verify_journal()? >= 68);
        assert!(again.verify_save()? >= 68);

        // Taking play back to before most of the snapshots, and moving on, drops the later ones.
        server.handle(seat, Command::Cheat(Cheat::Enable(true)))?;
        server.handle(seat, Command::Cheat(Cheat::Rewind { to: 20 }))?;
        let (back, _) = restored(&saves, stamp)?;
        assert_eq!(shown(&server), shown(&back));
        server.handle(seat, Command::EndTurn)?;
        let (moved, _) = restored(&saves, stamp)?;
        assert_eq!(shown(&server), shown(&moved));
        let kept = saves.look(|kept| kept.snapshots.iter().map(|each| each.at).max());
        assert!(kept.is_some_and(|at| at <= server.journal.len()));
        assert!(server.journal.len() < 40);
        Ok(())
    }

    #[test]
    fn a_game_that_was_set_up_by_hand_is_not_saved() -> TestResult {
        let (mut server, _) = server()?;
        server.director();
        let saves = save::MemorySaves::new();
        server.keep_saves(Box::new(saves.clone()), SaveStamp::of_data(DATA));
        assert!(saves.look(|kept| kept.header.is_none()));
        Ok(())
    }

    fn refusal(result: Result<(Server, SeatId), Box<dyn std::error::Error>>) -> String {
        match result {
            Ok(_) => "restored".to_owned(),
            Err(error) => error.to_string(),
        }
    }

    #[test]
    fn a_save_from_other_data_or_that_plays_out_differently_is_refused() -> TestResult {
        let (mut server, seat, saves, stamp) = saved_server()?;
        for _ in 0..3 {
            server.handle(seat, Command::EndTurn)?;
        }
        let other = SaveStamp::of_data("something else");
        assert_ne!(other.data, stamp.data);
        assert!(refusal(restored(&saves, other)).contains("changed"));

        let older = SaveStamp {
            format: stamp.format + 1,
            ..stamp
        };
        assert!(refusal(restored(&saves, older)).contains("format"));

        // An entry that no longer comes to what it did.
        let kept = saves.clone().load()?.ok_or("nothing was saved")?;
        let (header, mut entries) = (kept.header, kept.entries);
        entries[1].after = entries[0].after.clone();
        let data: GameData = DATA.parse()?;
        let result = Server::restore(&data, stamp, header.clone(), entries, Vec::new());
        assert!(matches!(result, Err(SaveError::Diverged { entry: 1, .. })));

        // A save that lost its end.
        let mut entries = saves.clone().load()?.ok_or("nothing was saved")?.entries;
        entries.pop();
        let result = Server::restore(&data, stamp, header, entries, Vec::new());
        assert!(matches!(result, Err(SaveError::Corrupt(_))));
        Ok(())
    }

    #[test]
    fn a_forced_haunt_is_made_again() -> TestResult {
        let (mut server, _) = server()?;
        server.force_haunt(3);
        let saves = save::MemorySaves::new();
        let stamp = SaveStamp::of_data(DATA);
        server.keep_saves(Box::new(saves.clone()), stamp);
        let (again, _) = restored(&saves, stamp)?;
        assert!(again.game().haunt_started());
        assert_eq!(shown(&server), shown(&again));
        Ok(())
    }

    #[test]
    fn entries_pack_into_text_and_back() -> TestResult {
        let (mut server, seat, saves, _) = saved_server()?;
        for _ in 0..40 {
            server.handle(seat, Command::EndTurn)?;
        }
        let entries = saves.look(|kept| kept.entries.clone());
        let text = save::pack(&entries)?;
        let plain = serde_json::to_string(&entries)?;
        assert!(
            text.chars().count() * 4 < plain.len(),
            "{} of {}",
            text.len(),
            plain.len()
        );
        let back = save::unpack(&text)?;
        assert_eq!(serde_json::to_string(&back)?, plain);
        assert!(matches!(
            save::unpack("not packed \u{2603}"),
            Err(SaveError::Corrupt(_))
        ));
        Ok(())
    }
}
