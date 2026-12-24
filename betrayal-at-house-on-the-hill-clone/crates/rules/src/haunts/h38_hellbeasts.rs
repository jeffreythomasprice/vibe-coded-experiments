//! Haunt 38, Hellbeasts.

use data::{DamageKind, Stat};

use super::Room;
use crate::game::{Game, HauntScript};

/// As many Firebats as there are tokens for.
const MOST: usize = 20;

pub(super) struct Hellbeasts;

impl Hellbeasts {
    fn nest(game: &Game) -> Option<Room> {
        let haunt = game.haunt.as_ref()?;
        game.house.find(&haunt.room)
    }

    fn breed(game: &mut Game, count: usize) {
        let room = count.min(MOST.saturating_sub(game.living_monsters("firebat").len()));
        if let Some((area, pos)) = Self::nest(game) {
            for _ in 0..room {
                game.spawn_haunt_monster("firebat", area, pos, 1);
            }
        }
    }
}

impl HauntScript for Hellbeasts {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        Self::breed(game, game.party.len().div_ceil(2));
    }

    fn round_end(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        // The bats burn whoever they share a room with.
        for hero in game.heroes() {
            let Some(at) = game.room_of(hero) else {
                continue;
            };
            let bats = game
                .living_monsters("firebat")
                .into_iter()
                .filter(|&bat| game.monster_room(bat) == Some(at))
                .count();
            if bats > 0 {
                let damage = game.dice_roll(u32::try_from(bats).unwrap_or(1).min(8), rng);
                game.damage(hero, DamageKind::Physical, damage);
            }
        }
        // And more are born: as many as they moved.
        let speed = game
            .monsters
            .iter()
            .find_map(|each| each.kind.stat(Stat::Speed))
            .unwrap_or(3);
        let born = crate::monsters::group_moves(speed, rng);
        Self::breed(game, usize::try_from(born).unwrap_or(0));
    }
}
