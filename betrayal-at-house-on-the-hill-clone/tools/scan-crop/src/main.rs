//! Finds and cuts out the pieces on the scanned PDFs in `assets/scans/raw`.
//!
//! `detect` prints the boxes it sees on each page, to help fill in the `crop` of each
//! transcription. `crop` cuts each transcribed piece out into `assets/scans/ocr/images`.

mod crop;
mod detect;
mod error;
mod pdf;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

use error::{Error, Result};

#[derive(Parser)]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Print the boxes found on each page of a PDF, and write an overlay of each page.
    Detect {
        pdf: PathBuf,
        /// Where the overlays go.
        #[arg(long, default_value = "build/scans")]
        out: PathBuf,
        /// Only this page, counted from 1.
        #[arg(long)]
        page: Option<u32>,
    },
    /// Cut every transcribed piece out of its scan.
    Crop {
        #[arg(long, default_value = "assets/scans/raw")]
        raw: PathBuf,
        #[arg(long, default_value = "assets/scans/ocr")]
        ocr: PathBuf,
        /// Only these transcriptions, by file stem (e.g. `rooms`). Default: all.
        only: Vec<String>,
    },
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "scan_crop=info".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    match run(Args::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "failed");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Args) -> Result<()> {
    match args.command {
        Command::Crop { raw, ocr, only } => crop::run(&raw, &ocr, &only),
        Command::Detect { pdf, out, page } => {
            let scan = pdf::Scan::open(&pdf)?;
            std::fs::create_dir_all(&out).map_err(|source| Error::Io {
                path: out.clone(),
                source,
            })?;
            let stem = pdf.file_stem().and_then(|s| s.to_str()).unwrap_or("scan");
            let pages = match page {
                Some(p) => p..=p,
                None => 1..=scan.page_count(),
            };
            for page in pages {
                let image = scan.page_image(page)?;
                let found = detect::regions(&image);
                println!("page {page}: {}x{}", image.width(), image.height());
                for r in &found {
                    println!("  x={} y={} w={} h={}", r.x, r.y, r.w, r.h);
                }
                let path = out.join(format!("{stem}-{page}.png"));
                detect::overlay(&image, &found)
                    .save(&path)
                    .map_err(|source| Error::Write { path, source })?;
            }
            Ok(())
        }
    }
}
