//! abyssal: a reimplementation of the Barotrauma engine.
//!
//! One executable: the launcher (default), the game, the dedicated server and
//! developer tools are subcommands. Only `check-install` exists so far.

mod check_install;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(
    name = "abyssal",
    version,
    about = "Barotrauma engine reimplementation (requires the original game)"
)]
struct Cli {
    /// Game install folder (otherwise ABYSSAL_GAME_DIR, then Steam libraries).
    #[arg(long, global = true, value_name = "DIR")]
    game_dir: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Validate the game install and all content packages, then print a report.
    CheckInstall {
        /// Print the report as JSON.
        #[arg(long)]
        json: bool,
    },
}

fn main() -> ExitCode {
    abyssal_core::logging::init("warn");
    let cli = Cli::parse();
    match cli.command {
        Some(Command::CheckInstall { json }) => check_install::run(cli.game_dir.as_deref(), json),
        None => {
            tracing::error!("the launcher is not implemented yet; try `abyssal check-install`");
            ExitCode::FAILURE
        }
    }
}
