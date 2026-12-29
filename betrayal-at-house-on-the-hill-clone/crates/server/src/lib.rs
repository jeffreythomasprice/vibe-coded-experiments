//! The server: it owns the game and its dice, says who may do what, and tells each seat
//! what happened. Clients only ever send [`Command`]s and read [`ServerMessage`]s.
//!
//! There is no network yet. A [`LocalHost`] runs the server in the same program, and the
//! [`LocalConnection`]s it hands out pass every message through JSON in debug builds, so
//! that anything that could not cross a wire is found now.

mod local;

use std::collections::VecDeque;

use data::GameData;
use protocol::{Command, DEFAULT_SEAT_NAME, SeatId, SeatInfo, ServerMessage};
use rules::game::{Game, GameError, GameView, Viewer};
use thiserror::Error;

pub use local::{LocalConnection, LocalHost};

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
        let mut game = Game::new(data, chosen, today, &mut rng)?;
        // The traitor's player moves the monsters.
        game.manual_monsters = true;
        Ok(Self::around(game, rng))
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
        let mut server = Self {
            game,
            rng,
            seats: vec![seat],
        };
        server.collect();
        (server, id)
    }

    /// Starts haunt `number` now, for looking at it: a debugging aid only.
    pub fn force_haunt(&mut self, number: u32) {
        tracing::warn!(number, "the haunt is forced");
        self.game.force_haunt_number(number, 0, &mut self.rng);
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
        self.collect();
        ids
    }

    pub fn seats(&self) -> Vec<SeatInfo> {
        self.seats.iter().map(|seat| seat.info.clone()).collect()
    }

    /// Does what a seat asks, if it may. The result of it comes to the seats as messages.
    pub fn handle(&mut self, seat: SeatId, command: Command) -> Result<(), CommandError> {
        tracing::debug!(%seat, ?command, "received command");
        let result = self.dispatch(seat, command.clone());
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
        self.collect();
        result
    }

    /// Lets time pass: figures walk and wander, and what waits on them goes on.
    pub fn tick(&mut self, dt: f32) {
        self.game.tick(dt, &mut self.rng);
        self.game.step(&mut self.rng);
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
        }
    }

    /// The character whose turn it is to do what a command does.
    fn actor(&self, command: &Command) -> usize {
        let asked = || self.game.asking().map(|ask| ask.chooser);
        match command {
            // An open card is its owner's, even on someone else's turn.
            Command::Pick(_) | Command::Answer(_) => self
                .game
                .who_picks()
                .or_else(|| self.game.card_owner())
                .unwrap_or(self.game.active),
            Command::Dismiss | Command::DeclineCard => {
                self.game.card_owner().unwrap_or(self.game.active)
            }
            Command::PickHauntRoom { .. } | Command::AttackChoose { .. } => {
                asked().unwrap_or(self.game.active)
            }
            // A room put down where a question says is turned by whoever is asked.
            Command::Turn { .. } if self.game.asking().is_some_and(|ask| ask.placing.is_some()) => {
                asked().unwrap_or(self.game.active)
            }
            _ => self.game.active,
        }
    }

    fn dispatch(&mut self, seat: SeatId, command: Command) -> Result<(), CommandError> {
        let info = &self
            .seats
            .iter()
            .find(|each| each.info.id == seat)
            .ok_or(CommandError::NoSuchSeat)?
            .info;
        let actor = self.actor(&command);
        if !info.members.contains(&actor) {
            let name = self
                .game
                .party
                .get(actor)
                .map_or_else(|| "that".to_owned(), |member| member.name.clone());
            return Err(CommandError::NotYours(name));
        }
        let rng = &mut self.rng;
        let game = &mut self.game;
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
        }
        Ok(())
    }
}

/// For tests and tools that need the whole game, which no client ever may have.
#[cfg(any(test, feature = "inspect"))]
impl Server {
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
        &mut self.game
    }

    /// The game and the dice it uses, for a scenario to arrange what no player could.
    pub fn director(&mut self) -> (&mut Game, &mut fastrand::Rng) {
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
}
