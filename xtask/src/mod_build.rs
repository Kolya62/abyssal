// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `cargo xtask mod-build <folder>`: builds a Rust mod and puts everything the game needs of it into
//! `<folder>/target/package`, a content package that can be copied into a folder of mods.

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};

/// The target mods are built for: it asks nothing of the system (ADR 0036).
const TARGET: &str = "wasm32-unknown-unknown";
const MANIFEST: &str = "abyssal-mod.toml";

/// The mod in `folder`, from the workspace root or as a whole path.
pub fn run(root: &Path, folder: &str) -> Result<()> {
    let folder = root.join(folder);
    let manifest = std::fs::read_to_string(folder.join(MANIFEST))
        .with_context(|| format!("{} has no {MANIFEST}", folder.display()))?;
    let manifest: toml::Table = manifest.parse().context(MANIFEST)?;
    let module = { manifest.get("module").and_then(toml::Value::as_str) }
        .context("the manifest names no `module`")?;
    // The mod's own target folder, whatever this program was built into.
    let target = folder.join("target");
    let done = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned()))
        .args(["build", "--release", "--target", TARGET])
        .env("CARGO_TARGET_DIR", &target)
        .current_dir(&folder)
        .status()
        .context("cargo cannot be started")?;
    if !done.success() {
        bail!("the mod was not built; is the target there? `rustup target add {TARGET}`");
    }
    let built = target.join(TARGET).join("release").join(module);
    ensure!(built.is_file(), "{} was not built", built.display());
    let package = target.join("package");
    std::fs::create_dir_all(&package)?;
    std::fs::copy(&built, package.join(module))?;
    for name in [MANIFEST, "filelist.xml"] {
        let from = folder.join(name);
        ensure!(from.is_file(), "{} is missing", from.display());
        std::fs::copy(from, package.join(name))?;
    }
    super::license::log(&format!("mod-build: {}", package.display()));
    Ok(())
}
