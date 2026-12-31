//! Haunt 24, Fly Away Home.

use std::collections::{BTreeSet, VecDeque};

use data::{Area, DamageKind, Stat};
use house::Pos;

use super::{Room, heroes_win};
use crate::game::{Game, HauntOption, HauntScript, Outcome, RollCard, RollDice};
use crate::haunt::Role;

/// The rooms Bats can get in by.
const WAYS_IN: [&str; 13] = [
    "tower",
    "chasm",
    "conservatory",
    "entrance_hall",
    "gardens",
    "graveyard",
    "patio",
    "balcony",
    "grand_staircase",
    "master_bedroom",
    "bedroom",
    "chapel",
    "dining_room",
];
/// As many as there are tokens for.
const MOST: usize = 24;
const SWAT: &str = "swat";
const SWAT_WITH: &str = "swat:";
const ROOST: &str = "roost";
const ENTRY: &str = "bat_entry";
const LATCH: &str = "latch:";
const ARRIVE: &str = "arrive";
const SWAT_ROLL: &str = "swat_roll:";
const SWAT_BAT: &str = "swat_bat";
/// The start of the key of the question of whom a Bat goes after, ending in its token.
const PREY: &str = "bat_prey:";
const ORGAN_WAYS: [&str; 2] = ["play_organ", "play_organ_music"];
/// Where the first Bats are, three in one of each pair.
const ROOSTS: [[&str; 2]; 2] = [["tower", "attic"], ["chasm", "catacombs"]];

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(super) struct Bats {
    /// Who has Bats on them, and how many.
    clinging: Vec<u32>,
    begun: bool,
    /// The pairs of rooms the traitor has still to choose between.
    roosts: VecDeque<Vec<Room>>,
    /// Those that came in this turn, which used a space of their move.
    new: BTreeSet<u32>,
    /// The Bats still to be let in by hand, and the rooms given one this time round.
    coming: u32,
    given: Vec<Room>,
    /// The heroes each Bat that waits for the traitor's word could go after.
    choices: Vec<(u32, Vec<usize>)>,
    /// A swat under way: who, whom it is at, and what the swatter rolled.
    swat: Option<Swat>,
}

#[derive(Clone, Copy, serde::Serialize, serde::Deserialize)]
struct Swat {
    member: usize,
    bitten: usize,
    rolled: u32,
}

impl Bats {
    fn clinging_to(&self, member: usize) -> u32 {
        self.clinging.get(member).copied().unwrap_or(0)
    }

    fn total(&self) -> u32 {
        self.clinging.iter().sum()
    }

    fn count(&self, game: &mut Game) {
        game.set_counter("clinging", i64::from(self.total()));
    }

    fn enter(&self, game: &mut Game, room: Room) -> Vec<u32> {
        let out = game.living_monsters("bat").len() + self.total() as usize;
        if out < MOST {
            game.spawn_haunt_monster("bat", room.0, room.1, 1)
        } else {
            Vec::new()
        }
    }

    fn roost(&mut self, game: &mut Game, at: Room) {
        for _ in 0..3 {
            self.enter(game, at);
        }
    }

    fn next_roost(&mut self, game: &mut Game) {
        if let (Some(rooms), Some(traitor)) = (self.roosts.front(), game.traitor()) {
            let rooms = rooms.clone();
            game.ask_room(
                traitor,
                ROOST,
                "Where do three Bats roost?",
                rooms,
                Vec::new(),
            );
        }
    }

    fn fly_in(&mut self, game: &mut Game, at: Room) {
        self.new.extend(self.enter(game, at));
    }

    /// Asks the traitor which way the next Bat gets in: each way has one before any has
    /// two.
    fn ask_entry(&mut self, game: &mut Game) {
        let Some(traitor) = game.traitor() else {
            return;
        };
        if self.coming == 0 {
            return;
        }
        let ways = game.found(&WAYS_IN);
        if ways.iter().all(|way| self.given.contains(way)) {
            self.given.clear();
        }
        let free: Vec<Room> = ways
            .into_iter()
            .filter(|way| !self.given.contains(way))
            .collect();
        let prompt = format!("Which way does a Bat get in? {} to come", self.coming);
        game.ask_room(traitor, ENTRY, &prompt, free, Vec::new());
    }

    /// The Bat tries to latch onto the hero: a die is rolled for it.
    fn latch(&mut self, game: &mut Game, bat: u32, hero: usize) {
        let name = game.name_of(hero);
        let roller = game.villain_roller();
        game.roll_card(
            RollCard::new(
                format!("{LATCH}{bat}:{hero}"),
                roller,
                "A Bat swoops",
                RollDice::Fixed(1),
            )
            .text(format!("A roll of 2 and the Bat latches onto {name}."))
            .pass(2, "The Bat latches on", "The Bat flutters off"),
        );
    }

    /// The die of a Bat's swoop has been rolled.
    fn latched(&mut self, game: &mut Game, bat: u32, hero: usize, row: usize) {
        if row == 0
            && !game.party[hero].dead
            && game.living_monsters("bat").contains(&bat)
            && let Some(clinging) = self.clinging.get_mut(hero)
        {
            game.kill_monster(bat);
            *clinging += 1;
            game.note_card(format!("A Bat latches onto {}", game.name_of(hero)));
            self.count(game);
        }
    }

    /// The dice for the Bats that get in have been rolled.
    fn arrive(&mut self, game: &mut Game, coming: u32, rng: &mut fastrand::Rng) {
        let mut ways: Vec<Room> = game.found(&WAYS_IN);
        if ways.is_empty() || coming == 0 {
            return;
        }
        let out = game.living_monsters("bat").len() + self.total() as usize;
        let coming = coming.min(u32::try_from(MOST.saturating_sub(out)).unwrap_or(0));
        if game.manual_monsters {
            self.coming = coming;
            self.given.clear();
            // Enough for every way in leaves no choice for the first of them.
            if self.coming as usize >= ways.len() {
                for &at in &ways {
                    self.fly_in(game, at);
                }
                self.coming -= u32::try_from(ways.len()).unwrap_or(0);
            }
            self.ask_entry(game);
        } else {
            rng.shuffle(&mut ways);
            for bat in 0..coming as usize {
                self.fly_in(game, ways[bat % ways.len()]);
            }
        }
        self.count(game);
    }

    fn musician(game: &Game, member: usize) -> bool {
        game.party.get(member).is_some_and(|member| {
            game.data
                .characters
                .iter()
                .filter(|each| each.id == member.id)
                .flat_map(|each| &each.hobbies)
                .any(|hobby| hobby.contains("Music"))
        })
    }

    /// Someone in the member's room who has a Bat on them, themselves first.
    fn bitten_near(&self, game: &Game, member: usize) -> Option<usize> {
        std::iter::once(member)
            .chain(0..game.party.len())
            .find(|&each| {
                self.clinging_to(each) > 0
                    && !game.party[each].dead
                    && game.room_of(each) == game.room_of(member)
            })
    }
}

impl HauntScript for Bats {
    fn setup(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        self.clinging = vec![0; game.party.len()];
        if let Some(traitor) = game.traitor() {
            game.kill(traitor);
        }
        for rooms in ROOSTS {
            let found = game.found(&rooms);
            match found[..] {
                [] => {}
                [only] => self.roost(game, only),
                _ => self.roosts.push_back(found),
            }
        }
        self.next_roost(game);
        self.begun = true;
    }

    /// More get in before the Bats move.
    fn monster_phase(&mut self, game: &mut Game, _rng: &mut fastrand::Rng) {
        self.new.clear();
        if game.counter("quiet") > 0 {
            return;
        }
        let dice = u32::try_from(game.party.len()).unwrap_or(0);
        if dice == 0 || game.found(&WAYS_IN).is_empty() {
            return;
        }
        let roller = game.villain_roller();
        game.roll_card(
            RollCard::new(ARRIVE, roller, "More Bats", RollDice::Fixed(dice))
                .text("One Bat gets into the house for each point rolled.")
                .total(),
        );
    }

    /// Coming in counts as a room moved.
    fn monster_steps(&self, _game: &Game, token: u32, steps: u32) -> u32 {
        if self.new.contains(&token) {
            steps.saturating_sub(1)
        } else {
            steps
        }
    }

    fn picked(
        &mut self,
        game: &mut Game,
        key: &str,
        at: (Area, Pos),
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        match key {
            ROOST => {
                self.roosts.pop_front();
                self.roost(game, at);
                self.next_roost(game);
            }
            ENTRY => {
                self.coming = self.coming.saturating_sub(1);
                self.given.push(at);
                self.fly_in(game, at);
                self.ask_entry(game);
                self.count(game);
            }
            _ => {}
        }
    }

    /// Those in the air try to latch on.
    fn round_end(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        self.new.clear();
        for bat in game.living_monsters("bat") {
            let Some(at) = game.monster_room(bat) else {
                continue;
            };
            let prey: Vec<usize> = game
                .heroes()
                .into_iter()
                .filter(|&hero| game.room_of(hero) == Some(at))
                .collect();
            match (prey.len(), game.traitor()) {
                (2.., Some(traitor)) if game.manual_monsters => {
                    // The traitor's player says which hero it goes after.
                    let names = prey.iter().map(|&hero| game.name_of(hero)).collect();
                    let prompt = format!(
                        "Which hero does the Bat in {} go after?",
                        game.room_name(at.0, at.1)
                    );
                    game.ask(traitor, &format!("{PREY}{bat}"), &prompt, names);
                    self.choices.push((bat, prey));
                }
                _ => {
                    if let Some(hero) = rng.choice(prey) {
                        self.latch(game, bat, hero);
                    }
                }
            }
        }
        self.count(game);
    }

    fn chose(
        &mut self,
        game: &mut Game,
        key: &str,
        option: usize,
        _member: usize,
        _rng: &mut fastrand::Rng,
    ) {
        let Some(bat) = key.strip_prefix(PREY).and_then(|id| id.parse::<u32>().ok()) else {
            return;
        };
        let Some(place) = self.choices.iter().position(|each| each.0 == bat) else {
            return;
        };
        let (_, prey) = self.choices.remove(place);
        if let Some(&hero) = prey.get(option)
            && !game.party[hero].dead
            && game.living_monsters("bat").contains(&bat)
        {
            self.latch(game, bat, hero);
        }
        self.count(game);
    }

    fn turn_start(
        &mut self,
        game: &mut Game,
        member: usize,
        _role: Role,
        _rng: &mut fastrand::Rng,
    ) {
        game.damage(member, DamageKind::Physical, self.clinging_to(member));
    }

    fn speed(&self, _game: &Game, member: usize, speed: u32) -> u32 {
        match self.clinging_to(member) {
            0 => speed,
            bats => speed.saturating_sub(bats).max(1),
        }
    }

    fn on_death(&mut self, game: &mut Game, member: usize) {
        if let Some(bats) = self.clinging.get_mut(member) {
            *bats = 0;
        }
        self.count(game);
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        if game.role(member) == Role::Hero
            && !game.attacked
            && self.bitten_near(game, member).is_some()
        {
            let mut actions = vec![HauntOption::new(SWAT, "Attack a clinging Bat (Might)")];
            for weapon in game.ready_weapons(member) {
                // Those that must pass a check first are no use for a swat.
                if weapon
                    .weapon
                    .as_ref()
                    .is_some_and(|each| each.stat == Stat::Might && !each.roll_first)
                {
                    actions.push(HauntOption::new(
                        format!("{SWAT_WITH}{}", weapon.serial()),
                        format!("Attack a clinging Bat with the {}", weapon.name),
                    ));
                }
            }
            actions
        } else {
            Vec::new()
        }
    }

    /// A musician plays the organ more easily.
    fn may_use(&self, game: &Game, member: usize, action: &str) -> bool {
        match ORGAN_WAYS.iter().position(|&each| each == action) {
            Some(way) => (way == 1) == Self::musician(game, member),
            None => true,
        }
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, _rng: &mut fastrand::Rng) {
        let weapon = id
            .strip_prefix(SWAT_WITH)
            .and_then(|serial| serial.parse::<u32>().ok());
        if id != SWAT && weapon.is_none() {
            return;
        }
        let Some(bitten) = self.bitten_near(game, member) else {
            return;
        };
        game.attacked = true;
        let extra = weapon.map_or(0, |serial| game.spend_weapon(serial));
        self.swat = Some(Swat {
            member,
            bitten,
            rolled: 0,
        });
        game.roll_card(
            RollCard::new(
                format!("{SWAT_ROLL}{member}"),
                member,
                "Swat a Bat",
                RollDice::Trait(Stat::Might, extra),
            )
            .text("Your Might against two dice for the Bat. Win and the Bat is killed; lose and you take the difference.")
            .total(),
        );
    }

    fn rolled(
        &mut self,
        game: &mut Game,
        key: &str,
        row: usize,
        total: u32,
        _member: usize,
        rng: &mut fastrand::Rng,
    ) {
        if let Some(rest) = key.strip_prefix(LATCH) {
            let mut parts = rest.split(':').map(|part| part.parse::<usize>().ok());
            if let (Some(Some(bat)), Some(Some(hero))) = (parts.next(), parts.next()) {
                self.latched(game, u32::try_from(bat).unwrap_or(0), hero, row);
            }
        } else if key == ARRIVE {
            self.arrive(game, total, rng);
        } else if key.starts_with(SWAT_ROLL) {
            if let Some(swat) = &mut self.swat {
                swat.rolled = total;
                let roller = game.villain_roller();
                game.roll_card(
                    RollCard::new(SWAT_BAT, roller, "The Bat's roll", RollDice::Fixed(2))
                        .text("The Bat fights back with two dice.")
                        .total(),
                );
            }
        } else if key == SWAT_BAT
            && let Some(Swat {
                member,
                bitten,
                rolled,
            }) = self.swat.take()
        {
            if rolled > total {
                if let Some(clinging) = self.clinging.get_mut(bitten) {
                    *clinging = clinging.saturating_sub(1);
                }
                game.note_card("The Bat is killed");
                self.count(game);
            } else if total > rolled {
                // As in any attack that is lost.
                game.damage(member, DamageKind::Physical, total - rolled);
            } else {
                game.note_card("Neither wins");
            }
        }
    }

    fn check_win(&mut self, game: &Game) -> Option<Outcome> {
        (self.begun && game.counter("quiet") > 0 && self.total() == 0)
            .then(|| heroes_win("the Bats are gone"))
    }
}
