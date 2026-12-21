// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `cargo xtask pgo`: a profile-guided build of the game (ADR 0024).
//!
//! 1. Build `abyssal` with `-Cprofile-generate` into its own target folder.
//! 2. Run the training scene: the submarine view of Humpback with the
//!    reactor on, scripted (no input needed), with a throwaway settings
//!    file so the player's settings are never touched.
//! 3. Merge the raw profiles with `llvm-profdata` (system LLVM or the
//!    `llvm-tools` rustup component; its major version must match rustc's).
//! 4. Build the `dist` profile with `-Cprofile-use`.
//!
//! Both builds use their own target folders under `target/pgo/`, so they
//! never hold the lock of the normal `target/` folder.
//!
//! The install comes from `ABYSSAL_GAME_DIR`. Nothing is written outside
//! `target/`.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};

/// Frames the training scene draws before it quits (about 30 s at 60 Hz).
const TRAINING_FRAMES: &str = "1800";

/// Runs the whole PGO pipeline.
pub fn run(root: &Path) -> Result<()> {
    let game_dir = std::env::var_os("ABYSSAL_GAME_DIR")
        .context("set ABYSSAL_GAME_DIR to the game install for the training run")?;
    let profdata = llvm_profdata()?;
    let work = root.join("target").join("pgo");
    let raw = work.join("raw");
    if raw.exists() {
        std::fs::remove_dir_all(&raw).context("clearing old raw profiles")?;
    }
    std::fs::create_dir_all(&raw)?;

    // 1. Instrumented build.
    let gen_target = work.join("gen-target");
    cargo_build(
        root,
        "release",
        &gen_target,
        &format!("-Cprofile-generate={}", raw.display()),
    )?;

    // 2. Training run.
    let exe = gen_target.join("release").join(exe_name());
    let shot = work.join("training.png");
    let config = work.join("training-config.toml");
    let status = Command::new(&exe)
        .args(["--config"])
        .arg(&config)
        .args(["play", "--sub", "Humpback", "--reactor-on", "--screenshot"])
        .arg(&shot)
        .args(["--screenshot-frame", TRAINING_FRAMES])
        .env("ABYSSAL_GAME_DIR", &game_dir)
        .status()
        .with_context(|| format!("running {}", exe.display()))?;
    if !status.success() {
        bail!("the training run failed ({status})");
    }

    // 3. Merge.
    let merged = work.join("merged.profdata");
    let status = Command::new(&profdata)
        .arg("merge")
        .arg("-o")
        .arg(&merged)
        .arg(&raw)
        .status()
        .with_context(|| format!("running {}", profdata.display()))?;
    if !status.success() {
        bail!("llvm-profdata merge failed ({status})");
    }

    // 4. Optimised build.
    cargo_build(
        root,
        "dist",
        &work.join("dist-target"),
        &format!("-Cprofile-use={}", merged.display()),
    )?;
    report(&format!(
        "PGO build: {}",
        work.join("dist-target")
            .join("dist")
            .join(exe_name())
            .display()
    ));
    Ok(())
}

#[allow(clippy::print_stderr)] // xtask reports to the terminal.
fn report(message: &str) {
    eprintln!("{message}");
}

fn exe_name() -> &'static str {
    if cfg!(windows) {
        "abyssal.exe"
    } else {
        "abyssal"
    }
}

/// `cargo build -p abyssal --profile <profile>` with extra rustc flags.
fn cargo_build(root: &Path, profile: &str, target_dir: &Path, flag: &str) -> Result<()> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    // CARGO_ENCODED_RUSTFLAGS separates flags with 0x1f, so a profile path
    // with spaces (the repo may live under "Рабочий стол") stays one flag.
    let mut flags: Vec<String> = std::env::var("RUSTFLAGS")
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    // The environment variable replaces `.cargo/config.toml`'s rustflags:
    // keep its CPU target (ADR 0024).
    if !flags.iter().any(|f| f.contains("target-cpu")) {
        flags.push("-Ctarget-cpu=x86-64-v2".to_owned());
    }
    flags.push(flag.to_owned());
    let encoded = flags.join("\u{1f}");
    let status = Command::new(cargo)
        .current_dir(root)
        .args([
            "build",
            "-p",
            "abyssal",
            "--profile",
            profile,
            "--target-dir",
        ])
        .arg(target_dir)
        .env_remove("RUSTFLAGS")
        .env("CARGO_ENCODED_RUSTFLAGS", encoded)
        .status()
        .context("running cargo build")?;
    if !status.success() {
        bail!("cargo build --profile {profile} failed ({status})");
    }
    Ok(())
}

/// `llvm-profdata`: the rustup `llvm-tools` component first (its version
/// always matches rustc), then the system one.
fn llvm_profdata() -> Result<PathBuf> {
    if let Ok(out) = Command::new("rustc").args(["--print", "sysroot"]).output()
        && out.status.success()
    {
        let sysroot = String::from_utf8_lossy(&out.stdout).trim().to_owned();
        let lib = Path::new(&sysroot).join("lib").join("rustlib");
        if let Ok(entries) = std::fs::read_dir(&lib) {
            for e in entries.flatten() {
                let p = e.path().join("bin").join(if cfg!(windows) {
                    "llvm-profdata.exe"
                } else {
                    "llvm-profdata"
                });
                if p.is_file() {
                    return Ok(p);
                }
            }
        }
    }
    let system = PathBuf::from("llvm-profdata");
    if Command::new(&system).arg("--version").output().is_ok() {
        return Ok(system);
    }
    bail!(
        "llvm-profdata not found: install the rustup component `llvm-tools` \
         (`rustup component add llvm-tools`) or LLVM with the same major version as rustc"
    )
}
