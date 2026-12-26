// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `cargo xtask dist <folder>`: builds the program for players and puts it
//! together with its licences into a folder, or an AppImage
//! (`docs/ARCHITECTURE.md` §17). Only our own files and free components go
//! into it, never anything of the game or of Steam.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};

const USAGE: &str = "usage: cargo xtask dist <folder> [switches]
  --target <triple>    for another system
  --program <file>     take this program and build none
  --profile <file>     build it with this profile (cargo xtask pgo)
  --compat <folder>    the libraries for C# mods (cargo xtask compat-build)
  --dotnet <folder>    a .NET 8 runtime for them
  --appimage <tool>    also make an AppImage with this appimagetool
  --update <text>      what the AppImage says of its updates";

/// Files that every package has, from the root of the repository.
const PAPERS: [&str; 5] = [
    "COPYING",
    "LICENSE-EXCEPTIONS.md",
    "THIRD_PARTY_NOTICES.md",
    "AUTHORS.md",
    "README.md",
];
/// Names that must never be in a package: the game's and Steam's.
const FOREIGN: [&str; 6] = [
    "steam_api",
    "libsteam",
    "barotrauma",
    "facepunch",
    "steamclient",
    "vanilla.xml",
];

#[derive(Debug, Default)]
struct Wanted {
    folder: PathBuf,
    target: Option<String>,
    program: Option<PathBuf>,
    profile: Option<PathBuf>,
    compat: Option<PathBuf>,
    dotnet: Option<PathBuf>,
    appimage: Option<PathBuf>,
    update: Option<String>,
}

fn read(args: &[&str]) -> Result<Wanted> {
    let mut wanted = Wanted::default();
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let mut value = || args.next().map(|v| (*v).to_owned()).context(USAGE);
        match *arg {
            "--target" => wanted.target = Some(value()?),
            "--program" => wanted.program = Some(value()?.into()),
            "--profile" => wanted.profile = Some(value()?.into()),
            "--compat" => wanted.compat = Some(value()?.into()),
            "--dotnet" => wanted.dotnet = Some(value()?.into()),
            "--appimage" => wanted.appimage = Some(value()?.into()),
            "--update" => wanted.update = Some(value()?),
            other if !other.starts_with('-') && wanted.folder.as_os_str().is_empty() => {
                wanted.folder = other.into();
            }
            _ => bail!("{USAGE}"),
        }
    }
    ensure!(!wanted.folder.as_os_str().is_empty(), "{USAGE}");
    Ok(wanted)
}

fn copy_all(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from).with_context(|| from.display().to_string())? {
        let path = entry?.path();
        let Some(name) = path.file_name() else {
            continue;
        };
        if path.is_dir() {
            copy_all(&path, &to.join(name))?;
        } else {
            std::fs::copy(&path, to.join(name)).with_context(|| path.display().to_string())?;
        }
    }
    Ok(())
}

/// Files that must not be given to others.
fn foreign(folder: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        // Our own facade for mods is named after the game's assembly, as mods ask for it.
        let ours = path.parent().is_some_and(|p| p.ends_with("compat"));
        if !ours && FOREIGN.iter().any(|f| name.contains(f)) {
            out.push(path.clone());
        }
        if path.is_dir() {
            foreign(&path, out)?;
        }
    }
    Ok(())
}

fn run_it(command: &mut Command) -> Result<()> {
    let done = command.status().with_context(|| format!("{command:?}"))?;
    ensure!(done.success(), "{command:?} has failed");
    Ok(())
}

fn program_name(target: Option<&str>) -> &'static str {
    let windows = target.map_or(cfg!(windows), |t| t.contains("windows"));
    if windows { "abyssal.exe" } else { "abyssal" }
}

/// Builds the program for players, with more switches for the compiler. Gives where it lies.
pub fn build(root: &Path, target: Option<&str>, flags: &[String]) -> Result<PathBuf> {
    let mut cargo = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    cargo.current_dir(root);
    cargo.args(["build", "--locked", "--profile", "dist", "-p", "abyssal"]);
    cargo.args(target.iter().flat_map(|t| ["--target", t]));
    let mut flags = flags.to_vec();
    // On Windows the C library goes into the program: players may not have Visual C++'s.
    if target.is_some_and(|t| t.ends_with("windows-msvc")) {
        flags.push("-Ctarget-feature=+crt-static".to_owned());
    }
    if !flags.is_empty() {
        // Cargo adds these to those of `.cargo/config.toml`; only a named target can have them.
        let target = target.context("switches for the compiler need --target")?;
        // Read as TOML: a quoted text there is written as one here.
        cargo.args(["--config", &format!("target.{target}.rustflags={flags:?}")]);
    }
    run_it(&mut cargo)?;
    let base = std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root.join("target"), Into::into);
    let base = target.map_or(base.clone(), |t| base.join(t));
    Ok(base.join("dist").join(program_name(target)))
}

/// Makes the package.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    let wanted = read(args)?;
    let target = wanted.target.as_deref();
    let name = program_name(target);
    let program = match &wanted.program {
        Some(program) => root.join(program),
        None => {
            let profile = wanted.profile.as_deref();
            let profile = profile.map(|p| super::pgo::switch(&root.join(p)));
            build(root, target, profile.transpose()?.as_slice())?
        }
    };
    let folder = root.join(&wanted.folder);
    ensure!(!folder.exists(), "{} is there already", folder.display());
    // In an AppImage the program lies where programs lie.
    let home = if wanted.appimage.is_some() {
        folder.join("usr/bin")
    } else {
        folder.clone()
    };
    let papers = if wanted.appimage.is_some() {
        folder.join("usr/share/doc/abyssal")
    } else {
        folder.clone()
    };
    std::fs::create_dir_all(&home)?;
    std::fs::create_dir_all(&papers)?;
    std::fs::copy(&program, home.join(name)).with_context(|| program.display().to_string())?;
    for paper in PAPERS {
        std::fs::copy(root.join(paper), papers.join(paper)).with_context(|| paper.to_owned())?;
    }
    super::licences::write(root, &papers.join("LICENCES-OF-CRATES.txt"), target)?;
    for (from, to) in [(&wanted.compat, "compat"), (&wanted.dotnet, "dotnet")] {
        if let Some(from) = from {
            copy_all(&root.join(from), &home.join(to))?;
        }
    }
    let mut wrong = Vec::new();
    foreign(&folder, &mut wrong)?;
    ensure!(wrong.is_empty(), "this must not go to others: {wrong:?}");

    if let Some(tool) = &wanted.appimage {
        let linux = root.join("packaging/linux");
        copy_all(&linux.join("icons"), &folder.join("usr/share/icons"))?;
        let entry = "abyssal.desktop";
        std::fs::create_dir_all(folder.join("usr/share/applications"))?;
        std::fs::copy(
            linux.join(entry),
            folder.join("usr/share/applications").join(entry),
        )?;
        std::fs::copy(linux.join(entry), folder.join(entry))?;
        let icon = linux.join("icons/hicolor/256x256/apps/abyssal.png");
        std::fs::copy(icon, folder.join("abyssal.png"))?;
        #[cfg(unix)]
        std::os::unix::fs::symlink("usr/bin/abyssal", folder.join("AppRun"))?;
        let mut make = Command::new(tool);
        make.args(wanted.update.iter().flat_map(|u| ["-u", u]));
        // Not `with_extension`: the version in the name has points, too.
        let mut image = folder.clone().into_os_string();
        image.push(".AppImage");
        make.arg(&folder).arg(image);
        // The tool looks for tools of the desktop that are not needed here.
        make.env(
            "ARCH",
            target
                .and_then(|t| t.split('-').next())
                .unwrap_or(std::env::consts::ARCH),
        );
        run_it(&mut make)?;
    }
    super::license::log(&format!("dist: {}", folder.display()));
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn switches_are_read() {
        let wanted = read(&[
            "out",
            "--target",
            "aarch64-unknown-linux-gnu",
            "--compat",
            "c",
        ])
        .unwrap();
        assert_eq!(wanted.folder, Path::new("out"));
        assert_eq!(wanted.target.as_deref(), Some("aarch64-unknown-linux-gnu"));
        assert_eq!(wanted.compat.as_deref(), Some(Path::new("c")));
        for wrong in [&[][..], &["a", "b"], &["a", "--target"], &["a", "--what"]] {
            assert!(read(wrong).is_err(), "{wrong:?}");
        }
    }

    #[test]
    fn nothing_of_the_game_goes_out() {
        let folder = std::env::temp_dir().join(format!("abyssal-dist-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("compat")).unwrap();
        std::fs::create_dir_all(folder.join("deep")).unwrap();
        for file in ["abyssal", "compat/Barotrauma.dll", "deep/libsteam_api.so"] {
            std::fs::write(folder.join(file), b"").unwrap();
        }
        let mut wrong = Vec::new();
        foreign(&folder, &mut wrong).unwrap();
        assert_eq!(wrong, [folder.join("deep/libsteam_api.so")]);
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
