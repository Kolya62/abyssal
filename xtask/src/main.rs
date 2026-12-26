// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Project automation: `cargo xtask <command>`.
//!
//! - `i18n-check`: every language in `i18n/languages.toml` has exactly the
//!   message ids of English.
//! - `ledger sync`: refreshes `ledger/*.toml` from the reference source
//!   (`ABYSSAL_REFERENCE_SRC`), keeping existing statuses and notes.
//! - `license-check`: every source file carries the GPL-3.0-or-later header.
//! - `mod-build <folder>`: builds a Rust mod (`mods/`) into a content package.
//! - `compat-build <folder>`: builds the C# side for mods (`compat/`) into a folder.
//! - `pgo`: the profile for faster packages (ADR 0024; the training needs `ABYSSAL_GAME_DIR`).

mod compat_build;
mod dist;
mod i18n;
mod ledger;
mod licences;
mod license;
mod mod_build;
mod net_client;
mod net_decode;
mod net_decode_campaign;
mod net_deeds;
mod net_play;
mod net_relay;
mod net_round;
mod net_voice;
mod pgo;
mod steam_check;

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
        ["mod-build", folder] => mod_build::run(&root, folder),
        ["compat-build", folder] => compat_build::run(&root, folder),
        ["pgo", rest @ ..] => pgo::run(&root, rest),
        ["dist", rest @ ..] => dist::run(&root, rest),
        ["licences", file] => licences::write(&root, std::path::Path::new(file), None),
        ["net-relay", rest @ ..] => net_relay::run(rest),
        ["net-client", rest @ ..] => net_client::run(rest),
        ["net-play", rest @ ..] => net_play::run(rest),
        ["net-decode", rest @ ..] => net_decode::run(rest),
        ["net-round", rest @ ..] => net_round::run(rest),
        ["steam-check", rest @ ..] => steam_check::run(rest),
        _ => bail!(
            "usage: cargo xtask <i18n-check | ledger sync | license-check | mod-build | compat-build | pgo | dist | licences | net-relay | net-client | net-play | net-decode | net-round | steam-check>"
        ),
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::path::Path;

    /// `.cargo/config.toml` names the folder of `libz-sys` for the Windows build of FreeType.
    #[test]
    fn zlib_is_where_the_windows_build_looks() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let read = |name: &str| std::fs::read_to_string(root.join(name)).unwrap();
        let lock = read("Cargo.lock").replace('\r', "");
        let version = lock
            .split("name = \"libz-sys\"\nversion = \"")
            .nth(1)
            .unwrap();
        let version = version.split('"').next().unwrap();
        let config = read(".cargo/config.toml");
        let folder = format!("-I../libz-sys-{version}/src/zlib\"");
        assert_eq!(config.matches(&folder).count(), 3, "libz-sys is {version}");
    }
}
