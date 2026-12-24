//! Haunt 15, Here There Be Dragons.

use data::{DamageKind, Stat};

use super::{Room, heroes_win};
use crate::game::{
    AttackInfo, AttackMods, DefeatResult, FightReport, Foe, Game, HauntScript, Hit, Outcome,
};

/// The heroes' gear, and the two rooms each may lie in.
const GEAR: [(&str, [&str; 2]); 2] = [
    ("shield", ["chasm", "crypt"]),
    ("antique_armor", ["catacombs", "underground_lake"]),
];

#[derive(Default)]
pub(super) struct Dragon {
    /// The gear not yet put down.
    waiting: Vec<usize>,
    begun: bool,
}

impl Dragon {
    fn put_down(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        self.waiting.retain(|&gear| {
            let (item, rooms) = GEAR[gear];
            let found = game.found(&rooms);
            match rng.choice(found) {
                Some(at) => {
                    game.drop_at(at, item);
                    false
                }
                None => true,
            }
        });
    }

    fn dragon(game: &Game) -> Option<u32> {
        game.living_monsters("dragon").first().copied()
    }

    /// Fire in the Dragon's room and the rooms its doors open on.
    fn breathe(game: &mut Game, at: Room, rng: &mut fastrand::Rng) {
        let near = game.rooms_beside(at, false);
        let shielded: Vec<Room> = (0..game.party.len())
            .filter(|&member| game.held(member, "shield") > 0)
            .filter_map(|member| game.room_of(member))
            .collect();
        for member in 0..game.party.len() {
            let Some(room) = game.room_of(member) else {
                continue;
            };
            if game.party[member].dead
                || shielded.contains(&room)
                || (room != at && !near.contains(&room))
            {
                continue;
            }
            if game.trait_roll(member, Stat::Speed, 0, rng) < 4 {
                let dice = if room == at { 4 } else { 2 };
                let damage = game.dice_roll(dice, rng);
                game.damage(member, DamageKind::Physical, damage);
            }
        }
    }
}

impl HauntScript for Dragon {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        self.begun = true;
        self.waiting = vec![0, 1];
        self.put_down(game, rng);
    }

    fn on_room_discovered(
        &mut self,
        game: &mut Game,
        _area: data::Area,
        _pos: house::Pos,
        rng: &mut fastrand::Rng,
    ) {
        self.put_down(game, rng);
    }

    fn monster_turn(&mut self, game: &mut Game, token: u32, rng: &mut fastrand::Rng) {
        if let Some(at) = game.monster_room(token) {
            Self::breathe(game, at, rng);
        }
    }

    fn may_attack(
        &self,
        game: &Game,
        attacker: Foe,
        defender: Foe,
        stat: Option<Stat>,
        _weapon: Option<&str>,
    ) -> bool {
        match (attacker, defender) {
            (Foe::Explorer(hero), Foe::Monster(_)) if stat == Some(Stat::Sanity) => {
                game.held(hero, "ring") > 0
            }
            _ => true,
        }
    }

    fn attack_modifiers(&mut self, game: &Game, attack: &AttackInfo) -> AttackMods {
        let mut mods = AttackMods::default();
        if attack.stat == Stat::Might {
            match (attack.attacker, attack.defender) {
                (Foe::Explorer(hero), Foe::Monster(_)) if game.held(hero, "spear") > 0 => {
                    mods.attacker_total = 4;
                }
                (Foe::Monster(_), Foe::Explorer(hero)) if game.held(hero, "spear") > 0 => {
                    mods.defender_total = 4;
                }
                _ => {}
            }
        }
        mods
    }

    /// Its hide takes two from every wound.
    fn defeat_result(&mut self, _game: &Game, hit: &Hit) -> Option<DefeatResult> {
        if hit.stat == Some(Stat::Speed) {
            return None;
        }
        Some(match hit.margin.saturating_sub(2) {
            0 => DefeatResult::NoEffect,
            wound => DefeatResult::Damage(wound),
        })
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        match (fight.winner, fight.loser) {
            (Foe::Monster(_), Foe::Explorer(victim)) if game.held(victim, "antique_armor") > 0 => {
                game.damage(victim, DamageKind::Physical, fight.margin.saturating_sub(5));
                true
            }
            _ => false,
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        (self.begun && Self::dragon(game).is_none()).then(|| heroes_win("the Dragon is slain"))
    }
}
