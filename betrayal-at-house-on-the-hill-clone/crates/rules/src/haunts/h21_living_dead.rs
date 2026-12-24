//! Haunt 21, House of the Living Dead.

use data::Stat;

use super::{Room, heroes_win};
use crate::game::{AttackInfo, AttackMods, DefeatResult, Foe, Game, HauntScript, Hit, Outcome};
use crate::haunt::Role;

/// Where the Zombies rise, in the order they are filled.
const GRAVES: [&str; 8] = [
    "crypt",
    "graveyard",
    "entrance_hall",
    "underground_lake",
    "gardens",
    "chapel",
    "conservatory",
    "pentagram_chamber",
];

#[derive(Default)]
pub(super) struct LivingDead {
    begun: bool,
}

impl LivingDead {
    fn is_zombie(game: &Game, token: u32) -> bool {
        game.living_monsters("zombie").contains(&token)
    }
}

impl HauntScript for LivingDead {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        if let Some(traitor) = game.traitor() {
            let at = game.room_of(traitor);
            game.kill(traitor);
            if let Some((area, pos)) = at {
                game.spawn_haunt_monster("zombie_lord", area, pos, 1);
            }
        }
        let graves: Vec<Room> = game.found(&GRAVES);
        let players = game.party.len();
        let mut used: Vec<Room> = Vec::new();
        for index in 0..players {
            if let Some(&at) = graves.get(index % graves.len().max(1)) {
                game.spawn_haunt_monster("zombie", at.0, at.1, 1);
                if !used.contains(&at) {
                    used.push(at);
                }
            }
        }
        // A second for each room that has one.
        for at in used {
            game.spawn_haunt_monster("zombie", at.0, at.1, 1);
        }
        self.begun = true;
    }

    fn on_death(&mut self, game: &mut Game, member: usize) {
        if self.begun
            && game.role(member) == Role::Hero
            && let Some((area, pos)) = game.room_of(member)
        {
            game.spawn_haunt_monster("zombie", area, pos, 1);
        }
    }

    fn attack_modifiers(&mut self, game: &Game, attack: &AttackInfo) -> AttackMods {
        let mut mods = AttackMods::default();
        if attack.stat == Stat::Might
            && let (Foe::Monster(token), Foe::Explorer(victim)) = (attack.attacker, attack.defender)
            && Self::is_zombie(game, token)
            && game.held(victim, "holy_symbol") > 0
        {
            mods.attacker_dice = -2;
        }
        mods
    }

    fn defeat_result(&mut self, game: &Game, hit: &Hit) -> Option<DefeatResult> {
        let attacker = game.active;
        if Self::is_zombie(game, hit.token) {
            let blade = hit.weapon.is_some() && hit.stat == Some(Stat::Might);
            let dynamite = hit.weapon.as_deref() == Some("dynamite");
            (blade || dynamite).then_some(DefeatResult::Kill)
        } else {
            // Only the Medallion can harm the Lord.
            Some(if game.held(attacker, "medallion") > 0 {
                DefeatResult::Damage(hit.margin)
            } else {
                DefeatResult::NoEffect
            })
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        if !self.begun {
            return None;
        }
        if game.living_monsters("zombie_lord").is_empty() {
            Some(heroes_win("the Zombie Lord is destroyed"))
        } else if game.living_monsters("zombie").is_empty() {
            Some(heroes_win("every Zombie is destroyed"))
        } else {
            None
        }
    }
}
