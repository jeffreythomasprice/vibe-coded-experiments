//! Every scenario in `scenarios/`, with what it expects.

use std::path::Path;

use autoplay::{Scenario, check, par_map, play};
use data::GameData;

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
fn the_committed_scenarios_come_out_as_they_expect() -> TestResult {
    let data: GameData = include_str!("../../../data.toml").parse()?;
    let folder = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../scenarios"));
    let mut failures = Vec::new();
    let mut found = 0;
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        if path.extension().is_none_or(|extension| extension != "toml") {
            continue;
        }
        found += 1;
        let scenario = Scenario::load(&path)?;
        let seeds: Vec<u64> = scenario.seed_range().collect();
        let reports = par_map(&seeds, |&seed| play(&data, &scenario, seed))
            .into_iter()
            .collect::<Result<Vec<_>, _>>()?;
        failures.extend(
            check(&scenario, &reports, true)
                .into_iter()
                .filter(|check| !check.met)
                .map(|check| {
                    format!(
                        "{}: {}\n  run: cargo run --profile simulate -p simulate -- {}",
                        path.display(),
                        check.what,
                        path.display()
                    )
                }),
        );
    }
    assert!(found > 0, "there are no scenarios in {}", folder.display());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    Ok(())
}
