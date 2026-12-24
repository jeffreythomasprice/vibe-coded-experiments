//! Haunt 50, Treasure Hunt. Nobody is the traitor and one hero alone wins. Clues are kept
//! by whoever finds them and do not change hands.

use data::{Area, DamageKind, Stat};
use house::Pos;

use super::{Room, heroes_win, ruin};
use crate::game::{Game, HauntOption, HauntScript};
use crate::haunt::Role;

const CLUE: &str = "clue_token";
const SEARCH: &str = "search_treasure";
const CLUES: u32 = 20;

#[derive(Default)]
pub(super) struct Treasure {
    /// Clues not yet put down.
    spare: Vec<u32>,
    /// The clue of each room that has one, and whether it has been taken.
    rooms: Vec<(Room, u32, bool)>,
    /// Whose clue each is.
    held: Vec<(usize, u32)>,
    /// Those the poison dart has struck.
    poisoned: Vec<usize>,
}

impl Treasure {
    fn place(&mut self, game: &mut Game, at: Room) {
        if self.rooms.iter().any(|room| room.0 == at) {
            return;
        }
        if let Some(clue) = self.spare.pop() {
            self.rooms.push((at, clue, false));
            game.tokens.entry(at).or_default().push(CLUE.to_owned());
        }
    }

    fn symbol(game: &Game, id: &str) -> bool {
        game.room_cards.get(id).copied().flatten().is_some()
    }

    /// What the member's clues add in the room they are in.
    fn bonus(&self, game: &Game, member: usize) -> u32 {
        let room = game.room_id_of(member);
        let at = game.room_of(member);
        let window = at.is_some_and(|at| {
            game.house
                .board(at.0)
                .is_some_and(|board| board.has_outside_window(at.1))
        });
        let value = |stat: Stat| game.party[member].stats.get(stat).value().unwrap_or(0);
        let in_any = |ids: &[&str]| ids.contains(&room.as_str());
        self.held
            .iter()
            .filter(|each| each.0 == member && each.1 <= 16)
            .map(|&(_, clue)| {
                1 + match clue {
                    1 if in_any(&["catacombs"]) => 7,
                    2 if in_any(&["wine_cellar"]) => 7,
                    3 if in_any(&["library"]) => 7,
                    4 if in_any(&["dining_room"]) => 7,
                    5 if in_any(&["conservatory", "underground_lake"]) => 6,
                    6 if in_any(&["crypt", "chapel"]) => 6,
                    7 if in_any(&["attic", "kitchen", "storeroom", "larder"]) => 5,
                    8 if at.is_some_and(|at| at.0 == Area::Basement) => 4,
                    9 => 3,
                    10 if in_any(&["research_laboratory", "operating_laboratory"]) => {
                        value(Stat::Knowledge)
                    }
                    11 if in_any(&["organ_room"]) => value(Stat::Knowledge),
                    12 if in_any(&["game_room"]) => value(Stat::Knowledge),
                    13 if in_any(&["statuary_corridor"]) => value(Stat::Might),
                    14 if in_any(&["furnace_room"]) => value(Stat::Sanity),
                    15 if window || in_any(&["tower", "balcony"]) => 6,
                    16 if in_any(&["chasm"]) => value(Stat::Might).max(value(Stat::Sanity)),
                    _ => 0,
                }
            })
            .sum()
    }

    fn deadly(&self, game: &Game, member: usize) -> bool {
        let room = game.room_id_of(member);
        let has = |clue| self.held.contains(&(member, clue));
        (has(15) && ["tower", "balcony"].contains(&room.as_str())) || (has(16) && room == "chasm")
    }

    fn found(&mut self, game: &mut Game, member: usize, clue: u32, rng: &mut fastrand::Rng) {
        self.held.push((member, clue));
        game.notice(format!("{} finds clue {clue}", game.name_of(member)));
        match clue {
            17 => self.poisoned.push(member),
            18 => {
                if game.trait_roll(member, Stat::Speed, 0, rng) < 4 {
                    let harm = game.dice_roll(3, rng);
                    game.damage(member, DamageKind::Physical, harm);
                }
            }
            19 => {
                let floor = game.room_of(member).map(|at| at.0);
                for each in game.heroes() {
                    if game.room_of(each).map(|at| at.0) == floor
                        && game.trait_roll(each, Stat::Might, 0, rng) < 3
                    {
                        let harm = game.dice_roll(3, rng);
                        game.damage(each, DamageKind::Physical, harm);
                    }
                }
            }
            20 => {
                if game.trait_roll(member, Stat::Knowledge, 0, rng) >= 5 {
                    for _ in 0..2 {
                        if let Some(extra) = self.spare.pop() {
                            self.held.push((member, extra));
                        }
                    }
                } else {
                    let harm = game.dice_roll(4, rng);
                    game.damage(member, DamageKind::Physical, harm);
                }
            }
            _ => {}
        }
    }

    /// The upper floor falls first, then the ground floor, and the basement with it.
    fn collapse(game: &mut Game, rng: &mut fastrand::Rng) {
        let started = game.change_counter("collapsed", 1) > 1;
        let floor = [Area::SecondFloor, Area::GroundFloor]
            .into_iter()
            .map(|area| ruin::floor(game, area))
            .find(|rooms| !rooms.is_empty());
        let Some(floor) = floor else {
            for at in ruin::floor(game, Area::Basement) {
                ruin::ruin(game, at, "is buried", false, rng);
            }
            return;
        };
        let near: Vec<Room> = ruin::frontier(game)
            .into_iter()
            .filter(|room| floor.contains(room))
            .collect();
        let empty: Vec<Room> = floor
            .iter()
            .copied()
            .filter(|&at| (0..game.party.len()).all(|each| game.room_of(each) != Some(at)))
            .collect();
        let pick = if started && !near.is_empty() {
            rng.choice(near)
        } else {
            rng.choice(empty).or_else(|| rng.choice(floor))
        };
        if let Some(at) = pick {
            ruin::ruin(game, at, "collapses", false, rng);
        }
    }
}

impl HauntScript for Treasure {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        self.spare = (1..=CLUES).collect();
        rng.shuffle(&mut self.spare);
        for (id, area, pos) in game.open_rooms() {
            if Self::symbol(game, &id) {
                self.place(game, (area, pos));
            }
        }
    }

    fn on_room_discovered(
        &mut self,
        game: &mut Game,
        area: Area,
        pos: Pos,
        _rng: &mut fastrand::Rng,
    ) {
        if Self::symbol(game, &game.room_name(area, pos)) {
            self.place(game, (area, pos));
        }
    }

    fn turn_start(
        &mut self,
        game: &mut Game,
        member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        if self.poisoned.contains(&member) {
            game.damage(member, DamageKind::Physical, 1);
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let here = game.room_of(member);
        let clued = self.rooms.iter().any(|room| Some(room.0) == here);
        if clued && game.moves_left > 0 {
            vec![HauntOption::new(SEARCH, "Search for the treasure (1 move)")]
        } else {
            Vec::new()
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        if id != SEARCH {
            return;
        }
        game.moves_left = game.moves_left.saturating_sub(1);
        let bonus = self.bonus(game, member);
        let total = game.trait_roll(member, Stat::Knowledge, 0, rng) + bonus;
        game.notice(format!("The search comes to {total}"));
        if total < 13 && self.deadly(game, member) {
            game.kill(member);
            return;
        }
        match total {
            0 => {
                let harm = game.dice_roll(2, rng);
                game.damage(member, DamageKind::Physical, harm);
            }
            1..=3 => {}
            4..=12 => {
                let here = game.room_of(member);
                let clue = self
                    .rooms
                    .iter_mut()
                    .find(|room| Some(room.0) == here && !room.2)
                    .map(|room| {
                        room.2 = true;
                        room.1
                    });
                if let Some(clue) = clue {
                    self.found(game, member, clue, rng);
                }
            }
            13..=15 => Self::collapse(game, rng),
            _ => {
                let name = game.name_of(member);
                game.finish(heroes_win(&format!("{name} finds the treasure")));
            }
        }
    }
}
