//! Haunt 7, Carnivorous Ivy.

use data::{Area, Stat};
use house::Pos;

use super::grab::Pairs;
use super::{Room, traitor_wins};
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript};
use crate::haunt::Role;

/// The rooms a Creeper can take root in.
const BEDS: [&str; 12] = [
    "entrance_hall",
    "balcony",
    "bedroom",
    "chapel",
    "conservatory",
    "dining_room",
    "gardens",
    "grand_staircase",
    "graveyard",
    "master_bedroom",
    "patio",
    "tower",
];
/// Where the Spray can be thrown to its doom.
const PITS: [&str; 3] = ["chasm", "furnace_room", "underground_lake"];
const SPRAY: &str = "plant_spray";
const USE: &str = "spray_creeper";

#[derive(Default)]
pub(super) struct Ivy {
    creepers: Pairs,
    /// Creepers yet to take root.
    waiting: usize,
}

impl Ivy {
    fn root(&mut self, game: &mut Game, at: Room) {
        if self.waiting > 0 {
            self.waiting -= 1;
            self.creepers.spawn(game, "root", "tip", at);
        }
    }

    /// A part of a Creeper in the member's room.
    fn creeper_here(game: &Game, member: usize) -> Option<u32> {
        let at = game.room_of(member)?;
        ["root", "tip"]
            .iter()
            .flat_map(|kind| game.living_monsters(kind))
            .find(|&token| game.monster_room(token) == Some(at))
    }
}

impl HauntScript for Ivy {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        if let Some(traitor) = game.traitor()
            && game.held(traitor, "book") > 0
        {
            game.drop_everything(traitor);
        }
        self.waiting = (game.party.len() * 2).min(10);
        let mut beds = game.found(&BEDS);
        rng.shuffle(&mut beds);
        for at in beds {
            self.root(game, at);
        }
    }

    fn on_room_discovered(
        &mut self,
        game: &mut Game,
        area: Area,
        pos: Pos,
        _rng: &mut fastrand::Rng,
    ) {
        if BEDS.contains(&game.room_name(area, pos).as_str()) {
            self.root(game, (area, pos));
        }
    }

    fn monster_turn(&mut self, game: &mut Game, token: u32, rng: &mut fastrand::Rng) {
        self.creepers.turn(game, token, rng);
    }

    fn may_attack(
        &self,
        game: &Game,
        attacker: Foe,
        defender: Foe,
        _stat: Option<Stat>,
        _weapon: Option<&str>,
    ) -> bool {
        self.creepers.may_attack(game, attacker, defender)
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        match (fight.winner, fight.loser) {
            (Foe::Monster(tip), Foe::Explorer(member)) if self.creepers.is_grabber(tip) => {
                self.creepers.grab(game, tip, member);
                true
            }
            (Foe::Explorer(_), Foe::Monster(token)) if self.creepers.is_grabber(token) => {
                self.creepers.beaten(game, token, false);
                true
            }
            _ => false,
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        if game.role(member) == Role::Hero
            && game.held(member, SPRAY) > 0
            && !game.attacked
            && Self::creeper_here(game, member).is_some()
        {
            vec![HauntOption::new(USE, "Spray the Creeper")]
        } else {
            Vec::new()
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        if id != USE {
            return;
        }
        if let Some(token) = Self::creeper_here(game, member)
            && self.creepers.destroy(game, token)
        {
            game.attacked = true;
            game.change_counter("killed", 1);
            game.check_outcome();
        }
    }

    fn turn_end(&mut self, game: &mut Game, member: usize, role: Role, _rng: &mut fastrand::Rng) {
        if role != Role::Hero
            && game.held(member, SPRAY) > 0
            && PITS.contains(&game.room_id_of(member).as_str())
        {
            game.take_item(member, SPRAY);
            game.finish(traitor_wins("the Plant Spray is destroyed"));
        }
    }
}
