//! Haunt 25, Voodoo.

use data::{DamageKind, Stat};

use super::{heroes_win, traitor_wins};
use crate::game::{Game, HauntOption, HauntScript, Outcome};
use crate::haunt::Role;

const SEARCH: &str = "search_doll";

#[derive(Debug, Clone, Copy)]
enum Doll {
    Wax,
    China,
    Stone,
    Glass,
    Rag,
}

impl Doll {
    const ALL: [Self; 5] = [Self::Wax, Self::China, Self::Stone, Self::Glass, Self::Rag];

    fn rooms(self) -> [&'static str; 2] {
        match self {
            Self::Wax => ["furnace_room", "kitchen"],
            Self::China => ["balcony", "tower"],
            Self::Stone => ["underground_lake", "graveyard"],
            Self::Glass => ["pentagram_chamber", "chapel"],
            Self::Rag => ["gardens", "conservatory"],
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Wax => "Wax Doll",
            Self::China => "China Doll",
            Self::Stone => "Stone Doll",
            Self::Glass => "Glass Doll",
            Self::Rag => "Rag Doll",
        }
    }

    fn clue(self) -> &'static str {
        match self {
            Self::Wax => "You're burning up!",
            Self::China => "The ground, far below, is waiting.",
            Self::Stone => "Muck in your mouth. You're choking.",
            Self::Glass => "Evil, evil everywhere. Unholy evil.",
            Self::Rag => "Stabbing punctures. Dirt and blood.",
        }
    }
}

#[derive(Default)]
pub(super) struct Voodoo {
    /// Each hero's doll, and the room it is hidden in.
    dolls: Vec<(usize, Doll, &'static str)>,
    begun: bool,
}

impl Voodoo {
    fn curse(game: &mut Game, hero: usize, doll: Doll, turn: i64, rng: &mut fastrand::Rng) {
        match doll {
            Doll::Wax => game.damage(hero, DamageKind::Physical, 1),
            Doll::Glass => game.damage(hero, DamageKind::Mental, 1),
            Doll::China => {
                if i64::from(game.dice_roll(4, rng)) < turn {
                    game.notice("The China Doll falls and shatters");
                    game.kill(hero);
                }
            }
            Doll::Stone => {
                if i64::from(game.trait_roll(hero, Stat::Might, 0, rng)) < turn {
                    for stat in Stat::ALL {
                        game.change_trait(hero, stat, -1);
                    }
                }
            }
            Doll::Rag => {
                if i64::from(game.trait_roll(hero, Stat::Knowledge, 0, rng)) < turn {
                    game.damage(hero, DamageKind::Physical, 2);
                }
            }
        }
    }
}

impl HauntScript for Voodoo {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        let mut dolls = Doll::ALL;
        rng.shuffle(&mut dolls);
        for (hero, doll) in game.heroes().into_iter().zip(dolls) {
            // A room that is in the house, if only one of the two is.
            let [one, two] = doll.rooms();
            let room = match (game.house.find(one), game.house.find(two)) {
                (Some(_), None) => one,
                (None, Some(_)) => two,
                _ if rng.bool() => one,
                _ => two,
            };
            self.dolls.push((hero, doll, room));
            game.notice(format!("To {}: \"{}\"", game.name_of(hero), doll.clue()));
        }
        self.begun = true;
    }

    fn turn_end(&mut self, game: &mut Game, member: usize, _role: Role, rng: &mut fastrand::Rng) {
        if game.traitor() != Some(member) {
            return;
        }
        let turn = game.change_counter("turn", 1);
        for &(hero, doll, _) in &self.dolls {
            if !game.party[hero].dead {
                Self::curse(game, hero, doll, turn, rng);
            }
        }
    }

    /// A hero's doll goes with them.
    fn on_death(&mut self, _game: &mut Game, member: usize) {
        self.dolls.retain(|doll| doll.0 != member);
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let room = game.room_id_of(member);
        let hiding = Doll::ALL
            .iter()
            .any(|doll| doll.rooms().contains(&room.as_str()));
        if game.role(member) == Role::Hero && hiding && !game.acted(SEARCH) {
            vec![HauntOption::new(SEARCH, "Search for a doll (Knowledge 2+)")]
        } else {
            Vec::new()
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        if id != SEARCH || game.trait_roll(member, Stat::Knowledge, 0, rng) < 2 {
            return;
        }
        let room = game.room_id_of(member);
        let found = self.dolls.iter().position(|doll| doll.2 == room);
        match found {
            Some(place) if self.dolls[place].0 == member => {
                let (_, doll, _) = self.dolls.remove(place);
                game.change_counter("dolls", 1);
                game.notice(format!("{} is destroyed", doll.name()));
                game.check_outcome();
            }
            Some(place) => {
                let (owner, doll, _) = self.dolls[place];
                game.notice(format!(
                    "The {} is here: it is {}'s",
                    doll.name(),
                    game.name_of(owner)
                ));
            }
            None => game.notice("There is no doll here"),
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        if !self.begun {
            return None;
        }
        let began = game.rt.as_ref().map_or(0, |rt| rt.heroes_at_start);
        let alive = game.heroes().len();
        if (began - alive.min(began)) * 2 > began {
            Some(traitor_wins("the dolls have taken most of the heroes"))
        } else if self.dolls.is_empty() && alive >= began.div_ceil(2) {
            Some(heroes_win("every doll is destroyed"))
        } else {
            None
        }
    }
}
