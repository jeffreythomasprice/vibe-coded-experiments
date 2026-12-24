//! Haunt 38, Hellbeasts.

use data::{DamageKind, Stat};

use super::Room;
use crate::game::{Game, HauntScript};

/// As many Firebats as there are tokens for.
const MOST: usize = 20;

#[derive(Default)]
pub(super) struct Hellbeasts {
    /// What was rolled for the Firebats' moves this turn.
    roll: Option<u32>,
    /// Those that have only just appeared, and stay where they are.
    born: Vec<u32>,
}

impl Hellbeasts {
    fn nest(game: &Game) -> Option<Room> {
        let haunt = game.haunt.as_ref()?;
        game.house.find(&haunt.room)
    }

    fn breed(game: &mut Game, count: usize) -> Vec<u32> {
        let room = count.min(MOST.saturating_sub(game.living_monsters("firebat").len()));
        let Some((area, pos)) = Self::nest(game) else {
            return Vec::new();
        };
        game.spawn_haunt_monster("firebat", area, pos, u32::try_from(room).unwrap_or(0))
    }
}

impl HauntScript for Hellbeasts {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        Self::breed(game, game.party.len().div_ceil(2));
    }

    /// One roll moves the Firebats, and as many are born as it comes to.
    fn monster_phase(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let speed = game
            .monsters
            .iter()
            .find_map(|each| each.kind.stat(Stat::Speed))
            .unwrap_or(3);
        let roll = crate::monsters::group_moves(speed, rng);
        self.roll = Some(roll);
        self.born = Self::breed(game, usize::try_from(roll).unwrap_or(0));
    }

    fn monster_steps(&self, _game: &Game, token: u32, steps: u32) -> u32 {
        if self.born.contains(&token) {
            0
        } else {
            self.roll.unwrap_or(steps)
        }
    }

    /// Once they have all moved, the bats burn whoever they share a room with: one roll
    /// for each room, taken by everyone in it.
    fn round_end(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let mut burnt: Vec<(Room, u32)> = Vec::new();
        for hero in game.heroes() {
            let Some(at) = game.room_of(hero) else {
                continue;
            };
            let damage = match burnt.iter().find(|each| each.0 == at) {
                Some(&(_, damage)) => damage,
                None => {
                    let bats = game
                        .living_monsters("firebat")
                        .into_iter()
                        .filter(|&bat| game.monster_room(bat) == Some(at))
                        .count();
                    if bats == 0 {
                        continue;
                    }
                    let dice = u32::try_from(bats).unwrap_or(1).min(cards::dice::MAX_DICE);
                    let damage = game.dice_roll(dice, rng);
                    burnt.push((at, damage));
                    damage
                }
            };
            game.damage(hero, DamageKind::Physical, damage);
        }
        self.born.clear();
    }
}
