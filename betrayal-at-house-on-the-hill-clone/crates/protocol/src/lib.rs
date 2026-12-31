//! What a client and the server say to each other. Nothing here does anything: the types
//! are all `Serialize` and `Deserialize`, so that putting a network between the two later
//! changes how messages travel and nothing about what they are.
//!
//! The value types the rules already have (`Pick`, `Answer`, `Opening`, places) are used
//! as they are; no rule state crosses this boundary.

use cards::Answer;
use data::Area;
use house::Pos;
use rules::game::{Opening, Pick};
use serde::{Deserialize, Serialize};

/// The name a seat gets until its player picks one.
pub const DEFAULT_SEAT_NAME: &str = "Player 1";

/// Who a seat is, for good: it does not change with the name or the characters held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct SeatId(pub uuid::Uuid);

impl SeatId {
    /// A new random id; `rng` is only used to make it, so a seed gives the same ids.
    pub fn random(rng: &mut fastrand::Rng) -> Self {
        let mut bytes = [0u8; 16];
        for byte in &mut bytes {
            *byte = rng.u8(..);
        }
        Self(uuid::Builder::from_random_bytes(bytes).into_uuid())
    }
}

/// The first eight hex digits, enough to tell seats apart in a log.
impl std::fmt::Display for SeatId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (start, ..) = self.0.as_fields();
        write!(f, "{start:08x}")
    }
}

/// A player's place at the table, and whom they control.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatInfo {
    pub id: SeatId,
    /// What the other players call them. Not a key: two seats may share one.
    pub name: String,
    /// The characters they play, as places in the party.
    pub members: Vec<usize>,
}

/// Something a player asks of the game. Whether it is allowed, and who is asking, is for
/// the server to say.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum Command {
    /// Walk the active character to a room.
    MoveTo {
        area: Area,
        pos: Pos,
    },
    /// Start discovering a room at an empty position.
    BeginReveal(Opening),
    /// Put the room just drawn down.
    PlaceDrawn,
    /// Turn the room being placed; `hovered` is the room under the pointer, for a fall.
    Turn {
        quarter_turns: u8,
        hovered: Option<(Area, Pos)>,
    },
    /// Pick a place on the map for what the open card is waiting for.
    Pick(Pick),
    /// Answer the open card.
    Answer(Answer),
    /// Put the open card away.
    Dismiss,
    EndTurn,
    UseItem {
        serial: u32,
    },
    DropItem {
        serial: u32,
    },
    GiveItem {
        serial: u32,
        to: usize,
    },
    PickUp {
        place: usize,
    },
    UseFixture {
        id: u32,
    },
    BeginAttack,
    /// An answer to the attack prompt, by its place in the list.
    AttackChoose {
        place: usize,
    },
    CancelAttack,
    FreeOther {
        victim: usize,
        condition: u32,
    },
    TakeLink {
        place: usize,
    },
    DeclineCard,
    PlaceBasementStairs,
    RevealTraitor,
    ExchangeTokens {
        with: usize,
    },
    HauntAction {
        id: String,
    },
    /// A room picked for a question the haunt asks.
    PickHauntRoom {
        area: Area,
        pos: Pos,
    },
    /// The debug cheats: refused unless they are turned on, which `Cheat::Enable` does.
    Cheat(Cheat),
}

/// In a cheat's totals, a place left to the dice.
pub const UNFORCED: u32 = u32::MAX;

/// What the debug cheats let a player do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cheat {
    /// Turns the cheats on or off.
    Enable(bool),
    /// Rolls the dice that wait so that they come to these totals: the first is the number
    /// shown by the dice (the attacker's, in a fight), the second the defender's;
    /// `u32::MAX` leaves one to the dice.
    RollAs { totals: Vec<u32> },
    /// Takes play back to the last point on the timeline.
    Undo,
    /// Goes forward again, if play was taken back.
    Redo,
    /// Goes to a point on the timeline: the places count from the oldest, those taken back
    /// from coming after the ones before now.
    Rewind { to: usize },
}

/// One point play can be taken back, or forward, to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mark {
    /// How many entries the event log had at that point.
    pub log_len: usize,
    /// The turn it was in, counting from 1.
    pub turn: u32,
    /// What was about to happen, as anyone at the table may be told.
    pub label: String,
}

/// Whether the cheats are on, and where play can be taken back to.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheatState {
    pub enabled: bool,
    /// The cheats have been on at some point in this game, even if they are off now.
    pub ever_enabled: bool,
    /// Points before now, oldest first.
    pub past: Vec<Mark>,
    /// Points play was taken back from, the next to go forward to first.
    pub future: Vec<Mark>,
}

/// What the server tells a client.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ServerMessage {
    /// Sent once on connecting: who you are, and everyone at the table.
    Welcome { you: SeatId, seats: Vec<SeatInfo> },
    /// The game as this seat may see it, now. Only the latest matters.
    State(Box<rules::game::GameView>),
    /// What happened in the game, in order.
    Events(Vec<rules::game::Event>),
    /// A command was refused, and why.
    Rejected { reason: String },
    /// The cheats were turned on or off, or the timeline changed.
    Cheats(CheatState),
    /// Play was taken back or forward: this is the whole event log as it now stands.
    Rewound {
        log: Vec<rules::game::LogEntry>,
        /// Where play now stands, in words.
        to: String,
    },
    /// The game was brought back from a save: this is the whole event log as it stands.
    Resumed { log: Vec<rules::game::LogEntry> },
}

/// A client's way to a server. Sending never fails on the spot: whatever the server makes of
/// a command, it says in a message.
pub trait Connection {
    /// Asks the server for something.
    fn send(&mut self, command: Command);

    /// What the server has said since the last call.
    fn poll(&mut self) -> Vec<ServerMessage>;

    /// Gives the other end time to run, `dt` seconds' worth. A server in the same program
    /// moves its figures along; one across a network has nothing to do.
    fn pump(&mut self, dt: f32);
}
