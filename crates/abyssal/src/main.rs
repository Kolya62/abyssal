// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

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
        /// Extra folder with one mod per subfolder (like the Workshop folder),
        /// e.g. a steamcmd download. Can be given several times.
        #[arg(long = "mods-dir", value_name = "DIR")]
        mods_dirs: Vec<PathBuf>,
    },
}

fn main() -> ExitCode {
    abyssal_core::logging::init("warn");
    let cli = Cli::parse();
    match cli.command {
        Some(Command::CheckInstall { json, mods_dirs }) => {
            check_install::run(cli.game_dir.as_deref(), &mods_dirs, json)
        }
        None => {
            tracing::error!("the launcher is not implemented yet; try `abyssal check-install`");
            ExitCode::FAILURE
        }
    }
}
