//! Rooms that are ruined (burnt, swallowed or fallen in) and how ruin spreads.

use data::{Area, Stat};

use super::Room;
use crate::game::Game;

/// Rooms joined from one floor to another, which ruin passes along.
const LINKS: [(&str, &str); 4] = [
    ("stairs_from_basement", "foyer"),
    ("coal_chute", "basement_landing"),
    ("collapsed_room", "basement_landing"),
    ("grand_staircase", "upper_landing"),
];

pub(super) fn standing(game: &Game) -> Vec<(String, Room)> {
    game.open_rooms()
        .into_iter()
        .map(|(id, area, pos)| (id, (area, pos)))
        .collect()
}

fn ruined_id(game: &Game, id: &str) -> bool {
    game.house.find(id).is_some_and(|at| game.is_closed(at))
}

/// Whether the standing room is next to a ruined one, with or without doors.
pub(super) fn touches(game: &Game, id: &str, at: Room) -> bool {
    near(game, id, at, false)
}

/// As [`touches`], but only through a door that meets one.
pub(super) fn touches_by_door(game: &Game, id: &str, at: Room) -> bool {
    near(game, id, at, true)
}

fn near(game: &Game, id: &str, at: Room, door: bool) -> bool {
    let beside = game.house.board(at.0).is_some_and(|board| {
        board
            .adjacent(at.1, door)
            .iter()
            .any(|&pos| game.is_closed((at.0, pos)))
    });
    beside
        || LINKS.iter().any(|&(one, two)| {
            (one == id && ruined_id(game, two)) || (two == id && ruined_id(game, one))
        })
}

/// The standing rooms ruin can spread to.
pub(super) fn frontier(game: &Game) -> Vec<Room> {
    standing(game)
        .into_iter()
        .filter(|(id, at)| touches(game, id, *at))
        .map(|(_, at)| at)
        .collect()
}

pub(super) fn floor(game: &Game, area: Area) -> Vec<Room> {
    standing(game)
        .into_iter()
        .filter(|(_, at)| at.0 == area)
        .map(|(_, at)| at)
        .collect()
}

/// Ruins the room. With `leap`, those in it roll Speed 4+ to jump clear through a door.
pub(super) fn ruin(game: &mut Game, at: Room, what: &str, leap: bool, rng: &mut fastrand::Rng) {
    if leap {
        let ways = game.rooms_beside(at, false);
        for member in 0..game.party.len() {
            if game.party[member].dead || game.room_of(member) != Some(at) {
                continue;
            }
            if game.trait_roll(member, Stat::Speed, 0, rng) < 4 {
                continue;
            }
            let open: Vec<Room> = ways
                .iter()
                .copied()
                .filter(|&room| !game.is_closed(room))
                .collect();
            // They are clear of the room at once; with a choice they may go further.
            let Some(&first) = open.first() else {
                continue;
            };
            game.place_explorer(member, first, rng);
            if open.len() > 1 {
                game.ask_room(
                    member,
                    crate::game::LEAP,
                    "Which room do you leap into?",
                    open,
                    Vec::new(),
                );
            }
        }
    }
    game.close_room(at, what);
}
