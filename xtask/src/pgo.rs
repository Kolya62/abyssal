// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `cargo xtask pgo`: what profile-guided packages need (ADR 0024).
//!
//! 1. `pgo program <file>` builds the program that counts how often each part of it runs. The
//!    workflow `pgo.yml` does it on GitHub, for it needs much memory and no game.
//! 2. `pgo train <program> <profile>` plays scenes with it and merges the counts. This needs the
//!    game (`ABYSSAL_GAME_DIR`) and is done by hand.
//! 3. `dist --profile <profile>` builds the package with it.
//!
//! The names of functions contain a number that Cargo makes of the profile, the target, the
//! compiler and the version of the crate. So 1 and 3 must agree in all of them, or the counts fit
//! nothing: both go through `dist::build`, and the versions of the compiler and of Abyssal are
//! kept beside the program and the profile. Every release needs a training of its own.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail, ensure};

use crate::{dist, license::log};

const USAGE: &str = "usage: cargo xtask pgo program <file> [--target <triple>]
       cargo xtask pgo train <program> <profile>";

/// Without sound, without Steam and in a small window: the counts are of our code, not of the card.
const SETTINGS: &str = r#"
[graphics]
width = 640
height = 360
display_mode = "Windowed"
vsync = false
[audio]
music_volume = 0.0
sound_volume = 0.0
ui_volume = 0.0
voice_chat_volume = 0.0
[gameplay]
pause_on_focus_lost = false
[online]
use_steam = false
achievements = false
"#;

/// A crew and monsters around it, typed into the console.
const SPAWNED: [&str; 12] = [
    "human",
    "human",
    "human",
    "human",
    "human",
    "human",
    "crawler",
    "crawler",
    "crawler",
    "mudraptor",
    "crawler",
    "crawler",
];

/// The scenes: arguments of `abyssal play`, the frames to draw, and whether there is a fight.
const SCENES: [(&str, u32, bool); 3] = [
    (
        "--sub Berilia --level heavy --level-difficulty 80",
        900,
        true,
    ),
    (
        "--sub Berilia --outpost 7 --biome coldcavernsoutpost",
        900,
        false,
    ),
    (
        "--sub Dugong --level quiet --level-difficulty 20",
        900,
        false,
    ),
];

/// Runs a part of it.
pub fn run(root: &Path, args: &[&str]) -> Result<()> {
    match args {
        ["program", file] => program(root, Path::new(file), None),
        ["program", file, "--target", target] => program(root, Path::new(file), Some(target)),
        ["train", program, profile] => train(root, Path::new(program), Path::new(profile)),
        _ => bail!("{USAGE}"),
    }
}

fn program(root: &Path, file: &Path, target: Option<&str>) -> Result<()> {
    let flags = ["-Cprofile-generate".to_owned()];
    let built = dist::build(root, target, &flags)?;
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::copy(&built, file).with_context(|| built.display().to_string())?;
    std::fs::write(beside(file), made_by()?)?;
    log(&format!("counts when it runs: {}", file.display()));
    Ok(())
}

fn train(root: &Path, program: &Path, profile: &Path) -> Result<()> {
    let game = std::env::var_os("ABYSSAL_GAME_DIR").context("set ABYSSAL_GAME_DIR to the game")?;
    let work = root.join("target/pgo");
    if work.exists() {
        std::fs::remove_dir_all(&work).context("clearing the last training")?;
    }
    // That of the program: the compiler here may be another.
    let maker = beside(program);
    let maker = std::fs::read_to_string(&maker).with_context(|| maker.display().to_string())?;
    let raw = work.join("raw");
    std::fs::create_dir_all(&raw)?;
    let settings = work.join("config.toml");
    std::fs::write(&settings, SETTINGS)?;
    let program = std::path::absolute(program)?;
    for (number, (scene, frames, fight)) in SCENES.iter().enumerate() {
        log(&format!("scene {}: {scene}", number + 1));
        let mut play = Command::new(&program);
        play.arg("--config").arg(&settings);
        play.args(["play", "--skip-intro", "--dev", "--reactor-on"]);
        play.args(["--seed", "1", "--supplies-seed", "1"]);
        play.args(scene.split(' '));
        play.args(["--screenshot-frame", &frames.to_string(), "--screenshot"]);
        play.arg(work.join(format!("scene-{}.png", number + 1)));
        if *fight {
            for step in fight_steps() {
                play.args(["--step", &step]);
            }
        }
        play.env("ABYSSAL_GAME_DIR", &game)
            // Nothing of the player's own is read or written.
            .env("XDG_DATA_HOME", work.join("data"))
            .env("XDG_CACHE_HOME", work.join("cache"))
            .env("LLVM_PROFILE_FILE", raw.join("%p-%m.profraw"));
        let done = play.status().with_context(|| format!("{play:?}"))?;
        ensure!(done.success(), "scene {} has failed ({done})", number + 1);
    }
    if let Some(folder) = profile.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let done = Command::new(llvm_profdata()?)
        .args(["merge", "--sparse", "-o"])
        .arg(profile)
        .arg(&raw)
        .status()?;
    ensure!(done.success(), "llvm-profdata has failed ({done})");
    std::fs::write(beside(profile), maker)?;
    log(&format!("the profile: {}", profile.display()));
    Ok(())
}

/// Opens the console, types and closes it.
fn fight_steps() -> Vec<String> {
    let mut steps: Vec<String> = ["wait:240", "key:f3", "wait:10"].map(str::to_owned).into();
    for what in SPAWNED {
        steps.extend([format!("type:spawn {what}"), "key:enter".to_owned()]);
    }
    steps.push("key:f3".to_owned());
    steps
}

/// The file beside a counting program or a profile that names its compiler and its version.
fn beside(profile: &Path) -> PathBuf {
    profile.with_extension("rustc")
}

/// What a profile belongs to: the compiler, and the version of our crates.
fn made_by() -> Result<String> {
    let out = Command::new("rustc").arg("-V").output()?;
    let compiler = String::from_utf8(out.stdout)?;
    let version = env!("CARGO_PKG_VERSION");
    Ok(format!("{}\nabyssal {version}\n", compiler.trim()))
}

/// The compiler's switch for a profile. An error if the profile is of another compiler or version:
/// it would fit nothing, and nobody would notice.
pub fn switch(profile: &Path) -> Result<String> {
    let profile = std::path::absolute(profile)?;
    ensure!(profile.is_file(), "no profile {}", profile.display());
    let file = beside(&profile);
    let of = std::fs::read_to_string(&file).with_context(|| file.display().to_string())?;
    let now = made_by()?;
    ensure!(
        of.trim() == now.trim(),
        "the profile was taken with {}, this is {}: take it anew (ADR 0024) or build without it",
        of.trim(),
        now.trim()
    );
    Ok(format!("-Cprofile-use={}", profile.display()))
}

/// `llvm-profdata`: that of the rustup component `llvm-tools` first (always of rustc's version),
/// then the system's.
fn llvm_profdata() -> Result<PathBuf> {
    let name = format!("llvm-profdata{}", std::env::consts::EXE_SUFFIX);
    let out = Command::new("rustc")
        .args(["--print", "sysroot"])
        .output()?;
    let sysroot = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let folders = std::fs::read_dir(Path::new(&sysroot).join("lib/rustlib"));
    let own = folders
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("bin").join(&name))
        .find(|p| p.is_file());
    if let Some(own) = own {
        return Ok(own);
    }
    if Command::new(&name).arg("--version").output().is_ok() {
        return Ok(name.into());
    }
    bail!("llvm-profdata not found: `rustup component add llvm-tools`, or LLVM of rustc's version")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_of_another_compiler_is_refused() {
        let folder = std::env::temp_dir().join(format!("abyssal-pgo-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let profile = folder.join("linux.profdata");
        assert!(switch(&profile).is_err(), "no such file");
        std::fs::write(&profile, b"").unwrap();
        assert!(switch(&profile).is_err(), "of an unknown compiler");
        std::fs::write(beside(&profile), "rustc 1.0.0 (old)\n").unwrap();
        assert!(switch(&profile).is_err(), "of an old one");
        let older = made_by().unwrap().replace("abyssal ", "abyssal 0.");
        std::fs::write(beside(&profile), older).unwrap();
        assert!(switch(&profile).is_err(), "of another version of ours");
        std::fs::write(beside(&profile), made_by().unwrap()).unwrap();
        assert!(switch(&profile).unwrap().starts_with("-Cprofile-use="));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
