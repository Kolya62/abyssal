// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `cargo xtask compat-build <folder>`: builds the C# side for mods (`compat/`, ADR 0037) and puts its assemblies into
//! a folder; Abyssal looks for it as `compat` beside the program. Needs a .NET 8 SDK: `dotnet`, or what `DOTNET`
//! names.

use std::path::Path;
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};

/// The assemblies of a client and of a server with all they need, and those that only mods for
/// other systems name.
const PROJECTS: [&str; 5] = [
    "LuaCsForBarotraumaPluginClient",
    "LuaCsForBarotraumaPluginServer",
    "MonoGame.Framework.Linux.NetStandard",
    "MonoGame.Framework.MacOS.NetStandard",
    "MonoGame.Framework.Windows.NetStandard",
];

/// Builds into `folder`, from the workspace root or as a whole path.
pub fn run(root: &Path, folder: &str) -> Result<()> {
    let out = root.join(folder);
    let compat = root.join("compat");
    let dotnet = std::env::var_os("DOTNET").unwrap_or_else(|| "dotnet".into());
    std::fs::create_dir_all(&out)?;
    let mut copied = 0;
    for project in PROJECTS {
        // One after another: they share what they are built from.
        let done = Command::new(&dotnet)
            .args(["build", "-c", "Release", "-nodeReuse:false", "-v", "quiet"])
            .arg(compat.join("src").join(project))
            .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
            .env("DOTNET_NOLOGO", "1")
            .status()
            .context("dotnet cannot be started; is there a .NET 8 SDK?")?;
        if !done.success() {
            bail!("{project} was not built");
        }
        let built = compat
            .join("target/bin")
            .join(project)
            .join("Release/net8.0");
        for entry in std::fs::read_dir(&built).with_context(|| built.display().to_string())? {
            let path = entry?.path();
            if path.extension().is_some_and(|e| e == "dll")
                && let Some(name) = path.file_name()
            {
                std::fs::copy(&path, out.join(name))?;
                copied += 1;
            }
        }
    }
    ensure!(copied > 0, "nothing was built");
    super::license::log(&format!("compat-build: {}", out.display()));
    Ok(())
}
