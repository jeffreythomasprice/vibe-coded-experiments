//! Rooms that are ruined (burnt, swallowed or fallen in) and how ruin spreads.

use data::{Area, Stat};

use super::Room;
use crate::game::{Game, RollCard, RollDice};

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

/// Ruins the room. With `leap`, those in it roll Speed 4+ on a card to jump clear through a
/// door; the room is lost once the last of them has rolled.
pub(super) fn ruin(game: &mut Game, at: Room, what: &str, leap: bool, _rng: &mut fastrand::Rng) {
    if leap {
        let inside: Vec<usize> = (0..game.party.len())
            .filter(|&member| !game.party[member].dead && game.room_of(member) == Some(at))
            .collect();
        for (place, &member) in inside.iter().enumerate() {
            let last = u8::from(place + 1 == inside.len());
            game.roll_card(
                RollCard::new(
                    format!(
                        "{}leap:{member}:{last}:{}:{what}",
                        crate::game::ENGINE,
                        crate::game::place_key(at)
                    ),
                    member,
                    "Leap clear",
                    RollDice::Trait(Stat::Speed, 0),
                )
                .text(format!(
                    "The room {what}. A roll of 4+ gets you out through a door."
                ))
                .pass(4, "You leap clear", "You cannot get out"),
            );
        }
        if !inside.is_empty() {
            return;
        }
    }
    game.close_room(at, what);
}
