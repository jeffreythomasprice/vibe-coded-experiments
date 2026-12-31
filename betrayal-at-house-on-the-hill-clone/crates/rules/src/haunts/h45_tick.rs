//! Haunt 45, Tick, Tick, Tick.

use data::{Area, Stat};
use house::Pos;

use super::{Room, heroes_win, traitor_wins};
use crate::game::{Game, HauntOption, HauntScript, Outcome, RollCard, RollDice};
use crate::haunt::Role;

const ARMED: &str = "armed";
const DEFUSE: &str = "defuse:";
const BLAST: &str = "tick_blast";
const DEFUSED: &str = "tick_defused:";
/// The turn on which the Big Bomb is finished.
const FINISHED: i64 = 12;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Tick {
    stopped: bool,
}

impl Tick {
    /// Every hero in the room is blown up with all they have.
    fn explode(game: &mut Game, at: Room) {
        let caught: Vec<usize> = game
            .heroes()
            .into_iter()
            .filter(|&hero| game.room_of(hero) == Some(at))
            .collect();
        for hero in caught {
            let serials: Vec<u32> = game.party[hero]
                .inventory
                .items()
                .iter()
                .map(cards::Item::serial)
                .collect();
            for serial in serials {
                let member = &mut game.party[hero];
                member.inventory.remove(serial, &mut member.stats);
            }
            game.kill(hero);
        }
        game.notice("A Time Bomb goes off");
    }

    /// Whether the traitor's trigger reaches the room.
    fn triggered(game: &Game, room: Room) -> bool {
        game.traitor()
            .filter(|&traitor| !game.party[traitor].dead)
            .and_then(|traitor| game.room_of(traitor))
            .is_some_and(|at| {
                at == room
                    || game.house.board(at.0).is_some_and(|board| {
                        at.0 == room.0 && board.adjacent(at.1, false).contains(&room.1)
                    })
            })
    }
}

impl HauntScript for Tick {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        for hero in game.heroes() {
            game.add_state(hero, ARMED);
        }
        if let Some(traitor) = game.traitor() {
            game.add_state(traitor, "at_work");
            if game.held(traitor, "dynamite") == 0 {
                match game.holder_of("dynamite") {
                    Some(holder) => {
                        game.take_item(holder, "dynamite");
                        game.grant(traitor, "dynamite");
                    }
                    None => {
                        game.take_card(traitor, "dynamite", rng);
                    }
                }
            }
        }
    }

    fn turn_end(&mut self, game: &mut Game, member: usize, _role: Role, _rng: &mut fastrand::Rng) {
        if game.traitor() != Some(member) || game.party[member].dead {
            return;
        }
        let turn = game.change_counter("turn", 1);
        if turn >= FINISHED {
            game.finish(traitor_wins("the Big Bomb goes off"));
            return;
        }
        let dice = u32::try_from(turn).unwrap_or(0) + game.heroes().len() as u32;
        game.roll_card(
            RollCard::new(
                BLAST,
                member,
                "The Big Bomb",
                RollDice::Fixed(dice.min(cards::dice::MAX_DICE)),
            )
            .text("A bomb goes off if the roll is 8 or more.")
            .pass(8, "A bomb goes off", "The bombs stay quiet"),
        );
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        _total: u32,
        member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if let Some(wearer) = key
            .strip_prefix(DEFUSED)
            .and_then(|s| s.parse::<usize>().ok())
        {
            if row == 0 {
                game.remove_state(wearer, ARMED);
                game.note_card("The bomb is dead");
            } else if row == 2
                && let Some(at) = game.room_of(member)
            {
                Self::explode(game, at);
            }
            return;
        }
        if key != BLAST || row != 0 {
            return;
        }
        // The closest to their left who still wears one.
        let count = game.party.len();
        let next = (1..count)
            .map(|step| (member + step) % count)
            .find(|&hero| !game.party[hero].dead && game.has_state(hero, ARMED));
        if let Some(at) = next.and_then(|hero| game.room_of(hero)) {
            Self::explode(game, at);
        }
    }

    fn on_enter_room(
        &mut self,
        game: &mut Game,
        member: usize,
        area: Area,
        pos: Pos,
        _rng: &mut fastrand::Rng,
    ) {
        if game.counter("turn") > 0
            && game.has_state(member, ARMED)
            && Self::triggered(game, (area, pos))
        {
            Self::explode(game, (area, pos));
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let tried = (0..game.party.len()).any(|each| game.acted(&format!("{DEFUSE}{each}")));
        if game.role(member) != Role::Hero || tried {
            return Vec::new();
        }
        game.heroes()
            .into_iter()
            .filter(|&hero| {
                game.has_state(hero, ARMED) && game.room_of(hero) == game.room_of(member)
            })
            .map(|hero| {
                let whose = if hero == member {
                    "your".to_owned()
                } else {
                    format!("{}'s", game.name_of(hero))
                };
                HauntOption::new(format!("{DEFUSE}{hero}"), format!("Defuse {whose} bomb"))
            })
            .collect()
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        let Some(wearer) = id
            .strip_prefix(DEFUSE)
            .and_then(|seat| seat.parse::<usize>().ok())
        else {
            return;
        };
        let needed = if game.held(member, "madman") > 0 {
            5
        } else {
            7
        };
        game.roll_card(
            RollCard::new(
                format!("{DEFUSED}{wearer}"),
                member,
                "Defuse the bomb",
                RollDice::Trait(Stat::Knowledge, 0),
            )
            .text(format!(
                "Knowledge {needed}+ defuses the bomb. A roll of 0-2 sets it off where you stand."
            ))
            .row(needed, "The bomb is dead")
            .row(3, "Nothing comes of it")
            .row(0, "The bomb goes off"),
        );
    }

    fn on_death(&mut self, game: &mut Game, member: usize) {
        self.stopped |= game.traitor() == Some(member);
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        (self.stopped && !game.heroes().is_empty()).then(|| heroes_win("the demolitionist is dead"))
    }
}
