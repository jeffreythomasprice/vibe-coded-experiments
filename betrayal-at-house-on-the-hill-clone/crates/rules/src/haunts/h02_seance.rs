//! Haunt 2, The Séance.

use data::{Area, Stat};

use super::{Room, heroes_win};
use crate::game::{FightReport, Foe, Game, HauntScript};
use crate::haunt::Role;

/// The values of the `summoned` counter.
const BY_HEROES: i64 = 1;
const BY_TRAITOR: i64 = 2;
const COLLAPSE: &str = "collapse";
/// The turn by which the bones must be buried.
const TOO_LATE: i64 = 5;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Seance {
    /// The explorer whose roll completed the heroes' séance.
    completer: Option<usize>,
    /// The house has started to fall in.
    collapsing: bool,
}

impl Seance {
    fn ghost(game: &Game) -> Option<u32> {
        game.living_monsters("ghost").first().copied()
    }

    fn call_ghost(game: &mut Game, at: Room) {
        if Self::ghost(game).is_none() {
            game.spawn_haunt_monster("ghost", at.0, at.1, 1);
        }
    }

    /// The traitor takes control of the Ghost.
    fn turn_on_the_house(game: &mut Game) {
        game.set_counter("summoned", BY_TRAITOR);
        if let Some(ghost) = Self::ghost(game)
            && let Some(each) = game.monsters.iter_mut().find(|e| e.monster.token == ghost)
        {
            each.kind.mover = crate::monsters::Mover::Traitor;
        }
    }

    /// The rooms that may collapse next.
    fn fallable(game: &Game) -> Vec<Room> {
        let rooms = game.open_rooms();
        for (area, first) in [
            (Area::SecondFloor, "attic"),
            (Area::GroundFloor, "grand_staircase"),
            (Area::Basement, "basement_landing"),
        ] {
            let floor: Vec<&(String, Area, house::Pos)> =
                rooms.iter().filter(|room| room.1 == area).collect();
            if floor.is_empty() {
                continue;
            }
            let beside: Vec<Room> = floor
                .iter()
                .filter(|room| {
                    game.house.board(area).is_some_and(|board| {
                        board
                            .adjacent(room.2, false)
                            .iter()
                            .any(|&pos| game.is_closed((area, pos)))
                    })
                })
                .map(|room| (area, room.2))
                .collect();
            if !beside.is_empty() {
                return beside;
            }
            // The floor has not started to go.
            if let Some(start) = floor.iter().find(|room| room.0 == first) {
                return vec![(area, start.2)];
            }
            return floor.iter().map(|room| (area, room.2)).collect();
        }
        Vec::new()
    }
}

impl HauntScript for Seance {
    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        if id != "summon" || game.counter("summoned") > 0 {
            return;
        }
        let Some(here) = game.room_of(member) else {
            return;
        };
        let players = i64::try_from(game.party.len()).unwrap_or(0);
        if game.role(member) != Role::Hero {
            if game.counter("traitor_knowledge") > 0 && game.counter("traitor_sanity") > 0 {
                Self::call_ghost(game, here);
                game.set_counter("summoned", BY_TRAITOR);
                game.notice("\"I will have my revenge against the living!\"");
            }
        } else if game.counter("heroes") >= players / 2 {
            Self::call_ghost(game, here);
            game.set_counter("summoned", BY_HEROES);
            self.completer = Some(member);
            game.notice("\"Bury my bones!\"");
            if let Some(ghost) = Self::ghost(game)
                && let Some(each) = game.monsters.iter_mut().find(|e| e.monster.token == ghost)
            {
                each.kind.mover = crate::monsters::Mover::Nobody;
            }
        }
    }

    fn turn_end(&mut self, game: &mut Game, member: usize, role: Role, rng: &mut fastrand::Rng) {
        match game.counter("summoned") {
            BY_HEROES
                if self.completer == Some(member)
                    && game.change_counter("clock", 1) >= TOO_LATE =>
            {
                game.notice("The bones were not buried in time");
                Self::turn_on_the_house(game);
            }
            BY_TRAITOR => {
                if !self.collapsing {
                    if role == Role::Hero && !game.party[member].dead {
                        return;
                    }
                    self.collapsing = true;
                    // The attic first, or else another upper room with nobody in it.
                    let empty: Vec<Room> = game
                        .open_rooms()
                        .into_iter()
                        .filter(|room| room.1 == Area::SecondFloor)
                        .map(|room| (room.1, room.2))
                        .filter(|&at| {
                            (0..game.party.len()).all(|each| game.room_of(each) != Some(at))
                        })
                        .collect();
                    let attic = game.house.find("attic");
                    if let Some(at) = attic {
                        game.close_room(at, "collapses");
                    } else if let Some(traitor) = game.traitor().filter(|_| !empty.is_empty()) {
                        game.ask_room(
                            traitor,
                            COLLAPSE,
                            "Which upper room collapses first?",
                            empty,
                            Vec::new(),
                        );
                    } else if let Some(at) = rng.choice(empty) {
                        game.close_room(at, "collapses");
                    }
                } else {
                    let rooms = Self::fallable(game);
                    let chooser = if game.party[member].dead {
                        Some(game.hero_chooser())
                    } else {
                        Some(member)
                    };
                    if let Some(chooser) = chooser
                        && !rooms.is_empty()
                    {
                        game.ask_room(
                            chooser,
                            COLLAPSE,
                            "Which room collapses?",
                            rooms,
                            Vec::new(),
                        );
                    }
                }
            }
            _ => {}
        }
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: Room,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == COLLAPSE {
            game.close_room(at, "collapses");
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
        match game.counter("summoned") {
            BY_TRAITOR => match (attacker, defender) {
                (Foe::Explorer(hero), Foe::Monster(_)) => {
                    stat.is_none_or(|stat| stat == Stat::Sanity)
                        && (game.held(hero, "ring") > 0
                            || game.room_id_of(hero) == "pentagram_chamber")
                }
                _ => true,
            },
            _ => false,
        }
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        if game.counter("summoned") == BY_TRAITOR
            && matches!(
                (fight.winner, fight.loser),
                (Foe::Explorer(_), Foe::Monster(_))
            )
            && matches!(fight.attacker, Foe::Explorer(_))
        {
            game.finish(heroes_win("the Ghost is destroyed"));
            return true;
        }
        false
    }
}
