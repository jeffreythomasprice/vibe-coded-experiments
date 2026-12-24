//! Haunt 8, Wail of the Banshee. The Banshee goes its own way; where the traitor has a
//! choice to make for it, it heads for the heroes.

use data::{Area, DamageKind, Stat};
use house::Pos;
use rooms::Side;

use super::{Room, by_distance};
use crate::game::{Game, HauntScript};

pub(super) struct Banshee;

/// The sides a turn to the left, straight on and a turn to the right of a heading.
fn turns(heading: Side) -> [Side; 4] {
    let sides = [Side::North, Side::East, Side::South, Side::West];
    let at = sides.iter().position(|&side| side == heading).unwrap_or(0);
    let turned = |by: usize| sides[(at + by) % 4];
    // Left, straight, right and back.
    [turned(3), turned(0), turned(1), turned(2)]
}

fn side_to(from: Pos, to: Pos) -> Option<Side> {
    [Side::North, Side::East, Side::South, Side::West]
        .into_iter()
        .find(|&side| from.neighbor(side) == to)
}

impl Banshee {
    fn heroes_in(game: &Game, room: Room) -> usize {
        game.heroes()
            .into_iter()
            .filter(|&hero| game.room_of(hero) == Some(room))
            .count()
    }

    /// The first room on the way to the nearest hero.
    fn towards_heroes(game: &Game, from: Room) -> Option<Room> {
        game.rooms_beside(from, false)
            .into_iter()
            .min_by_key(|&room| {
                game.heroes()
                    .into_iter()
                    .filter_map(|hero| game.room_of(hero))
                    .filter_map(|at| game.rooms_between(room, at))
                    .min()
                    .unwrap_or(u32::MAX)
            })
    }

    fn wail(game: &mut Game, room: Room, rng: &mut fastrand::Rng) {
        for hero in 0..game.party.len() {
            if game.party[hero].dead
                || game.room_of(hero) != Some(room)
                || game.held(hero, "spirit_board_card") > 0
            {
                continue;
            }
            let rolled = game.trait_roll(hero, Stat::Sanity, 0, rng);
            let dice = match rolled {
                6.. => 1,
                3..6 => 2,
                _ => 4,
            };
            let damage = game.dice_roll(dice, rng);
            game.damage(hero, DamageKind::Mental, damage);
        }
    }

    /// The way it goes on, keeping to the turn it rolled.
    fn next(game: &Game, from: Room, heading: Side, mode: u32) -> Option<(Room, Side)> {
        let [left, straight, right, back] = turns(heading);
        let order = match mode {
            1 => [left, straight, right, back],
            3 => [right, straight, left, back],
            _ => [straight, left, right, back],
        };
        let beside = game.rooms_beside(from, false);
        order.into_iter().find_map(|side| {
            beside
                .iter()
                .copied()
                .find(|&(area, pos): &(Area, Pos)| area == from.0 && pos == from.1.neighbor(side))
                .map(|room| (room, side))
        })
    }
}

impl HauntScript for Banshee {
    fn monster_turn(&mut self, game: &mut Game, token: u32, rng: &mut fastrand::Rng) {
        let Some(mut at) = game.monster_room(token) else {
            return;
        };
        let steps = game.dice_roll(8, rng);
        let mode = game.dice_roll(2, rng);
        if steps == 0 {
            return;
        }
        if mode == 0 {
            // Anywhere within eight rooms, passing through nothing.
            let target = by_distance(game, at, None)
                .into_iter()
                .filter(|&(distance, _)| distance <= 8)
                .map(|(_, room)| room)
                .max_by_key(|&room| Self::heroes_in(game, room));
            if let Some(room) = target {
                game.move_monster(token, room);
                Self::wail(game, room, rng);
            }
            return;
        }
        let mut heading = None;
        let mut wailed: Vec<Room> = Vec::new();
        for _ in 0..steps {
            let step = match (heading, mode) {
                (Some(heading), 1..=3) => Self::next(game, at, heading, mode),
                _ => Self::towards_heroes(game, at).map(|room| {
                    let side = side_to(at.1, room.1).unwrap_or(Side::North);
                    (room, side)
                }),
            };
            let Some((room, side)) = step else {
                break;
            };
            at = room;
            heading = Some(side);
            game.move_monster(token, room);
            // When the traitor steers it, its wail reaches each only once.
            if mode != 4 || !wailed.contains(&room) {
                wailed.push(room);
                Self::wail(game, room, rng);
            }
        }
    }
}
