//! Every written haunt, played with random moves at every player count: it must not panic,
//! stall or ask something that cannot be answered.

use autoplay::{Scenario, play};
use data::GameData;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Fewer than the tool allows, to keep the test quick.
const MOVES: u32 = 700;

/// Plays the haunts whose number leaves this remainder, at every player count.
fn part(remainder: u32) -> TestResult {
    let data: GameData = include_str!("../../../data.toml").parse()?;
    let mut failures = Vec::new();
    for def in data
        .haunt_defs
        .iter()
        .filter(|def| def.number % 8 == remainder)
    {
        for players in 3..=6 {
            for seed in 0..2 {
                let number = def.number;
                let seed = u64::from(number) * 100 + u64::from(players) * 10 + seed;
                let mut scenario = Scenario::quick(Some(number), players)?;
                scenario.max_moves = Some(MOVES);
                let report = play(&data, &scenario, seed)?;
                if report.ending.is_broken() {
                    failures.push(format!(
                        "haunt {number}, {players} players: {}\n  replay: cargo run --profile \
                         simulate -p simulate -- --haunt {number} --players {players} --seed \
                         {seed} --max-moves {MOVES}",
                        report.ending
                    ));
                }
                if failures.len() > 5 {
                    return Err(failures.join("\n").into());
                }
            }
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n").into())
    }
}

#[test]
fn random_play_first_eighth() -> TestResult {
    part(0)
}

#[test]
fn random_play_second_eighth() -> TestResult {
    part(1)
}

#[test]
fn random_play_third_eighth() -> TestResult {
    part(2)
}

#[test]
fn random_play_fourth_eighth() -> TestResult {
    part(3)
}

#[test]
fn random_play_fifth_eighth() -> TestResult {
    part(4)
}

#[test]
fn random_play_sixth_eighth() -> TestResult {
    part(5)
}

#[test]
fn random_play_seventh_eighth() -> TestResult {
    part(6)
}

#[test]
fn random_play_eighth_eighth() -> TestResult {
    part(7)
}
