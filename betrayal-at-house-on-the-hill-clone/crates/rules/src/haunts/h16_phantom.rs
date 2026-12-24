//! Haunt 16, The Phantom's Embrace.

use data::{Area, CardKind, Stat};

use super::{Room, door, heroes_win, traitor_wins};
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript};
use crate::haunt::Role;

const DEFUSE: &str = "defuse";

#[derive(Default)]
pub(super) struct Phantom {
    /// Rooms it has been found in.
    haunted: Vec<Room>,
    /// Where it was killed, which is where the bomb is.
    bomb: Option<Room>,
}

impl Phantom {
    fn abroad(game: &Game) -> Option<u32> {
        game.living_monsters("phantom").first().copied()
    }

    fn appear(&mut self, game: &mut Game, at: Room) {
        if self.bomb.is_none() && Self::abroad(game).is_none() {
            self.haunted.push(at);
            game.spawn_haunt_monster("phantom", at.0, at.1, 1);
            game.notice("The Phantom is here, with the Girl");
        }
    }

    /// It slips away with the Girl.
    fn flee(game: &mut Game) {
        game.monsters
            .retain(|each| each.kind.def.as_deref() != Some("phantom"));
        game.notice("The Phantom escapes with the Girl");
    }
}

impl HauntScript for Phantom {
    fn before_draw(
        &mut self,
        game: &mut Game,
        member: usize,
        kind: CardKind,
        _rng: &mut fastrand::Rng,
    ) -> bool {
        let Some(at) = game.room_of(member) else {
            return false;
        };
        if game.role(member) != Role::Hero
            || at.0 != Area::Basement
            || kind == CardKind::Item
            || self.bomb.is_some()
            || Self::abroad(game).is_some()
        {
            return false;
        }
        self.appear(game, at);
        true
    }

    fn round_end(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        // Once there is nothing left to explore down there, the traitor hides it.
        let explored = game
            .house
            .board(Area::Basement)
            .is_some_and(|board| board.openings().is_empty());
        if !explored {
            return;
        }
        let rooms: Vec<Room> = game
            .open_rooms()
            .into_iter()
            .filter(|room| room.1 == Area::Basement)
            .map(|room| (room.1, room.2))
            .filter(|room| !self.haunted.contains(room))
            .collect();
        if let Some(at) = rng.choice(rooms) {
            self.appear(game, at);
        }
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        match (fight.winner, fight.loser) {
            (Foe::Explorer(hero), Foe::Monster(token)) => {
                self.bomb = game.monster_room(token);
                game.kill_monster(token);
                game.grant(hero, "girl");
                true
            }
            (Foe::Monster(_), Foe::Explorer(_)) => {
                Self::flee(game);
                false
            }
            _ => false,
        }
    }

    fn track_advanced(
        &mut self,
        game: &mut Game,
        _from: i64,
        to: i64,
        _events: &[usize],
        rng: &mut fastrand::Rng,
    ) {
        let needed = match game.party.len() {
            ..=3 => 8,
            4 => 7,
            5 => 6,
            _ => 5,
        };
        let dice = u32::try_from(to).unwrap_or(0).min(cards::dice::MAX_DICE);
        if game.dice_roll(dice, rng) >= needed {
            game.finish(traitor_wins("the house blows up"));
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if game.role(member) != Role::Hero {
            return actions;
        }
        if self.bomb.is_some() && game.room_of(member) == self.bomb && !game.acted(DEFUSE) {
            actions.push(HauntOption::new(DEFUSE, "Defuse the bomb (Knowledge 7+)"));
        }
        actions.extend(door::actions(game, member));
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        if id == DEFUSE {
            if game.trait_roll(member, Stat::Knowledge, 0, rng) >= 7 {
                game.finish(heroes_win("the Girl is saved and the bomb defused"));
            }
            return;
        }
        let with_girl = game.held(member, "girl") > 0;
        if door::step(game, id, member, rng) && with_girl {
            game.finish(heroes_win("the Girl gets out before the house blows up"));
        }
    }
}
