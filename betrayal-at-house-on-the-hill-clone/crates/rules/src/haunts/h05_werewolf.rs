//! Haunt 5, I Was a Teenage Lycanthrope.

use data::Stat;

use super::heroes_win;
use crate::game::{FightReport, Foe, Game, HauntScript, Outcome, RollCard, RollDice};
use crate::haunt::Role;

const BITTEN_ASK: &str = "grow";
const POINT: &str = "point";
const CURSE: &str = "werewolf";
const TURNING: &str = "curse_roll";

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Werewolf {
    /// Heroes who carry the curse and may yet turn.
    bitten: Vec<usize>,
    begun: bool,
}

impl Werewolf {
    /// What becoming a Werewolf does.
    fn turn(game: &mut Game, member: usize) {
        game.join_villains(member);
        game.drop_everything(member);
        let heroes = game.heroes().len();
        for stat in Stat::ALL {
            game.party[member].stats.get_mut(stat).heal();
        }
        game.add_state(member, CURSE);
        for left in (1..=heroes).rev() {
            game.ask(
                member,
                POINT,
                &format!("The change: a point to spend ({left} left)"),
                Stat::ALL.map(|stat| stat.name().to_owned()).to_vec(),
            );
        }
    }

    fn is_wolf(game: &Game, foe: Foe) -> bool {
        match foe {
            Foe::Explorer(member) => game.role(member) != Role::Hero,
            Foe::Monster(token) => game.living_monsters("dog").contains(&token),
        }
    }
}

impl HauntScript for Werewolf {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        if let Some(traitor) = game.traitor() {
            Self::turn(game, traitor);
            self.begun = true;
        }
    }

    fn turn_start(&mut self, game: &mut Game, member: usize, role: Role, _rng: &mut fastrand::Rng) {
        if role != Role::Hero {
            game.drop_everything(member);
            game.ask(
                member,
                BITTEN_ASK,
                "The beast grows stronger",
                vec!["Gain 1 Might".to_owned(), "Gain 1 Speed".to_owned()],
            );
        } else if self.bitten.contains(&member) {
            game.roll_card(
                RollCard::new(
                    TURNING,
                    member,
                    "Fight the curse",
                    RollDice::Trait(Stat::Sanity, 0),
                )
                .text("The bite festers. A Sanity roll of 4+ holds the curse off for now; less and you become a Werewolf.")
                .pass(4, "The curse holds off", "The curse takes hold"),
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
        _rng: &mut fastrand::Rng,
    ) {
        if key == TURNING && row != 0 && self.bitten.contains(&member) {
            self.bitten.retain(|&each| each != member);
            game.note_card("The curse takes hold: a Werewolf");
            Self::turn(game, member);
            game.end_turn_soon();
        }
    }

    fn chose(
        &mut self,
        game: &mut Game,
        key: &str,
        option: usize,
        member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == POINT
            && let Some(&stat) = Stat::ALL.get(option)
        {
            game.change_trait(member, stat, 1);
        } else if key == BITTEN_ASK {
            let stat = if option == 0 {
                Stat::Might
            } else {
                Stat::Speed
            };
            game.change_trait(member, stat, 1);
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        if id == "find_revolver" && !game.take_card(member, "revolver", rng) {
            game.notice("The Revolver is not in the stack");
        }
    }

    fn may_use(&self, game: &Game, _member: usize, action: &str) -> bool {
        match action {
            "find_revolver" => !game.in_play("revolver"),
            "make_bullets" => !game.in_play("silver_bullets"),
            _ => true,
        }
    }

    fn on_skull(&mut self, game: &mut Game, member: usize, _rng: &mut fastrand::Rng) -> bool {
        game.role(member) != Role::Hero
    }

    fn fought(&mut self, game: &mut Game, fight: &FightReport, _rng: &mut fastrand::Rng) -> bool {
        let silver = match fight.winner {
            Foe::Explorer(hero) => {
                game.role(hero) == Role::Hero
                    && game.held(hero, "silver_bullets") > 0
                    && fight.weapon.as_deref() == Some("revolver")
            }
            Foe::Monster(_) => false,
        };
        if silver && Self::is_wolf(game, fight.loser) {
            match fight.loser {
                Foe::Explorer(wolf) => game.kill(wolf),
                Foe::Monster(token) => game.kill_monster(token),
            }
            return true;
        }
        if let Foe::Explorer(victim) = fight.loser
            && Self::is_wolf(game, fight.winner)
            && game.role(victim) == Role::Hero
            && !self.bitten.contains(&victim)
        {
            self.bitten.push(victim);
        }
        false
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        let wolves = (0..game.party.len())
            .filter(|&member| game.role(member) != Role::Hero)
            .any(|member| !game.party[member].dead);
        (self.begun && !wolves).then(|| heroes_win("every Werewolf is dead"))
    }
}
