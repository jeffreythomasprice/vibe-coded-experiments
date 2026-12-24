//! Haunt 10, Family Gathering.

use data::{CardKind, Stat};

use super::{Room, heroes_win};
use crate::game::{DefeatResult, Game, HauntScript, Hit, Outcome};
use crate::monsters::Mover;

/// The rooms that mattered to the Zombies in life.
const DEAR: [&str; 6] = [
    "master_bedroom",
    "chapel",
    "conservatory",
    "game_room",
    "library",
    "attic",
];

#[derive(Default)]
pub(super) struct Family {
    /// Rooms that already hold a Zombie.
    taken: Vec<Room>,
    begun: bool,
}

impl Family {
    fn zombies(game: &Game) -> Vec<u32> {
        game.living_monsters("zombie")
    }

    /// The Zombie tries not to stay where it remembers.
    fn linger(&mut self, game: &mut Game, token: u32, rng: &mut fastrand::Rng) {
        if !Self::zombies(game).contains(&token) {
            return;
        }
        let Some(at) = game.monster_room(token) else {
            return;
        };
        let free = game
            .monsters
            .iter()
            .any(|each| each.monster.token == token && each.kind.mover != Mover::Nobody);
        if !free
            || self.taken.contains(&at)
            || !DEAR.contains(&game.room_name(at.0, at.1).as_str())
            || game.dice_roll(3, rng) >= 4
        {
            return;
        }
        self.taken.push(at);
        if let Some(each) = game.monsters.iter_mut().find(|e| e.monster.token == token) {
            each.kind.mover = Mover::Nobody;
            each.kind.attacks = false;
            each.kind.slows = false;
        }
        game.change_counter("trapped", 1);
        game.notice("A Zombie is at peace");
    }
}

impl HauntScript for Family {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        if let Some(traitor) = game.traitor() {
            let at = game.room_of(traitor);
            game.take_item(traitor, "madman");
            game.kill(traitor);
            if let Some((area, pos)) = at {
                game.spawn_haunt_monster("madman", area, pos, 1);
            }
        }
        let mut omen = Vec::new();
        let mut others = Vec::new();
        for (id, area, pos) in game.open_rooms() {
            match game.room_cards.get(&id).copied().flatten() {
                Some(CardKind::Omen) => omen.push((area, pos)),
                Some(CardKind::Event) => {}
                _ => others.push((area, pos)),
            }
        }
        rng.shuffle(&mut omen);
        rng.shuffle(&mut others);
        let mut rooms = omen;
        rooms.extend(others);
        for index in 0..game.party.len() {
            if let Some(&(area, pos)) = rooms.get(index % rooms.len().max(1)) {
                game.spawn_haunt_monster("zombie", area, pos, 1);
            }
        }
        self.begun = true;
    }

    fn monster_turn(&mut self, game: &mut Game, token: u32, rng: &mut fastrand::Rng) {
        self.linger(game, token, rng);
    }

    fn monster_moved(&mut self, game: &mut Game, token: u32, rng: &mut fastrand::Rng) {
        self.linger(game, token, rng);
    }

    /// Only wounds to the body count against the Madman.
    fn defeat_result(&mut self, game: &Game, hit: &Hit) -> Option<DefeatResult> {
        let madman = game.living_monsters("madman").contains(&hit.token);
        (madman && matches!(hit.stat, Some(Stat::Sanity | Stat::Knowledge)))
            .then_some(DefeatResult::NoEffect)
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        let all = i64::try_from(Self::zombies(game).len()).unwrap_or(0);
        (self.begun && all > 0 && game.counter("trapped") >= all)
            .then(|| heroes_win("every Zombie is trapped"))
    }
}
