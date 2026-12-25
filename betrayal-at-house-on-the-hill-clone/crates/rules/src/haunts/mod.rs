//! The code of the haunts whose rules data alone cannot say. Each runs beside the script
//! for the haunt's data (`DataScript`), which does its setup, actions' results and goals.

// An arm's `if` often rolls dice; as a match guard that would be hidden.
#![allow(clippy::collapsible_match)]

use data::{Area, Winner};
use house::Pos;

use crate::game::{Game, HauntScript, Outcome};

mod door;
mod grab;
mod h01_mummy;
mod h02_seance;
mod h03_frog;
mod h04_web;
mod h05_werewolf;
mod h06_eye;
mod h07_ivy;
mod h08_banshee;
mod h09_dance;
mod h10_family;
mod h11_specters;
mod h12_twins;
mod h13_dream;
mod h14_stars;
mod h15_dragon;
mod h16_phantom;
mod h17_wind;
mod h18_united;
mod h19_portrait;
mod h20_bride;
mod h21_living_dead;
mod h22_abyss;
mod h23_tentacles;
mod h24_bats;
mod h25_voodoo;
mod h26_piper;
mod h27_blob;
mod h28_solomon;
mod h29_frankenstein;
mod h30_dracula;
mod h31_airborne;
mod h32_lost;
mod h33_darkness;
mod h34_collars;
mod h35_small;
mod h36_flood;
mod h37_checkmate;
mod h38_hellbeasts;
mod h39_heir;
mod h40_buried;
mod h41_invisible;
mod h42_hero;
mod h43_sickness;
mod h44_aging;
mod h45_tick;
mod h46_feast;
mod h47_worm;
mod h48_jack;
mod h49_souls;
mod h50_treasure;
mod ruin;

/// The code of the haunt with this number, if it has any.
pub(crate) fn script_for(number: u32) -> Option<Box<dyn HauntScript>> {
    Some(match number {
        1 => Box::new(h01_mummy::Mummy),
        2 => Box::new(h02_seance::Seance::default()),
        8 => Box::new(h08_banshee::Banshee::default()),
        16 => Box::new(h16_phantom::Phantom::default()),
        26 => Box::new(h26_piper::Piper::default()),
        28 => Box::new(h28_solomon::Solomon::default()),
        33 => Box::new(h33_darkness::Darkness::default()),
        38 => Box::new(h38_hellbeasts::Hellbeasts::default()),
        5 => Box::new(h05_werewolf::Werewolf::default()),
        15 => Box::new(h15_dragon::Dragon::default()),
        21 => Box::new(h21_living_dead::LivingDead::default()),
        23 => Box::new(h23_tentacles::Tentacles::default()),
        24 => Box::new(h24_bats::Bats::default()),
        29 => Box::new(h29_frankenstein::Frankenstein::default()),
        30 => Box::new(h30_dracula::Dracula::default()),
        48 => Box::new(h48_jack::Jack),
        3 => Box::new(h03_frog::Frog::default()),
        4 => Box::new(h04_web::Web::default()),
        6 => Box::new(h06_eye::Eye::default()),
        7 => Box::new(h07_ivy::Ivy::default()),
        10 => Box::new(h10_family::Family::default()),
        11 => Box::new(h11_specters::Specters::default()),
        13 => Box::new(h13_dream::Dream::default()),
        35 => Box::new(h35_small::Small::default()),
        14 => Box::new(h14_stars::Stars::default()),
        17 => Box::new(h17_wind::Wind::default()),
        19 => Box::new(h19_portrait::Portrait::default()),
        20 => Box::new(h20_bride::Bride::default()),
        25 => Box::new(h25_voodoo::Voodoo::default()),
        37 => Box::new(h37_checkmate::Checkmate::default()),
        40 => Box::new(h40_buried::Buried::default()),
        45 => Box::new(h45_tick::Tick::default()),
        9 => Box::new(h09_dance::Dance),
        12 => Box::new(h12_twins::Twins::default()),
        34 => Box::new(h34_collars::Collars::default()),
        39 => Box::new(h39_heir::Heir::default()),
        41 => Box::new(h41_invisible::Invisible::default()),
        43 => Box::new(h43_sickness::Sickness::default()),
        44 => Box::new(h44_aging::Aging::default()),
        49 => Box::new(h49_souls::Souls::default()),
        18 => Box::new(h18_united::United::default()),
        22 => Box::new(h22_abyss::Abyss::default()),
        27 => Box::new(h27_blob::Blob::default()),
        31 => Box::new(h31_airborne::Airborne::default()),
        32 => Box::new(h32_lost::Lost::default()),
        36 => Box::new(h36_flood::Flood::default()),
        42 => Box::new(h42_hero::Hero::default()),
        46 => Box::new(h46_feast::Feast::default()),
        47 => Box::new(h47_worm::Worm::default()),
        50 => Box::new(h50_treasure::Treasure::default()),
        _ => return None,
    })
}

/// A room, by where it is.
pub(crate) type Room = (Area, Pos);

/// The heroes win for this reason.
pub(crate) fn heroes_win(reason: &str) -> Outcome {
    Outcome::new(Winner::Heroes, reason)
}

/// The traitor wins for this reason.
pub(crate) fn traitor_wins(reason: &str) -> Outcome {
    Outcome::new(Winner::Traitor, reason)
}

/// The rooms of a floor (or of the whole house) with their walking distance from `from`,
/// the farthest first. Those that cannot be walked to count as farthest of all.
pub(crate) fn by_distance(game: &Game, from: Room, area: Option<Area>) -> Vec<(u32, Room)> {
    let mut rooms: Vec<(u32, Room)> = game
        .open_rooms()
        .into_iter()
        .filter(|&(_, floor, _)| area.is_none_or(|area| area == floor))
        .map(|(_, floor, pos)| {
            let room = (floor, pos);
            (game.rooms_between(from, room).unwrap_or(u32::MAX), room)
        })
        .collect();
    rooms.sort_by_key(|&(distance, _)| std::cmp::Reverse(distance));
    rooms
}

/// A room at least this far from `from`, or else one of the farthest there is.
pub(crate) fn far_room(
    rooms: &[(u32, Room)],
    at_least: u32,
    rng: &mut fastrand::Rng,
) -> Option<Room> {
    let farthest = rooms.first()?.0;
    let wanted = at_least.min(farthest);
    let far: Vec<Room> = rooms
        .iter()
        .filter(|&&(distance, _)| distance >= wanted)
        .map(|&(_, room)| room)
        .collect();
    rng.choice(far)
}
