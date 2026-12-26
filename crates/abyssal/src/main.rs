// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Abyssal: a reimplementation of the Barotrauma engine.
//!
//! One executable: the launcher (default), the game, the dedicated server and
//! developer tools are subcommands. Only `check-install` exists so far.

mod check_install;
mod editor;
mod event_run;
mod memory;
mod outposts;
mod play;
mod video_frame;
mod view;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};

// mimalloc (MIT): faster than the system allocator for the many small
// allocations of content loading, the UI and particles. It does not change
// results, so determinism is unaffected.
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[derive(Debug, Parser)]
#[command(
    name = "abyssal",
    version,
    about = "Barotrauma engine reimplementation (requires the original game)"
)]
struct Cli {
    /// Game install folder (otherwise the launcher setting, ABYSSAL_GAME_DIR,
    /// then Steam libraries).
    #[arg(long, global = true, value_name = "DIR")]
    game_dir: Option<PathBuf>,

    /// Settings file (default: the platform config folder).
    #[arg(long, global = true, value_name = "FILE")]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Option<Command>,
}

// Parsed once at startup: the size of the `play` variant does not matter.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Subcommand)]
enum Command {
    /// Open the launcher (the default).
    Launcher {
        /// Save a frame of a tab to this PNG file and quit.
        #[arg(long, value_name = "FILE")]
        screenshot: Option<PathBuf>,
        /// Tab for --screenshot: play, install, mods, graphics, performance,
        /// audio, language, diagnostics, about.
        #[arg(long, default_value = "play")]
        tab: String,
    },
    /// Run a server without a window. Type `quit` to stop it.
    Server {
        /// The UDP port (default: the server settings').
        #[arg(long, value_name = "PORT")]
        port: Option<u16>,
        /// The server's name.
        #[arg(long, value_name = "NAME")]
        name: Option<String>,
        /// The password players have to give.
        #[arg(long, value_name = "PASSWORD")]
        password: Option<String>,
        /// How many players fit in (1–16).
        #[arg(long, value_name = "N")]
        max_players: Option<i32>,
        /// The submarine, by its name.
        #[arg(long, value_name = "SUB")]
        sub: Option<String>,
        /// Start a round as soon as the players say that they are ready.
        #[arg(long)]
        start_when_ready: bool,
        /// Use Steam: players prove who they are with a ticket, and a public server appears in
        /// Steam's list for everybody.
        #[arg(long)]
        steam: bool,
    },
    /// Start the game window.
    Play {
        /// Join this server (`host` or `host:port`) at once.
        #[arg(long, value_name = "ADDRESS")]
        join: Option<String>,
        /// Save the first frames to this PNG file and quit.
        #[arg(long, value_name = "FILE")]
        screenshot: Option<PathBuf>,
        /// Testing: click at X,Y (window pixels) once the GUI is up; repeat
        /// for several clicks.
        #[arg(long, value_name = "X,Y", value_parser = parse_point)]
        click: Vec<[f32; 2]>,
        /// Frames to draw before the screenshot.
        #[arg(long, default_value_t = 20, value_name = "N")]
        screenshot_frame: u32,
        /// Testing: leave the pointer at X,Y after the clicks.
        #[arg(long, value_name = "X,Y", value_parser = parse_point)]
        hover: Option<[f32; 2]>,
        /// Testing: more input after the clicks, in order: `click:X,Y`,
        /// `rclick:X,Y` (right button), `move:X,Y`, `down:X,Y` (move and
        /// press), `up` (release), `type:TEXT`, `key:NAME` (enter, escape,
        /// backspace, left, right, ctrl+a, …) `wheel:LINES` (mouse wheel), `wait:N` (N GUI
        /// updates), `hold:F` / `release:F` (letter key held).
        #[arg(long, value_name = "STEP")]
        step: Vec<String>,
        /// Open a submarine view instead of the main menu: a `.sub` file or
        /// a name from the install's `Content/Submarines` (e.g. Humpback).
        #[arg(long, value_name = "SUB")]
        sub: Option<PathBuf>,
        /// Submarine view: initial camera position and zoom.
        #[arg(long, value_name = "X,Y,ZOOM", value_parser = parse_camera)]
        camera: Option<[f32; 3]>,
        /// Submarine view: show this level generation entry (biome), e.g.
        /// `greatseabasic`, instead of a random one (letter case ignored).
        #[arg(long, value_name = "IDENTIFIER")]
        biome: Option<String>,
        /// Developer mode: debug keys the original does not have (Q
        /// detaches the camera from the controlled character and cycles
        /// control, middle mouse pans the free camera).
        #[arg(long)]
        dev: bool,
        /// Submarine view: power up every reactor at once with automatic
        /// control (`reactor.md` §13), so the sub has power from the start.
        #[arg(long)]
        reactor_on: bool,
        /// Submarine view: the rules of the initial supplies placed at start
        /// (`initial-supplies.md`): `test` like the original's sub editor test
        /// mode, or `campaign` (campaign filters and the campaign setting's
        /// start item set).
        #[arg(long, value_name = "RULES", value_enum, default_value_t = play::SuppliesRules::Test)]
        supplies: play::SuppliesRules,
        /// Submarine view: no initial supplies (an empty sub).
        #[arg(long)]
        no_supplies: bool,
        /// Submarine view: seed the synced random stream with this value
        /// before the supplies are placed (reproducible contents).
        #[arg(long, value_name = "SEED", allow_negative_numbers = true)]
        supplies_seed: Option<i32>,
        /// Submarine view: seed of the unsynced random stream (wear delays,
        /// AI draws); without it the clock seeds it like the original.
        #[arg(long, value_name = "N")]
        seed: Option<u32>,
        /// Submarine view: generate an outpost from modules with this seed
        /// and dock the submarine to it.
        #[arg(long, value_name = "SEED", allow_negative_numbers = true)]
        outpost: Option<i32>,
        /// With --outpost: the parameter set (e.g. `city`); default: the
        /// location type's forced set or a random suitable one.
        #[arg(long, value_name = "IDENTIFIER")]
        outpost_params: Option<String>,
        /// With --outpost: the location type (e.g. `Outpost`, `City`).
        #[arg(long, value_name = "IDENTIFIER", default_value = "Outpost")]
        location_type: String,
        /// Submarine view: generate a level from this seed text around the
        /// submarine (Abyssal development option; the original's test mode
        /// has no level).
        #[arg(long, value_name = "SEED")]
        level: Option<String>,
        /// With --level: the level generation parameter set (e.g.
        /// `coldcavernsbasic`); default: chosen from the seed.
        #[arg(long, value_name = "IDENTIFIER")]
        level_params: Option<String>,
        /// With --level: the difficulty 0–100; default: drawn.
        #[arg(long, value_name = "N")]
        level_difficulty: Option<f32>,
        /// With --level: mirror the level.
        #[arg(long)]
        level_mirror: bool,
        /// Submarine view: start this scripted event (e.g. a tutorial step);
        /// what it shows is logged with `RUST_LOG=abyssal_sim=info`.
        #[arg(long, value_name = "IDENTIFIER")]
        event: Option<String>,
        /// Load this single-player campaign save at once, as the Load Game
        /// panel does (round flow `LoadSave`, ADR 0021 §8).
        #[arg(long, value_name = "FILE")]
        save: Option<PathBuf>,
        /// Do not play the intro videos at startup (the original's
        /// `-skipintro` is accepted too).
        #[arg(long)]
        skip_intro: bool,
        /// Developer: show the tutorial video panel with this video
        /// (absolute, or relative to the game folder) instead of the main
        /// menu; Back or Escape closes it and quits.
        #[arg(long, value_name = "FILE")]
        video_panel: Option<PathBuf>,
        /// With --video-panel: the autoplay layout (text frame and OK).
        #[arg(long)]
        video_panel_text: bool,
        /// Developer: run the Home & Harbor ending video screen instead of
        /// the main menu (optionally with another video, e.g. a missing
        /// file to see the failure path), then quit.
        #[arg(long, value_name = "FILE", num_args = 0..=1)]
        dlc_ending_test: Option<Option<PathBuf>>,
    },
    /// Developer: decode frame N of each intro video (or the given videos)
    /// and save it as a PNG, converted exactly as the game converts it
    /// (`video-playback.md` §5.1), for comparison with the original.
    VideoFrame {
        /// The frame index (0-based, in file order).
        #[arg(long, default_value_t = 0)]
        frame: usize,
        /// Output folder.
        #[arg(long, value_name = "DIR", default_value = ".")]
        out: PathBuf,
        /// Videos (absolute, or relative to the game folder); default: the
        /// three intros.
        #[arg(value_name = "FILE")]
        videos: Vec<PathBuf>,
    },
    /// Developer tool: run a scripted event headless on loaded submarines
    /// and print what it shows tick by tick.
    RunEvent {
        /// The event identifier (e.g. `tutorial_basic_1`).
        #[arg(long, value_name = "IDENTIFIER")]
        event: String,
        /// Submarines: files or names from `Content/Submarines`; the first
        /// is the main one. Can be given several times.
        #[arg(long = "sub", value_name = "SUB")]
        subs: Vec<PathBuf>,
        /// Ticks to run (60 per second).
        #[arg(long, default_value_t = 600)]
        ticks: u32,
        /// Answer conversations with their first option after a second and
        /// use NPCs that offer an interaction.
        #[arg(long)]
        auto: bool,
        /// Seed of the unsynced random stream.
        #[arg(long, default_value_t = 0)]
        seed: u32,
    },
    /// Developer tool: generate an outpost from modules and print its layout.
    Outpost {
        /// Seed of the synced random stream.
        #[arg(long, default_value_t = 0, allow_negative_numbers = true)]
        seed: i32,
        /// The parameter set (default: forced by the location type, else
        /// a random suitable one).
        #[arg(long, value_name = "IDENTIFIER")]
        params: Option<String>,
        /// The location type.
        #[arg(long, value_name = "IDENTIFIER", default_value = "Outpost")]
        location_type: String,
        /// Also load this submarine and dock it to the outpost.
        #[arg(long, value_name = "SUB")]
        sub: Option<PathBuf>,
    },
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

/// Accepts the original's single-dash `-skipintro` as `--skip-intro`
/// (`docs/specs/video-playback.md` §7.5).
fn original_spellings(
    args: impl IntoIterator<Item = std::ffi::OsString>,
) -> Vec<std::ffi::OsString> {
    args.into_iter()
        .map(|a| {
            if a.to_str()
                .is_some_and(|s| s.eq_ignore_ascii_case("-skipintro"))
            {
                "--skip-intro".into()
            } else {
                a
            }
        })
        .collect()
}

fn main() -> ExitCode {
    // Before there is a second thread. By itself it starts nothing (`net-steam.md` §11).
    abyssal_steam::announce_game();
    memory::return_at_once();
    let cli = Cli::parse_from(original_spellings(std::env::args_os()));
    // The game feeds its debug console from `tracing` too
    // (`debug-console.md` §13); other commands only log to stderr.
    let console_log = match cli.command {
        Some(Command::Play { .. }) => abyssal_core::logging::init_with_console("warn"),
        _ => {
            abyssal_core::logging::init("warn");
            None
        }
    };
    let config = cli
        .config
        .clone()
        .or_else(abyssal_config::Settings::default_path)
        .unwrap_or_else(|| PathBuf::from(abyssal_config::FILE_NAME));
    start_worker_pool(&config);
    match cli.command {
        Some(Command::CheckInstall { json, mods_dirs }) => {
            check_install::run(&config, cli.game_dir.as_deref(), &mods_dirs, json)
        }
        Some(Command::VideoFrame { frame, out, videos }) => {
            video_frame::run(cli.game_dir.as_deref(), frame, &out, &videos)
        }
        Some(Command::Server {
            port,
            name,
            password,
            max_players,
            sub,
            start_when_ready,
            steam,
        }) => {
            let options = play::online::ServerOptions {
                port,
                name,
                password,
                max_players,
                sub,
                start_when_ready,
                steam,
            };
            let done = abyssal_platform::GameInstall::discover(
                cli.game_dir
                    .clone()
                    .or_else(|| {
                        abyssal_config::Settings::load(&config)
                            .settings
                            .game
                            .install_dir
                    })
                    .as_deref(),
            )
            .map_err(anyhow::Error::from)
            .and_then(|install| play::online::run_server(&install, &config, options));
            match done {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    tracing::error!("{e:#}");
                    ExitCode::FAILURE
                }
            }
        }
        Some(Command::Play {
            join,
            screenshot,
            screenshot_frame,
            click,
            hover,
            step,
            sub,
            camera,
            biome,
            dev,
            reactor_on,
            supplies,
            no_supplies,
            supplies_seed,
            seed,
            outpost,
            outpost_params,
            location_type,
            level,
            level_params,
            level_difficulty,
            level_mirror,
            event,
            save,
            skip_intro,
            video_panel,
            video_panel_text,
            dlc_ending_test,
        }) => {
            let script = play::TestInput {
                click,
                hover,
                screenshot_frame,
                steps: step,
                sub,
                camera,
                biome,
                dev,
                reactor_on,
                supplies: (!no_supplies).then_some(supplies),
                supplies_seed,
                seed,
                outpost: outpost.map(|seed| outposts::OutpostOptions {
                    seed,
                    params: outpost_params,
                    location_type,
                }),
                level: level.map(|seed| abyssal_world::round::TestLevel {
                    seed,
                    params: level_params,
                    difficulty: level_difficulty,
                    mirror: level_mirror,
                }),
                event,
                save,
                skip_intro,
                join,
                video_test: match (video_panel, dlc_ending_test) {
                    (Some(path), _) => Some(play::VideoTest::Panel {
                        path,
                        text: video_panel_text,
                    }),
                    (None, Some(path)) => Some(play::VideoTest::DlcEnding(path)),
                    (None, None) => None,
                },
            };
            match play::run(
                &config,
                cli.game_dir.as_deref(),
                screenshot,
                script,
                console_log,
            ) {
                Ok(()) => ExitCode::SUCCESS,
                Err(e) => {
                    tracing::error!("{e:#}");
                    ExitCode::FAILURE
                }
            }
        }
        Some(Command::Outpost {
            seed,
            params,
            location_type,
            sub,
        }) => outposts::run(
            &config,
            cli.game_dir.as_deref(),
            &outposts::OutpostOptions {
                seed,
                params,
                location_type,
            },
            sub.as_ref(),
        ),
        Some(Command::RunEvent {
            event,
            subs,
            ticks,
            auto,
            seed,
        }) => event_run::run(
            &config,
            cli.game_dir.as_deref(),
            &event_run::EventRunOptions {
                subs,
                event,
                ticks,
                auto,
                seed,
            },
        ),
        None => launcher(&config, None, "play"),
        Some(Command::Launcher { screenshot, tab }) => launcher(&config, screenshot, &tab),
    }
}

fn parse_point(s: &str) -> Result<[f32; 2], String> {
    let (x, y) = s.split_once(',').ok_or("expected X,Y")?;
    Ok([
        x.trim().parse().map_err(|_| "bad X")?,
        y.trim().parse().map_err(|_| "bad Y")?,
    ])
}

fn parse_camera(s: &str) -> Result<[f32; 3], String> {
    let parts: Vec<f32> = s
        .split(',')
        .map(|p| {
            p.trim()
                .parse::<f32>()
                .map_err(|_| format!("bad number {p:?}"))
        })
        .collect::<Result<_, _>>()?;
    match parts.as_slice() {
        [x, y, z] => Ok([*x, *y, *z]),
        _ => Err("expected X,Y,ZOOM".to_owned()),
    }
}

/// Sizes the shared worker pool (content loading, decoding, data-parallel
/// systems) from the settings: every logical core unless the user chose a
/// number (docs/ARCHITECTURE.md §3).
fn start_worker_pool(config: &std::path::Path) {
    let threads = abyssal_config::Settings::load(config)
        .settings
        .performance
        .effective_worker_threads();
    let built = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .thread_name(|i| format!("worker-{i}"))
        .build_global();
    match built {
        Ok(()) => tracing::info!("worker pool: {threads} threads"),
        Err(e) => tracing::warn!("worker pool: {e}"),
    }
}

fn launcher(config: &std::path::Path, screenshot: Option<PathBuf>, tab: &str) -> ExitCode {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("abyssal"));
    let tab = abyssal_launcher::Tab::ALL
        .into_iter()
        .find(|t| t.message_id().trim_start_matches("tab-") == tab)
        .unwrap_or(abyssal_launcher::Tab::Play);
    let options = abyssal_launcher::LaunchOptions {
        screenshot: screenshot.map(|path| (path, tab)),
    };
    match abyssal_launcher::run(config, exe, options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_takes_biome_and_dev() {
        let cli = Cli::try_parse_from([
            "abyssal",
            "play",
            "--sub",
            "Humpback",
            "--biome",
            "GreatSeaBasic",
            "--dev",
        ])
        .unwrap();
        match cli.command {
            Some(Command::Play { biome, dev, .. }) => {
                assert_eq!(biome.as_deref(), Some("GreatSeaBasic"));
                assert!(dev);
            }
            other => panic!("{other:?}"),
        }
        let cli = Cli::try_parse_from([
            "abyssal",
            "play",
            "--supplies=campaign",
            "--supplies-seed",
            "-7",
        ])
        .unwrap();
        match cli.command {
            Some(Command::Play {
                supplies,
                no_supplies,
                supplies_seed,
                ..
            }) => {
                assert_eq!(supplies, play::SuppliesRules::Campaign);
                assert!(!no_supplies);
                assert_eq!(supplies_seed, Some(-7));
            }
            other => panic!("{other:?}"),
        }
        let cli = Cli::try_parse_from(["abyssal", "play", "--no-supplies"]).unwrap();
        match cli.command {
            Some(Command::Play {
                supplies,
                no_supplies,
                ..
            }) => assert!(no_supplies && supplies == play::SuppliesRules::Test),
            other => panic!("{other:?}"),
        }
        let cli = Cli::try_parse_from(["abyssal", "play", "--camera=-300,0,1.2"]).unwrap();
        match cli.command {
            Some(Command::Play {
                biome, dev, camera, ..
            }) => {
                assert!(biome.is_none() && !dev);
                assert_eq!(camera, Some([-300.0, 0.0, 1.2]));
            }
            other => panic!("{other:?}"),
        }
    }

    /// `-skipintro` (the original's spelling) and `--skip-intro`
    /// (`video-playback.md` §7.5).
    #[test]
    fn video_test_flags() {
        let cli = Cli::try_parse_from(["abyssal", "play", "--dlc-ending-test"]).unwrap();
        match cli.command {
            Some(Command::Play {
                dlc_ending_test, ..
            }) => assert_eq!(dlc_ending_test, Some(None)),
            other => panic!("{other:?}"),
        }
        let cli = Cli::try_parse_from(["abyssal", "play", "--dlc-ending-test", "x.webm"]).unwrap();
        match cli.command {
            Some(Command::Play {
                dlc_ending_test, ..
            }) => assert_eq!(dlc_ending_test, Some(Some(PathBuf::from("x.webm")))),
            other => panic!("{other:?}"),
        }
        let cli = Cli::try_parse_from([
            "abyssal",
            "play",
            "--video-panel",
            "a.webm",
            "--video-panel-text",
        ])
        .unwrap();
        match cli.command {
            Some(Command::Play {
                video_panel,
                video_panel_text,
                ..
            }) => {
                assert_eq!(video_panel, Some(PathBuf::from("a.webm")));
                assert!(video_panel_text);
            }
            other => panic!("{other:?}"),
        }
        let cli =
            Cli::try_parse_from(["abyssal", "video-frame", "--frame", "30", "--out", "o"]).unwrap();
        match cli.command {
            Some(Command::VideoFrame { frame, out, videos }) => {
                assert_eq!((frame, out, videos.len()), (30, PathBuf::from("o"), 0));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn skip_intro_spellings() {
        for flag in ["-skipintro", "-SkipIntro", "--skip-intro"] {
            let args = original_spellings(["abyssal", "play", flag].map(std::ffi::OsString::from));
            match Cli::try_parse_from(args).map(|c| c.command) {
                Ok(Some(Command::Play { skip_intro, .. })) => assert!(skip_intro, "{flag}"),
                other => panic!("{flag}: {other:?}"),
            }
        }
        match Cli::try_parse_from(["abyssal", "play"]).map(|c| c.command) {
            Ok(Some(Command::Play { skip_intro, .. })) => assert!(!skip_intro),
            other => panic!("{other:?}"),
        }
    }
}
