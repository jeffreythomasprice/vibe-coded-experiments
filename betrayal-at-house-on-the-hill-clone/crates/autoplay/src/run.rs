//! Playing one seed of a scenario from start to end.

use std::collections::BTreeMap;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};

use data::{Area, GameData, Stat, Winner};
use house::Pos;
use protocol::Command;
use rules::game::{Event, Game};

use crate::play::Play;
use crate::player::{act, name, room_at, settle, title};
use crate::scenario::{CharacterSetup, Scenario, ScenarioError};

const MAX_MOVES: u32 = 2000;
/// How many of the same state in a row count as being stuck.
const STUCK: usize = 80;

/// How a game came out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ending {
    Won {
        side: Winner,
        reason: String,
    },
    /// Still going when the moves ran out.
    MoveLimit,
    /// Nothing changed for many moves in a row.
    Stuck(String),
    Panicked(String),
}

impl Ending {
    /// Whether this is a fault in the game, whatever the scenario expects.
    pub fn is_broken(&self) -> bool {
        matches!(self, Self::Stuck(_) | Self::Panicked(_))
    }
}

pub(crate) fn side_name(side: Winner) -> &'static str {
    match side {
        Winner::Heroes => "heroes",
        Winner::Traitor => "traitor",
    }
}

impl fmt::Display for Ending {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Won { side, reason } => write!(f, "the {} won: {reason}", side_name(*side)),
            Self::MoveLimit => f.write_str("still going when the moves ran out"),
            Self::Stuck(at) => write!(f, "stuck: {at}"),
            Self::Panicked(message) => write!(f, "panicked: {message}"),
        }
    }
}

/// How the haunt stood as it began.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StartState {
    pub number: u32,
    /// The traitor's character id.
    pub traitor: Option<String>,
    pub monsters: BTreeMap<String, u32>,
    pub counters: BTreeMap<String, i64>,
}

/// What became of one seed.
#[derive(Debug, Clone)]
pub struct Report {
    pub seed: u64,
    pub log: Vec<String>,
    pub ending: Ending,
    /// None if no haunt began.
    pub start: Option<StartState>,
    /// Full rounds of the haunt.
    pub rounds: u32,
    /// The highest each counter of the haunt got.
    pub counters: BTreeMap<String, i64>,
}

/// The member's Might, Speed, Sanity and Knowledge.
fn stats(game: &Game, member: usize) -> String {
    game.party.get(member).map_or_else(String::new, |member| {
        Stat::ALL
            .map(|stat| member.stats.get(stat).value().unwrap_or(0).to_string())
            .join("/")
    })
}

#[derive(Default)]
struct Record {
    log: Vec<String>,
    start: Option<StartState>,
    rounds: u32,
    counters: BTreeMap<String, i64>,
    /// Where each monster was last seen.
    monsters: BTreeMap<u32, String>,
}

impl Record {
    fn say(&mut self, line: impl Into<String>) {
        let line = line.into();
        if !line.is_empty() {
            self.log.push(line);
        }
    }

    /// Takes down what the game has to tell, and where the monsters have got to.
    fn observe(&mut self, play: &mut Play) {
        play.refresh();
        let events = std::mem::take(&mut play.events);
        let game: &Game = &play.client;
        for event in events {
            match event {
                Event::TurnStarted(member) => {
                    let at = game
                        .room_of(member)
                        .map_or_else(String::new, |(area, pos)| room_at(game, area, pos));
                    self.say(format!(
                        "== {}'s turn, in the {at} (stats {})",
                        name(game, member),
                        stats(game, member)
                    ));
                }
                Event::Thrown(faces) => self.say(format!(
                    "   dice {faces:?} = {}",
                    faces.iter().map(|&face| u32::from(face)).sum::<u32>()
                )),
                Event::CardOpened => {
                    if let Some(card) = &game.card {
                        self.say(format!("   card: {}", card.resolution.face().name));
                    }
                }
                Event::Died(deaths) => {
                    for death in deaths {
                        self.say(format!("   {death}"));
                    }
                }
                Event::Moved(member) | Event::MovedWith(member) => {
                    if let Some((area, pos)) = game.room_of(member) {
                        self.say(format!(
                            "   {} is moved to the {}",
                            name(game, member),
                            room_at(game, area, pos)
                        ));
                    }
                }
                Event::RoomPlaced { area, pos } => self.say(format!(
                    "   the {} is placed on the {}",
                    room_at(game, area, pos),
                    area.title()
                )),
                Event::Notice(text) => self.say(format!("   {text}")),
                Event::NothingDrawn { room } => {
                    self.say(format!("   nothing in the {}", title(&game.data, &room)));
                }
                Event::HauntBegan { number, name } => {
                    self.say(format!("*** haunt {number}: {name}"));
                }
                Event::Fought {
                    attacker,
                    defender,
                    attacker_name,
                    defender_name,
                } => self.say(format!(
                    "   fight: {attacker_name} {attacker:?} against {defender_name} {defender:?}"
                )),
                // Said by a notice as well, and by the last line.
                Event::HauntOutcome { .. }
                | Event::CardClosed
                | Event::RoomsChanged(_)
                | Event::FallingDrawn { .. }
                | Event::ItemUsed
                | Event::Shown { .. }
                | Event::MonstersChanged => {}
            }
        }
        for index in 0..game.monsters.len() {
            let Some(each) = game.monsters.get(index) else {
                break;
            };
            let token = each.monster.token;
            let what = format!("{} {token}", each.kind.name);
            let now = if each.monster.dead {
                "gone".to_owned()
            } else {
                format!("in the {}", room_at(game, each.at.0, each.at.1))
            };
            if self.monsters.get(&token) != Some(&now) {
                self.say(format!("   {what} is {now}"));
                self.monsters.insert(token, now);
            }
        }
        if let Some(rt) = &game.rt {
            self.rounds = rt.rounds;
            for counter in rt.def.iter().flat_map(|def| &def.counters) {
                let now = rt.counters.get(&counter.id);
                let highest = self.counters.entry(counter.id.clone()).or_insert(now);
                *highest = (*highest).max(now);
            }
        }
    }

    /// Takes down how the haunt stands at its beginning.
    fn take_start(&mut self, game: &Game) {
        let Some(haunt) = &game.haunt else {
            return;
        };
        for (member, explorer) in game.party.iter().enumerate() {
            let at = game
                .room_of(member)
                .map_or_else(String::new, |(area, pos)| room_at(game, area, pos));
            let held: Vec<&str> = explorer
                .inventory
                .items()
                .iter()
                .map(|item| item.name.as_str())
                .collect();
            self.say(format!(
                "   {}: in the {at}, stats {}, holding [{}]",
                explorer.name,
                stats(game, member),
                held.join(", ")
            ));
        }
        let monsters = game
            .snapshot()
            .monsters_alive
            .into_iter()
            .map(|(kind, count)| (kind, count as u32))
            .collect();
        let counters = game
            .haunt_def()
            .into_iter()
            .flat_map(|def| &def.counters)
            .map(|counter| (counter.id.clone(), game.counter(&counter.id)))
            .collect();
        self.start = Some(StartState {
            number: haunt.number,
            traitor: haunt
                .traitor
                .and_then(|seat| game.party.get(seat))
                .map(|member| member.id.clone()),
            monsters,
            counters,
        });
    }
}

/// What tells one state of the game from the next.
fn fingerprint(game: &Game) -> String {
    format!(
        "{} {} {} {:?} {:?} {} {:?}",
        game.active,
        game.moves_left,
        game.turns,
        game.card
            .as_ref()
            .map(|card| format!("{:?}", card.resolution.step())),
        game.asking().map(|ask| ask.prompt.clone()),
        game.history.len(),
        // With one explorer left, only this shows that a turn has passed.
        game.rt.as_ref().map(|rt| rt.rounds),
    )
}

/// What holds a stuck game up.
fn diagnosis(game: &Game) -> String {
    format!(
        "{}; reveal {}, queue {}, attacking {:?}, monsters moving {}, turn over {}, walking {}, \
         grant due {}, monster {:?}",
        fingerprint(game),
        game.reveal.is_some(),
        game.queue.len(),
        game.attacking,
        game.moving_monsters(),
        game.turn_over,
        game.walk.is_some(),
        game.grant_due,
        game.current_monster()
    )
}

/// Whether there is something open that has to be answered before anything else.
fn busy(game: &Game) -> bool {
    !game.idle() || game.attacking.is_some() || game.asking().is_some()
}

/// One move of exploring, with the house's own haunt held off.
fn explore(play: &mut Play, record: &mut Record) {
    play.director(|game, _| game.omens_drawn = 0);
    let line = act(play);
    record.say(line);
    settle(play);
    record.observe(play);
}

/// The party's place for this character.
fn seat(game: &Game, id: &str) -> Option<usize> {
    game.party.iter().position(|member| member.id == id)
}

/// The characters playing, as places in the data: those named, and others by the seed,
/// without two of a color.
fn cast(
    data: &GameData,
    scenario: &Scenario,
    rng: &mut fastrand::Rng,
) -> Result<Vec<usize>, ScenarioError> {
    let count = scenario.player_count()?;
    let mut chosen: Vec<usize> = scenario
        .characters
        .iter()
        .filter_map(|setup| data.characters.iter().position(|each| each.id == setup.id))
        .collect();
    let mut others: Vec<usize> = (0..data.characters.len())
        .filter(|index| !chosen.contains(index))
        .collect();
    rng.shuffle(&mut others);
    for index in others {
        if chosen.len() >= count {
            break;
        }
        let color = &data.characters[index].color;
        if !chosen
            .iter()
            .any(|&each| data.characters[each].color == *color)
        {
            chosen.push(index);
        }
    }
    Ok(chosen)
}

fn build(
    game: &mut Game,
    field: &'static str,
    room: &str,
    rng: &mut fastrand::Rng,
) -> Result<(Area, Pos), ScenarioError> {
    game.build_room(room, rng)
        .ok_or_else(|| ScenarioError::NoFit {
            field,
            room: room.to_owned(),
        })
}

/// Sets the member's stats and puts them in their room.
fn fit_out(
    game: &mut Game,
    member: usize,
    setup: &CharacterSetup,
    rng: &mut fastrand::Rng,
) -> Result<(), ScenarioError> {
    if let Some(values) = &setup.stats {
        for (stat, value) in [
            (Stat::Might, values.might),
            (Stat::Speed, values.speed),
            (Stat::Sanity, values.sanity),
            (Stat::Knowledge, values.knowledge),
        ] {
            let Some(value) = value else {
                continue;
            };
            let track = game.party[member].stats.get_mut(stat);
            let level = track.level();
            // The place with this value nearest where they are, as values repeat.
            let target = track
                .values()
                .iter()
                .enumerate()
                .filter(|&(_, &each)| each == value)
                .map(|(place, _)| place + 1)
                .min_by_key(|place| place.abs_diff(level));
            let Some(target) = target else {
                return Err(ScenarioError::Stat {
                    character: setup.id.clone(),
                    stat: stat.name(),
                    value,
                    track: track.values().to_vec(),
                });
            };
            track.adjust(target as i32 - level as i32);
        }
    }
    if let Some(room) = &setup.at {
        let at = build(game, "characters.at", room, rng)?;
        game.place_explorer(member, at, rng);
    }
    Ok(())
}

/// Takes the cards the scenario gives out of their decks, so that nobody draws them.
fn reserve(game: &mut Game, id: &str, rng: &mut fastrand::Rng) -> Result<(), ScenarioError> {
    let Some(kind) = game.data.card(id).map(data::Card::kind) else {
        // A haunt's own item, which is in no deck.
        return Ok(());
    };
    if game.in_play(id) || !game.decks.search(id, rng) {
        return Err(ScenarioError::CardTaken(id.to_owned()));
    }
    game.decks.draw(kind, rng);
    Ok(())
}

/// Gives out the items, sets the stats and places everyone.
fn equip(
    game: &mut Game,
    scenario: &Scenario,
    rng: &mut fastrand::Rng,
) -> Result<(), ScenarioError> {
    for setup in &scenario.characters {
        let Some(member) = seat(game, &setup.id) else {
            continue;
        };
        for item in &setup.items {
            if !game.grant(member, item) {
                return Err(ScenarioError::CardTaken(item.clone()));
            }
        }
        // After the items, which may move stats.
        fit_out(game, member, setup, rng)?;
    }
    Ok(())
}

fn place_tokens(
    game: &mut Game,
    scenario: &Scenario,
    rng: &mut fastrand::Rng,
) -> Result<(), ScenarioError> {
    for token in &scenario.tokens {
        let at = build(game, "tokens.room", &token.room, rng)?;
        game.place_token(at, &token.token);
    }
    Ok(())
}

/// Builds the house and party, explores it a while, and starts the haunt the scenario
/// names. What a player could not do is done as the director: straight on the game.
fn set_up(
    data: &GameData,
    scenario: &Scenario,
    seed: u64,
    record: &mut Record,
) -> Result<Play, ScenarioError> {
    let mut rng = fastrand::Rng::with_seed(seed);
    let chosen = cast(data, scenario, &mut rng)?;
    let mut game = Game::new(data, &chosen, 1, &mut rng)?;
    game.manual_monsters = scenario
        .manual_monsters
        .unwrap_or_else(|| seed.is_multiple_of(2));
    game.tick(0.0, &mut rng);
    let mut play = Play::new(game, rng)?;
    record.say(format!(
        "seed {seed}: {}",
        play.client
            .party
            .iter()
            .map(|member| member.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    ));
    record.observe(&mut play);

    let start = scenario.start(data)?;
    play.director(|game, rng| {
        if let (Some(start), Some(haunt)) = (&start, &scenario.haunt) {
            // A room of the chart's that does not fit is only its name; one asked for by
            // name has to be there.
            if game.build_room(&start.room, rng).is_none() && haunt.room.is_some() {
                return Err(ScenarioError::NoFit {
                    field: "haunt.room",
                    room: start.room.clone(),
                });
            }
        }
        for room in &scenario.rooms {
            build(game, "rooms", room, rng)?;
        }
        for setup in &scenario.characters {
            if let Some(room) = &setup.at {
                build(game, "characters.at", room, rng)?;
            }
            for item in &setup.items {
                reserve(game, item, rng)?;
            }
        }
        Ok(())
    })?;

    let (Some(start), Some(haunt)) = (start, &scenario.haunt) else {
        play.director(|game, rng| {
            equip(game, scenario, rng)?;
            place_tokens(game, scenario, rng)?;
            game.step(rng);
            Ok::<(), ScenarioError>(())
        })?;
        record.observe(&mut play);
        return Ok(play);
    };

    let omen_given = scenario
        .characters
        .iter()
        .any(|setup| setup.items.contains(&start.omen));
    let warm_up = play.director(|game, rng| {
        if !omen_given {
            reserve(game, &start.omen, rng)?;
        }
        Ok::<u32, ScenarioError>(scenario.warm_up.unwrap_or_else(|| rng.u32(40..200)))
    })?;
    record.say(format!("-- exploring for {warm_up} moves"));
    for _ in 0..warm_up {
        explore(&mut play, record);
    }
    for _ in 0..30 {
        if !busy(&play.client) {
            break;
        }
        explore(&mut play, record);
    }

    let wanted = haunt
        .revealer
        .as_deref()
        .and_then(|id| seat(&play.client, id));
    if let Some(wanted) = wanted {
        for _ in 0..200 {
            if busy(&play.client) {
                explore(&mut play, record);
            } else if play.client.active == wanted {
                break;
            } else {
                play.director(|game, _| game.omens_drawn = 0);
                if let Err(reason) = play.send(Command::EndTurn) {
                    tracing::warn!(reason, "the turn could not be ended");
                }
                settle(&mut play);
                record.observe(&mut play);
            }
        }
    }
    let revealer = wanted.unwrap_or(play.client.active);

    record.say(format!(
        "-- the haunt: {} reveals it",
        name(&play.client, revealer)
    ));
    play.director(|game, rng| {
        equip(game, scenario, rng)?;
        if !omen_given {
            game.grant(revealer, &start.omen);
        }
        let placed = scenario
            .characters
            .iter()
            .any(|setup| setup.at.is_some() && seat(game, &setup.id) == Some(revealer));
        if !placed && let Some(at) = game.house.find(&start.room) {
            game.place_explorer(revealer, at, rng);
        }
        let held = game
            .party
            .iter()
            .flat_map(|member| member.inventory.items())
            .filter(|item| item.omen)
            .count() as u32;
        game.omens_drawn = held.max(1);
        game.begin_haunt(haunt.number, revealer, &start.omen, &start.room, rng);
        game.step(rng);
        Ok::<(), ScenarioError>(())
    })?;
    record.observe(&mut play);
    Ok(play)
}

/// Adds what the scenario puts in once the haunt has begun.
fn add_to_haunt(
    play: &mut Play,
    scenario: &Scenario,
    record: &mut Record,
) -> Result<(), ScenarioError> {
    let Some(haunt) = &scenario.haunt else {
        return Ok(());
    };
    play.director(|game, rng| {
        place_tokens(game, scenario, rng)?;
        // In order, as setting one can end the haunt.
        let counters: BTreeMap<_, _> = haunt.counters.iter().collect();
        for (id, &value) in counters {
            game.set_counter(id, value);
        }
        for monster in &haunt.monsters {
            let (area, pos) = build(game, "haunt.monsters.room", &monster.room, rng)?;
            game.spawn_haunt_monster(&monster.id, area, pos, monster.count.unwrap_or(1));
        }
        game.step(rng);
        Ok::<(), ScenarioError>(())
    })?;
    record.observe(play);
    Ok(())
}

fn run(
    data: &GameData,
    scenario: &Scenario,
    seed: u64,
    record: &mut Record,
) -> Result<Ending, ScenarioError> {
    let mut play = set_up(data, scenario, seed, record)?;
    let mut limit = scenario.max_moves.unwrap_or(MAX_MOVES);
    let mut begun = false;
    let mut last = String::new();
    let mut same = 0;
    let mut moves = 0;
    while !play.client.is_over() {
        // Once the haunt is there and has asked what it has to.
        let opening = play.client.card.is_some() || play.client.asking().is_some();
        if !begun && play.client.haunt_started() && !opening {
            begun = true;
            record.take_start(&play.client);
            add_to_haunt(&mut play, scenario, record)?;
            // A game played from the start has its moves counted anew for the haunt.
            limit = limit.saturating_add(moves);
            continue;
        }
        if moves >= limit {
            return Ok(Ending::MoveLimit);
        }
        moves += 1;
        let line = act(&mut play);
        record.say(line);
        settle(&mut play);
        record.observe(&mut play);
        let now = fingerprint(&play.client);
        same = if now == last { same + 1 } else { 0 };
        last = now;
        if same >= STUCK {
            return Ok(Ending::Stuck(diagnosis(&play.client)));
        }
    }
    if !begun {
        record.take_start(&play.client);
    }
    Ok(match play.client.outcome() {
        Some(outcome) => Ending::Won {
            side: outcome.winners,
            reason: outcome.reason.clone(),
        },
        None => Ending::MoveLimit,
    })
}

/// Plays one seed of the scenario. A panic in the game is caught and reported as how the
/// game ended.
pub fn play(data: &GameData, scenario: &Scenario, seed: u64) -> Result<Report, ScenarioError> {
    scenario.validate(data)?;
    let mut record = Record::default();
    let ending = catch_unwind(AssertUnwindSafe(|| run(data, scenario, seed, &mut record)));
    let ending = match ending {
        Ok(ending) => ending?,
        Err(payload) => {
            let message = payload
                .downcast_ref::<&str>()
                .map(|&message| message.to_owned())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "no message".to_owned());
            Ending::Panicked(message)
        }
    };
    record.say(format!("*** {ending}"));
    Ok(Report {
        seed,
        log: record.log,
        ending,
        start: record.start,
        rounds: record.rounds,
        counters: record.counters,
    })
}
