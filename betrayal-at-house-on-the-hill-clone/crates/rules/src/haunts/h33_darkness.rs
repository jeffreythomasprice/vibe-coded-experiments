//! Haunt 33, An Invocation of Darkness.

use data::Stat;

use super::{by_distance, far_room, heroes_win};
use crate::game::{Game, HauntScript, Outcome};

/// The rolls the summoning takes.
const RITE: i64 = 5;

#[derive(Default)]
pub(super) struct Darkness {
    /// The traitor died before finishing.
    stopped: bool,
}

impl HauntScript for Darkness {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let Some(traitor) = game.traitor() else {
            return;
        };
        for stat in Stat::ALL {
            game.party[traitor].stats.get_mut(stat).heal();
            let more = game.dice_roll(2, rng);
            game.change_trait(traitor, stat, i32::try_from(more).unwrap_or(0));
        }
        if !game.in_play("book") {
            game.take_card(traitor, "book", rng);
        }
        game.take_next_turn(traitor);
        if game.house.find("chapel").is_none() && game.house.find("pentagram_chamber").is_none() {
            game.run_step(
                &data::SetupStep::SearchAndPlaceTile {
                    room: "chapel".to_owned(),
                    area: None,
                    far_from_revealer: true,
                    chooser: Some(data::TileChooser::LeftOfRevealer),
                },
                rng,
            );
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        if id != "summon" || game.counter("rite") < RITE || game.counter("god") > 0 {
            return;
        }
        let Some(here) = game.room_of(member) else {
            return;
        };
        game.set_counter("god", 1);
        game.notice("The Elder God comes through, and the traitor is no more");
        game.kill(member);
        // Were there nowhere to stand, it would come in far away instead.
        let at = game
            .house
            .find(&game.room_name(here.0, here.1))
            .or_else(|| {
                let rooms = by_distance(game, here, None);
                far_room(&rooms, 1, rng)
            });
        if let Some((area, pos)) = at {
            game.spawn_haunt_monster("elder_god", area, pos, 1);
        }
    }

    fn on_death(&mut self, game: &mut Game, member: usize) {
        self.stopped |= game.traitor() == Some(member) && game.counter("god") == 0;
    }

    fn check_win(&mut self, _game: &Game) -> Option<Outcome> {
        self.stopped
            .then(|| heroes_win("the summoner is dead before the Elder God comes"))
    }
}
