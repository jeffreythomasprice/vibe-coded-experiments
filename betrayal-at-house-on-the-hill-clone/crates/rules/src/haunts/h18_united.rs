//! Haunt 18, United We Stand.

use data::Stat;

use super::{door, heroes_win, ruin, traitor_wins};
use crate::game::{Foe, Game, HauntOption, HauntScript, Outcome};
use crate::haunt::Role;

const MONSTROUS: &str = "monstrous";
const HEAT: &str = "overheat";
const PULL: &str = "pull_back:";
const FLEE: &str = "slip_out";
/// Where the traitor can reach those outside from.
const OPENINGS: [&str; 11] = [
    "entrance_hall",
    "grand_staircase",
    "master_bedroom",
    "bedroom",
    "chapel",
    "dining_room",
    "conservatory",
    "gardens",
    "graveyard",
    "patio",
    "tower",
];
const HEART: [&str; 3] = ["foyer", "entrance_hall", "grand_staircase"];

#[derive(Default)]
pub(super) struct United {
    /// Who set the furnace, until it blows.
    stoker: Option<usize>,
    /// The turns of the stoker still to end before it does.
    fuse: u32,
    burning: bool,
    begun: bool,
    /// A pull has failed this turn.
    spent: bool,
}

impl United {
    fn spread(game: &mut Game, rng: &mut fastrand::Rng) {
        if let Some(at) = rng.choice(ruin::frontier(game)) {
            ruin::ruin(game, at, "burns", false, rng);
        }
        let gone = HEART
            .iter()
            .all(|id| game.house.find(id).is_some_and(|at| game.is_closed(at)));
        if gone {
            for (_, at) in ruin::standing(game) {
                ruin::ruin(game, at, "falls in", false, rng);
            }
        }
    }

    fn absorbed(game: &mut Game) {
        game.change_counter("absorbed", 1);
        if let Some(traitor) = game.traitor() {
            game.change_trait(traitor, Stat::Might, 1);
        }
    }
}

impl HauntScript for United {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        game.build_room("stairs_from_basement", rng);
        if let Some(traitor) = game.traitor() {
            game.add_state(traitor, MONSTROUS);
            let track = game.party[traitor].stats.get_mut(Stat::Might);
            // The track has only so many steps.
            for _ in 0..8 {
                if track.value().is_some_and(|might| might < 5) {
                    track.adjust(1);
                }
            }
        }
        self.begun = true;
    }

    fn turn_start(&mut self, game: &mut Game, _member: usize, role: Role, rng: &mut fastrand::Rng) {
        self.spent = false;
        if role == Role::Traitor {
            let speed = (game.party.len() + 1)
                .saturating_sub(usize::try_from(game.counter("absorbed")).unwrap_or(0));
            let dice = u32::try_from(speed).unwrap_or(1).min(cards::dice::MAX_DICE);
            game.moves_left = game.dice_roll(dice, rng).max(1);
        }
    }

    fn turn_end(&mut self, game: &mut Game, member: usize, _role: Role, rng: &mut fastrand::Rng) {
        if self.burning {
            Self::spread(game, rng);
        } else if self.stoker == Some(member) {
            if self.fuse > 0 {
                self.fuse -= 1;
            } else if let Some(at) = game.house.find("furnace_room") {
                self.burning = true;
                ruin::ruin(game, at, "explodes", false, rng);
            }
        }
        game.check_outcome();
    }

    fn on_death(&mut self, game: &mut Game, member: usize) {
        let near = game
            .traitor()
            .filter(|&traitor| !game.party[traitor].dead)
            .is_some_and(|traitor| game.room_of(traitor) == game.room_of(member));
        if game.role(member) == Role::Hero && near && !self.burning {
            Self::absorbed(game);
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
        let traitor = game.traitor().map(Foe::Explorer);
        // Only the Ring reaches it through the mind.
        let ringed = matches!(attacker, Foe::Explorer(hero) if game.held(hero, "ring") > 0);
        Some(defender) != traitor || stat != Some(Stat::Sanity) || ringed
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if game.role(member) == Role::Hero {
            if game.room_id_of(member) == "furnace_room"
                && self.stoker.is_none()
                && !game.acted(HEAT)
            {
                actions.push(HauntOption::new(
                    HEAT,
                    "Overheat the furnace (Knowledge 5+)",
                ));
            }
            actions.extend(door::actions(game, member));
            return actions;
        }
        if OPENINGS.contains(&game.room_id_of(member).as_str()) && !self.spent {
            for hero in game.escaped() {
                actions.push(HauntOption::new(
                    format!("{PULL}{hero}"),
                    format!("Pull {} back in (Might)", game.name_of(hero)),
                ));
            }
        }
        let open = game.rt.as_ref().is_some_and(|rt| rt.exit_open);
        if open && game.counter("absorbed") >= 2 && game.room_id_of(member) == "entrance_hall" {
            actions.push(HauntOption::new(FLEE, "Escape the house"));
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        if id == HEAT {
            if game.trait_roll(member, Stat::Knowledge, 0, rng) >= 5 {
                self.stoker = Some(member);
                self.fuse = 1;
                game.set_counter("furnace", 1);
                game.notice("The furnace begins to overheat");
            }
        } else if let Some(hero) = id.strip_prefix(PULL).and_then(|s| s.parse::<usize>().ok()) {
            let outside = game.escaped();
            let might = outside
                .iter()
                .filter_map(|&each| game.party[each].stats.get(Stat::Might).value())
                .max()
                .unwrap_or(1);
            let theirs = game.dice_roll(might, rng) + outside.len().saturating_sub(1) as u32;
            if game.trait_roll(member, Stat::Might, 0, rng) > theirs {
                if let Some(at) = game.room_of(member) {
                    game.unescape(hero, at, rng);
                }
            } else {
                self.spent = true;
            }
        } else if id == FLEE {
            game.finish(traitor_wins("the monster gets out into the world"));
        } else {
            door::step(game, id, member, rng);
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        if !self.begun {
            return None;
        }
        let traitor = game.traitor()?;
        if game.party[traitor].dead {
            return Some(heroes_win("the monster is destroyed"));
        }
        let out = game.escaped().len();
        (out == 0 && game.heroes().len() <= 1)
            .then(|| traitor_wins("nobody will believe the one who is left"))
    }
}
