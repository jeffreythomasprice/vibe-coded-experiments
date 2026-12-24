//! Haunt 32, Lost. The house is not rearranged.

use data::{CardKind, Stat};

use super::heroes_win;
use crate::game::{Game, HauntOption, HauntScript};
use crate::haunt::Role;

const ORGAN: &str = "organ_room";
const SPENT: &str = "tampered_token";
const PLAY: &str = "play_organ";
const SPOIL: &str = "spoil_controls";
/// Each clue: the action, its room, the trait, and the counter it sets.
const CLUES: [(&str, &str, Stat, &str, &str); 3] = [
    (
        "find_books",
        "library",
        Stat::Knowledge,
        "books",
        "Find the music books (Knowledge 5+)",
    ),
    (
        "study_beasts",
        "game_room",
        Stat::Sanity,
        "beasts",
        "Study the trophies (Sanity 5+)",
    ),
    (
        "read_stars",
        "tower",
        Stat::Knowledge,
        "stars",
        "Read the stars (Knowledge 5+)",
    ),
];
const CONTROLS: [&str; 5] = [
    "chapel",
    "game_room",
    "research_laboratory",
    "operating_laboratory",
    "pentagram_chamber",
];

pub(super) struct Lost;

impl Lost {
    fn in_organ_room(game: &Game, item: &str) -> bool {
        let organ = game.house.find(ORGAN);
        game.holder_of(item)
            .is_some_and(|holder| game.room_of(holder) == organ)
    }

    fn bonus(game: &Game) -> i64 {
        let omens = game
            .open_rooms()
            .iter()
            .filter(|room| game.room_cards.get(&room.0).copied().flatten() == Some(CardKind::Omen))
            .count();
        let clues: i64 = CLUES.iter().map(|clue| 2 * game.counter(clue.3)).sum();
        let helpers = ["madman", "book"]
            .iter()
            .filter(|item| Self::in_organ_room(game, item))
            .count();
        i64::try_from(omens + 2 * helpers).unwrap_or(0) + clues - 3 * game.counter("spoiled")
    }

    fn needed(players: usize) -> i64 {
        match players {
            ..=3 => 15,
            4 => 16,
            5 => 18,
            _ => 20,
        }
    }
}

impl HauntScript for Lost {
    fn setup(&mut self, game: &mut Game, rng: &mut fastrand::Rng) {
        game.build_room(ORGAN, rng);
    }

    /// The air eats at the heroes.
    fn turn_start(&mut self, game: &mut Game, member: usize, role: Role, rng: &mut fastrand::Rng) {
        if role != Role::Hero {
            return;
        }
        for _ in 0..game.dice_roll(2, rng) {
            let highest = Stat::ALL
                .into_iter()
                .max_by_key(|&stat| game.party[member].stats.get(stat).value());
            if let Some(stat) = highest {
                game.change_trait(member, stat, -1);
            }
        }
    }

    fn actions(&self, game: &Game, member: usize) -> Vec<HauntOption> {
        let mut actions = Vec::new();
        let room = game.room_id_of(member);
        if game.role(member) == Role::Hero {
            if room == ORGAN && !game.acted(PLAY) {
                actions.push(HauntOption::new(PLAY, "Play the organ (Knowledge)"));
            }
            for (id, at, _, counter, label) in CLUES {
                if room == at && game.counter(counter) == 0 && !game.acted(id) {
                    actions.push(HauntOption::new(id, label));
                }
            }
        } else {
            let fresh = game.room_of(member).is_some_and(|at| {
                !game
                    .tokens
                    .get(&at)
                    .is_some_and(|tokens| tokens.iter().any(|token| token == SPENT))
            });
            if fresh && CONTROLS.contains(&room.as_str()) && !game.acted(SPOIL) {
                actions.push(HauntOption::new(SPOIL, "Spoil the controls (Knowledge 4+)"));
            }
        }
        actions
    }

    fn step(&mut self, game: &mut Game, id: &str, member: usize, rng: &mut fastrand::Rng) {
        if id == PLAY {
            let song =
                i64::from(game.trait_roll(member, Stat::Knowledge, 0, rng)) + Self::bonus(game);
            game.notice(format!(
                "The song comes to {song} of {}",
                Self::needed(game.party.len())
            ));
            if song >= Self::needed(game.party.len()) {
                game.finish(heroes_win("the house comes home"));
            }
        } else if id == SPOIL {
            if game.trait_roll(member, Stat::Knowledge, 0, rng) >= 4
                && let Some(at) = game.room_of(member)
            {
                game.tokens.entry(at).or_default().push(SPENT.to_owned());
                game.change_counter("spoiled", 1);
            }
        } else if let Some(&(_, _, stat, counter, _)) = CLUES.iter().find(|clue| clue.0 == id)
            && game.trait_roll(member, stat, 0, rng) >= 5
        {
            game.set_counter(counter, 1);
        }
    }
}
