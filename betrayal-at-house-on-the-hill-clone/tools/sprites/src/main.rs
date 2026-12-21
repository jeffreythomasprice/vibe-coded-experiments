//! Builds every sprite and texture in `data.toml`. Raw images are never overwritten.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use sprites::palette::Style;
use sprites::{Paths, SpriteError, pipeline, review, sheet, slice, texture};

#[derive(Parser)]
struct Args {
    /// The project directory.
    #[arg(long, global = true, default_value = concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))]
    root: PathBuf,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show the calls a run would make.
    Plan,
    /// Generate whatever is missing, then process everything.
    Run {
        /// Model calls at once.
        #[arg(long, default_value_t = 4)]
        jobs: usize,
    },
    /// Generate fresh images for these ids, then process.
    Redo {
        #[arg(required = true)]
        ids: Vec<String>,
        /// One image per item.
        #[arg(long)]
        single: bool,
        /// Of a character, only the portrait.
        #[arg(long, conflicts_with = "sheet")]
        portrait: bool,
        /// Of a character, only the sheet of frames.
        #[arg(long)]
        sheet: bool,
        /// Model calls at once.
        #[arg(long, default_value_t = 4)]
        jobs: usize,
    },
    /// Generate the portrait and frames these characters are missing, then process.
    Character {
        #[arg(required = true)]
        ids: Vec<String>,
        /// Print the prompts only.
        #[arg(long)]
        dry_run: bool,
        /// Characters at once.
        #[arg(long, default_value_t = 4)]
        jobs: usize,
    },
    /// Recut from the raw images (no model calls).
    Process,
    /// Generate one grid sheet of things.
    Generate {
        /// Thing ids, in reading order.
        #[arg(required = true)]
        ids: Vec<String>,
        #[arg(long, value_enum, default_value_t = Style::Nes)]
        style: Style,
        #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u32).range(1..))]
        cols: u32,
        /// Path without extension.
        #[arg(long)]
        out: PathBuf,
        /// Style reference image (default: style_ref.png on grids).
        #[arg(long = "ref", conflicts_with = "no_ref")]
        reference: Option<PathBuf>,
        /// Generate without a style reference.
        #[arg(long)]
        no_ref: bool,
        /// Print the prompt only.
        #[arg(long)]
        dry_run: bool,
    },
    /// Cut sheets into one transparent, palette-locked PNG per thing.
    Slice {
        /// Sheet .png files with a .json beside each.
        #[arg(required = true)]
        sheets: Vec<PathBuf>,
        #[arg(long)]
        out: PathBuf,
        /// Color distance treated as background.
        #[arg(long, default_value_t = slice::TOLERANCE)]
        tolerance: f64,
        /// Pixels per tile.
        #[arg(long, default_value_t = slice::TILE)]
        tile: u32,
    },
    /// Generate textures, or with --out turn the generated images into seamless tiles.
    Texture {
        #[arg(required = true)]
        ids: Vec<String>,
        /// Cut tiles into this folder (no model calls).
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long, default_value_t = slice::TILE)]
        tile: u32,
    },
    /// Make a labelled, enlarged contact sheet of every sprite in a folder.
    Review {
        folder: PathBuf,
        #[arg(long)]
        out: PathBuf,
        #[arg(long, default_value_t = 2)]
        zoom: u32,
        #[arg(long, default_value_t = 6, value_parser = clap::value_parser!(u32).range(1..))]
        cols: u32,
    },
}

fn run(args: Args) -> Result<ExitCode, SpriteError> {
    let paths = Paths::new(args.root);
    match args.command {
        Command::Plan => print!("{}", pipeline::plan_text(&paths)?),
        Command::Run { jobs } => pipeline::run(&paths, jobs)?,
        Command::Redo {
            ids,
            single,
            portrait,
            sheet,
            jobs,
        } => {
            // Both, unless one is asked for.
            let images = pipeline::Images {
                portrait: !sheet,
                sheet: !portrait,
            };
            pipeline::redo(&paths, &ids, single, images, jobs)?;
        }
        Command::Character { ids, dry_run, jobs } => {
            if dry_run {
                print!("{}", pipeline::character_prompts(&paths, &ids)?);
            } else {
                pipeline::characters(&paths, &ids, jobs)?;
            }
        }
        Command::Process => pipeline::process(&paths, &paths.data()?)?,
        Command::Generate {
            ids,
            style,
            cols,
            out,
            reference,
            no_ref,
            dry_run,
        } => {
            let reference = match (reference, no_ref) {
                (_, true) => sheet::Reference::None,
                (Some(path), false) => sheet::Reference::Image(path),
                (None, false) => sheet::Reference::Default,
            };
            let data = paths.data()?;
            let request = sheet::Request::new(&paths, &data, &ids, style, cols, reference)?;
            if dry_run {
                println!("{}", request.prompt);
            } else {
                let png = request.generate(&out, 1)?;
                tracing::info!(path = %png.display(), "generated");
            }
        }
        Command::Slice {
            sheets,
            out,
            tolerance,
            tile,
        } => {
            let mut cut = slice::Cut::default();
            for path in &sheets {
                slice::slice_sheet(path, tolerance, tile, &mut cut)?;
            }
            let incomplete = cut.incomplete;
            cut.save(&out)?;
            if incomplete {
                return Ok(ExitCode::FAILURE);
            }
        }
        Command::Texture { ids, out, tile } => {
            let data = paths.data()?;
            for t in texture::find(&data, &ids)? {
                match &out {
                    Some(out) => texture::tile(&paths, t, out, tile)?,
                    None => {
                        texture::generate(&paths, t, 1)?;
                    }
                }
            }
        }
        Command::Review {
            folder,
            out,
            zoom,
            cols,
        } => review::contact_sheet(&sprites::pngs(&folder)?, &out, zoom, cols)?,
    }
    Ok(ExitCode::SUCCESS)
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "sprites=info".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    match run(Args::parse()) {
        Ok(code) => code,
        Err(error) => {
            tracing::error!(%error, "failed");
            ExitCode::FAILURE
        }
    }
}
