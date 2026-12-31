//! Haunt 29, Frankenstein's Legacy.

use data::{Area, Stat};

use super::heroes_win;
use crate::game::{
    AttackInfo, AttackMods, FightReport, Foe, Game, HauntOption, HauntScript, RollCard, RollDice,
};
use crate::haunt::Role;

const LABS: [&str; 2] = ["research_laboratory", "operating_laboratory"];
const THROW: &str = "throw_torch";
const PUSH: &str = "push_monster";
const WHICH: &str = "monster_lab";
const BUILD: &str = "build_lab";
const FLING: &str = "frankenstein:throw";
const DODGE: &str = "frankenstein:dodge";
const SHOVE: &str = "frankenstein:push";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Frankenstein {
    /// The laboratory being put in the house.
    lab: String,
    /// What the hero threw the Torch with, while the Monster rolls to dodge.
    thrown: u32,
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
                        self.lab = lab.to_owned();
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
            BUILD => game.build_room_at(&self.lab, at, rng),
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

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        total: u32,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        match key {
            FLING => self.thrown = total,
            DODGE => {
                if self.thrown > total {
                    game.change_counter("torch_hits", 1);
                    game.note_card("The Torch strikes the Monster");
                } else {
                    game.note_card("The Torch misses");
                }
            }
            SHOVE if row == 0 => game.finish(heroes_win("the Monster falls to its death")),
            _ => {}
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        match id {
            "light_torch" => {
                game.grant(member, "torch");
            }
            THROW if Self::in_reach(game, member) && game.take_item(member, "torch") => {
                game.attacked = true;
                let aim = RollCard::new(
                    FLING,
                    member,
                    "Throw the Torch",
                    RollDice::Trait(Stat::Speed, 0),
                )
                .text("Roll Speed: it strikes if you beat the Monster's 3 dice")
                .total();
                let dodge = RollCard::new(
                    DODGE,
                    game.villain_roller(),
                    "The Monster dodges",
                    RollDice::Fixed(3),
                )
                .text("Roll 3 dice: the Torch strikes if the thrower rolled higher")
                .total();
                game.roll_card(aim);
                game.roll_card(dodge);
            }
            PUSH => {
                let card = RollCard::new(
                    SHOVE,
                    member,
                    "Push the Monster",
                    RollDice::Trait(Stat::Might, 0),
                )
                .text("Roll Might: 6 or more sends it over the edge")
                .pass(6, "It falls to its death", "It holds its ground");
                game.roll_card(card);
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
