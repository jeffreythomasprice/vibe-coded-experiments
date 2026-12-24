//! Getting out by the front door: it is locked until someone forces it, and then the
//! heroes can walk out of the Entrance Hall.

use data::{CardKind, Stat};

use crate::game::{Game, HauntOption};

const FORCE: &str = "force_door_might";
const PICK: &str = "force_door_knowledge";
const LEAVE: &str = "leave_house";

fn open(game: &Game) -> bool {
    game.rt.as_ref().is_some_and(|rt| rt.exit_open)
}

/// What a hero in the Entrance Hall can do about the door.
pub(super) fn actions(game: &Game, member: usize, need: u32) -> Vec<HauntOption> {
    if game.room_id_of(member) != "entrance_hall" {
        return Vec::new();
    }
    if open(game) {
        if game.moves_left > 0 {
            return vec![HauntOption::new(LEAVE, "Leave the house")];
        }
    } else if !game.acted(FORCE) && !game.acted(PICK) {
        return vec![
            HauntOption::new(FORCE, format!("Break down the door (Might {need}+)")),
            HauntOption::new(PICK, format!("Pick the lock (Knowledge {need}+)")),
        ];
    }
    Vec::new()
}

/// Does what was chosen. Says whether the member got out.
pub(super) fn step(
    game: &mut Game,
    id: &str,
    member: usize,
    need: u32,
    rng: &mut fastrand::Rng,
) -> bool {
    match id {
        FORCE | PICK => {
            let stat = if id == FORCE {
                Stat::Might
            } else {
                Stat::Knowledge
            };
            if game.trait_roll(member, stat, 0, rng) >= need {
                if let Some(rt) = &mut game.rt {
                    rt.exit_open = true;
                }
                game.notice("The front door is open");
                game.draw_soon(member, CardKind::Event);
                game.end_turn_soon();
            }
            false
        }
        LEAVE => {
            game.moves_left = game.moves_left.saturating_sub(1);
            game.escape(member);
            true
        }
        _ => false,
    }
}
