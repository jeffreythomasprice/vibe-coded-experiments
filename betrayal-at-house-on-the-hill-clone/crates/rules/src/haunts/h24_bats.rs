//! Haunt 24, Fly Away Home.

use data::{DamageKind, Stat};

use super::{Room, heroes_win};
use crate::game::{Game, HauntOption, HauntScript, Outcome};
use crate::haunt::Role;

/// The rooms Bats can get in by.
const WAYS_IN: [&str; 13] = [
    "tower",
    "chasm",
    "conservatory",
    "entrance_hall",
    "gardens",
    "graveyard",
    "patio",
    "balcony",
    "grand_staircase",
    "master_bedroom",
    "bedroom",
    "chapel",
    "dining_room",
];
/// As many as there are tokens for.
const MOST: usize = 24;
const SWAT: &str = "swat";

#[derive(Default)]
pub(super) struct Bats {
    /// Who has Bats on them, and how many.
    clinging: Vec<u32>,
    begun: bool,
}

impl Bats {
    fn clinging_to(&self, member: usize) -> u32 {
        self.clinging.get(member).copied().unwrap_or(0)
    }

    fn total(&self) -> u32 {
        self.clinging.iter().sum()
    }

    fn count(&self, game: &mut Game) {
        game.set_counter("clinging", i64::from(self.total()));
    }

    fn enter(&self, game: &mut Game, room: Room) {
        let out = game.living_monsters("bat").len() + self.total() as usize;
        if out < MOST {
            game.spawn_haunt_monster("bat", room.0, room.1, 1);
        }
    }

    /// Someone in the member's room who has a Bat on them, themselves first.
    fn bitten_near(&self, game: &Game, member: usize) -> Option<usize> {
        std::iter::once(member)
            .chain(0..game.party.len())
            .find(|&each| {
                self.clinging_to(each) > 0
                    && !game.party[each].dead
                    && game.room_of(each) == game.room_of(member)
            })
    }
}

impl HauntScript for Bats {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        self.clinging = vec![0; game.party.len()];
        if let Some(traitor) = game.traitor() {
            game.kill(traitor);
        }
        for rooms in [["tower", "attic"], ["chasm", "catacombs"]] {
            if let Some(at) = rng.choice(game.found(&rooms)) {
                for _ in 0..3 {
                    self.enter(game, at);
                }
            }
        }
        self.begun = true;
    }

    /// Those in the air try to latch on, and more get in.
    fn round_end(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        for bat in game.living_monsters("bat") {
            let Some(at) = game.monster_room(bat) else {
                continue;
            };
            let prey: Vec<usize> = game
                .heroes()
                .into_iter()
                .filter(|&hero| game.room_of(hero) == Some(at))
                .collect();
            if let Some(hero) = rng.choice(prey)
                && game.dice_roll(1, rng) == 2
            {
                game.kill_monster(bat);
                self.clinging[hero] += 1;
                game.notice(format!("A Bat latches onto {}", game.name_of(hero)));
            }
        }
        if game.counter("quiet") == 0 {
            let coming = game.dice_roll(u32::try_from(game.party.len()).unwrap_or(0), rng);
            let mut ways: Vec<Room> = game.found(&WAYS_IN);
            rng.shuffle(&mut ways);
            for bat in 0..coming as usize {
                if let Some(&at) = ways.get(bat % ways.len().max(1)) {
                    self.enter(game, at);
                }
            }
        }
        self.count(game);
    }

    fn turn_start(
        &mut self,
        game: &mut Game,
        member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        game.damage(member, DamageKind::Physical, self.clinging_to(member));
    }

    fn speed(&self, _game: &Game, member: usize, speed: u32) -> u32 {
        match self.clinging_to(member) {
            0 => speed,
            bats => speed.saturating_sub(bats).max(1),
        }
    }

    fn on_death(&mut self, game: &mut Game, member: usize) {
        if let Some(bats) = self.clinging.get_mut(member) {
            *bats = 0;
        }
        self.count(game);
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        if game.role(member) == Role::Hero
            && !game.attacked
            && self.bitten_near(game, member).is_some()
        {
            vec![HauntOption::new(SWAT, "Attack a clinging Bat (Might)")]
        } else {
            Vec::new()
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        if id != SWAT {
            return;
        }
        let Some(bitten) = self.bitten_near(game, member) else {
            return;
        };
        game.attacked = true;
        let rolled = game.trait_roll(member, Stat::Might, 0, rng);
        if rolled > game.dice_roll(2, rng) {
            self.clinging[bitten] -= 1;
            game.notice("The Bat is killed");
            self.count(game);
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        (self.begun && game.counter("quiet") > 0 && self.total() == 0)
            .then(|| heroes_win("the Bats are gone"))
    }
}
