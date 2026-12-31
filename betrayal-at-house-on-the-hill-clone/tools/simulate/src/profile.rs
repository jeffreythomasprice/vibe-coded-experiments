//! What a snapshot every so many turns would do to a save: its size and the time to load it,
//! for games of every length. Written as CSV, and as a table for a person to read.

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use autoplay::{Policy, Report, TurnSample, costs};

/// How many turns apart snapshots are taken. `None` is none at all, as saves are now.
const INTERVALS: [Option<u32>; 12] = [
    None,
    Some(1),
    Some(2),
    Some(3),
    Some(5),
    Some(8),
    Some(10),
    Some(15),
    Some(20),
    Some(30),
    Some(50),
    Some(100),
];

/// Games are grouped by how many turns they lasted.
const BUCKETS: [(&str, u32, u32); 6] = [
    ("1-10", 1, 10),
    ("11-30", 11, 30),
    ("31-60", 31, 60),
    ("61-120", 61, 120),
    ("121-250", 121, 250),
    ("251+", 251, u32::MAX),
];

fn millis(time: Duration) -> f64 {
    time.as_secs_f64() * 1000.0
}

fn percentile<T: Copy + PartialOrd>(sorted: &[T], at: f64) -> Option<T> {
    let place = ((sorted.len().saturating_sub(1)) as f64 * at).round() as usize;
    sorted.get(place).copied()
}

fn rows_path(path: &Path) -> PathBuf {
    path.with_extension("summary.csv")
}

pub fn write(out: &mut impl Write, path: &Path, reports: &[Report]) -> io::Result<()> {
    let games: Vec<&[TurnSample]> = reports
        .iter()
        .map(|report| report.samples.as_slice())
        .filter(|samples| !samples.is_empty())
        .collect();

    let mut rows = BufWriter::new(File::create(path)?);
    writeln!(
        rows,
        "seed,turn,entries,entries_bytes,snapshot_bytes,snapshot_bytes_no_log,log_bytes,replay_ms,restore_ms"
    )?;
    for sample in games.iter().flat_map(|game| game.iter()) {
        writeln!(
            rows,
            "{},{},{},{},{},{},{},{:.3},{:.3}",
            sample.seed,
            sample.turn,
            sample.entries,
            sample.entries_bytes,
            sample.snapshot_bytes,
            sample.snapshot_bytes_no_log,
            sample.log_bytes,
            millis(sample.replay),
            millis(sample.restore),
        )?;
    }
    rows.flush()?;

    let summary_path = rows_path(path);
    let mut summary = BufWriter::new(File::create(&summary_path)?);
    writeln!(
        summary,
        "policy,every,bucket,games,median_bytes,p95_bytes,max_bytes,median_load_ms,p95_load_ms,max_load_ms"
    )?;
    writeln!(
        out,
        "\nsave size at the end of a game (characters, as the browser would keep them) and the slowest load\n"
    )?;
    writeln!(
        out,
        "{:<15} {:>6} {:>8} {:>6} {:>10} {:>10} {:>10} {:>11}",
        "policy", "every", "turns", "games", "median", "p95", "max", "slowest ms"
    )?;
    for policy in Policy::EVERY {
        for every in INTERVALS {
            // Taking no snapshot is the same under every policy.
            if every.is_none() && policy != Policy::All {
                continue;
            }
            for (name, low, high) in BUCKETS {
                let mut sizes = Vec::new();
                let mut loads = Vec::new();
                for game in &games {
                    let turns = game.last().map_or(0, |last| last.turn);
                    if !(low..=high).contains(&turns) {
                        continue;
                    }
                    let costs = costs(game, every, policy);
                    sizes.push(costs.last().map_or(0, |cost| cost.bytes));
                    loads.push(
                        costs
                            .iter()
                            .map(|cost| millis(cost.load))
                            .fold(0.0, f64::max),
                    );
                }
                if sizes.is_empty() {
                    continue;
                }
                sizes.sort_unstable();
                loads.sort_by(f64::total_cmp);
                let (median, p95, most) = (
                    percentile(&sizes, 0.5).unwrap_or(0),
                    percentile(&sizes, 0.95).unwrap_or(0),
                    sizes.last().copied().unwrap_or(0),
                );
                let (fast, slow, slowest) = (
                    percentile(&loads, 0.5).unwrap_or(0.0),
                    percentile(&loads, 0.95).unwrap_or(0.0),
                    loads.last().copied().unwrap_or(0.0),
                );
                let label = every.map_or("never".to_owned(), |every| every.to_string());
                writeln!(
                    summary,
                    "{},{label},{name},{},{median},{p95},{most},{fast:.2},{slow:.2},{slowest:.2}",
                    policy.name(),
                    sizes.len(),
                )?;
                writeln!(
                    out,
                    "{:<15} {label:>6} {name:>8} {:>6} {median:>10} {p95:>10} {most:>10} {slowest:>11.1}",
                    policy.name(),
                    sizes.len(),
                )?;
            }
        }
    }
    summary.flush()?;
    writeln!(
        out,
        "\nwrote {} and {}",
        path.display(),
        summary_path.display()
    )
}
