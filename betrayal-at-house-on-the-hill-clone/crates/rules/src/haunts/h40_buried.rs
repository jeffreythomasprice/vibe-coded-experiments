//! Haunt 40, Buried Alive.

use data::{Area, Stat};

use super::Room;
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript};
use crate::haunt::Role;

const BOARD: &str = "spirit_board_card";
const SEARCH: &str = "search_grave";
const DIG: &str = "dig_grave";
const ASK: &str = "ask_board";
const PLACE: &str = "place_basement_room";
const GRAVE: &str = "choose_grave";
/// The basement rooms there are at least to hide in.
const ROOMS: usize = 5;

#[derive(Default)]
pub(super) struct Buried {
    grave: Option<Room>,
    /// Rooms searched this turn.
    searched: Vec<Room>,
    /// The basement room drawn and waiting to be put down.
    drawn: String,
    /// A room that cannot be put anywhere: no more are drawn.
    stuck: bool,
}

impl Buried {
    fn basement(game: &Game) -> Vec<Room> {
        game.open_rooms()
            .into_iter()
            .filter(|room| room.1 == Area::Basement)
            .map(|room| (room.1, room.2))
            .collect()
    }

    /// Draws the next basement room at random and has the traitor say where it goes, or,
    /// with five there, has them write down which holds the grave.
    fn next(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let traitor = game.traitor();
        while !self.stuck && Self::basement(game).len() < ROOMS {
            let Some(tile) = game.house.draw_anywhere(Area::Basement, rng) else {
                break;
            };
            let room = tile.room.clone();
            game.house.return_tile(tile);
            self.drawn.clone_from(&room);
            let Some(traitor) = traitor else {
                game.build_room(&room, rng);
                continue;
            };
            let places: Vec<Room> = game
                .places_for_room(&room, rng)
                .into_iter()
                .filter(|place| place.0 == Area::Basement)
                .collect();
            let prompt = format!(
                "Where does the {} go? ({} basement rooms so far)",
                room.replace('_', " "),
                Self::basement(game).len()
            );
            if game.ask_build(traitor, PLACE, &prompt, &room, Some(places), rng) {
                return;
            }
            if game.build_room(&room, rng).is_none() {
                break;
            }
        }
        let rooms = Self::basement(game);
        match traitor.filter(|_| !rooms.is_empty()) {
            Some(traitor) => {
                game.ask_room(
                    traitor,
                    GRAVE,
                    "Secretly choose the room the grave is in",
                    rooms,
                    Vec::new(),
                );
                game.ask_in_secret();
            }
            None => self.grave = rng.choice(rooms),
        }
    }

    fn found(game: &mut Game) {
        game.set_counter("found", 1);
        game.notice("The grave is found");
        if let Some(holder) = game.holder_of(BOARD) {
            game.take_item(holder, BOARD);
        }
    }
}

impl HauntScript for Buried {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        self.next(game, rng);
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: Room,
        _member: usize,
        rng: &mut fastrand::Rng,
    ) {
        match key {
            PLACE => {
                let drawn = self.drawn.clone();
                if !game.build_room_at(&drawn, at, rng) && game.build_room(&drawn, rng).is_none() {
                    self.stuck = true;
                }
                self.next(game, rng);
            }
            GRAVE => self.grave = Some(at),
            _ => {}
        }
    }

    fn turn_start(
        &mut self,
        _game: &mut Game,
        _member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        self.searched.clear();
    }

    /// The air runs out.
    fn turn_end(&mut self, game: &mut Game, member: usize, _role: Role, rng: &mut fastrand::Rng) {
        if game.traitor() != Some(member) {
            return;
        }
        let turn = u32::try_from(game.change_counter("turn", 1)).unwrap_or(0);
        let harm = game.dice_roll(turn.min(cards::dice::MAX_DICE), rng);
        game.change_counter("harm", i64::from(harm));
        game.check_outcome();
    }

    /// The traitor who wins the Board by force breaks it.
    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        match (fight.winner, fight.loser) {
            (Foe::Explorer(_), Foe::Explorer(victim))
                if fight.margin >= 2 && game.role(victim) == Role::Hero =>
            {
                game.take_item(victim, BOARD)
            }
            _ => false,
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if game.role(member) != Role::Hero {
            return actions;
        }
        let here = game.room_of(member);
        if game.counter("found") == 0 {
            if here.is_some_and(|here| here.0 == Area::Basement && !self.searched.contains(&here)) {
                actions.push(HauntOption::new(
                    SEARCH,
                    "Search for the grave (Knowledge 3+)",
                ));
            }
            if game.held(member, BOARD) > 0 && !game.acted(ASK) {
                actions.push(HauntOption::new(
                    ASK,
                    "Ask the Spirit Board (ends the turn)",
                ));
            }
        } else if here == self.grave && !game.acted(DIG) {
            actions.push(HauntOption::new(DIG, "Dig (Might 4+)"));
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        match id {
            SEARCH => {
                let Some(here) = game.room_of(member) else {
                    return;
                };
                self.searched.push(here);
                if game.trait_roll(member, Stat::Knowledge, 0, rng) >= 3 {
                    if Some(here) == self.grave {
                        Self::found(game);
                    } else {
                        game.notice("Nobody is buried here");
                    }
                }
            }
            DIG => {
                if game.trait_roll(member, Stat::Might, 0, rng) >= 4 {
                    game.change_counter("dug", 1);
                    game.check_outcome();
                }
            }
            ASK => {
                match game.trait_roll(member, Stat::Sanity, 0, rng) {
                    5 | 6 => {
                        let healed = game.dice_roll(2, rng);
                        game.change_counter("harm", -i64::from(healed));
                    }
                    7.. => Self::found(game),
                    _ => game.notice("The Board says nothing"),
                }
                game.end_turn_soon();
            }
            _ => {}
        }
    }
}
