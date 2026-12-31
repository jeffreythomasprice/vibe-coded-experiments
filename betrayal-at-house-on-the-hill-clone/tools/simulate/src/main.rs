//! Plays whole games without the browser, from a scenario file or just a haunt number. See
//! `SIMULATE.md`.

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

mod profile;

use autoplay::{Ending, Report, Scenario, ScenarioError};
use clap::Parser;
use data::{DataError, GameData, Winner};

#[derive(Parser)]
struct Args {
    /// A scenario file.
    scenario: Option<PathBuf>,
    /// Start this haunt, instead of reading a scenario.
    #[arg(long, conflicts_with = "scenario")]
    haunt: Option<u32>,
    /// How many play, without a scenario.
    #[arg(long, conflicts_with = "scenario")]
    players: Option<u32>,
    /// Play just this seed and print its log.
    #[arg(long, conflicts_with = "count")]
    seed: Option<u64>,
    /// How many games to play, instead of the scenario's `seeds`.
    #[arg(long)]
    count: Option<u64>,
    /// Instead of the scenario's `max_moves`.
    #[arg(long)]
    max_moves: Option<u32>,
    /// Print the log of every game.
    #[arg(long)]
    log: bool,
    /// Measure what saves of each game would cost with a snapshot every so many turns,
    /// write one row per turn of every game to this CSV, and its summary beside it.
    #[arg(long)]
    save_profile: Option<PathBuf>,
    #[arg(long, default_value = "data.toml")]
    data: PathBuf,
}

#[derive(Debug, thiserror::Error)]
enum SimulateError {
    #[error(transparent)]
    Data(#[from] DataError),
    #[error(transparent)]
    Scenario(#[from] ScenarioError),
    #[error("seed {seed}: {source}")]
    Seed { seed: u64, source: ScenarioError },
    #[error("give a scenario file, or --haunt or --players")]
    Nothing,
    #[error("cannot write output: {0}")]
    Io(#[from] io::Error),
}

/// The command that plays this seed again on its own.
fn replay(args: &Args, seed: u64) -> String {
    let mut command = "cargo run --profile simulate -p simulate --".to_owned();
    if let Some(path) = &args.scenario {
        command.push_str(&format!(" {}", path.display()));
    }
    if let Some(haunt) = args.haunt {
        command.push_str(&format!(" --haunt {haunt}"));
    }
    if let Some(players) = args.players {
        command.push_str(&format!(" --players {players}"));
    }
    if let Some(moves) = args.max_moves {
        command.push_str(&format!(" --max-moves {moves}"));
    }
    format!("{command} --seed {seed}")
}

fn summary(out: &mut impl Write, reports: &[Report]) -> io::Result<()> {
    let count = reports.len();
    let mut heroes = 0;
    let mut traitor = 0;
    let mut unfinished = 0;
    let mut broken = 0;
    let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
    for report in reports {
        match &report.ending {
            Ending::Won { side, reason } => {
                let side = match side {
                    Winner::Heroes => {
                        heroes += 1;
                        "heroes"
                    }
                    Winner::Traitor => {
                        traitor += 1;
                        "traitor"
                    }
                };
                *reasons.entry(format!("{side}: {reason}")).or_default() += 1;
            }
            Ending::MoveLimit => unfinished += 1,
            Ending::Stuck(_) | Ending::Panicked(_) => broken += 1,
        }
    }
    let rounds: u32 = reports.iter().map(|report| report.rounds).sum();
    writeln!(
        out,
        "{count} games: heroes won {heroes}, traitor won {traitor}, {unfinished} hit the move \
         limit, {broken} broke"
    )?;
    writeln!(
        out,
        "average rounds of haunt: {:.1}",
        f64::from(rounds) / count.max(1) as f64
    )?;
    for (reason, times) in reasons {
        writeln!(out, "  {times:>4}  {reason}")?;
    }
    Ok(())
}

/// Plays the games; `false` if something broke or an expectation was missed.
fn run(args: &Args) -> Result<bool, SimulateError> {
    let data = GameData::load(&args.data)?;
    let mut scenario = match &args.scenario {
        Some(path) => Scenario::load(path)?,
        None if args.haunt.is_none() && args.players.is_none() => {
            return Err(SimulateError::Nothing);
        }
        None => Scenario::quick(args.haunt, args.players.unwrap_or(3))?,
    };
    if args.max_moves.is_some() {
        scenario.max_moves = args.max_moves;
    }
    scenario.validate(&data)?;

    let range = scenario.seed_range();
    let seeds: Vec<u64> = match (args.seed, args.count) {
        (Some(seed), _) => vec![seed],
        (None, Some(count)) => (range.start..range.start.saturating_add(count)).collect(),
        (None, None) => range.collect(),
    };
    let whole = args.seed.is_none() && args.count.is_none();

    // Every seed is played at once; `AUTOPLAY_THREADS=1` plays them one at a time.
    let played = autoplay::par_map(&seeds, |&seed| {
        tracing::debug!(seed, "playing");
        autoplay::play_profiled(&data, &scenario, seed, args.save_profile.is_some())
            .map_err(|source| SimulateError::Seed { seed, source })
    });
    let mut out = io::stdout().lock();
    let mut reports = Vec::new();
    for report in played {
        let report = report?;
        if args.log || args.seed.is_some() {
            for line in &report.log {
                writeln!(out, "{line}")?;
            }
            writeln!(out)?;
        }
        reports.push(report);
    }

    if args.seed.is_none() {
        summary(&mut out, &reports)?;
    }
    if let Some(path) = &args.save_profile {
        profile::write(&mut out, path, &reports)?;
    }
    let checks = autoplay::check(&scenario, &reports, whole);
    for check in &checks {
        let mark = if check.met { "ok  " } else { "FAIL" };
        writeln!(out, "{mark} {}", check.what)?;
    }
    if !whole && scenario.expect.is_some() {
        writeln!(
            out,
            "(what the scenario expects of all its games together was not checked)"
        )?;
    }
    for report in reports.iter().filter(|report| report.ending.is_broken()) {
        writeln!(out, "seed {}: {}", report.seed, report.ending)?;
        writeln!(out, "  replay: {}", replay(args, report.seed))?;
    }
    Ok(checks.iter().all(|check| check.met))
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                // The rules say much at `info` that the game log already has.
                .unwrap_or_else(|_| "simulate=info,autoplay=info,rules=warn".into()),
        )
        .with_writer(io::stderr)
        .init();
    match run(&Args::parse()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            tracing::error!(%error, "simulation failed");
            ExitCode::FAILURE
        }
    }
}
