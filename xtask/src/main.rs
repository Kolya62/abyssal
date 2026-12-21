// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Project automation: `cargo xtask <command>`.
//!
//! - `i18n-check`: every language in `i18n/languages.toml` has exactly the
//!   message ids of English.
//! - `ledger sync`: refreshes `ledger/*.toml` from the reference source
//!   (`ABYSSAL_REFERENCE_SRC`), keeping existing statuses and notes.
//! - `license-check`: every source file carries the GPL-3.0-or-later header.
//! - `pgo`: profile-guided `dist` build of the game (needs `ABYSSAL_GAME_DIR`).

mod i18n;
mod ledger;
mod license;
mod pgo;

use std::path::PathBuf;

use anyhow::{Context, Result, bail};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = workspace_root()?;
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["i18n-check"] => i18n::check(&root),
        ["ledger", "sync"] => ledger::sync(&root),
        ["license-check"] => license::check(&root),
        ["pgo"] => pgo::run(&root),
        _ => bail!("usage: cargo xtask <i18n-check | ledger sync | license-check | pgo>"),
    }
}

/// The workspace root (parent of the `xtask` crate).
fn workspace_root() -> Result<PathBuf> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .map(PathBuf::from)
        .context("xtask must live inside the workspace")
}
