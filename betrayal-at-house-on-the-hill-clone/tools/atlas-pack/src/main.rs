//! Packs sprites and fonts into texture atlases, as described by `assets/atlas.toml`.

use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;

#[derive(Parser)]
struct Args {
    #[arg(long, default_value = "assets/atlas.toml")]
    config: PathBuf,
    #[arg(long, default_value = "build/atlas")]
    out: PathBuf,
    /// Pack even if the outputs look up to date.
    #[arg(long)]
    force: bool,
}

fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "atlas_pack=info".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    let args = Args::parse();
    match atlas_pack::run(&args.config, &args.out, args.force) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "packing failed");
            ExitCode::FAILURE
        }
    }
}
