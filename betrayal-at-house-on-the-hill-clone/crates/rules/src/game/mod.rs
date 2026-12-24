//! The rules of a game in progress: who is playing and where, whose turn it is, the
//! cards on the table, what rooms and characters have been left with, and discovering
//! rooms. Nothing here knows about the screen. Where something should be shown, a
//! rule pushes an [`Event`] for the caller to take with [`Game::take_events`], and
//! what needs a click on the map comes in as a [`Pick`].

use std::collections::{HashMap, HashSet, VecDeque};

use cards::{Decks, Inventory};
use data::{Area, CardKind, Fixture, GameData};
use house::{House, HouseError, Location, Pos};
use mobs::{Mob, MobError, MobKind};
use rooms::Side;
use stats::Stats;

mod combat;
mod commands;
mod fixtures;
mod haunt;
mod haunt_play;
mod help;
mod items;
mod moves;
mod play;
mod reveal;
mod script;
mod turn;
mod types;
mod walk;

#[cfg(test)]
mod tests;

pub use combat::{Attacking, Choice, Foe, MonsterToken};
pub use commands::Link;
pub use haunt::{HauntState, RevealedOmen};
pub use haunt_play::{HauntError, HauntRuntime, Waiting};
pub use help::TASK;
pub use items::Refused;
pub use script::{
    AttackInfo, AttackMods, DataScript, DefeatResult, HauntScript, Hit, NoScript, Outcome,
};
pub use types::{Explorer, Falling, Lasting, OpenCard, Opening, Origin, Reveal, Source};
pub use walk::{Checkpoint, Walk};

#[derive(Debug, thiserror::Error)]
pub enum GameError {
    #[error(transparent)]
    House(#[from] HouseError),
    #[error("cannot place a player: {0}")]
    Player(#[from] MobError),
    #[error("there is nobody to play: no characters were chosen")]
    NoCharacters,
}

/// Something that happened in the rules which the screen has to show or take note of.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The turn passed to the explorer at this place in the party; the view goes to them.
    TurnStarted(usize),
    /// New dice were thrown for the open card, with these faces.
    Thrown(Vec<u8>),
    /// A card was opened.
    CardOpened,
    /// The open card was put away.
    CardClosed,
    /// These were announced dead.
    Died(Vec<String>),
    /// The explorer at this place was moved, and the view should go to them once no
    /// card is open.
    Moved(usize),
    /// The explorer at this place was taken along with a room that moved; as `Moved`,
    /// unless someone else is already to be looked at.
    MovedWith(usize),
    /// These rooms were made again or moved, and their pictures are out of date.
    RoomsChanged(Vec<(Area, Pos)>),
    /// A room was put down here.
    RoomPlaced { area: Area, pos: Pos },
    /// A room was drawn to fall into, and could go in any of these places (with how it
    /// would be turned) on this board.
    FallingDrawn { area: Area, spots: Vec<(Pos, u8)> },
    /// Something to tell the player for a while.
    Notice(String),
    /// An item was used from the stat panel.
    ItemUsed,
    /// The haunt roll was made at the end of a turn: these faces, against this many omens.
    HauntRoll { faces: Vec<u8>, omens: u32 },
    /// The haunt began.
    HauntBegan { number: u32, name: String },
    /// An attack was rolled: these are the attacker's and the defender's faces.
    Fought {
        attacker: Vec<u8>,
        defender: Vec<u8>,
    },
    /// The monsters on the board changed or moved.
    MonstersChanged,
    /// The haunt is over: this side won, and why.
    HauntOutcome {
        winners: data::Winner,
        reason: String,
    },
}

/// A place picked on the map for what the open card is waiting for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// A room in play.
    Room(Area, Pos),
    /// Where a room just drawn is put down.
    NewRoom(Area, Pos),
    /// The side of the room they are in, whose blocked door is opened.
    Doorway(Side),
    /// Where the room that is to move goes.
    Spot(Area, Pos),
}

/// The state of a game, and its rules.
pub struct Game {
    /// What the rooms and their printed rules are.
    pub data: GameData,
    pub house: House,
    /// In turn order.
    pub party: Vec<Explorer>,
    /// Whose turn it is, in `party`.
    pub active: usize,
    /// How many more rooms the active character may enter this turn.
    pub moves_left: u32,
    /// The rooms that have to be entered to get the active character to each room.
    pub reach: HashMap<(Area, Pos), u32>,
    /// How far the room just drawn is turned, in clockwise quarter turns.
    pub turns: u8,
    /// A room being discovered by the active character, if one is.
    pub reveal: Option<Reveal>,
    /// A room that was drawn for someone to fall into, and has not been put down yet.
    pub falling: Option<Falling>,
    pub decks: Decks,
    /// The deck each room draws from, by its id; none if it has no symbol.
    pub room_cards: HashMap<String, Option<CardKind>>,
    pub card: Option<OpenCard>,
    /// Cards still to be shown after the open one.
    pub queue: VecDeque<Source>,
    pub fixtures: HashMap<(Area, Pos), Vec<Lasting<Fixture>>>,
    /// The fixtures already used this turn.
    pub used_fixtures: HashSet<u32>,
    /// The fixtures that a character has used up their one go at, by id and member.
    pub spent: HashSet<(u32, usize)>,
    /// A walk that stops at rooms with rules to check, if one is under way.
    pub walk: Option<Walk>,
    /// What happens at the end of this turn has been dealt with.
    pub end_rules_done: bool,
    pub next_id: u32,
    /// The turn ends once nothing is left to deal with.
    pub turn_over: bool,
    /// Whether the active character has nothing left to move with. The turn then ends
    /// unless there is something in their room only they may use first.
    pub lingering: bool,
    /// The active character's speed is still to be given.
    pub grant_due: bool,
    /// The tokens in rooms, by place.
    pub tokens: HashMap<(Area, Pos), Vec<String>>,
    /// How many omen symbols have been revealed.
    pub omens_drawn: u32,
    /// The haunt, once it has begun. Until then nobody can die: a stat stops at its lowest
    /// value.
    pub haunt: Option<HauntState>,
    /// An omen drawn this turn, whose haunt roll is made as the turn ends.
    pub revealed_omen: Option<RevealedOmen>,
    /// Which haunt each omen and room make.
    pub chart: Option<crate::haunt::Chart>,
    /// The rolls attempted this turn, and the tasks done.
    pub attempts: crate::roll::Attempts,
    /// What has been done with each item this turn, and what once-a-turn handling is used.
    pub ledger: crate::piles::ItemLedger,
    /// A card was drawn this turn, which has ended the moving.
    pub drew_card: bool,
    /// The active character was moved on from a room nobody may end a turn in.
    pub pushed_on: bool,
    /// The active character has made their attack this turn.
    pub attacked: bool,
    /// Items on the floor and companions left alone, by room.
    pub floors: crate::piles::Floors<(Area, Pos), cards::Item>,
    /// The monsters on the board.
    pub monsters: Vec<MonsterToken>,
    /// Whether the Mystic Elevator has moved since the villains last had their turn.
    pub villains: crate::monsters::VillainRound,
    /// Who discovered each room that only its first discoverer is rolled for.
    pub discoverers: HashMap<(Area, Pos), usize>,
    /// Ways between rooms that are not doors: secret stairs and passages, wall switches.
    pub links: Vec<Link>,
    /// The held item being used, until its card is put away.
    pub using: Option<u32>,
    /// The active character must attack as soon as they can.
    pub must_attack: bool,
    /// An attack being made, between the pick of a target and its end.
    pub attacking: Option<Attacking>,
    /// The haunt in play: its counters, track and secrets, and how it ended.
    pub rt: Option<HauntRuntime>,
    /// Code for haunts that have it, by number, in place of the haunt's data.
    pub scripts: HashMap<u32, Box<dyn HauntScript>>,
    /// What the screen has yet to be told.
    pub events: Vec<Event>,
}

impl Game {
    /// `chosen` are those playing, as places in `data.characters`, in the order they sit.
    /// The one whose birthday comes next after `today` (a day of the year) goes first, and
    /// the rest follow in their seats.
    pub fn new(
        data: &GameData,
        chosen: &[usize],
        today: u32,
        rng: &mut fastrand::Rng,
    ) -> Result<Self, GameError> {
        let house = House::new(data, rng)?;
        let mut order: Vec<&data::Character> = chosen
            .iter()
            .filter_map(|&index| data.characters.get(index))
            .collect();
        if order.is_empty() {
            return Err(GameError::NoCharacters);
        }
        let birthdays: Vec<Option<u32>> = order
            .iter()
            .map(|character| {
                character
                    .birthday
                    .as_deref()
                    .and_then(crate::turns::birthday)
            })
            .collect();
        order.rotate_left(crate::turns::first_by_birthday(&birthdays, today));

        // Everyone starts in the entrance hall.
        let (start_area, start_pos) = house
            .find("entrance_hall")
            .unwrap_or((Area::GroundFloor, Pos::ORIGIN));
        let mut free: Vec<Location> = house.standable_cells(start_area, start_pos).collect();
        rng.shuffle(&mut free);
        let party = order
            .into_iter()
            .map(|character| {
                let at = free.pop().ok_or(MobError::NowhereToStand)?;
                Ok(Explorer {
                    name: character.name.clone(),
                    id: character.id.clone(),
                    mob: Mob::new(MobKind::Player, at),
                    stats: Stats::new(&character.stats, &data.stats, rng),
                    inventory: Inventory::default(),
                    conditions: Vec::new(),
                    dead: false,
                    entered_by: None,
                })
            })
            .collect::<Result<Vec<_>, MobError>>()?;

        let mut game = Self {
            data: data.clone(),
            house,
            party,
            active: 0,
            moves_left: 0,
            reach: HashMap::new(),
            turns: 0,
            reveal: None,
            falling: None,
            decks: Decks::new(data, rng),
            room_cards: data
                .rooms
                .iter()
                .map(|room| (room.id.clone(), room.card))
                .collect(),
            card: None,
            queue: VecDeque::new(),
            fixtures: HashMap::new(),
            used_fixtures: HashSet::new(),
            spent: HashSet::new(),
            walk: None,
            end_rules_done: false,
            next_id: 0,
            turn_over: false,
            lingering: false,
            grant_due: false,
            tokens: HashMap::new(),
            omens_drawn: 0,
            haunt: None,
            revealed_omen: None,
            chart: crate::haunt::Chart::from_data(&data.haunt_chart).ok(),
            attempts: crate::roll::Attempts::default(),
            ledger: crate::piles::ItemLedger::default(),
            drew_card: false,
            attacked: false,
            pushed_on: false,
            floors: crate::piles::Floors::default(),
            monsters: Vec::new(),
            villains: crate::monsters::VillainRound::default(),
            attacking: None,
            links: Vec::new(),
            using: None,
            must_attack: false,
            discoverers: HashMap::new(),
            rt: None,
            scripts: HashMap::new(),
            events: Vec::new(),
        };
        game.add_all_rules();
        game.begin_turn();
        game.advance(rng);
        Ok(game)
    }

    /// What the screen has yet to be told, in the order it happened.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// Moves everyone along; `dt` is the seconds since the last call. Those left standing
    /// drift about their rooms.
    pub fn tick(&mut self, dt: f32, rng: &mut fastrand::Rng) {
        for member in &mut self.party {
            member.mob.update(&self.house, dt);
        }
        self.wander(dt, rng);
    }

    /// Lets those left standing drift about their rooms, keeping to cells of their own.
    fn wander(&mut self, dt: f32, rng: &mut fastrand::Rng) {
        for index in 0..self.party.len() {
            // Whoever is discovering a room stays where they are put.
            if self.reveal.is_some() && index == self.active {
                continue;
            }
            let taken = self.taken(index);
            if let Some(member) = self.party.get_mut(index).filter(|member| !member.dead) {
                member.mob.wander(&self.house, dt, &taken, rng);
            }
        }
    }

    /// The cells that those other than the member at `index` are on or heading for.
    pub fn taken(&self, index: usize) -> HashSet<Location> {
        self.party
            .iter()
            .enumerate()
            .filter(|&(other, member)| other != index && !member.dead)
            .map(|(_, member)| member.mob.destination())
            .collect()
    }

    /// Works out again how far off the rooms are, after the active character or the
    /// house has changed.
    pub fn refresh_reach(&mut self) {
        let member = self.party.get(self.active);
        self.reach = member.map_or_else(HashMap::new, |member| {
            let extra = |area, pos| self.extra_cost(area, pos);
            let start = member.mob.destination();
            let mut costs = self.house.room_costs(start, extra);
            // Opponents in the room slow whoever leaves it.
            let slowed = self.leaving_surcharge((start.area, start.pos));
            if slowed > 0 {
                for (&place, cost) in &mut costs {
                    if place != (start.area, start.pos) {
                        *cost += slowed;
                    }
                }
            }
            costs
        });
    }

    /// What moving the active character into a placed room would cost, if they have
    /// the speed for it.
    pub fn move_cost(&self, area: Area, pos: Pos) -> Option<u32> {
        let cost = *self.reach.get(&(area, pos))?;
        (cost <= self.moves_left && !self.is_over()).then_some(cost)
    }

    /// Walks the member to `target`, or puts them there if there is no way.
    pub fn send(&mut self, index: usize, target: Location) {
        let Some(member) = self.party.get_mut(index) else {
            return;
        };
        if !member.mob.go(&self.house, target) {
            tracing::warn!(?target, "no way there");
            member.mob.teleport(target);
        }
    }

    /// Sends whoever's turn it is to a random cell of a placed room.
    pub fn send_active(&mut self, area: Area, pos: Pos, rng: &mut fastrand::Rng) {
        match self.cell_in(self.active, area, pos, rng) {
            Some(target) => self.send(self.active, target),
            None => tracing::warn!(?area, ?pos, "nowhere to stand in the room"),
        }
    }

    /// The room the member is in or heading for.
    pub fn room_of(&self, index: usize) -> Option<(Area, Pos)> {
        let at = self.party.get(index)?.mob.destination();
        Some((at.area, at.pos))
    }

    /// Whether nothing is waiting to be dealt with.
    pub fn idle(&self) -> bool {
        self.card.is_none()
            && self.queue.is_empty()
            && self.reveal.is_none()
            && self.walk.is_none()
            && !self.is_over()
    }

    /// Whether the haunt has begun.
    pub fn haunt_started(&self) -> bool {
        self.haunt.is_some()
    }

    pub fn everyone_dead(&self) -> bool {
        self.party.iter().all(|member| member.dead)
    }

    /// Passes a click on the map to what the open card wants picked.
    pub fn pick(&mut self, pick: Pick, rng: &mut fastrand::Rng) {
        self.pick_target(pick, rng);
    }
}
