//! Haunt 12, Fleshwalkers. A dead player's taking over their Twin is left to the game.

use data::Stat;

use super::{Room, heroes_win, traitor_wins};
use crate::game::{DefeatResult, FightReport, Foe, Game, HauntScript, Hit, Outcome};

const BALL: &str = "crystal_ball";

#[derive(Default)]
pub(super) struct Twins {
    /// Each Twin and whose it is.
    twins: Vec<(u32, usize)>,
}

impl Twins {
    fn original(&self, token: u32) -> Option<usize> {
        self.twins
            .iter()
            .find(|twin| twin.0 == token)
            .map(|twin| twin.1)
    }

    /// Facing oneself without the Ball wears away every trait.
    fn drain(&self, game: &mut Game, hero: usize, token: u32) {
        if self.original(token) == Some(hero) && game.held(hero, BALL) == 0 {
            for stat in Stat::ALL {
                game.change_trait(hero, stat, -1);
            }
        }
    }
}

impl HauntScript for Twins {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        let Some((area, pos)) = game.house.find("entrance_hall") else {
            return;
        };
        for hero in game.heroes() {
            let Some(&token) = game.spawn_haunt_monster("evil_twin", area, pos, 1).first() else {
                continue;
            };
            let explorer = &game.party[hero];
            let traits: Vec<(Stat, u32)> = Stat::ALL
                .iter()
                .map(|&stat| (stat, explorer.stats.get(stat).value().unwrap_or(1)))
                .collect();
            let id = explorer.id.clone();
            if let Some(twin) = game.monsters.iter_mut().find(|e| e.monster.token == token) {
                twin.kind.stats = traits;
                twin.twin_of = Some(id);
            }
            self.twins.push((token, hero));
        }
    }

    fn monster_targets(&self, game: &Game, token: u32) -> Option<Vec<Room>> {
        let hero = self
            .original(token)
            .filter(|&hero| !game.party[hero].dead)?;
        game.room_of(hero).map(|room| vec![room])
    }

    /// A Twin goes for its own hero when both are there.
    fn may_attack(
        &self,
        game: &Game,
        attacker: Foe,
        defender: Foe,
        _stat: Option<Stat>,
        _weapon: Option<&str>,
    ) -> bool {
        let (Foe::Monster(token), Foe::Explorer(victim)) = (attacker, defender) else {
            return true;
        };
        let Some(own) = self.original(token).filter(|&own| !game.party[own].dead) else {
            return true;
        };
        victim == own || game.room_of(own) != game.monster_room(token)
    }

    fn defeat_result(&mut self, game: &Game, hit: &Hit) -> Option<DefeatResult> {
        let own = self.original(hit.token)?;
        let hero = game.active;
        let kills = game.held(hero, BALL) > 0 && (hero == own || game.party[own].dead);
        Some(if kills {
            DefeatResult::Kill
        } else {
            DefeatResult::Stun
        })
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        match (fight.attacker, fight.defender) {
            (Foe::Explorer(hero), Foe::Monster(token))
            | (Foe::Monster(token), Foe::Explorer(hero)) => self.drain(game, hero, token),
            _ => {}
        }
        false
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        if self.twins.is_empty() {
            None
        } else if game.heroes().is_empty() {
            Some(traitor_wins("no hero is left alive"))
        } else {
            game.living_monsters("evil_twin")
                .is_empty()
                .then(|| heroes_win("every Evil Twin is dead"))
        }
    }
}
