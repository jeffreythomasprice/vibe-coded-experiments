//! Prints generated rooms as text, to look over layouts without the browser.

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use data::{DataError, GameData, Placement};
use rooms::{Cell, GenError, ROOM_SIZE, RoomPlan};

#[derive(Parser)]
struct Args {
    /// Room ids; all rooms if none are given.
    rooms: Vec<String>,
    #[arg(long, default_value = "data.toml")]
    data: PathBuf,
    /// The seed of the first instance.
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// Instances of each room.
    #[arg(long, default_value_t = 1)]
    count: u64,
}

#[derive(Debug, thiserror::Error)]
enum PreviewError {
    #[error(transparent)]
    Data(#[from] DataError),
    #[error(transparent)]
    Gen(#[from] GenError),
    #[error("cannot write output: {0}")]
    Io(#[from] io::Error),
}

/// Floor things are capital letters; things that do not block are lower case.
fn picture(plan: &RoomPlan) -> String {
    let mut cells: Vec<Vec<char>> = (0..ROOM_SIZE)
        .map(|row| {
            (0..ROOM_SIZE)
                .map(|col| match plan.cells.get(col, row) {
                    Cell::Wall => '#',
                    Cell::Door => 'D',
                    Cell::Floor => '.',
                    Cell::Fill => '~',
                })
                .collect()
        })
        .collect();
    let mut legend = String::new();
    // Floor things last, so they show over what they stand on.
    let mut things: Vec<_> = plan.things.iter().collect();
    things.sort_by_key(|t| t.placement == Placement::Floor);
    for (letter, thing) in ('a'..='z').cycle().zip(things) {
        let letter = if thing.placement == Placement::Floor {
            letter.to_ascii_uppercase()
        } else {
            letter
        };
        for row in thing.row..thing.row + thing.footprint[1] {
            for col in thing.col..thing.col + thing.footprint[0] {
                cells[row as usize][col as usize] = letter;
            }
        }
        legend.push_str(&format!(
            "  {letter} {} ({})\n",
            thing.id,
            thing.placement.as_str()
        ));
    }
    let grid: String = cells
        .into_iter()
        .map(|row| row.into_iter().flat_map(|c| [c, ' ']).collect::<String>() + "\n")
        .collect();
    grid + &legend
}

fn run(args: &Args) -> Result<(), PreviewError> {
    let data = GameData::load(&args.data)?;
    let ids: Vec<String> = if args.rooms.is_empty() {
        data.rooms.iter().map(|room| room.id.clone()).collect()
    } else {
        args.rooms.clone()
    };
    let mut out = io::stdout().lock();
    for id in &ids {
        for seed in args.seed..args.seed.saturating_add(args.count) {
            let plan = rooms::generate(&data, id, &mut fastrand::Rng::with_seed(seed))?;
            writeln!(
                out,
                "{id} seed {seed}: {}, floor {}, wall {}, fill {:?}\n{}",
                plan.style,
                plan.floor,
                plan.wall,
                plan.fill,
                picture(&plan)
            )?;
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "room_preview=info,rooms=info".into()),
        )
        .with_writer(io::stderr)
        .init();
    match run(&Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "preview failed");
            ExitCode::FAILURE
        }
    }
}
