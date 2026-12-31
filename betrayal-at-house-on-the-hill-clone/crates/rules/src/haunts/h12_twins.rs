//! Haunt 12, Fleshwalkers.

use data::Stat;

use super::{Room, heroes_win, traitor_wins};
use crate::game::{DefeatResult, Foe, Game, HauntOption, HauntScript, Hit, Outcome};

const BALL: &str = "crystal_ball";
/// Asks the Ball's holder for it; then `lend:<asker>` is the question put to them.
const BORROW: &str = "borrow:";
const LEND: &str = "lend:";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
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

    fn settled(
        &mut self,
        game: &mut Game,
        attacker: Foe,
        defender: Foe,
        _winner: Option<Foe>,
        _rng: &mut fastrand::Rng,
    ) {
        match (attacker, defender) {
            (Foe::Explorer(hero), Foe::Monster(token))
            | (Foe::Monster(token), Foe::Explorer(hero)) => self.drain(game, hero, token),
            _ => {}
        }
    }

    /// A dead player takes over their Twin.
    fn monster_controller(&self, game: &Game, token: u32) -> Option<usize> {
        self.original(token).filter(|&own| game.party[own].dead)
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let asked = (0..game.party.len()).any(|each| game.acted(&format!("{BORROW}{each}")));
        game.holder_of(BALL)
            .filter(|&holder| {
                holder != member && game.room_of(holder) == game.room_of(member) && !asked
            })
            .map(|holder| {
                HauntOption::new(
                    format!("{BORROW}{holder}"),
                    format!("Ask {} for the Crystal Ball", game.name_of(holder)),
                )
            })
            .into_iter()
            .collect()
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        if let Some(holder) = id.strip_prefix(BORROW).and_then(|s| s.parse().ok()) {
            let prompt = format!("Let {} take the Crystal Ball?", game.name_of(member));
            let options = vec!["Yes".to_owned(), "No".to_owned()];
            game.ask(holder, &format!("{LEND}{member}"), &prompt, options);
        }
    }

    fn chose(
        &mut self,
        game: &mut Game,
        key: &str,
        option: usize,
        holder: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if option == 0
            && let Some(asker) = key.strip_prefix(LEND).and_then(|s| s.parse().ok())
            && game.take_item(holder, BALL)
        {
            game.grant(asker, BALL);
        }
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
