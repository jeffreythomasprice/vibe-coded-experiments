//! Haunt 49, You Wear It Well. The heroes' figures are their Souls; where each body lies
//! is marked with a token.

use data::{DamageKind, Stat};

use super::{Room, heroes_win, traitor_wins};
use crate::game::{FightReport, Foe, Game, HauntOption, HauntScript, RollCard, RollDice};
use crate::haunt::Role;

const STAIRS: &str = "stairs_from_basement";
const SOUL: &str = "soul";
const BODY: &str = "body_token";
const STRIKE: &str = "strike_body:";
const DRIFT: &str = "drift";
const POSSESS: &str = "souls_possess:";
const BLOW: &str = "souls_blow:";
const DAZED: &str = "dazed";
/// The rooms a Soul goes up and down between.
const SHAFTS: [(&str, &str); 3] = [
    ("coal_chute", "basement_landing"),
    ("collapsed_room", "basement_landing"),
    ("gallery", "ballroom"),
];

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Body {
    owner: usize,
    at: Room,
    /// The Sanity they started the game with.
    sanity: u32,
    marks: usize,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Souls {
    bodies: Vec<Body>,
    /// Whose body is being struck, until the harm has landed.
    striking: Option<usize>,
    /// Whether the traitor was stunned in the turn still running.
    stunned_now: bool,
}

impl Souls {
    /// The body of a hero whose Soul is destroyed, if the Spirit can still use it.
    fn vacant(game: &Game, body: &Body) -> bool {
        game.party[body.owner].dead
    }

    /// Where a Soul may drift to: through any wall, and up or down the shafts.
    fn drifts(game: &Game, at: Room) -> Vec<Room> {
        let mut rooms: Vec<Room> = game.house.board(at.0).map_or_else(Vec::new, |board| {
            board
                .adjacent(at.1, false)
                .into_iter()
                .map(|pos| (at.0, pos))
                .collect()
        });
        let here = game.room_name(at.0, at.1);
        for (one, two) in SHAFTS {
            let other = if here == one {
                Some(two)
            } else if here == two {
                Some(one)
            } else {
                None
            };
            rooms.extend(other.and_then(|room| game.house.find(room)));
        }
        rooms.retain(|&room| !game.is_closed(room));
        rooms
    }
}

impl HauntScript for Souls {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        // A hero puts the stairs where they like.
        let chooser = game.hero_chooser();
        if game.house.find(STAIRS).is_some()
            || !game.ask_build(
                chooser,
                STAIRS,
                "Where do the Stairs from Basement go?",
                STAIRS,
                None,
                rng,
            )
        {
            game.build_room(STAIRS, rng);
        }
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
                        .start_value()
                        .unwrap_or(3),
                    marks: 0,
                });
            }
        }
    }

    /// Room text about the body means nothing to a Soul.
    fn ignores_room(&self, game: &Game, member: usize, room: &str) -> bool {
        game.has_state(member, SOUL)
            && game.data.rooms.iter().any(|each| {
                each.id == room
                    && each.text.as_deref().is_some_and(|text| {
                        ["Might", "Speed", "physical"]
                            .iter()
                            .any(|word| text.contains(word))
                    })
            })
    }

    /// A Soul gets nothing new.
    fn may_take(&self, game: &Game, member: usize, _item: &str) -> bool {
        !game.has_state(member, SOUL)
    }

    fn on_death(&mut self, game: &mut Game, member: usize) {
        // A body broken this way is no use to the Spirit.
        if self.striking != Some(member) {
            return;
        }
        if let Some(body) = self.bodies.iter().find(|body| body.owner == member)
            && let Some(tokens) = game.tokens.get_mut(&body.at)
            && let Some(place) = tokens.iter().position(|token| token == BODY)
        {
            tokens.remove(place);
        }
        self.bodies.retain(|body| body.owner != member);
    }

    fn turn_start(
        &mut self,
        _game: &mut Game,
        _member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        self.striking = None;
    }

    fn turn_end(&mut self, game: &mut Game, member: usize, _role: Role, _rng: &mut fastrand::Rng) {
        if game.traitor() == Some(member) && !std::mem::take(&mut self.stunned_now) {
            game.remove_state(member, DAZED);
        }
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        to: Room,
        member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if key == STAIRS {
            game.build_room_at(STAIRS, to, rng);
        } else if key == DRIFT && game.moves_left > 0 {
            game.moves_left -= 1;
            game.place_explorer(member, to, rng);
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

    fn monster_turn(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        let at = game.monster_room(token);
        let Some(body) = self
            .bodies
            .iter()
            .find(|body| Some(body.at) == at && Self::vacant(game, body))
        else {
            return;
        };
        let (owner, sanity) = (body.owner, body.sanity);
        let name = game.name_of(owner);
        let roller = game.villain_roller();
        game.roll_card(
            RollCard::new(
                format!("{POSSESS}{owner}"),
                roller,
                "Possess the body",
                RollDice::Fixed(6),
            )
            .text(format!(
                "The Astral Spirit tries to take {name}'s body: more than {sanity} (their starting \
                 Sanity) takes hold."
            ))
            .pass(sanity + 1, "The body is claimed", "The body resists"),
        );
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        total: u32,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if let Some(owner) = key
            .strip_prefix(POSSESS)
            .and_then(|s| s.parse::<usize>().ok())
        {
            let players = game.party.len();
            if row == 0
                && let Some(body) = self.bodies.iter_mut().find(|body| body.owner == owner)
            {
                body.marks += 1;
                let marks = body.marks;
                game.change_counter("possession", 1);
                if marks >= players {
                    game.finish(traitor_wins("the Astral Spirit has a body"));
                }
            }
        } else if let Some(owner) = key.strip_prefix(BLOW).and_then(|s| s.parse::<usize>().ok()) {
            self.striking = Some(owner);
            game.damage(owner, DamageKind::Mental, total);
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
            (Foe::Explorer(winner), Foe::Explorer(loser)) => {
                let mental = !matches!(fight.stat, Stat::Might | Stat::Speed);
                let stuns = soul(winner) && mental && game.traitor() == Some(loser);
                if stuns {
                    self.stunned_now = game.active == loser;
                    game.add_state(loser, DAZED);
                }
                stuns
            }
            _ => false,
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        if game.role(member) == Role::Hero {
            return if game.moves_left > 0 && game.has_state(member, SOUL) {
                vec![HauntOption::new(DRIFT, "Drift through a wall (1 move)")]
            } else {
                Vec::new()
            };
        }
        if game.attacked {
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

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        if id == DRIFT {
            let rooms = game
                .room_of(member)
                .map(|at| Self::drifts(game, at))
                .unwrap_or_default();
            game.ask_room(member, DRIFT, "Where do you drift?", rooms, Vec::new());
            return;
        }
        let Some(owner) = id.strip_prefix(STRIKE).and_then(|s| s.parse().ok()) else {
            return;
        };
        game.attacked = true;
        let name = game.name_of(owner);
        game.roll_card(
            RollCard::new(
                format!("{BLOW}{owner}"),
                member,
                "Attack the body",
                RollDice::Fixed(2),
            )
            .text(format!("{name} takes the total as mental damage."))
            .total(),
        );
    }
}
