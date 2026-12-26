// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The client screens driven by the round flow: the main menu, the in-game
//! loading screen and the game screen are screens of one client program;
//! the flow (`abyssal_world::flow`) decides which one shows, and the
//! screens send the player's choices back as commands.
//!
//! Rules: `docs/adr/0021-round-flow-state-machine.md` §1, §5, §8.
//! The flow runs on this (client) thread, which owns the live simulation
//! until the simulation gets its own thread (ADR 0005, ADR 0020).

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use abyssal_config::Settings;
use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_ui::screens::loading::LoadingScreen;
use abyssal_ui::screens::new_game::StartRequest;
use abyssal_ui::screens::pause_menu::SessionMode;
use abyssal_world::round::{BuiltRound, RoundBuilderImpl, RoundContent, RoundTexts, TestSetup};
use abyssal_world::session::{MemberAppearance, NewCampaignSetup};
use winit::event_loop::EventLoopProxy;

pub use abyssal_world::flow::{FlowCommand, FlowEvent, FlowState, JobMode, RoundMode};

use super::client::{MenuExit, System, Trouble};
use super::sound::SoundSystem;
use super::{Content, UserEvent};

/// The round flow with the real builder.
pub type Flow = abyssal_world::flow::RoundFlow<RoundBuilderImpl>;

/// Shared copies of the registries a round build reads on its thread.
#[derive(Debug, Clone)]
pub struct SharedPrefabs {
    /// Structure and item prefabs.
    pub prefabs: Arc<MapPrefabs>,
    /// Character prefabs.
    pub characters: Arc<CharacterPrefabs>,
}

/// The game screen's options from the command line.
#[derive(Debug, Clone, Default)]
pub struct ViewOptions {
    /// Initial camera (x, y, zoom) of the test mode.
    pub camera: Option<[f32; 3]>,
    /// The level-less view's biome (`--biome`).
    pub biome: Option<String>,
    /// Developer keys.
    pub dev: bool,
    /// A scripted event to start (`--event`).
    pub event: Option<String>,
    /// Scripted or screenshot run.
    pub unattended: bool,
    /// The round is a test of the submarine editor.
    pub editor: bool,
}

/// Everything a screen hands to the next one.
pub struct Screens {
    /// The content.
    pub content: Content,
    /// The settings in effect.
    pub settings: Settings,
    /// Where settings are saved.
    pub settings_path: PathBuf,
    /// Resolutions and displays.
    pub system: System,
    /// The window size.
    pub size: (u32, u32),
    /// GUI updates per second, shared and changed by the settings.
    pub rate_hz: super::GuiRate,
    /// The menu's sound system, if one runs.
    pub sound: Option<SoundSystem>,
    /// Steam, once the player has gone online.
    pub steam: super::steam::Seat,
    /// The picture behind the round summary.
    pub backdrop: Option<abyssal_content::prefabs::SpriteDef>,
    /// The summary of the last round, open over the one that starts
    /// (`round-flow.md` §11 step 3).
    pub summary: Option<Box<abyssal_ui::screens::round_summary::RoundSummaryUi>>,
    /// The debug console's `tracing` feed, and what it remembers.
    pub console_feed: super::console::ConsoleFeed,
    /// Window events.
    pub input: super::input_queue::InputQueue,
    /// Frames to the render thread.
    pub frames: super::frames::FrameIn,
    /// Events to the main thread.
    pub proxy: EventLoopProxy<UserEvent>,
    /// Game screen options.
    pub view: ViewOptions,
}

/// A start command from the main menu.
#[derive(Debug, Clone, PartialEq)]
pub enum MenuRequest {
    /// New Game, Start.
    NewCampaign(Box<StartRequest>),
    /// Load Game: read `load`, save to `save`.
    LoadSave {
        /// The file read.
        load: PathBuf,
        /// The save path.
        save: PathBuf,
    },
}

/// The content a round build reads, for the current language.
pub fn round_content(content: &Content, settings: &Settings) -> Arc<RoundContent> {
    let language = abyssal_l10n::fluent::effective_language(settings.language.as_deref())
        .original
        .to_owned();
    Arc::new(RoundContent {
        game_version: content.game_version,
        events: Some(Arc::clone(&content.events)),
        prefabs: Arc::clone(&content.shared.prefabs),
        characters: Arc::clone(&content.shared.characters),
        crew: Arc::clone(&content.crew),
        outposts: Arc::clone(&content.outposts),
        map: Arc::clone(&content.map),
        item_sets: Arc::new(content.new_game.item_sets.clone()),
        presets: Arc::clone(&content.new_game.presets),
        texts: Arc::new(RoundTexts {
            english: content.texts.store("English"),
            current: content.texts.store(&language),
        }),
        content_packages: content
            .packages
            .iter()
            .filter(|p| p.synced)
            .map(|p| p.name.clone())
            .collect(),
        level_objects: Some(Arc::clone(&content.level_objects)),
    })
}

/// Sends a menu start command to the flow with a builder over the current
/// content and language.
pub fn send_menu_request(
    flow: &mut Flow,
    request: MenuRequest,
    content: &Content,
    settings: &Settings,
) {
    if flow.state() != FlowState::MainMenu {
        tracing::warn!("ignored a start request in {:?}", flow.state());
        return;
    }
    flow.set_builder(Arc::new(RoundBuilderImpl::new(round_content(
        content, settings,
    ))));
    let command = match request {
        MenuRequest::NewCampaign(r) => {
            let r = *r;
            FlowCommand::NewCampaign(NewCampaignSetup {
                sub: r.sub,
                save_path: r.save_path,
                seed: r.seed,
                settings: r.settings,
                appearance: r
                    .crew
                    .iter()
                    .map(|c| MemberAppearance {
                        variant: c.variant,
                        head: c.head,
                    })
                    .collect(),
                crew: r.crew.into_iter().map(|c| (c.job, c.name)).collect(),
            })
        }
        MenuRequest::LoadSave { load, save } => FlowCommand::LoadSave { load, save },
    };
    if let Err(e) = flow.command(command) {
        tracing::warn!("{e}");
    }
}

/// What the game screen asks the flow to do when it ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewAction {
    /// Pause-menu Main Menu (`round-flow.md` §14.3).
    MainMenu,
    /// Pause-menu Retry (§14.2).
    Retry,
    /// Pause-menu Save and Quit (§14.1).
    SaveAndQuit,
    /// The round ends with a level transition (round-flow §7.3 step 6,
    /// §7.6).
    EndRound(abyssal_world::campaign::TransitionKind),
    /// The crew-dead timer ran out (round-flow §7.8).
    CrewDead,
    /// Back to the lobby of the server.
    ServerLobby,
    /// Back to the submarine editor, which this round was a test of.
    Editor,
    /// The story of the Home & Harbor DLC is over: the game is saved, then
    /// come the video, the slideshow (its place in the content) and the
    /// credits.
    StoryEnding(usize),
}

/// A test round for the submarine editor (`sub-editor/01-screen.md` §18.2).
fn editor_test(sub: PathBuf) -> TestSetup {
    TestSetup {
        sub,
        reactor_on: false,
        supplies: None,
        supplies_seed: None,
        start_item_set: String::new(),
        unsynced_seed: abyssal_world::flow::clock_seed(),
        outpost: None,
        level: None,
    }
}

/// Packages that the editor has made or changed: they are enabled, and the content is loaded anew.
fn take_packages(
    screens: &mut Screens,
    flow: &mut Flow,
    changed: &[PathBuf],
) -> anyhow::Result<()> {
    let install = screens.content.install.clone();
    let mut list = screens
        .settings
        .content_packages
        .clone()
        .unwrap_or_else(|| {
            let mods = &screens.content.mods;
            abyssal_launcher::to_settings(&mods.enabled.stored_list(&install.root, &mods.packages))
        });
    for manifest in changed.iter().filter(|m| m.is_file()) {
        let path = manifest.display().to_string();
        let name =
            abyssal_content::ContentPackage::read(manifest, abyssal_content::PackageOrigin::Local)
                .map(|p| p.name)
                .ok();
        let known = |p: &abyssal_config::StoredPackage| p.path.as_ref() == Some(&path);
        if !list.regular.iter().any(known) {
            let path = Some(path);
            list.regular
                .push(abyssal_config::StoredPackage { path, name });
        }
    }
    screens.settings.content_packages = Some(list);
    if let Err(e) = screens.settings.save(&screens.settings_path) {
        tracing::error!("{e}");
    }
    screens.content = super::load_content(&install, &screens.settings)?;
    let content = round_content(&screens.content, &screens.settings);
    flow.set_builder(Arc::new(RoundBuilderImpl::new(content)));
    Ok(())
}

/// The pause menu's mode for a round (`pause-menu.md` §6.1).
pub fn session_mode(round: &BuiltRound, editor: bool) -> SessionMode {
    match round.mode {
        RoundMode::Campaign => SessionMode::SinglePlayerCampaign {
            friendly_outpost: round.info.friendly_outpost,
            crew_dead: false,
            saving_disallowed: round.campaign.missions.disallow_saving(),
        },
        RoundMode::Test => SessionMode::Test { editor },
    }
}

/// Runs the client screens until the window closes or the game quits.
pub fn run(
    mut screens: Screens,
    test: Option<TestSetup>,
    save: Option<PathBuf>,
    join: Option<String>,
    mut loading: LoadingScreen,
    closing: Arc<AtomicBool>,
) {
    let builder = Arc::new(RoundBuilderImpl::new(round_content(
        &screens.content,
        &screens.settings,
    )));
    let mut flow = Flow::new(builder, JobMode::Thread);
    let proxy = screens.proxy.clone();
    let mut error_box: Option<Trouble> = None;
    let mut exit_error: Option<String> = None;
    let mut exit_sent = false;
    // The startup screen stays up for the test round (ADR 0021 §8).
    let mut reuse_startup_screen = test.is_some();
    if let Some(t) = test
        && let Err(e) = flow.command(FlowCommand::StartTest(t))
    {
        tracing::error!("{e}");
    }
    if let Some(path) = save {
        let request = MenuRequest::LoadSave {
            load: path.clone(),
            save: path,
        };
        send_menu_request(&mut flow, request, &screens.content, &screens.settings);
    }
    // `--join`: online without the main menu.
    let mut online = join.and_then(|address| {
        let found = abyssal_ui::screens::server_list::ServerAddress::parse(&address);
        if found.is_none() {
            error_box = Some(Trouble::Server(format!("{address}?")));
        }
        found.map(super::online::Start::Join)
    });
    // The submarine editor is to be shown, as it was if it was left for a test round.
    let mut editing: Option<Option<Box<crate::editor::Editor>>> = None;
    let mut tested: Option<Box<crate::editor::Editor>> = None;
    // The character editor is to be shown, with a species or with people.
    let mut character: Option<Option<String>> = None;
    loop {
        // The settings may have changed since the last screen. Nobody plays in a run for a picture.
        if !screens.view.unattended {
            let install = screens.content.install_root.clone();
            screens.steam.begin(&screens.settings.online, &install);
        }
        if let Some(start) = online.take() {
            let mut new_content = |content| {
                flow.set_builder(Arc::new(RoundBuilderImpl::new(content)));
            };
            match super::online::run(screens, start, &mut loading, &closing, &mut new_content) {
                (Some(s), super::online::Exit::Menu(error)) => {
                    screens = s;
                    error_box = error.map(Trouble::Server);
                }
                (_, super::online::Exit::Closed(told)) => {
                    exit_sent = told;
                    break;
                }
                (None, super::online::Exit::Menu(error)) => {
                    exit_error = error;
                    break;
                }
            }
        }
        if editing.is_some() || character.is_some() {
            let exit = match (editing.take(), character.take()) {
                (Some(kept), _) => {
                    let since = std::time::Instant::now();
                    let exit = crate::editor::run(&mut screens, kept, &closing);
                    screens.steam.edited(since.elapsed());
                    exit
                }
                (None, species) => {
                    let species = species.flatten();
                    crate::editor::character::run(&mut screens, species.as_deref(), &closing)
                }
            };
            match exit {
                crate::editor::Exit::Closed => break,
                crate::editor::Exit::Menu(changed) => {
                    if !changed.is_empty()
                        && let Err(e) = take_packages(&mut screens, &mut flow, &changed)
                    {
                        exit_error = Some(format!("{e:#}"));
                        break;
                    }
                }
                crate::editor::Exit::Species(changed, species) => {
                    if let Err(e) = take_packages(&mut screens, &mut flow, &changed) {
                        exit_error = Some(format!("{e:#}"));
                        break;
                    }
                    character = Some(Some(species));
                }
                crate::editor::Exit::Test(editor, sub) => {
                    let command = FlowCommand::StartTest(editor_test(sub));
                    match flow.command(command) {
                        Ok(()) => tested = Some(editor),
                        Err(e) => {
                            tracing::error!("{e}");
                            editing = Some(Some(editor));
                        }
                    }
                }
            }
            continue;
        }
        flow.poll();
        for event in flow.take_events() {
            match event {
                FlowEvent::ErrorBox(text) => error_box = Some(Trouble::Round(text)),
                FlowEvent::TestFailed(text) => match tested.take() {
                    Some(mut editor) => {
                        editor.tell(&text);
                        editing = Some(Some(editor));
                    }
                    None => exit_error = Some(text),
                },
                FlowEvent::Feats(feats) => screens.steam.feats(&feats),
                FlowEvent::ShowSummary => screens.steam.store(),
                other => tracing::debug!("flow: {other:?}"),
            }
        }
        if exit_error.is_some() {
            break;
        }
        if editing.is_some() {
            continue;
        }
        match flow.state() {
            FlowState::MainMenu | FlowState::PreparingSession => {
                let (back, exit) =
                    super::client::run(screens, &mut flow, error_box.take(), &mut online);
                match (back, exit) {
                    (Some(s), MenuExit::Flow | MenuExit::Online) => screens = s,
                    (Some(s), MenuExit::SubEditor) => {
                        screens = s;
                        editing = Some(None);
                    }
                    (Some(s), MenuExit::CharacterEditor) => {
                        screens = s;
                        character = Some(None);
                    }
                    (_, MenuExit::Failed(e)) => {
                        exit_error = Some(e);
                        break;
                    }
                    _ => break,
                }
            }
            FlowState::LoadingRound { mode, .. } => {
                let open = !std::mem::take(&mut reuse_startup_screen);
                let result = super::loading::round(
                    &mut screens,
                    &mut flow,
                    &mut loading,
                    open,
                    mode == RoundMode::Campaign,
                    &closing,
                );
                if result == super::loading::RoundLoad::Closed {
                    break;
                }
            }
            FlowState::Running { .. } => {
                let Some(round) = flow.take_round() else {
                    break;
                };
                screens.view.editor = tested.is_some();
                match crate::view::viewer::run_round(screens, round) {
                    crate::view::viewer::ViewOutcome::Leave {
                        screens: back,
                        round,
                        action,
                    } => {
                        screens = *back;
                        flow.return_round(*round);
                        // Whoever leaves for the main menu leaves the editor too.
                        let kept = tested.take();
                        if action == ViewAction::Editor {
                            editing = Some(kept);
                        }
                        let story = match action {
                            ViewAction::StoryEnding(slides) => Some(slides),
                            _ => None,
                        };
                        let command = match action {
                            ViewAction::StoryEnding(_) => FlowCommand::SaveAndQuit,
                            ViewAction::MainMenu | ViewAction::ServerLobby | ViewAction::Editor => {
                                FlowCommand::Quit
                            }
                            ViewAction::Retry => FlowCommand::Reload,
                            ViewAction::SaveAndQuit => FlowCommand::SaveAndQuit,
                            ViewAction::EndRound(kind) => FlowCommand::EndRound(kind),
                            ViewAction::CrewDead => FlowCommand::CrewDead,
                        };
                        if let Err(e) = flow.command(command) {
                            tracing::warn!("{e}");
                            if let Err(e) = flow.command(FlowCommand::Quit) {
                                tracing::error!("{e}");
                                break;
                            }
                        }
                        if let Some(slides) = story
                            && super::ending::run_story(&mut screens, &mut flow, slides, &closing)
                                == super::summary::SummaryExit::Closed
                        {
                            break;
                        }
                    }
                    crate::view::viewer::ViewOutcome::Exit => {
                        // The view already told the main thread.
                        exit_sent = true;
                        break;
                    }
                }
            }
            FlowState::Summary { .. } | FlowState::GameOver => {
                if super::summary::run(&mut screens, &mut flow, &closing)
                    == super::summary::SummaryExit::Closed
                {
                    break;
                }
            }
            FlowState::CampaignEnd => {
                if super::ending::run(&mut screens, &mut flow, &closing)
                    == super::summary::SummaryExit::Closed
                {
                    break;
                }
            }
            FlowState::Leaving => {
                // The save is written; the last frame stays up.
                if matches!(
                    screens.input.try_recv(),
                    Err(crossbeam_channel::TryRecvError::Disconnected)
                ) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }
    }
    // Exit: cancel a running build, wait for the save writer (ADR 0021 §4,
    // §7).
    flow.shutdown();
    if !exit_sent {
        let _ = proxy.send_event(UserEvent::Exit(exit_error));
    }
}
