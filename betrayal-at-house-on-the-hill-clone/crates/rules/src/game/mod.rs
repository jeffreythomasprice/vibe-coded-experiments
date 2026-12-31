//! The rules of a game in progress: who is playing and where, whose turn it is, the
//! cards on the table, what rooms and characters have been left with, and discovering
//! rooms. Nothing here knows about the screen. Where something should be shown, a
//! rule pushes an [`Event`] for the caller to take with [`Game::take_events`], and
//! what needs a click on the map comes in as a [`Pick`].

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::sync::Arc;

use cards::{Decks, Inventory};
use data::{Area, CardKind, Fixture, GameData};
use house::{House, HouseError, Location, Pos};
use mobs::{Mob, MobError, MobKind};
use rooms::Side;
use stats::Stats;

mod actions;
mod asks;
mod cheats;
mod combat;
mod commands;
mod errand;
mod fixtures;
mod haunt;
mod haunt_play;
mod help;
mod history;
mod items;
mod log;
mod monster_turn;
mod moves;
mod parts;
mod play;
mod rearrange;
mod reveal;
mod rolls;
mod scatter;
mod script;
mod scripts;
mod snapshot;
mod stacks;
mod states;
mod stuck;
mod token_figures;
mod turn;
mod types;
mod view;
mod walk;

#[cfg(test)]
mod tests;

pub use asks::{Ask, LEAP, Placing};
pub use cheats::{MobSet, Progress};
pub use combat::{Attacking, Choice, ContestSide, Foe, MonsterToken};
pub use commands::Link;
pub use haunt::{HauntState, OmenTracker, RevealedOmen};
pub use haunt_play::{HauntError, HauntRuntime, Waiting};
pub use help::TASK;
pub use history::{CardPlace, CardRecord};
pub use items::Refused;
pub use log::{LogEntry, LogKind};
pub use monster_turn::MonsterPhase;
pub use rolls::{ENGINE, RollCard, RollDice, parse_place, place_key};
pub use script::{
    AttackInfo, AttackMods, DataScript, DefeatResult, FightReport, HauntOption, HauntScript, Hit,
    NoScript, Outcome,
};
pub use states::Effects;
pub use token_figures::{Object, Standing, TokenFigure};
pub use types::{Explorer, Falling, Lasting, OpenCard, Opening, Origin, Reveal, Source};
pub use view::{GameView, StateSummary, Viewer};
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
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Event {
    /// The turn passed to the explorer at this place in the party; the view goes to them.
    TurnStarted(usize),
    /// New dice were thrown for the open card, with these faces.
    Thrown(Vec<u8>),
    /// The dice an attack rolled against the open card's explorer, just before theirs.
    AttackThrown(Vec<u8>),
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
    /// Someone discovered the room with this id, which has no card to draw.
    NothingDrawn { room: String },
    /// An item was used from the stat panel.
    ItemUsed,
    /// The haunt began.
    HauntBegan { number: u32, name: String },
    /// An attack was rolled: these are the attacker's and the defender's faces.
    Fought {
        attacker: Vec<u8>,
        defender: Vec<u8>,
        attacker_name: String,
        defender_name: String,
    },
    /// The monsters on the board changed or moved.
    MonstersChanged,
    /// The haunt is over: this side won, and why.
    HauntOutcome {
        winners: data::Winner,
        reason: String,
    },
    /// These entries were added to the game's log. Added by the server as it sends the
    /// events, and not by a rule.
    Logged(Vec<LogEntry>),
}

/// A place picked on the map for what the open card is waiting for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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

/// The state of a game, and its rules. It is saved whole as a [`snapshot`].
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Game {
    /// What the rooms and their printed rules are.
    #[serde(skip, default = "snapshot::data_now")]
    pub data: Arc<GameData>,
    pub house: House,
    /// In turn order.
    pub party: Vec<Explorer>,
    /// Whose turn it is, in `party`.
    pub active: usize,
    /// How many more rooms the active character may enter this turn.
    pub moves_left: u32,
    /// The rooms that have to be entered to get the active character to each room.
    #[serde(with = "data::pairs")]
    pub reach: HashMap<(Area, Pos), u32>,
    /// The rooms that are really entered to get to each room, with nothing slowing the
    /// way: what "you can always move at least 1 space" is judged by.
    #[serde(with = "data::pairs")]
    pub(super) hops: HashMap<(Area, Pos), u32>,
    /// The active character has moved a room already this turn.
    pub(super) stepped: bool,
    /// How far the room just drawn is turned, in clockwise quarter turns.
    pub turns: u8,
    /// A room being discovered by the active character, if one is.
    pub reveal: Option<Reveal>,
    /// A room that was drawn for someone to fall into, and has not been put down yet.
    pub falling: Option<Falling>,
    #[serde(with = "snapshot::decks")]
    pub decks: Decks,
    /// The deck each room draws from, by its id; none if it has no symbol.
    pub room_cards: HashMap<String, Option<CardKind>>,
    pub card: Option<OpenCard>,
    /// Cards still to be shown after the open one.
    pub queue: VecDeque<Source>,
    #[serde(with = "data::pairs")]
    pub fixtures: HashMap<(Area, Pos), Vec<Lasting<Fixture>>>,
    /// The fixtures already used this turn.
    pub used_fixtures: HashSet<u32>,
    /// The fixtures that a character has used up their one go at, by id and member.
    pub spent: HashSet<(u32, usize)>,
    /// A walk that stops at rooms with rules to check, if one is under way.
    pub walk: Option<Walk>,
    /// What happens at the end of this turn has been dealt with.
    pub end_rules_done: bool,
    /// Rooms found this turn whose card is drawn only if the turn's moving ends there.
    pub(super) undrawn_rooms: Vec<(Area, Pos)>,
    /// What is left of passing the turn, once a haunt's questions are answered.
    pub(super) passing: Option<turn::Passing>,
    pub next_id: u32,
    /// The turn ends once nothing is left to deal with.
    pub turn_over: bool,
    /// Whether the active character has nothing left to move with. The turn then ends
    /// unless there is something in their room only they may use first.
    pub lingering: bool,
    /// The active character's speed is still to be given.
    pub grant_due: bool,
    /// The tokens in rooms, by place. Ordered, as haunts go through them and a seed has to
    /// play out the same way every time.
    #[serde(with = "data::pairs")]
    pub tokens: BTreeMap<(Area, Pos), Vec<String>>,
    /// The figures of the tokens that walk, kept in step with `tokens` by `tick`.
    pub figures: Vec<TokenFigure>,
    /// Every card drawn, oldest first.
    pub history: Vec<CardRecord>,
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
    /// Something has barred the active character from attacking for the rest of the turn.
    pub attack_barred: bool,
    /// An attack waiting for the check its weapon makes first: foe, trait and weapon.
    pub(super) pending_attack: Option<(Foe, data::Stat, Option<u32>)>,
    /// An attack to make once the card that rolled for it is put away, with the faces of
    /// that roll, which are the attacker's.
    pub(super) strike_due: Option<(Foe, data::Stat, Option<u32>, Vec<u8>)>,
    /// Faces already rolled on a card that the attack being made uses as its attacker's roll.
    pub(super) prerolled: Option<Vec<u8>>,
    /// Items on the floor and companions left alone, by room.
    pub floors: crate::piles::Floors<(Area, Pos), cards::Item>,
    /// The monsters on the board.
    pub monsters: Vec<MonsterToken>,
    /// Whether the Mystic Elevator has moved since the villains last had their turn.
    pub villains: crate::monsters::VillainRound,
    /// Who discovered each room that only its first discoverer is rolled for.
    #[serde(with = "data::pairs")]
    pub discoverers: HashMap<(Area, Pos), usize>,
    /// Ways between rooms that are not doors: secret stairs and passages, wall switches.
    pub links: Vec<Link>,
    /// The held item being used, until its card is put away.
    pub using: Option<u32>,
    /// The active character must attack as soon as they can.
    pub must_attack: bool,
    /// An attack being made, between the pick of a target and its end.
    pub attacking: Option<Attacking>,
    /// Whose Dog is to be sent on its errand once the card for it is put away.
    pub(super) errand_due: Option<usize>,
    /// Whoever has landed in a barrier room and is to choose their side of it.
    pub(super) part_due: Option<usize>,
    /// The fight that waits for the attacker to use a roll aid or not.
    pub(super) fight: Option<combat::Fight>,
    /// A fight or strike whose dice wait for the Roll button.
    pub(super) due: Option<combat::DueRoll>,
    /// Totals the next throws are to come to instead of being rolled: a cheat's.
    pub(super) forced: VecDeque<u32>,
    /// A floor with no free doorway left that the active player is to rearrange.
    pub(super) rearrange_due: Option<Area>,
    /// A stack effect to ask about once the card is put away.
    pub(super) stack_due: Option<(cards::StackOp, data::StackKind, u32)>,
    /// The haunt in play: its counters, track and secrets, and how it ended.
    #[serde(with = "snapshot::runtime")]
    pub rt: Option<HauntRuntime>,
    /// Code for haunts that have it, by number, in place of the haunt's data.
    #[serde(skip)]
    pub scripts: HashMap<u32, Box<dyn HauntScript>>,
    /// What the screen has yet to be told.
    #[serde(skip)]
    pub events: Vec<Event>,
    /// Haunt questions waiting to be put, and the one on the table.
    pub(super) asks: VecDeque<Ask>,
    pub(super) asking: Option<Ask>,
    /// The way round the chooser gave the room being built.
    pub(super) chosen_turn: Option<u8>,
    /// The monsters' turn, while a player moves them.
    pub(super) phase: Option<MonsterPhase>,
    /// The traitor's player moves the monsters. Otherwise the game does.
    pub manual_monsters: bool,
    /// The monsters the traitor may yet bring a room closer to this one, for the Spirit
    /// Board.
    pulling: Option<(Vec<u32>, (Area, Pos))>,
    /// Whose turn the haunt began in: the one after it goes to the first of its order.
    pub(super) restart_order: Option<usize>,
    /// Who takes a turn out of order next.
    pub(super) extra_turn: Option<usize>,
    /// Rooms that can no longer be entered, such as ones that have collapsed or burned, with
    /// the word for what happened to them.
    #[serde(with = "data::pairs")]
    pub closed: HashMap<(Area, Pos), String>,
    /// Everything that has happened, oldest first. See `log.rs`.
    pub log: Vec<LogEntry>,
    /// How much of `log` has been handed on by `take_log`.
    log_taken: usize,
    /// How the game stood when the log last looked.
    log_seen: Option<log::LogSnapshot>,
    /// How many turns have begun, the first character's included.
    turns_started: u32,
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
                    part: None,
                    states: Vec::new(),
                    guard: cards::Guard::default(),
                })
            })
            .collect::<Result<Vec<_>, MobError>>()?;

        let mut game = Self {
            data: Arc::new(data.clone()),
            house,
            party,
            active: 0,
            moves_left: 0,
            reach: HashMap::new(),
            hops: HashMap::new(),
            stepped: false,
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
            undrawn_rooms: Vec::new(),
            passing: None,
            next_id: 0,
            turn_over: false,
            lingering: false,
            grant_due: false,
            tokens: BTreeMap::new(),
            figures: Vec::new(),
            history: Vec::new(),
            omens_drawn: 0,
            haunt: None,
            revealed_omen: None,
            chart: crate::haunt::Chart::from_data(&data.haunt_chart).ok(),
            attempts: crate::roll::Attempts::default(),
            ledger: crate::piles::ItemLedger::default(),
            drew_card: false,
            attacked: false,
            attack_barred: false,
            pending_attack: None,
            strike_due: None,
            prerolled: None,
            pushed_on: false,
            floors: crate::piles::Floors::default(),
            monsters: Vec::new(),
            villains: crate::monsters::VillainRound::default(),
            attacking: None,
            errand_due: None,
            part_due: None,
            fight: None,
            due: None,
            forced: VecDeque::new(),
            rearrange_due: None,
            stack_due: None,
            links: Vec::new(),
            using: None,
            must_attack: false,
            discoverers: HashMap::new(),
            rt: None,
            scripts: HashMap::new(),
            events: Vec::new(),
            asks: VecDeque::new(),
            asking: None,
            chosen_turn: None,
            phase: None,
            manual_monsters: false,
            pulling: None,
            restart_order: None,
            extra_turn: None,
            closed: HashMap::new(),
            log: Vec::new(),
            log_taken: 0,
            log_seen: None,
            // The first character's turn begins with the game, with no event for it.
            turns_started: 1,
        };
        game.add_all_rules();
        game.begin_turn();
        game.advance(rng);
        Ok(game)
    }

    /// What the screen has yet to be told, in the order it happened.
    pub fn take_events(&mut self) -> Vec<Event> {
        self.observe_log();
        std::mem::take(&mut self.events)
    }

    /// Moves everyone along; `dt` is the seconds since the last call. Those left standing
    /// drift about their rooms.
    pub fn tick(&mut self, dt: f32, rng: &mut fastrand::Rng) {
        if self.finished() {
            return self.settle(dt);
        }
        for member in &mut self.party {
            member.mob.update(&self.house, dt);
        }
        self.wander(dt, rng);
        self.tick_monsters(dt, rng);
        self.tick_figures(dt, rng);
    }

    /// Once the game is over, those still stepping finish the step and then everyone
    /// stands still: nobody wanders, and a mob that is not updated does not breathe.
    fn settle(&mut self, dt: f32) {
        let house = &self.house;
        let mut settle = |mob: &mut Mob| {
            if !mob.is_idle() {
                mob.update(house, dt);
            }
        };
        for member in &mut self.party {
            settle(&mut member.mob);
        }
        for each in &mut self.monsters {
            each.mob.iter_mut().for_each(&mut settle);
        }
        for figure in &mut self.figures {
            settle(&mut figure.mob);
        }
    }

    /// Walks the monsters to the rooms they are in, and lets them drift about there.
    fn tick_monsters(&mut self, dt: f32, rng: &mut fastrand::Rng) {
        let mut taken: HashSet<Location> = self
            .party
            .iter()
            .filter(|member| !member.dead)
            .map(|member| member.mob.destination())
            .chain(
                self.monsters
                    .iter()
                    .filter_map(|each| each.mob.as_ref().map(Mob::destination)),
            )
            .chain(self.figures.iter().map(|figure| figure.mob.destination()))
            .chain(self.object_cells())
            .collect();
        for index in 0..self.monsters.len() {
            if self.monsters[index].monster.dead {
                self.monsters[index].mob = None;
                continue;
            }
            let at = self.monsters[index].at;
            let there = self.monsters[index]
                .mob
                .as_ref()
                .map(|mob| (mob.destination().area, mob.destination().pos));
            if there != Some(at) {
                let cells: Vec<Location> = self
                    .house
                    .standable_cells(at.0, at.1)
                    .filter(|cell| !taken.contains(cell))
                    .collect();
                let cell = rng
                    .choice(cells)
                    .or_else(|| self.house.standable_cells(at.0, at.1).next());
                if let Some(cell) = cell {
                    taken.insert(cell);
                    let each = &mut self.monsters[index];
                    match &mut each.mob {
                        Some(mob) => {
                            if !mob.go(&self.house, cell) {
                                mob.teleport(cell);
                            }
                        }
                        None => each.mob = Some(Mob::new(MobKind::Monster, cell)),
                    }
                }
            }
            let each = &mut self.monsters[index];
            if let Some(mob) = &mut each.mob {
                mob.update(&self.house, dt);
                if !each.monster.stunned && each.kind.mover != crate::monsters::Mover::Nobody {
                    mob.wander(&self.house, dt, &taken, rng);
                }
            }
        }
    }

    /// Something to tell the players for a while.
    pub fn notice(&mut self, text: impl Into<String>) {
        self.emit(Event::Notice(text.into()));
    }

    /// Whether the room can no longer be entered.
    pub fn is_closed(&self, room: (Area, Pos)) -> bool {
        self.closed.contains_key(&room)
    }

    /// Lets those left standing drift about their rooms, keeping to cells of their own.
    fn wander(&mut self, dt: f32, rng: &mut fastrand::Rng) {
        let objects = self.object_cells();
        for index in 0..self.party.len() {
            // Whoever is discovering a room stays where they are put.
            if self.reveal.is_some() && index == self.active {
                continue;
            }
            let mut taken = self.taken_by_others(index);
            taken.extend(&objects);
            if let Some(member) = self.party.get_mut(index).filter(|member| !member.dead) {
                member.mob.wander(&self.house, dt, &taken, rng);
            }
        }
    }

    /// The cells that the member at `index` should not stop on: those that others are on or
    /// heading for, and those that objects stand on.
    pub fn taken(&self, index: usize) -> HashSet<Location> {
        let mut taken = self.taken_by_others(index);
        taken.extend(self.object_cells());
        taken
    }

    /// The cells that those other than the member at `index` are on or heading for.
    fn taken_by_others(&self, index: usize) -> HashSet<Location> {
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
            // Opponents in a room slow whoever leaves it, wherever on the way it is.
            let leave = |area, pos| self.leaving_surcharge((area, pos));
            let mut costs = self.house.room_costs_leaving(start, extra, leave);
            // Nobody can go into a room that is closed.
            let active = Some(self.active);
            costs.retain(|room, _| !self.closed.contains_key(room));
            costs.retain(|&room, _| self.may_enter(active, room));
            costs
        });
        self.hops = self
            .party
            .get(self.active)
            .map_or_else(HashMap::new, |member| {
                self.house.room_hops(member.mob.destination())
            });
    }

    /// What moving the active character into a placed room would cost, if they have
    /// the speed for it.
    pub fn move_cost(&self, area: Area, pos: Pos) -> Option<u32> {
        let cost = *self.reach.get(&(area, pos))?;
        let alone = self.hops.get(&(area, pos)) == Some(&1);
        (!self.is_over()
            && crate::movement::can_step(self.moves_left, cost, self.rooms_stepped(alone)))
        .then_some(cost)
    }

    /// What `rooms_entered` is for [`crate::movement::can_step`]: nothing yet this turn if
    /// the first step is a single room, which "you can always move at least 1 space" lets
    /// through however it is slowed.
    /// Whether the active character has moved this turn.
    pub fn has_moved(&self) -> bool {
        self.stepped
    }

    /// The room next to `from` that lies on the shortest way to where the member is.
    pub fn way_to(&self, from: (Area, Pos), member: usize) -> Option<(Area, Pos)> {
        let hops = self
            .house
            .room_hops(self.party.get(member)?.mob.destination());
        self.rooms_beside(from, false)
            .into_iter()
            .filter_map(|room| Some((*hops.get(&room)?, room)))
            .min()
            .map(|(_, room)| room)
    }

    pub(super) fn rooms_stepped(&self, one_room_away: bool) -> u32 {
        u32::from(self.stepped || !one_room_away)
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

    /// Whether nothing more will happen: the haunt has been won, or everyone is dead.
    pub fn finished(&self) -> bool {
        self.is_over() || self.everyone_dead()
    }

    pub fn everyone_dead(&self) -> bool {
        self.party.iter().all(|member| member.dead)
    }

    /// Passes a click on the map to what the open card wants picked.
    pub fn pick(&mut self, pick: Pick, rng: &mut fastrand::Rng) {
        self.pick_target(pick, rng);
    }
}
