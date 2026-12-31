//! Haunt 38, Hellbeasts.

use std::cell::Cell;

use data::DamageKind;

use super::Room;
use crate::game::{Game, HauntScript, RollCard, RollDice, parse_place, place_key};

/// As many Firebats as there are tokens for.
const MOST: usize = 20;
const BURN: &str = "burn:";
const BREED: &str = "breed";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Hellbeasts {
    /// What was rolled for the Firebats' moves this turn, noted as the first of them moves.
    roll: Cell<Option<u32>>,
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

    /// One roll moves all the Firebats (they roll as a group, once), and as many are born
    /// as it comes to once they have moved. With none left to move, the roll is made for
    /// the births alone.
    fn monster_phase(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        self.roll.set(None);
        if game.living_monsters("firebat").is_empty() {
            let roller = game.villain_roller();
            game.roll_card(
                RollCard::new(BREED, roller, "Firebats breed", RollDice::Fixed(3))
                    .text("As many new Firebats appear as the roll comes to.")
                    .total(),
            );
        }
    }

    fn monster_steps(&self, _game: &Game, _token: u32, steps: u32) -> u32 {
        self.roll.set(Some(steps));
        steps
    }

    /// Once they have all moved, the bats burn whoever they share a room with: one roll
    /// for each room, taken by everyone in it.
    fn round_end(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        if let Some(born) = self.roll.take() {
            Self::breed(game, usize::try_from(born).unwrap_or(0));
        }
        let mut rooms: Vec<Room> = Vec::new();
        for hero in game.heroes() {
            let Some(at) = game.room_of(hero) else {
                continue;
            };
            if rooms.contains(&at) {
                continue;
            }
            let bats = game
                .living_monsters("firebat")
                .into_iter()
                .filter(|&bat| game.monster_room(bat) == Some(at))
                .count();
            if bats == 0 {
                continue;
            }
            rooms.push(at);
            let dice = u32::try_from(bats).unwrap_or(1).min(cards::dice::MAX_DICE);
            let name = game.room_name(at.0, at.1);
            let roller = game.villain_roller();
            game.roll_card(
                RollCard::new(
                    format!("{BURN}{}", place_key(at)),
                    roller,
                    "Firebats burn",
                    RollDice::Fixed(dice),
                )
                .text(format!(
                    "Everyone in the {name} takes the total as physical damage."
                ))
                .total(),
            );
        }
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        _row: usize,
        total: u32,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == BREED {
            Self::breed(game, usize::try_from(total).unwrap_or(0));
            return;
        }
        let Some(rest) = key.strip_prefix(BURN) else {
            return;
        };
        let Some(at) = parse_place(&mut rest.split(':')) else {
            return;
        };
        for hero in game.heroes() {
            if game.room_of(hero) == Some(at) {
                game.damage(hero, DamageKind::Physical, total);
            }
        }
    }
}
