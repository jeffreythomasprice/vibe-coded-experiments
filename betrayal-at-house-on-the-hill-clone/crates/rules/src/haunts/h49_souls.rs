//! Haunt 49, You Wear It Well. The heroes' figures are their Souls; where each body lies
//! is marked with a token.

use data::{DamageKind, Stat};

use super::{Room, heroes_win, traitor_wins};
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript};
use crate::haunt::Role;

const SOUL: &str = "soul";
const BODY: &str = "body_token";
const STRIKE: &str = "strike_body:";

struct Body {
    owner: usize,
    at: Room,
    /// Their Sanity when the Spirit came.
    sanity: u32,
    marks: usize,
}

#[derive(Default)]
pub(super) struct Souls {
    bodies: Vec<Body>,
}

impl Souls {
    /// The body of a hero whose Soul is destroyed, if the Spirit can still use it.
    fn vacant(game: &Game, body: &Body) -> bool {
        game.party[body.owner].dead
    }
}

impl HauntScript for Souls {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        game.build_room("stairs_from_basement", rng);
        let at = game.traitor().and_then(|traitor| game.room_of(traitor));
        if let Some((area, pos)) = at {
            game.spawn_haunt_monster("astral_spirit", area, pos, 1);
        }
        for hero in game.heroes() {
            game.add_state(hero, SOUL);
            if let Some(at) = game.room_of(hero) {
                game.tokens.entry(at).or_default().push(BODY.to_owned());
                self.bodies.push(Body {
                    owner: hero,
                    at,
                    sanity: game.party[hero]
                        .stats
                        .get(Stat::Sanity)
                        .value()
                        .unwrap_or(3),
                    marks: 0,
                });
            }
        }
    }

    fn monster_targets(&self, game: &Game, _token: u32) -> Option<Vec<Room>> {
        let empty: Vec<Room> = self
            .bodies
            .iter()
            .filter(|body| Self::vacant(game, body))
            .map(|body| body.at)
            .collect();
        (!empty.is_empty()).then_some(empty)
    }

    fn monster_turn(&mut self, game: &mut Game, token: u32, rng: &mut fastrand::Rng) {
        let at = game.monster_room(token);
        let players = game.party.len();
        let Some(body) = self
            .bodies
            .iter_mut()
            .find(|body| Some(body.at) == at && Self::vacant(game, body))
        else {
            return;
        };
        if game.dice_roll(6, rng) > body.sanity {
            body.marks += 1;
            game.change_counter("possession", 1);
            if body.marks >= players {
                game.finish(traitor_wins("the Astral Spirit has a body"));
            }
        }
    }

    fn may_attack(
        &self,
        game: &Game,
        attacker: Foe,
        defender: Foe,
        stat: Option<Stat>,
        weapon: Option<&str>,
    ) -> bool {
        let soul = |foe| matches!(foe, Foe::Explorer(member) if game.has_state(member, SOUL));
        let mental = !matches!(stat, Some(Stat::Might | Stat::Speed));
        (!soul(attacker) && !soul(defender)) || (mental && weapon.is_none())
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        let soul = |member| game.has_state(member, SOUL);
        match (fight.winner, fight.loser) {
            // The Spirit is not stunned.
            (Foe::Explorer(_), Foe::Monster(_)) => {
                let need = i64::try_from(game.party.len()).unwrap_or(0);
                if game.change_counter("wisdom", 1) >= need {
                    game.finish(heroes_win("the Astral Spirit is destroyed"));
                }
                true
            }
            // A Soul that goes for it and loses is not hurt.
            (Foe::Monster(token), Foe::Explorer(_)) => fight.attacker != Foe::Monster(token),
            // A Soul's blows do the traitor no harm.
            (Foe::Explorer(winner), Foe::Explorer(_)) => soul(winner) && fight.stat != Stat::Might,
            _ => false,
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        if game.role(member) == Role::Hero || game.attacked {
            return Vec::new();
        }
        self.bodies
            .iter()
            .filter(|body| !game.party[body.owner].dead && Some(body.at) == game.room_of(member))
            .map(|body| {
                HauntOption::new(
                    format!("{STRIKE}{}", body.owner),
                    format!("Attack {}'s body", game.name_of(body.owner)),
                )
            })
            .collect()
    }

    fn step(&mut self, game: &mut Game, id: &str, _member: usize, rng: &mut fastrand::Rng) {
        let Some(owner) = id.strip_prefix(STRIKE).and_then(|s| s.parse().ok()) else {
            return;
        };
        game.attacked = true;
        let harm = game.dice_roll(2, rng);
        game.damage(owner, DamageKind::Mental, harm);
        // A body broken this way is no use to the Spirit.
        if game.party[owner].dead {
            self.bodies.retain(|body| body.owner != owner);
        }
    }
}
