//! Haunt 22, The Abyss Gazes Back. Which rooms go is chosen by the game.

use data::{Area, CardKind};

use super::{Room, ruin};
use crate::game::{Game, HauntOption, HauntScript};
use crate::haunt::Role;

const SACRIFICE: &str = "sacrifice_symbol";

#[derive(Default)]
pub(super) struct Abyss {
    start: Option<Room>,
    begun: bool,
}

impl Abyss {
    /// The next room to go: beside the Abyss, or else on the lowest floor still standing.
    fn next(game: &Game, rng: &mut fastrand::Rng) -> Option<Room> {
        rng.choice(ruin::frontier(game)).or_else(|| {
            [Area::Basement, Area::GroundFloor, Area::SecondFloor]
                .into_iter()
                .map(|area| ruin::floor(game, area))
                .find(|rooms| !rooms.is_empty())
                .and_then(|rooms| rng.choice(rooms))
        })
    }

    fn take(game: &mut Game, count: u32, rng: &mut fastrand::Rng) {
        for _ in 0..count {
            let Some(at) = Self::next(game, rng) else {
                return;
            };
            ruin::ruin(game, at, "is swallowed by the Abyss", true, rng);
            if game.is_over() {
                return;
            }
        }
    }
}

impl HauntScript for Abyss {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let empty: Vec<Room> = game
            .open_rooms()
            .into_iter()
            .filter(|(id, area, pos)| {
                *area == Area::Basement
                    && matches!(
                        game.room_cards.get(id).copied().flatten(),
                        Some(CardKind::Omen | CardKind::Event)
                    )
                    && (0..game.party.len()).all(|each| game.room_of(each) != Some((*area, *pos)))
            })
            .map(|(_, area, pos)| (area, pos))
            .collect();
        let found = rng.choice(empty).or_else(|| {
            let ids: Vec<String> = game
                .data
                .rooms
                .iter()
                .filter(|room| room.areas.contains(&Area::Basement))
                .map(|room| room.id.clone())
                .collect();
            for id in ids {
                if game.house.find(&id).is_none()
                    && let Some(at) = game.build_room(&id, rng)
                {
                    return Some(at);
                }
            }
            None
        });
        self.start = found;
    }

    fn turn_end(&mut self, game: &mut Game, member: usize, _role: Role, rng: &mut fastrand::Rng) {
        let traitor = game.traitor() == Some(member);
        if traitor {
            let turn = game.change_counter("turn", 1);
            if turn == 1
                && let Some(at) = self.start
            {
                self.begun = true;
                ruin::ruin(game, at, "is swallowed by the Abyss", true, rng);
            }
        }
        if !self.begun || game.counter("turn") < 2 || game.party[member].dead && !traitor {
            return;
        }
        if game.counter("held") > 0 {
            if traitor {
                game.change_counter("held", -1);
            }
            return;
        }
        let dice = match game.counter("turn") {
            ..=2 => 0,
            3 => 2,
            4 => 3,
            _ => 4,
        };
        let count = if dice == 0 {
            1
        } else {
            game.dice_roll(dice, rng)
        };
        Self::take(game, count, rng);
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let beside = game
            .room_of(member)
            .is_some_and(|at| ruin::touches(game, &game.room_id_of(member), at));
        if game.role(member) == Role::Hero && beside && game.held(member, "holy_symbol") > 0 {
            vec![HauntOption::new(
                SACRIFICE,
                "Cast the Holy Symbol into the Abyss",
            )]
        } else {
            Vec::new()
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        if id == SACRIFICE && game.take_item(member, "holy_symbol") {
            game.set_counter("held", 1);
        }
    }
}
