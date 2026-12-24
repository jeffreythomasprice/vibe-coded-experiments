//! Haunt 40, Buried Alive.

use data::{Area, Stat};

use super::Room;
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript};
use crate::haunt::Role;

const BOARD: &str = "spirit_board_card";
const SEARCH: &str = "search_grave";
const DIG: &str = "dig_grave";
const ASK: &str = "ask_board";
/// The basement rooms there are at least to hide in.
const ROOMS: usize = 5;

#[derive(Default)]
pub(super) struct Buried {
    grave: Option<Room>,
    /// Rooms searched this turn.
    searched: Vec<Room>,
}

impl Buried {
    fn basement(game: &Game) -> Vec<Room> {
        game.open_rooms()
            .into_iter()
            .filter(|room| room.1 == Area::Basement)
            .map(|room| (room.1, room.2))
            .collect()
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
        let ids: Vec<String> = game
            .data
            .rooms
            .iter()
            .filter(|room| room.areas.contains(&Area::Basement))
            .map(|room| room.id.clone())
            .collect();
        for id in ids {
            if Self::basement(game).len() >= ROOMS {
                break;
            }
            game.build_room(&id, rng);
        }
        self.grave = rng.choice(Self::basement(game));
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
