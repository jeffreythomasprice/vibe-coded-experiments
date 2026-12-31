//! Haunt 6, The Floating Eye.

use data::{DamageKind, Stat};

use super::Room;
use crate::game::{FightReport, Foe, Game, HauntScript, RollCard, RollDice};
use crate::haunt::Role;

const SHIP: &str = "spaceship_token";
const CONTROLLED: &str = "controlled";
const IMMUNE: &str = "immune";
const MIND: &str = "eye_mind:";
const ALIEN: &str = "eye_alien:";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Eye {
    ship: Option<Room>,
}

impl Eye {
    fn may_control(game: &Game, member: usize) -> bool {
        !game.has_state(member, IMMUNE) && !game.has_state(member, CONTROLLED)
    }

    /// The Alien reaches for the minds of those in its room.
    fn reach(game: &mut Game, token: u32) {
        let at = game.monster_room(token);
        let prey: Vec<usize> = game
            .heroes()
            .into_iter()
            .filter(|&hero| game.room_of(hero) == at && Self::may_control(game, hero))
            .collect();
        for &hero in &prey {
            game.roll_card(
                RollCard::new(
                    format!("{MIND}{hero}"),
                    hero,
                    "Resist the Alien",
                    RollDice::Trait(Stat::Sanity, 0),
                )
                .text("The Alien reaches for your mind and rolls 6 dice next. Your Sanity roll must be at least as high.")
                .total(),
            );
        }
        // Doing that takes the place of its attack.
        if let Some(each) = game.monsters.iter_mut().find(|e| e.monster.token == token) {
            each.kind.attacks = prey.is_empty();
        }
    }
}

impl HauntScript for Eye {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        let aliens = if game.party.len() <= 4 { 1 } else { 2 };
        let room = game.haunt.as_ref().map(|haunt| haunt.room.clone());
        let traitor = game.traitor();
        self.ship = room
            .and_then(|room| game.house.find(&room))
            .or_else(|| traitor.and_then(|traitor| game.room_of(traitor)));
        // The traitor goes aboard with everything they have.
        if let Some(traitor) = traitor {
            game.kill(traitor);
        }
        if let Some((area, pos)) = self.ship {
            game.tokens
                .entry((area, pos))
                .or_default()
                .push(SHIP.to_owned());
            game.spawn_haunt_monster("alien", area, pos, aliens);
        }
    }

    fn monster_turn(&mut self, game: &mut Game, token: u32, _rng: &mut fastrand::Rng) {
        Self::reach(game, token);
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        _row: usize,
        total: u32,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if let Some(hero) = key
            .strip_prefix(MIND)
            .and_then(|part| part.parse::<usize>().ok())
        {
            let roller = game.villain_roller();
            game.roll_card(
                RollCard::new(
                    format!("{ALIEN}{hero}:{total}"),
                    roller,
                    "The Alien reaches",
                    RollDice::Fixed(6),
                )
                .text(format!(
                    "{} rolled {total} for Sanity. The Alien takes control with a higher total.",
                    game.name_of(hero)
                ))
                .total(),
            );
        } else if let Some(rest) = key.strip_prefix(ALIEN) {
            let mut parts = rest.split(':');
            let hero = parts.next().and_then(|part| part.parse::<usize>().ok());
            let sanity = parts.next().and_then(|part| part.parse::<u32>().ok());
            if let (Some(hero), Some(sanity)) = (hero, sanity)
                && total > sanity
            {
                game.add_state(hero, CONTROLLED);
                game.note_card(format!("{} is under its control", game.name_of(hero)));
            }
        }
    }

    /// The controlled walk to the Spaceship, and board it.
    fn turn_start(&mut self, game: &mut Game, member: usize, _role: Role, rng: &mut fastrand::Rng) {
        let Some(ship) = self.ship else {
            return;
        };
        if !game.has_state(member, CONTROLLED) {
            return;
        }
        if game.room_of(member) == Some(ship) {
            game.notice(format!("{} boards the Spaceship", game.name_of(member)));
            game.kill(member);
        } else {
            let speed = game.party[member]
                .stats
                .get(Stat::Speed)
                .value()
                .unwrap_or(1);
            let mut at = game.room_of(member);
            for _ in 0..speed {
                let Some(from) = at.filter(|&at| at != ship) else {
                    break;
                };
                at = game
                    .rooms_beside(from, false)
                    .into_iter()
                    .filter_map(|room| Some((game.rooms_between(room, ship)?, room)))
                    .min_by_key(|&(distance, _)| distance)
                    .map(|(_, room)| room)
                    .or(Some(ship));
            }
            if let Some(to) = at {
                game.place_explorer(member, to, rng);
            }
        }
        game.end_turn_soon();
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        match (fight.winner, fight.loser) {
            (Foe::Explorer(_), Foe::Explorer(freed)) if game.has_state(freed, CONTROLLED) => {
                game.remove_state(freed, CONTROLLED);
                game.add_state(freed, IMMUNE);
                game.damage(freed, DamageKind::Physical, fight.margin / 2);
                true
            }
            _ => false,
        }
    }
}
