// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `abyssal run-event`: runs a scripted event headless on loaded
//! submarines with the test-mode crew and prints what the event shows
//! (dialogs, message boxes, objectives, highlights) tick by tick. A
//! development tool for trying tutorial steps without a window
//! (`docs/specs/events.md`, implementation status).

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use abyssal_sim::sim::events::{EventSpawnContent, EventUi, TextLookup};
use abyssal_sim::{SimOptions, Simulation, World};

/// Options of the command.
#[derive(Debug, Clone)]
pub struct EventRunOptions {
    /// Submarines to load, the first is the main one; later ones are
    /// placed to its right.
    pub subs: Vec<PathBuf>,
    /// The event to start.
    pub event: String,
    /// Ticks to run (60 per second).
    pub ticks: u32,
    /// Answer every conversation with its first option after a second, and
    /// use every NPC that offers an interaction.
    pub auto: bool,
    /// Seed of the unsynced stream.
    pub seed: u32,
}

/// Runs the command.
pub fn run(config: &Path, game_dir: Option<&Path>, options: &EventRunOptions) -> ExitCode {
    match run_inner(config, game_dir, options) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e:#}");
            ExitCode::FAILURE
        }
    }
}

#[allow(clippy::print_stdout)]
fn run_inner(
    config: &Path,
    game_dir: Option<&Path>,
    options: &EventRunOptions,
) -> anyhow::Result<()> {
    let settings = abyssal_config::Settings::load(config).settings;
    let install = abyssal_platform::GameInstall::discover(game_dir)?;
    let content = crate::play::load_content(&install, &settings)?;
    let mut world = World::new();
    for (i, s) in options.subs.iter().enumerate() {
        let path = crate::view::viewer::find_sub(&install.root, s)
            .or_else(|| crate::view::viewer::find_sub(&install.root, &install.root.join(s)))
            .ok_or_else(|| anyhow::anyhow!("submarine not found: {}", s.display()))?;
        let doc = abyssal_formats::sub_file::read_submarine_file(&path)?;
        world.load_submarine(&doc.root, &content.prefabs, [i as f32 * 20000.0, 0.0])?;
    }
    let mut sim = Simulation::new(
        &world,
        &content.prefabs,
        SimOptions {
            unsynced_seed: options.seed,
            ..SimOptions::default()
        },
    );
    sim.set_crew_content(content.crew.clone(), false, false);
    if !world.submarines.is_empty() {
        let crew = sim.init_test_crew(&content.characters, 0);
        println!("crew: {crew:?}, controlled {:?}", sim.controlled());
    }
    let own = abyssal_l10n::fluent::Localizer::new(settings.language.as_deref());
    let language = own.language().original.to_owned();
    let store = Arc::new(abyssal_l10n::TextStore::build(
        &content.text_files,
        &language,
    ));
    let texts: TextLookup = Arc::new(move |tag: &str| store.get(tag).map(str::to_owned));
    sim.set_event_content(
        Arc::clone(&content.events),
        Some(texts),
        EventSpawnContent {
            characters: Some(Arc::new(content.characters.clone())),
            outposts: Some(Arc::clone(&content.outposts)),
        },
    );
    sim.start_event(&options.event)?;
    let mut last_debug = Vec::new();
    let mut pending: Vec<(u32, u16, i32)> = Vec::new();
    for tick in 1..=options.ticks {
        sim.tick();
        for u in sim.take_event_ui() {
            println!("[{tick:>6}] {}", describe(&u));
            if options.auto
                && let EventUi::Conversation { id, .. } = &u
            {
                pending.push((tick + 60, *id, 0));
            }
        }
        if options.auto {
            pending.retain(|&(at, id, option)| {
                if at <= tick {
                    println!("[{tick:>6}] (auto) answer {id} with option {option}");
                    sim.event_conversation_response(id, option);
                    false
                } else {
                    true
                }
            });
            if let Some(player) = sim.controlled() {
                for (npc, talk) in sim.event_snapshot().interactions {
                    println!(
                        "[{tick:>6}] (auto) {} NPC {}",
                        if talk { "talk to" } else { "examine" },
                        npc.0
                    );
                    sim.event_interact(npc, player);
                }
            }
        }
        let debug = sim.event_debug();
        if debug != last_debug {
            for line in &debug {
                println!("[{tick:>6}]   {line}");
            }
            last_debug = debug;
        }
    }
    let snap = sim.event_snapshot();
    println!("objectives: {:?}", snap.objectives);
    println!("tutorial completed: {}", snap.tutorial_completed);
    Ok(())
}

fn describe(u: &EventUi) -> String {
    match u {
        EventUi::Conversation {
            id,
            speaker,
            text,
            options,
            ..
        } => format!(
            "conversation {id} speaker {:?}: {text:?} options {options:?}",
            speaker.map(|s| s.0)
        ),
        EventUi::MessageBox {
            header,
            text,
            tag,
            close_on,
            ..
        } => format!("message box [{tag}] {header:?} {text:?} close on {close_on:?}"),
        other => format!("{other:?}"),
    }
}
