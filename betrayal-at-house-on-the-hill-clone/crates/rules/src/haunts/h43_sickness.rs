//! Haunt 43, The Star-Sickness. A dead traitor rises as an Alien at once.

use data::Stat;

use super::{heroes_win, traitor_wins};
use crate::framework::Secrets;
use crate::game::{Game, HauntOption, HauntScript, Outcome};
use crate::haunt::Role;

const LAB: &str = "research_laboratory";
const GROVES: [&str; 2] = ["conservatory", "gardens"];
const HERBS: &str = "herbs";
const SERUM: &str = "serum";
const SAFE: &str = "inoculated";
const BREW: &str = "brew";
const ADD: &str = "add_herbs";
const INJECT: &str = "inject:";

#[derive(Default)]
pub(super) struct Sickness {
    begun: bool,
    /// Explorers whose death was the Serum's doing.
    cured: Vec<usize>,
}

impl Sickness {
    fn needed(game: &Game) -> i64 {
        i64::try_from(game.party.len()).unwrap_or(0)
    }

    /// The last of the work in the lab yields the Serum.
    fn finish_brew(game: &mut Game, member: usize) {
        let lab = game.counter("lab");
        let herbs = game.counter("herbs_brought");
        if game.counter("serum") == 0 && lab >= 1 && herbs >= 1 && lab + herbs >= Self::needed(game)
        {
            game.set_counter("serum", 1);
            game.grant(member, SERUM);
        }
    }

    fn inject(&mut self, game: &mut Game, target: usize) {
        if game.role(target) == Role::Hero {
            game.add_state(target, SAFE);
            for stat in Stat::ALL {
                game.party[target].stats.get_mut(stat).heal();
            }
        } else {
            self.cured.push(target);
            game.kill(target);
        }
        game.check_outcome();
    }
}

impl HauntScript for Sickness {
    /// Two tokens each, of which the one numbered 1 makes a traitor.
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let players = game.party.len();
        let mut tokens: Vec<u32> = (1..=2 * players as u32).collect();
        rng.shuffle(&mut tokens);
        let hands: Vec<Vec<u32>> = tokens.chunks(2).map(<[u32]>::to_vec).collect();
        let secrets = Secrets::from_hands(hands);
        let first = secrets.holder_of_one();
        if let Some(rt) = &mut game.rt {
            rt.secrets = Some(secrets);
        }
        if let Some(haunt) = &mut game.haunt {
            haunt.traitor = first;
        }
        if let Some(first) = first {
            game.set_role(first, Role::HiddenTraitor);
            for other in 0..players {
                if other != first && game.role(other) == Role::HiddenTraitor {
                    game.set_role(other, Role::Hero);
                }
            }
        }
        game.build_room(LAB, rng);
        self.begun = true;
    }

    /// The sickness works on everyone at the end of the revealer's turn.
    fn turn_end(&mut self, game: &mut Game, member: usize, role: Role, rng: &mut fastrand::Rng) {
        if role == Role::Hero
            && GROVES.contains(&game.room_id_of(member).as_str())
            && game.trait_roll(member, Stat::Knowledge, 0, rng) >= 3
        {
            game.grant(member, HERBS);
        }
        if game
            .haunt
            .as_ref()
            .is_none_or(|haunt| haunt.revealer != member)
        {
            return;
        }
        let turn = u32::try_from(game.change_counter("turn", 1)).unwrap_or(1);
        for each in 0..game.party.len() {
            if game.party[each].dead || game.has_state(each, SAFE) {
                continue;
            }
            // No limit on these dice.
            let sickness = cards::dice::total(&cards::dice::roll(turn, rng));
            let resisted = game.trait_roll(each, Stat::Might, 0, rng);
            if sickness > resisted {
                game.damage(each, data::DamageKind::Physical, sickness - resisted);
            }
        }
    }

    fn on_death(&mut self, game: &mut Game, member: usize) {
        if game.role(member) != Role::Hero
            && !self.cured.contains(&member)
            && let Some((area, pos)) = game.room_of(member)
        {
            game.spawn_haunt_monster("star_alien", area, pos, 1);
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        if game.room_id_of(member) == LAB && game.counter("serum") == 0 {
            if !game.acted(BREW) {
                actions.push(HauntOption::new(BREW, "Work on the Serum (Knowledge 5+)"));
            }
            if game.held(member, HERBS) > 0 {
                actions.push(HauntOption::new(ADD, "Add the herbs"));
            }
        }
        if game.held(member, SERUM) > 0 && game.moves_left > 0 {
            for other in 0..game.party.len() {
                if !game.party[other].dead
                    && !game.has_state(other, SAFE)
                    && game.room_of(other) == game.room_of(member)
                {
                    actions.push(HauntOption::new(
                        format!("{INJECT}{other}"),
                        format!("Inoculate {} (1 move)", game.name_of(other)),
                    ));
                }
            }
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        match id {
            BREW => {
                let others = (0..game.party.len())
                    .filter(|&other| {
                        other != member
                            && !game.party[other].dead
                            && game.room_of(other) == game.room_of(member)
                    })
                    .count() as i32;
                let book = i32::from(game.held(member, "book") > 0);
                if game.trait_roll(member, Stat::Knowledge, others + book, rng) >= 5 {
                    game.change_counter("lab", 1);
                    Self::finish_brew(game, member);
                }
            }
            ADD => {
                if game.take_item(member, HERBS) {
                    game.change_counter("herbs_brought", 1);
                    Self::finish_brew(game, member);
                }
            }
            _ => {
                if let Some(target) = id.strip_prefix(INJECT).and_then(|s| s.parse().ok()) {
                    game.moves_left = game.moves_left.saturating_sub(1);
                    self.inject(game, target);
                }
            }
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        if !self.begun {
            return None;
        }
        let heroes = game.heroes();
        if heroes.is_empty() {
            Some(traitor_wins("nobody is left uninfected"))
        } else {
            heroes
                .iter()
                .all(|&hero| game.has_state(hero, SAFE))
                .then(|| heroes_win("everyone left is inoculated"))
        }
    }
}
