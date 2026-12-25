//! Haunt 29, Frankenstein's Legacy.

use data::{Area, Stat};

use super::heroes_win;
use crate::game::{AttackInfo, AttackMods, FightReport, Foe, Game, HauntOption, HauntScript};
use crate::haunt::Role;

const LABS: [&str; 2] = ["research_laboratory", "operating_laboratory"];
const THROW: &str = "throw_torch";
const PUSH: &str = "push_monster";
const WHICH: &str = "monster_lab";
const BUILD: &str = "build_lab";

#[derive(Default)]
pub(super) struct Frankenstein {
    /// The laboratory being put in the house.
    lab: &'static str,
}

impl Frankenstein {
    fn monster(game: &Game) -> Option<u32> {
        game.living_monsters("monster").first().copied()
    }

    /// Whether the Monster is in the member's room, or through a door from it.
    fn in_reach(game: &Game, member: usize) -> bool {
        let Some(at) = game.room_of(member) else {
            return false;
        };
        Self::monster(game)
            .and_then(|token| game.monster_room(token))
            .is_some_and(|room| room == at || game.rooms_beside(at, false).contains(&room))
    }
}

impl HauntScript for Frankenstein {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let labs = game.found(&LABS);
        let traitor = game.traitor();
        match (labs.len(), traitor) {
            (0, _) => {
                // The traitor puts the first laboratory from the stack on the upper level.
                for lab in LABS {
                    let places: Vec<_> = game
                        .places_for_room(lab, rng)
                        .into_iter()
                        .filter(|place| place.0 == Area::SecondFloor)
                        .collect();
                    if let Some(chooser) = traitor.filter(|_| !places.is_empty()) {
                        self.lab = lab;
                        let prompt = format!(
                            "Where does the {} go? The Monster starts there.",
                            lab.replace('_', " ")
                        );
                        if game.ask_build(chooser, BUILD, &prompt, lab, Some(places), rng) {
                            return;
                        }
                    }
                }
                if let Some((area, pos)) = LABS.iter().find_map(|room| game.build_room(room, rng)) {
                    game.spawn_haunt_monster("monster", area, pos, 1);
                }
            }
            (1, _) | (_, None) => {
                if let Some(&(area, pos)) = labs.first() {
                    game.spawn_haunt_monster("monster", area, pos, 1);
                }
            }
            (_, Some(traitor)) => {
                game.ask_room(
                    traitor,
                    WHICH,
                    "Which laboratory does the Monster start in?",
                    labs,
                    Vec::new(),
                );
            }
        }
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: (Area, house::Pos),
        _member: usize,
        rng: &mut fastrand::Rng,
    ) {
        let placed = match key {
            WHICH => true,
            BUILD => game.build_room_at(self.lab, at, rng),
            _ => return,
        };
        if placed {
            game.spawn_haunt_monster("monster", at.0, at.1, 1);
        }
    }

    fn attack_modifiers(&mut self, _game: &Game, attack: &AttackInfo) -> AttackMods {
        AttackMods {
            attacker_total: if matches!(attack.attacker, Foe::Monster(_)) {
                2
            } else {
                0
            },
            ..AttackMods::default()
        }
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        match (fight.winner, fight.loser) {
            (Foe::Monster(_), Foe::Explorer(victim)) if fight.margin >= 2 => {
                let taken = game.take_item(victim, "torch");
                if taken {
                    game.notice("The Monster crushes the Torch");
                }
                taken
            }
            _ => false,
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        match id {
            "light_torch" => {
                game.grant(member, "torch");
            }
            THROW if Self::in_reach(game, member) && game.take_item(member, "torch") => {
                game.attacked = true;
                let thrown = game.trait_roll(member, Stat::Speed, 0, rng);
                if thrown > game.dice_roll(3, rng) {
                    game.change_counter("torch_hits", 1);
                    game.notice("The Torch strikes the Monster");
                } else {
                    game.notice("The Torch misses");
                }
            }
            PUSH => {
                if game.trait_roll(member, Stat::Might, 0, rng) >= 6 {
                    game.finish(heroes_win("the Monster falls to its death"));
                }
            }
            _ => {}
        }
    }

    fn may_use(&self, game: &Game, member: usize, action: &str) -> bool {
        action != "light_torch" || game.held(member, "torch") == 0
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if game.role(member) != Role::Hero {
            return actions;
        }
        if game.held(member, "torch") > 0 && !game.attacked && Self::in_reach(game, member) {
            actions.push(HauntOption::new(THROW, "Throw the Torch (Speed)"));
        }
        let room = game.room_id_of(member);
        let there =
            Self::monster(game).and_then(|token| game.monster_room(token)) == game.room_of(member);
        if (room == "tower" || room == "chasm") && there && !game.acted(PUSH) {
            actions.push(HauntOption::new(PUSH, "Push it over the edge (Might 6+)"));
        }
        actions
    }
}
