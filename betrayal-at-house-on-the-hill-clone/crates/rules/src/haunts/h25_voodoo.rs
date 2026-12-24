//! Haunt 25, Voodoo.

use std::collections::VecDeque;

use data::{DamageKind, Stat};

use super::{heroes_win, traitor_wins};
use crate::game::{Game, HauntOption, HauntScript, Outcome};
use crate::haunt::Role;

const SEARCH: &str = "search_doll";
const HEAR: &str = "hear_clue";
const DOLL: &str = "doll";
const HIDE: &str = "doll_room";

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

    fn effect(self) -> &'static str {
        match self {
            Self::Wax => "Fire burns good and evil.",
            Self::China => "A strong wind pushes you.",
            Self::Stone => "You are sinking into grime. So dark. So dirty.",
            Self::Glass => "Unholy presence, where once there was goodness.",
            Self::Rag => "Blood red, rose death.",
        }
    }
}

#[derive(Default)]
pub(super) struct Voodoo {
    /// Each hero's doll, and the room it is hidden in.
    dolls: Vec<(usize, Doll, &'static str)>,
    begun: bool,
    /// The heroes who have no doll yet, and the dolls not yet given to one.
    waiting: VecDeque<usize>,
    spare: Vec<Doll>,
    /// The doll whose room is being chosen.
    choosing: Option<Doll>,
}

impl Voodoo {
    /// Asks the traitor for the next hero's doll, or else reads out the clues.
    fn next_doll(&mut self, game: &mut Game) {
        let Some(traitor) = game.traitor() else {
            return;
        };
        let Some(&hero) = self.waiting.front() else {
            for &(hero, doll, _) in &self.dolls {
                game.notice(format!("To {}: \"{}\"", game.name_of(hero), doll.clue()));
            }
            self.begun = true;
            return;
        };
        let names = self
            .spare
            .iter()
            .map(|doll| doll.name().to_owned())
            .collect();
        let prompt = format!("Which doll is {}'s?", game.name_of(hero));
        game.ask(traitor, DOLL, &prompt, names);
        game.ask_in_secret();
    }

    fn hide(&mut self, game: &mut Game, doll: Doll, room: &'static str) {
        if let Some(hero) = self.waiting.pop_front() {
            self.dolls.push((hero, doll, room));
        }
        self.next_doll(game);
    }

    fn curse(game: &mut Game, hero: usize, doll: Doll, turn: i64, rng: &mut fastrand::Rng) {
        game.notice(format!("To {}: \"{}\"", game.name_of(hero), doll.effect()));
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
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        self.waiting = game.heroes().into_iter().take(Doll::ALL.len()).collect();
        self.spare = Doll::ALL.to_vec();
        self.next_doll(game);
    }

    fn chose(
        &mut self,
        game: &mut Game,
        key: &str,
        option: usize,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        if key == DOLL && option < self.spare.len() {
            let doll = self.spare.remove(option);
            // A room that is in the house, if only one of the two is.
            let [one, two] = doll.rooms();
            match (game.house.find(one), game.house.find(two)) {
                (Some(_), None) => self.hide(game, doll, one),
                (None, Some(_)) => self.hide(game, doll, two),
                _ => {
                    let Some(traitor) = game.traitor() else {
                        return;
                    };
                    self.choosing = Some(doll);
                    let names = doll
                        .rooms()
                        .iter()
                        .map(|room| room.replace('_', " "))
                        .collect();
                    let prompt = format!("Where is the {}?", doll.name());
                    game.ask(traitor, HIDE, &prompt, names);
                    game.ask_in_secret();
                }
            }
        } else if key == HIDE
            && let Some(doll) = self.choosing.take()
            && let Some(&room) = doll.rooms().get(option)
        {
            self.hide(game, doll, room);
        }
    }

    /// Nobody need stop at a room found on the way.
    fn draws_at_end(&self, _game: &Game) -> bool {
        true
    }

    /// The dolls go on working when the traitor is dead.
    fn plays_when_dead(&self, game: &Game, member: usize) -> bool {
        game.traitor() == Some(member)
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
        let mut actions = Vec::new();
        if game.role(member) != Role::Hero {
            return actions;
        }
        if !game.acted(SEARCH) {
            actions.push(HauntOption::new(SEARCH, "Search for a doll (Knowledge 2+)"));
        }
        if !game.acted(HEAR) && self.dolls.iter().any(|doll| doll.0 == member) {
            actions.push(HauntOption::new(HEAR, "Ask to hear your clue again"));
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        if id == HEAR {
            if let Some(&(hero, doll, _)) = self.dolls.iter().find(|doll| doll.0 == member) {
                game.notice(format!("To {}: \"{}\"", game.name_of(hero), doll.clue()));
            }
            return;
        }
        if id != SEARCH {
            return;
        }
        // Searching a room just found draws what it has.
        game.draw_pending(member);
        if game.trait_roll(member, Stat::Knowledge, 0, rng) < 2 {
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
