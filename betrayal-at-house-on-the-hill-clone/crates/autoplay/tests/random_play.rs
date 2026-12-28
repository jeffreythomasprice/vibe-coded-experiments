//! Every written haunt, played with random moves at every player count: it must not panic,
//! stall or ask something that cannot be answered.

use autoplay::{Scenario, par_map, play};
use data::GameData;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Fewer than the tool allows, to keep the test quick.
const MOVES: u32 = 700;

/// Every haunt, at every player count, with two seeds each. All the games are played at
/// once, on every core, so this is one test and not several to be run side by side.
#[test]
fn random_play_every_haunt() -> TestResult {
    let data: GameData = include_str!("../../../data.toml").parse()?;
    let mut games = Vec::new();
    for def in &data.haunt_defs {
        for players in 3..=6 {
            for seed in 0..2 {
                let seed = u64::from(def.number) * 100 + u64::from(players) * 10 + seed;
                games.push((def.number, players, seed));
            }
        }
    }
    let results = par_map(&games, |&(number, players, seed)| {
        let mut scenario = Scenario::quick(Some(number), players)?;
        scenario.max_moves = Some(MOVES);
        let report = play(&data, &scenario, seed)?;
        Ok::<_, autoplay::ScenarioError>(report.ending.is_broken().then(|| {
            format!(
                "haunt {number}, {players} players: {}\n  replay: cargo run --profile simulate \
                 -p simulate -- --haunt {number} --players {players} --seed {seed} --max-moves \
                 {MOVES}",
                report.ending
            )
        }))
    });
    let mut failures = Vec::new();
    for result in results {
        failures.extend(result?);
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("\n").into())
    }
}
