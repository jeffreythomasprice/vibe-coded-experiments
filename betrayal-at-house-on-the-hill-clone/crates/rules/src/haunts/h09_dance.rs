//! Haunt 9, The Dance of Death. Nobody starts as the traitor.

use data::{Area, Stat};

use super::{Room, traitor_wins};
use crate::game::{Foe, Game, HauntOption, HauntScript, RollCard, RollDice};
use crate::haunt::Role;

const BUILT: [&str; 3] = [CHAMBER, "stairs_from_basement", BALLROOM];
const SYMBOL: &str = "holy_symbol";
const BALLROOM: &str = "ballroom";
const CHAMBER: &str = "pentagram_chamber";
const PITS: [&str; 3] = ["chasm", "furnace_room", "underground_lake"];
const DEFY: &str = "defy_fiddler";
const DEFIED: &str = "dance_defy";
const HOLD: &str = "dance_hold:";
const FIDDLE: &str = "dance_fiddle:";

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(super) struct Dance;

impl Dance {
    fn turn_traitor(game: &mut Game, member: usize) {
        if game.role(member) != Role::Hero {
            return;
        }
        for stat in Stat::ALL {
            game.party[member].stats.get_mut(stat).heal();
        }
        game.become_traitor(member);
    }

    /// Walked toward the Ballroom, as far as they can go in a turn.
    fn lure(game: &mut Game, member: usize, rng: &mut fastrand::Rng) {
        let (Some(ballroom), Some(mut at)) = (game.house.find(BALLROOM), game.room_of(member))
        else {
            return;
        };
        let speed = game.party[member]
            .stats
            .get(Stat::Speed)
            .value()
            .unwrap_or(1);
        for _ in 0..speed {
            if at == ballroom {
                break;
            }
            let next = game
                .rooms_beside(at, false)
                .into_iter()
                .filter_map(|room| Some((game.rooms_between(room, ballroom)?, room)))
                .min_by_key(|&(distance, _)| distance);
            match next {
                Some((_, room)) => at = room,
                None => break,
            }
        }
        if Some(at) != game.room_of(member) {
            game.place_explorer(member, at, rng);
            game.moves_left = 0;
        }
    }

    /// The haunt revealer searches the stack for the next of the Chamber, the stairs and the
    /// Ballroom that is not in the house, and puts it where they choose: the first two in the
    /// basement (the Chamber as far from them as it can be), the Ballroom on the ground floor.
    /// One at a time, as each changes where the next can go.
    fn place_next(game: &mut Game, rng: &mut fastrand::Rng) {
        for room in BUILT {
            if game.house.find(room).is_some() {
                continue;
            }
            let area = if room == BALLROOM {
                Area::GroundFloor
            } else {
                Area::Basement
            };
            let mut places = game.places_for_room(room, rng);
            places.retain(|at| at.0 == area);
            if room == CHAMBER {
                let from = game
                    .haunt
                    .as_ref()
                    .and_then(|haunt| game.room_of(haunt.revealer));
                let distance = |at: &Room| from.map_or(0, |(_, pos)| pos.distance(at.1));
                let farthest = places.iter().map(distance).max().unwrap_or(0);
                places.retain(|at| distance(at) == farthest);
            }
            let chooser = game.hero_chooser();
            let prompt = format!("Where does the {} go?", room.replace('_', " "));
            if game.ask_build(chooser, room, &prompt, room, Some(places), rng) {
                return;
            }
            game.build_room(room, rng);
        }
    }

    fn here_with_symbol(game: &Game, room: Option<Room>) -> bool {
        game.holder_of(SYMBOL)
            .is_some_and(|holder| game.room_of(holder) == room)
    }
}

impl HauntScript for Dance {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        Self::place_next(game, rng);
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: Room,
        _member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if BUILT.contains(&key) {
            game.build_room_at(key, at, rng);
            // Where the next goes may depend on where this one went.
            Self::place_next(game, rng);
        }
    }

    fn turn_start(&mut self, game: &mut Game, member: usize, role: Role, _rng: &mut fastrand::Rng) {
        if role != Role::Hero {
            game.roll_card(
                RollCard::new(
                    format!("{HOLD}{member}"),
                    member,
                    "Held by the dance",
                    RollDice::Trait(Stat::Might, 0),
                )
                .text("Break free of the dance: Might 3+, or you lose your moves and 1 Might.")
                .pass(3, "You break free", "The dance holds you"),
            );
            return;
        }
        if game.held(member, SYMBOL) > 0 {
            return;
        }
        game.roll_card(
            RollCard::new(
                format!("{FIDDLE}{member}"),
                member,
                "The Dark Fiddler",
                RollDice::Trait(Stat::Sanity, 0),
            )
            .text(
                "Resist the music: Sanity 4+. On a miss you lose 1 Sanity and are lured toward \
                 the Ballroom, or join the dance if you are in it.",
            )
            .pass(4, "You resist the music", "The music takes hold"),
        );
    }

    /// A mind that gives out joins the dance instead of dying.
    fn on_skull(&mut self, game: &mut Game, member: usize, _rng: &mut fastrand::Rng) -> bool {
        let stats = &game.party[member].stats;
        let mad = stats.get(Stat::Sanity).is_dead()
            && [Stat::Might, Stat::Speed, Stat::Knowledge]
                .iter()
                .all(|&stat| !stats.get(stat).is_dead());
        if mad && game.role(member) == Role::Hero {
            Self::turn_traitor(game, member);
            return true;
        }
        false
    }

    fn may_attack(
        &self,
        game: &Game,
        attacker: Foe,
        _defender: Foe,
        stat: Option<Stat>,
        _weapon: Option<&str>,
    ) -> bool {
        !matches!(attacker, Foe::Explorer(member) if game.role(member) == Role::Traitor)
            || stat != Some(Stat::Might)
    }

    fn turn_end(&mut self, game: &mut Game, member: usize, role: Role, _rng: &mut fastrand::Rng) {
        if role == Role::Traitor
            && game.held(member, SYMBOL) > 0
            && PITS.contains(&game.room_id_of(member).as_str())
        {
            game.take_item(member, SYMBOL);
            game.finish(traitor_wins("the Holy Symbol is destroyed"));
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        if game.role(member) == Role::Hero
            && game.room_id_of(member) == CHAMBER
            && Self::here_with_symbol(game, game.room_of(member))
            && !game.acted(DEFY)
        {
            vec![HauntOption::new(DEFY, "Defy the Dark Fiddler (Sanity 5+)")]
        } else {
            Vec::new()
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        if id == DEFY {
            game.roll_card(
                RollCard::new(
                    DEFIED,
                    member,
                    "Defy the Dark Fiddler",
                    RollDice::Trait(Stat::Sanity, 0),
                )
                .text("Defy the Fiddler at the Chamber: Sanity 5+ weakens him.")
                .pass(5, "The Fiddler is weakened", "The Fiddler laughs"),
            );
        }
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        _total: u32,
        member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if key.starts_with(HOLD) {
            if row != 0 {
                game.moves_left = 0;
                game.change_trait(member, Stat::Might, -1);
            }
        } else if key.starts_with(FIDDLE) {
            if row == 0 {
                return;
            }
            if game.room_id_of(member) == BALLROOM {
                Self::turn_traitor(game, member);
            } else {
                game.change_trait(member, Stat::Sanity, -1);
                if !game.party[member].dead && game.role(member) == Role::Hero {
                    Self::lure(game, member, rng);
                }
            }
        } else if key == DEFIED && row == 0 {
            game.change_counter("banish", 1);
            game.check_outcome();
        }
    }
}
