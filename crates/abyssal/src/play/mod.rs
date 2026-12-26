// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `abyssal play`: the game window.
//!
//! The main thread only runs the window's event loop; the GUI lives on the
//! client thread and the GPU on the render thread
//! (`docs/adr/0005-client-threads-and-ui-draw-lists.md`).

pub(crate) mod client;
pub(crate) mod console;
mod dlc;
pub(crate) mod ending;
pub(crate) mod flow;
pub(crate) mod frames;
mod honours;
pub mod input_queue;
pub(crate) mod loading;
mod mods;
pub mod online;
mod readout;
pub(crate) mod render;
pub(crate) mod sound;
pub(crate) mod steam;
pub(crate) mod summary;
pub(crate) mod video;
pub(crate) mod video_test;
pub(crate) mod warm;
mod workshop;

pub use video_test::VideoTest;

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_config::{DisplayMode, Settings};
use abyssal_content::{ContentPackage, ContentPath, EnabledSet, StoredList};
use abyssal_font::{FontDef, StyleFile};
use abyssal_l10n::{PackedTexts, TextFile};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall, OriginalUserData};
use abyssal_render::GpuOptions;
use abyssal_ui::screens::host_server::{
    ForbiddenWords, HostData, HostDefaults, ServerExecutable, parse_server_languages,
};
use abyssal_ui::screens::load_game::PackageInfo;
use abyssal_ui::screens::new_game::{NewGameData, SubEntry, SubOrigin};
use abyssal_ui::{InputEvent, Modifiers, MouseButton, StyleRegistry, StyleSource};
use abyssal_xml::Document;
use crossbeam_channel::Sender;
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Fullscreen, Window, WindowId};

/// Content needed by the window, loaded before it opens.
pub struct Content {
    /// Install root.
    pub install_root: PathBuf,
    /// The version of the installed game, as it is told to other players.
    pub game_version: abyssal_core::GameVersion,
    /// Font slots.
    pub fonts: Arc<HashMap<&'static str, FontDef>>,
    /// Component styles, colours and sprite slots.
    pub styles: Arc<StyleRegistry>,
    /// The texts of all enabled packages.
    pub texts: Arc<abyssal_l10n::TextLibrary>,
    /// Container tag prefabs (`inventory-hud.md` §4.5).
    pub container_tags: Vec<abyssal_content::container_tags::ContainerTag>,
    /// Tutorials in list order.
    pub tutorials: Vec<abyssal_ui::screens::tutorials::TutorialInfo>,
    /// Root element of `Content/Texts/Credits.xml`.
    pub credits: Option<abyssal_xml::Element>,
    /// Host Server panel data (`host-server-menu.md` §2, §5.4, §6.2).
    pub host: HostData,
    /// `ServerExecutable` files of the enabled packages (§5.5).
    pub server_executables: Vec<ServerExecutable>,
    /// Enabled packages, core first, for the save checks (`save-list.md`
    /// §2.9).
    pub packages: Vec<PackageInfo>,
    /// Single-player save folders in scan order (`save-list.md` §1.1).
    pub save_folders: Vec<PathBuf>,
    /// New Game panel data without the settings (`campaign-setup.md` §2).
    pub new_game: NewGameData,
    /// The install, for reloading after a mod-list change.
    pub install: GameInstall,
    /// Installed packages and the enabled set (`workshop-menu.md` §5.1).
    pub mods: ModsState,
    /// UI sounds and music of the enabled packages (`audio.md` §2).
    pub sounds: sound::SoundContent,
    /// Structure and item prefabs (`map-entity-prefabs.md`).
    pub prefabs: Arc<abyssal_content::prefabs::MapPrefabs>,
    /// Particle prefabs (`particles.md` §2).
    pub particles: abyssal_content::prefabs::particles::ParticlePrefabs,
    /// Character prefabs (`character-params.md`).
    pub characters: Arc<abyssal_content::characters::CharacterPrefabs>,
    /// Jobs, skill settings, personality traits and names
    /// (`character-info.md`).
    pub crew: Arc<abyssal_content::jobs::CrewContent>,
    /// Level generation entries (the level-less view's biome, ADR 0017).
    pub levels: Arc<abyssal_content::levels::LevelParamsSet>,
    /// Talents and talent trees (`tab-menu.md` §8.3).
    pub talents: Arc<abyssal_content::talents::TalentContent>,
    /// Outpost generation content (`outpost-generation.md` §2).
    pub outposts: Arc<abyssal_content::outposts::OutpostContent>,
    /// What the campaign map screen draws
    /// (`campaign-ui/01-campaign-map.md` §1).
    pub campaign_map: Arc<abyssal_content::campaign_map::CampaignMapContent>,
    /// Slideshows of the campaign's start and end.
    pub slideshows: Vec<abyssal_content::slideshows::Slideshow>,
    /// The in-game hints (`hints.md` §1).
    pub hints: abyssal_content::hints::HintFile,
    /// Campaign map content (`campaign-map.md` §2) with the mission prefabs.
    pub map: Arc<abyssal_world::map::MapContent>,
    /// Faction prefabs (`tab-menu.md` §7.2).
    pub factions: Arc<abyssal_content::factions::FactionPrefabs>,
    /// Level object prefabs (`level-objects.md` §2).
    pub level_objects: Arc<abyssal_content::level_objects::LevelObjectPrefabs>,
    /// The creatures far behind the level (`level-creatures.md` §12).
    pub background_creatures: Arc<abyssal_content::background_creatures::BackgroundCreatures>,
    /// Shared copies of the prefabs and character prefabs for round builds
    /// on the build thread (ADR 0021 §4).
    pub shared: flow::SharedPrefabs,
    /// Event prefabs, sets and settings (`events.md` §2).
    pub events: Arc<abyssal_content::events::EventContent>,
    /// The enabled packages as a server tells its clients of them.
    pub net_packages: Vec<abyssal_net::structs::ServerContentPackage>,
    /// The DLC among them that has to be owned, by their numbers at Steam.
    pub licences: Vec<u32>,
    /// Those of them a server sends to clients that lack them.
    pub net_mods: Vec<abyssal_net::mods::OfferedMod>,
    /// The hashes of the enabled packages, by their place in [`Content::mods`].
    pub hashes: Vec<(usize, abyssal_content::Md5Hash)>,
    /// The packages of the server the player is on, not the player's own selection.
    pub for_session: bool,
}

/// Every installed package, the applied enabled set and what is known about
/// each package (`workshop-menu.md` §5.1, §5.2).
#[derive(Debug, Clone)]
pub struct ModsState {
    /// Installed packages (discovery order).
    pub packages: Vec<ContentPackage>,
    /// The applied enabled set.
    pub enabled: EnabledSet,
    /// Fatal errors per package: manifest errors, plus load errors for
    /// the enabled packages.
    pub fatal: Vec<Vec<String>>,
    /// The code in each package (`workshop-menu.md` §12).
    pub code: Vec<abyssal_content::ModCode>,
}

/// The stored enabled list from the settings, if Abyssal has one.
pub fn stored_list(settings: &Settings) -> Option<StoredList> {
    settings
        .content_packages
        .as_ref()
        .map(abyssal_launcher::stored_list)
}

/// Reads the `Sounds` files: UI sounds are decoded now (in parallel), music
/// is streamed later (`audio.md` §2, §7.2).
fn load_sounds(
    docs: &[(usize, &ContentPackage, &Document)],
    resolve_file: &dyn Fn(usize, &str) -> Option<PathBuf>,
) -> sound::SoundContent {
    use abyssal_content::sounds::{SoundSet, parse_sounds};
    use rayon::prelude::*;
    let mut errors = Vec::new();
    let files: Vec<_> = docs
        .iter()
        .map(|(index, _, doc)| (*index, parse_sounds(&doc.root, &mut errors)))
        .collect();
    let set = SoundSet::build(&files, &mut errors);
    for e in &errors {
        tracing::error!("sounds: {}", e.0);
    }
    let resolve = |index: usize, file: &str| {
        let path = resolve_file(index, file);
        if path.is_none() {
            tracing::error!("sound file {file:?} not found");
        }
        path
    };
    let gui: Vec<(&'static str, PathBuf, f32)> = set
        .gui
        .iter()
        .filter_map(|(g, i)| Some((g.kind, resolve(*i, &g.file)?, g.volume)))
        .collect();
    let gui = gui
        .into_par_iter()
        .filter_map(|(kind, path, volume)| {
            let data = std::fs::read(&path)
                .map_err(|e| tracing::error!("{}: {e}", path.display()))
                .ok()
                .and_then(|bytes| {
                    abyssal_audio::decode_ogg(&bytes)
                        .map_err(|e| tracing::error!("{}: {e}", path.display()))
                        .ok()
                })?;
            Some(sound::UiSoundEntry {
                kind,
                data: Arc::new(data),
                volume,
            })
        })
        .collect::<Vec<_>>();
    let music = set
        .music
        .iter()
        .filter_map(|(clip, i)| {
            Some(sound::MusicEntry {
                clip: clip.clone(),
                path: resolve(*i, &clip.file)?,
            })
        })
        .collect::<Vec<_>>();
    // World kinds keep their files only; the view decodes what it plays
    // (`world-audio.md` §2). Flow and splash lists are ordered by package,
    // then document order (§2.4).
    let mut world: Vec<(usize, crate::view::audio::bank::WorldEntry)> = set
        .world
        .iter()
        .filter_map(|(w, i)| {
            Some((
                *i,
                crate::view::audio::bank::WorldEntry {
                    sound: w.clone(),
                    path: resolve(*i, &w.file)?,
                },
            ))
        })
        .collect();
    world.sort_by_key(|(package, _)| *package);
    let world: Vec<_> = world.into_iter().map(|(_, e)| e).collect();
    tracing::info!(
        "{} UI sounds, {} music clips, {} world sounds",
        gui.len(),
        music.len(),
        world.len()
    );
    sound::SoundContent {
        gui,
        music,
        world,
        decoded: Default::default(),
    }
}

/// Discovers the installed packages and resolves the enabled set
/// (`workshop-menu.md` §5.1 step 2, §12 decision).
pub fn scan_mods(install: &GameInstall, settings: &Settings) -> anyhow::Result<ModsState> {
    let user = OriginalUserData::locate().filter(OriginalUserData::exists);
    let discovery = abyssal_content::discover(install, user.as_ref(), &settings.game.mod_dirs());
    let packages = discovery.packages;
    let enabled = EnabledSet::resolve(stored_list(settings).as_ref(), &install.root, &packages)
        .ok_or_else(|| anyhow::anyhow!("no Vanilla package"))?;
    for note in &enabled.notes {
        tracing::warn!("enabled packages: {note}");
    }
    let fatal = packages.iter().map(|p| p.fatal_errors.clone()).collect();
    let code = packages.iter().map(abyssal_content::ModCode::of).collect();
    Ok(ModsState {
        packages,
        enabled,
        fatal,
        code,
    })
}

/// Content types whose files are submarines (`campaign-setup.md` §2.1).
const SUB_TYPES: &[&str] = &[
    "submarine",
    "outpost",
    "outpostmodule",
    "wreck",
    "beaconstation",
    "enemysubmarine",
    "nonplayersubmarine",
];

/// Writes a preview PNG into the cache folder and returns its path; the
/// renderer loads textures from files.
pub(crate) fn cache_preview(png: &[u8]) -> Option<PathBuf> {
    use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
    let dir = dirs::cache_dir()?.join("abyssal").join("sub-previews");
    let hash = BuildHasherDefault::<DefaultHasher>::default().hash_one(png);
    let path = dir.join(format!("{hash:016x}-{}.png", png.len()));
    if !path.exists() {
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(&path, png).ok()?;
    }
    Some(path)
}

/// Scripted input for screenshot tests.
#[derive(Debug, Clone, Default)]
pub struct TestInput {
    /// Clicks, in order.
    pub click: Vec<[f32; 2]>,
    /// Final pointer position.
    pub hover: Option<[f32; 2]>,
    /// Frames drawn before the screenshot.
    pub screenshot_frame: u32,
    /// Further steps (`click:X,Y`, `rclick:X,Y`, `move:X,Y`, `down:X,Y`,
    /// `up`, `rdown:X,Y`, `rup`, `type:TEXT`, `key:NAME`, `wheel:LINES`, `wait:N`, `hold:K`,
    /// `release:K`).
    pub steps: Vec<String>,
    /// Open this submarine in the submarine view instead of the menu.
    pub sub: Option<PathBuf>,
    /// Submarine view: initial camera (x, y, zoom).
    pub camera: Option<[f32; 3]>,
    /// Submarine view: the level generation entry (biome) to show instead
    /// of a random one (ADR 0017).
    pub biome: Option<String>,
    /// Developer mode: debug keys that the original does not have (Q
    /// detaches the camera and cycles control).
    pub dev: bool,
    /// Submarine view: power up every reactor at start (`reactor.md` §13).
    pub reactor_on: bool,
    /// Submarine view: the initial supplies' rules; `None` = no supplies
    /// (`initial-supplies.md` §16 decision 1).
    pub supplies: Option<SuppliesRules>,
    /// Submarine view: seed of the synced stream before the supplies.
    pub supplies_seed: Option<i32>,
    /// Submarine view: seed of the unsynced stream (`None` = the clock).
    pub seed: Option<u32>,
    /// Submarine view: generate an outpost and dock the sub to it.
    pub outpost: Option<crate::outposts::OutpostOptions>,
    /// Submarine view: generate a level around the sub (`play --level`).
    pub level: Option<abyssal_world::round::TestLevel>,
    /// Submarine view: start this scripted event (`events.md` §11.2).
    pub event: Option<String>,
    /// Load this single-player save at once (ADR 0021 §8).
    pub save: Option<PathBuf>,
    /// `--skip-intro` / `-skipintro`: no intro videos
    /// (`video-playback.md` §7.5).
    pub skip_intro: bool,
    /// Join this server at once.
    pub join: Option<String>,
    /// `--video-panel` / `--dlc-ending-test`: a video test screen instead
    /// of the main menu.
    pub video_test: Option<VideoTest>,
}

/// `play --sub`'s request before the content is loaded.
#[derive(Debug, Clone)]
struct TestRequest {
    sub: PathBuf,
    reactor_on: bool,
    supplies: Option<SuppliesRules>,
    supplies_seed: Option<i32>,
    seed: Option<u32>,
    outpost: Option<crate::outposts::OutpostOptions>,
    level: Option<abyssal_world::round::TestLevel>,
}

impl TestRequest {
    /// The test round's setup (ADR 0021 §8); `None` (and the process
    /// exits with the error) when the sub is not found.
    fn into_setup(
        self,
        content: &Content,
        settings: &Settings,
        proxy: &EventLoopProxy<UserEvent>,
    ) -> Option<abyssal_world::round::TestSetup> {
        let Some(path) = crate::view::viewer::find_sub(&content.install_root, &self.sub) else {
            let e = format!("submarine not found: {}", self.sub.display());
            let _ = proxy.send_event(UserEvent::Exit(Some(e)));
            return None;
        };
        // The clock seeds the unsynced stream like the original; logged at
        // WARN (the default level) so bug reports can name it (`play --seed
        // <n>` reproduces the run).
        let seed = self.seed.unwrap_or_else(abyssal_world::flow::clock_seed);
        tracing::warn!("unsynced seed {seed} (reproduce with --seed)");
        Some(abyssal_world::round::TestSetup {
            sub: path,
            reactor_on: self.reactor_on,
            supplies: self.supplies.map(|r| match r {
                SuppliesRules::Test => abyssal_world::round::SuppliesRules::Test,
                SuppliesRules::Campaign => abyssal_world::round::SuppliesRules::Campaign,
            }),
            supplies_seed: self.supplies_seed,
            start_item_set: settings.campaign.start_item_set.clone(),
            unsynced_seed: seed,
            outpost: self.outpost,
            level: self.level,
        })
    }
}

/// Which rules `play --sub` places the initial supplies with
/// (`initial-supplies.md` §1.2, §16).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, clap::ValueEnum)]
pub enum SuppliesRules {
    /// The sub editor's test mode: non-campaign filters, default set.
    #[default]
    Test,
    /// Campaign filters and the campaign setting's start item set.
    Campaign,
}

/// Sends one scripted click: move, press, release in separate updates.
fn scripted_click(tx: &Sender<InputEvent>, point: [f32; 2]) {
    scripted_button(tx, point, MouseButton::Left);
}

fn scripted_button(tx: &Sender<InputEvent>, point: [f32; 2], button: MouseButton) {
    let _ = tx.send(InputEvent::PointerMoved(point));
    let _ = tx.send(InputEvent::Barrier);
    let _ = tx.send(InputEvent::Button {
        button,
        pressed: true,
    });
    let _ = tx.send(InputEvent::Barrier);
    let _ = tx.send(InputEvent::Button {
        button,
        pressed: false,
    });
    let _ = tx.send(InputEvent::Barrier);
}

fn parse_point(text: &str) -> Option<[f32; 2]> {
    let mut it = text.split(',').filter_map(|v| v.trim().parse::<f32>().ok());
    Some([it.next()?, it.next()?])
}

/// Sends one scripted step (see [`TestInput::steps`]).
fn scripted_step(tx: &Sender<InputEvent>, step: &str) {
    use abyssal_ui::Key as K;
    if let Some(point) = step.strip_prefix("click:").and_then(parse_point) {
        scripted_click(tx, point);
    } else if let Some(point) = step.strip_prefix("rclick:").and_then(parse_point) {
        scripted_button(tx, point, MouseButton::Right);
    } else if let Some(point) = step.strip_prefix("rdown:").and_then(parse_point) {
        // The right button held down (aiming) until `rup`.
        let _ = tx.send(InputEvent::PointerMoved(point));
        let _ = tx.send(InputEvent::Barrier);
        let _ = tx.send(InputEvent::Button {
            button: MouseButton::Right,
            pressed: true,
        });
        let _ = tx.send(InputEvent::Barrier);
    } else if step == "rup" {
        let _ = tx.send(InputEvent::Button {
            button: MouseButton::Right,
            pressed: false,
        });
        let _ = tx.send(InputEvent::Barrier);
    } else if let Some(point) = step.strip_prefix("move:").and_then(parse_point) {
        let _ = tx.send(InputEvent::PointerMoved(point));
        let _ = tx.send(InputEvent::Barrier);
    } else if let Some(point) = step.strip_prefix("down:").and_then(parse_point) {
        let _ = tx.send(InputEvent::PointerMoved(point));
        let _ = tx.send(InputEvent::Barrier);
        let _ = tx.send(InputEvent::Button {
            button: MouseButton::Left,
            pressed: true,
        });
        let _ = tx.send(InputEvent::Barrier);
    } else if step == "up" {
        let _ = tx.send(InputEvent::Button {
            button: MouseButton::Left,
            pressed: false,
        });
        let _ = tx.send(InputEvent::Barrier);
    } else if let Some(n) = step.strip_prefix("wait:") {
        // N empty GUI updates (animations, page switches).
        for _ in 0..n.trim().parse::<u32>().unwrap_or(0) {
            let _ = tx.send(InputEvent::Barrier);
        }
    } else if let Some(text) = step.strip_prefix("type:") {
        let _ = tx.send(InputEvent::Text(text.to_owned()));
        let _ = tx.send(InputEvent::Barrier);
    } else if let Some((name, pressed)) = step
        .strip_prefix("hold:")
        .map(|n| (n, true))
        .or_else(|| step.strip_prefix("release:").map(|n| (n, false)))
    {
        // A letter key held down (or let go) until the next such step.
        let _ = tx.send(InputEvent::Key {
            key: K::Character(name.to_owned()),
            pressed,
            repeat: false,
            code: Some(name.to_ascii_uppercase()),
        });
        let _ = tx.send(InputEvent::Barrier);
    } else if let Some(lines) = step.strip_prefix("wheel:") {
        match lines.trim().parse::<f32>() {
            Ok(v) => {
                let _ = tx.send(InputEvent::Wheel(v));
                let _ = tx.send(InputEvent::Barrier);
            }
            Err(_) => tracing::warn!("bad wheel step {step:?}"),
        }
    } else if let Some(name) = step.strip_prefix("key:") {
        let (ctrl, name) = match name.strip_prefix("ctrl+") {
            Some(rest) => (true, rest),
            None => (false, name),
        };
        let key = match name {
            "enter" => K::Enter,
            "escape" => K::Escape,
            "backspace" => K::Backspace,
            "delete" => K::Delete,
            "left" => K::Left,
            "right" => K::Right,
            "up" => K::Up,
            "down" => K::Down,
            other => K::Character(other.to_owned()),
        };
        let mods = |ctrl| {
            InputEvent::Modifiers(Modifiers {
                ctrl,
                ..Modifiers::default()
            })
        };
        if ctrl {
            let _ = tx.send(mods(true));
        }
        // Single letters and function keys (`f5`) carry their key-table
        // name, like real key presses.
        let function_key = name.len() > 1
            && name.starts_with(['f', 'F'])
            && name[1..].parse::<u8>().is_ok_and(|n| (1..=24).contains(&n));
        // Tab carries its key-table name too (the `InfoTab` binding).
        let named = (name == "tab").then_some("Tab");
        let code = ((name.len() == 1 && name.chars().all(|c| c.is_ascii_alphabetic()))
            || function_key)
            .then(|| name.to_ascii_uppercase())
            .or_else(|| named.map(str::to_owned));
        let _ = tx.send(InputEvent::Key {
            key: key.clone(),
            pressed: true,
            repeat: false,
            code: code.clone(),
        });
        let _ = tx.send(InputEvent::Barrier);
        let _ = tx.send(InputEvent::Key {
            key,
            pressed: false,
            repeat: false,
            code,
        });
        if ctrl {
            let _ = tx.send(mods(false));
        }
        let _ = tx.send(InputEvent::Barrier);
    } else {
        tracing::warn!("unknown test step {step:?}");
    }
}

/// Runs the game window until it is closed.
pub fn run(
    settings_path: &Path,
    game_dir: Option<&Path>,
    screenshot: Option<PathBuf>,
    script: TestInput,
    console_log: Option<abyssal_core::logging::ConsoleLog>,
) -> anyhow::Result<()> {
    let settings = Settings::load(settings_path).settings;
    let install_dir = game_dir
        .map(Path::to_path_buf)
        .or_else(|| settings.game.install_dir.clone());
    let install = GameInstall::discover(install_dir.as_deref())?;
    let event_loop = EventLoop::<UserEvent>::with_user_event().build()?;
    let mut app = App {
        proxy: event_loop.create_proxy(),
        settings,
        install: Some(install),
        console_log,
        screenshot,
        script,
        settings_path: settings_path.to_path_buf(),
        running: None,
        error: None,
    };
    event_loop.run_app(&mut app)?;
    if let Some(running) = app.running.take() {
        running.join();
    }
    match app.error {
        Some(e) => Err(anyhow::anyhow!(e)),
        None => Ok(()),
    }
}

pub(crate) fn load_content(install: &GameInstall, settings: &Settings) -> anyhow::Result<Content> {
    load_content_with(install, settings, None)
}

/// [`load_content`] with progress reports for the loading screen
/// (`loading-screen.md` §3.1).
pub(crate) fn load_content_with(
    install: &GameInstall,
    settings: &Settings,
    reporter: Option<&mut loading::Reporter>,
) -> anyhow::Result<Content> {
    load_content_of(install, scan_mods(install, settings)?, reporter)
}

/// Loads the enabled packages of `mods`.
pub(crate) fn load_content_of(
    install: &GameInstall,
    mut mods: ModsState,
    mut reporter: Option<&mut loading::Reporter>,
) -> anyhow::Result<Content> {
    let packages = &mods.packages.clone();
    let enabled = mods.enabled.clone();
    let order: Vec<usize> = enabled.in_priority_order().collect();
    let selected: Vec<ContentPackage> = order.iter().map(|&i| packages[i].clone()).collect();
    let resolver = CaseInsensitiveResolver::new();
    if let Some(r) = reporter.as_deref_mut() {
        r.set_packages(&selected.iter().map(|p| p.files.len()).collect::<Vec<_>>());
    }
    let reporter = reporter.map(|r| &*r);
    let milestone = |state: f32| {
        if let Some(r) = reporter {
            r.set_state(state);
        }
    };
    let loaded = abyssal_content::load_package_files_with_progress(
        &selected,
        packages,
        &install.root,
        &resolver,
        &|j| {
            if let Some(r) = reporter {
                r.file_loaded(j);
            }
        },
    );
    for report in &loaded {
        if let Some(&index) = order.get(report.package) {
            mods.fatal[index] = abyssal_content::fatal_load_errors(&packages[index], report);
        }
    }

    let mut style_docs: Vec<(usize, &ContentPackage, &Document)> = Vec::new();
    let mut text_docs = Vec::new();
    let mut container_tags = Vec::new();
    let mut tutorial_docs: Vec<(&ContentPackage, &Document)> = Vec::new();
    let mut jobs = Vec::new();
    let mut item_files = Vec::new();
    let mut human: Option<(&ContentPackage, &Document)> = None;
    let mut sound_docs: Vec<(usize, &ContentPackage, &Document)> = Vec::new();
    let mut slideshow_docs: Vec<(&ContentPackage, &Document)> = Vec::new();
    for report in &loaded {
        let owner = &selected[report.package];
        for (entry, result) in &report.files {
            let Ok(file) = result else { continue };
            let Some(doc) = &file.document else { continue };
            if entry.kind.eq_ignore_ascii_case("uistyle") {
                style_docs.push((report.package, owner, doc));
            } else if entry.kind.eq_ignore_ascii_case("text") {
                text_docs.push(&doc.root);
            } else if entry.kind.eq_ignore_ascii_case("containertag") {
                abyssal_content::container_tags::parse_container_tags(
                    &doc.root,
                    &mut container_tags,
                );
            } else if entry.kind.eq_ignore_ascii_case("tutorials") {
                tutorial_docs.push((owner, doc));
            } else if entry.kind.eq_ignore_ascii_case("jobs") {
                jobs.extend(abyssal_content::crew::parse_jobs(&doc.root));
            } else if entry.kind.eq_ignore_ascii_case("startitems") {
                // Read like a generic prefab file (`initial-supplies.md`
                // §5.1); `<Clear>` is applied after every file is read.
                let file = abyssal_content::crew::read_start_item_file(&doc.root);
                for e in &file.errors {
                    tracing::error!("{}: {e}", owner.name);
                }
                item_files.push((report.package, file));
            } else if entry.kind.eq_ignore_ascii_case("sounds") {
                sound_docs.push((report.package, owner, doc));
            } else if entry.kind.eq_ignore_ascii_case("slideshows") {
                slideshow_docs.push((owner, doc));
            } else if entry.kind.eq_ignore_ascii_case("character") {
                let root = doc.root.child("Character").unwrap_or(&doc.root);
                if root
                    .attr("speciesname")
                    .is_some_and(|s| s.eq_ignore_ascii_case("human"))
                {
                    human = Some((owner, doc));
                }
            }
        }
    }

    // Thirteen languages of long texts.
    let text_files: Vec<PackedTexts> = {
        use rayon::prelude::*;
        text_docs
            .into_par_iter()
            .map(|root| PackedTexts::new(TextFile::from_element(root)))
            .collect()
    };
    let item_sets = abyssal_content::crew::merge_start_item_files(&item_files);

    let root = install.root.clone();
    let resolve_for = |owner: &ContentPackage| {
        let root = root.clone();
        let owner = owner.clone();
        let installed = packages.clone();
        let resolver = &resolver;
        move |raw: &str| -> Option<PathBuf> {
            let wanted = ContentPath::new(raw)
                .resolve(&owner, &root, &installed)
                .ok()?;
            resolver.resolve(&wanted).map(|r| r.path)
        }
    };
    let resolvers: Vec<_> = style_docs
        .iter()
        .map(|(_, owner, _)| resolve_for(owner))
        .collect();
    let files: Vec<StyleFile<'_>> = style_docs
        .iter()
        .zip(&resolvers)
        .map(|((priority, _, doc), resolve)| StyleFile {
            root: &doc.root,
            priority: *priority,
            resolve,
        })
        .collect();
    let fonts = Arc::new(abyssal_font::collect_fonts(&files));
    let sources: Vec<StyleSource<'_>> = style_docs
        .iter()
        .zip(&resolvers)
        .map(|((priority, _, doc), resolve)| StyleSource {
            root: &doc.root,
            priority: *priority,
            resolve,
        })
        .collect();
    let styles = StyleRegistry::build(&sources);
    tracing::info!("{} UI styles", styles.len());
    let texts = Arc::new(abyssal_l10n::TextLibrary::new(text_files));
    // Fonts and texts are drawable from here on (§2.2 step 4).
    if let Some(r) = reporter {
        r.early(&fonts, &texts);
    }

    let mut slideshows = Vec::new();
    for (owner, doc) in &slideshow_docs {
        let mut errors = Vec::new();
        let resolve = resolve_for(owner);
        let cx = abyssal_content::prefabs::sprite::TextureContext {
            folder: "",
            resolve: &resolve,
        };
        abyssal_content::slideshows::read(&doc.root, cx, &mut slideshows, &mut errors);
        for e in errors {
            tracing::error!("{}: slideshow: {e}", owner.name);
        }
    }
    // Highest priority first, as the packages are ordered.
    let resolve_sound = |index: usize, file: &str| {
        sound_docs
            .iter()
            .find(|(i, _, _)| *i == index)
            .and_then(|(_, owner, _)| resolve_for(owner)(file))
    };
    let sounds = load_sounds(&sound_docs, &resolve_sound);

    let tutorial_files = tutorial_docs
        .iter()
        .filter_map(|(owner, doc)| {
            let resolve = resolve_for(owner);
            abyssal_ui::screens::tutorials::parse_file(&doc.root, &resolve)
                .map_err(|e| tracing::error!("{}: {e}", owner.name))
                .ok()
        })
        .collect();
    let tutorials = abyssal_ui::screens::tutorials::combine(tutorial_files);
    // The credits file has a fixed path in the install (main-menu.md §5.7).
    let credits = resolver
        .resolve(&install.root.join("Content/Texts/Credits.xml"))
        .and_then(|r| std::fs::read(r.path).ok())
        .and_then(|bytes| Document::parse_bytes(&bytes).ok())
        .map(|doc| doc.root);

    // Host Server data: files at fixed paths in the install, read-only
    // (`host-server-menu.md` §2.1, §5.4, §6.2).
    let read_install = |rel: &str| {
        resolver
            .resolve(&install.root.join(rel))
            .and_then(|r| std::fs::read(r.path).ok())
    };
    let hints = read_install("hintmanager.xml")
        .and_then(|bytes| Document::parse_bytes(&bytes).ok())
        .map(|doc| abyssal_content::hints::HintFile::parse(&doc.root))
        .unwrap_or_default();
    let settings_root = read_install("serversettings.xml")
        .and_then(|bytes| Document::parse_bytes(&bytes).ok())
        .map(|doc| doc.root);
    let languages = read_install("Data/languageoptions.xml")
        .and_then(|bytes| Document::parse_bytes(&bytes).ok())
        .map(|doc| parse_server_languages(&doc.root))
        .unwrap_or_default();
    let forbidden = match read_install("Data/forbiddenwordlist.txt") {
        Some(bytes) => ForbiddenWords::parse(&String::from_utf8_lossy(&bytes)),
        None => {
            tracing::error!("cannot read Data/forbiddenwordlist.txt");
            ForbiddenWords::default()
        }
    };
    let host = HostData {
        defaults: HostDefaults::parse(settings_root.as_ref()),
        languages,
        ui_language: String::new(),
        forbidden: Arc::new(forbidden),
    };
    // Core package first, then the regular packages in list order.
    let vanilla_version = packages[enabled.core].game_version;
    let mut server_executables = Vec::new();
    for &i in std::iter::once(&enabled.core).chain(&enabled.regular) {
        let package = &packages[i];
        for entry in &package.files {
            if !entry.kind.eq_ignore_ascii_case("serverexecutable") {
                continue;
            }
            let Some(path) = entry
                .path
                .resolve(package, &install.root, packages)
                .ok()
                .and_then(|p| resolver.resolve(&p).map(|r| r.path))
            else {
                tracing::warn!("{}: server executable not found", package.name);
                continue;
            };
            let outdated = match (package.game_version, vanilla_version) {
                (Some(own), Some(vanilla)) if own < vanilla => {
                    Some((own.to_string(), vanilla.to_string()))
                }
                _ => None,
            };
            server_executables.push(ServerExecutable {
                package: package.name.clone(),
                path,
                outdated,
            });
        }
    }

    let package_info = std::iter::once(&enabled.core)
        .chain(&enabled.regular)
        .map(|&i| {
            let p = &packages[i];
            PackageInfo {
                name: p.name.clone(),
                alt_names: p.alt_names.clone(),
                synced: p.has_synced_content(),
                fresh: p.requires_fresh_save,
            }
        })
        .collect();
    // The default folder, then the legacy `Data/Saves` of the install
    // (`savepath` is not imported yet).
    let mut save_folders: Vec<PathBuf> = OriginalUserData::locate()
        .map(|u| u.root)
        .into_iter()
        .collect();
    if let Some(legacy) = resolver.resolve(&install.root.join("Data/Saves")) {
        save_folders.push(legacy.path);
    }

    // New Game data (`campaign-setup.md` §2.1, §2.2.2, §6).
    let names = human.and_then(|(owner, doc)| {
        let root = doc.root.child("Character").unwrap_or(&doc.root);
        let resolve = resolve_for(owner);
        abyssal_content::crew::names_path(root)
            .and_then(|p| resolve(&p))
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|bytes| Document::parse_bytes(&bytes).ok())
            .map(|doc| Arc::new(abyssal_content::crew::NamesFile::parse(&doc.root)))
    });
    let mut presets = read_install("Data/campaignsettings.xml")
        .and_then(|bytes| Document::parse_bytes(&bytes).ok())
        .map(|doc| abyssal_config::campaign::CampaignPresets::parse(&doc.root))
        .unwrap_or_else(|| {
            tracing::error!("cannot read Data/campaignsettings.xml");
            abyssal_config::campaign::CampaignPresets::parse(&abyssal_xml::Element::default())
        });
    let mut sub_files: Vec<(PathBuf, usize)> = Vec::new();
    for &i in std::iter::once(&enabled.core).chain(&enabled.regular) {
        let package = &packages[i];
        for entry in &package.files {
            if !SUB_TYPES.iter().any(|t| entry.kind.eq_ignore_ascii_case(t)) {
                continue;
            }
            if let Some(path) = entry
                .path
                .resolve(package, &install.root, packages)
                .ok()
                .and_then(|p| resolver.resolve(&p).map(|r| r.path))
                && !sub_files.iter().any(|(p, _)| *p == path)
            {
                sub_files.push((path, i));
            }
        }
    }
    let downloaded = install.root.join("Submarines").join("Downloaded");
    let subs: Vec<SubEntry> = {
        use rayon::prelude::*;
        sub_files
            .par_iter()
            .filter_map(|(path, owner)| {
                let mut info = abyssal_formats::sub_info::SubInfo::read(path)?;
                let package = &packages[*owner];
                let origin = match package.origin {
                    abyssal_content::PackageOrigin::Vanilla => SubOrigin::Vanilla,
                    abyssal_content::PackageOrigin::Dlc => {
                        SubOrigin::Dlc(package.name.clone(), package.accent_color.clone())
                    }
                    abyssal_content::PackageOrigin::Local => SubOrigin::Local(package.name.clone()),
                    abyssal_content::PackageOrigin::Workshop
                    | abyssal_content::PackageOrigin::Downloaded => {
                        SubOrigin::Workshop(package.name.clone())
                    }
                };
                let preview = if info.campaign_listable() {
                    info.preview_png.as_deref().and_then(cache_preview)
                } else {
                    None
                };
                // The PNG bytes live in the cache file now.
                info.preview_png = None;
                Some(SubEntry {
                    vanilla: package.origin == abyssal_content::PackageOrigin::Vanilla,
                    downloaded: path.parent() == Some(downloaded.as_path()),
                    origin,
                    info,
                    preview,
                })
            })
            .collect()
    };
    tracing::info!("{} submarines", subs.len());
    // The original's plugin of Home & Harbor switches radiation off.
    presets.no_radiation = { enabled.regular.iter().chain([&enabled.core]) }.any(|&i| {
        let mut files = packages[i].files.iter();
        files.any(|f| f.kind.eq_ignore_ascii_case("OutpostResources"))
    });
    let mut new_game = NewGameData {
        subs,
        packages: Vec::new(),
        settings: abyssal_config::campaign::CampaignSettings::default(),
        presets: Arc::new(presets),
        item_sets,
        jobs,
        names,
        art: None,
        save_folder: PathBuf::new(),
    };

    let prefabs = Arc::new(abyssal_content::prefabs::build_from_reports(
        &selected,
        &loaded,
        packages,
        &install.root,
        &resolver,
    ));
    for (package, error) in &prefabs.errors {
        tracing::warn!("{}: {error}", selected[*package].name);
    }
    tracing::info!(
        "{} structure and {} item prefabs",
        prefabs.structures.len(),
        prefabs.items.len()
    );
    milestone(75.0);
    let particles = abyssal_content::prefabs::particles::build_from_reports(
        &selected,
        &loaded,
        packages,
        &install.root,
        &resolver,
    );
    for (package, error) in &particles.errors {
        tracing::warn!("{}: {error}", selected[*package].name);
    }
    tracing::info!("{} particle prefabs", particles.prefabs.len());
    milestone(80.0);
    let characters = Arc::new(abyssal_content::characters::build_from_reports(
        &selected,
        &loaded,
        packages,
        &install.root,
        &resolver,
    ));
    for (package, error) in &characters.errors {
        tracing::warn!("{}: {error}", selected[*package].name);
    }
    tracing::info!("{} character prefabs", characters.species.len());
    // The New Game crew page's heads and textures (`campaign-setup.md`
    // §6.3.1, §6.6).
    new_game.art = human.and_then(|(owner, _)| {
        let prefab = characters.get("human")?;
        let ragdoll = characters.scaled_ragdoll("human")?;
        let looks = abyssal_content::characters::appearance::RagdollAppearance::read(
            &prefab.element,
            &ragdoll,
            None,
        );
        let head = ragdoll
            .limbs
            .iter()
            .position(|l| l.limb_type == abyssal_content::characters::LimbType::Head)
            .and_then(|k| looks.limbs.get(k));
        let resolve = resolve_for(owner);
        abyssal_ui::screens::new_game::CrewArt::new(
            &prefab.element,
            head.and_then(|h| h.sprite.as_ref()),
            head.and_then(|h| h.tint_mask.as_deref()),
            &resolve,
        )
        .map(Arc::new)
    });
    let crew = abyssal_content::jobs::build_from_reports(
        &selected,
        &loaded,
        packages,
        &install.root,
        &resolver,
        &characters,
    );
    for (package, error) in &crew.errors {
        tracing::warn!("{}: {error}", selected[*package].name);
    }
    tracing::info!(
        "{} job prefabs, {} personality traits",
        crew.jobs.jobs.len(),
        crew.traits.traits.len()
    );
    milestone(85.0);

    let levels = abyssal_content::levels::build_from_reports(
        &selected,
        &loaded,
        packages,
        &install.root,
        &resolver,
    );
    for (package, error) in &levels.errors {
        tracing::warn!("{}: {error}", selected[*package].name);
    }
    tracing::info!("{} level generation entries", levels.entries.len());
    milestone(90.0);

    // Factions for the campaign's Reputation tab (`tab-menu.md` §12).
    let factions = abyssal_content::factions::build_from_reports(&loaded);
    for (package, error) in &factions.errors {
        tracing::warn!("{}: {error}", selected[*package].name);
    }
    let talents = Arc::clone(&crew.talents);
    for (package, error) in &talents.errors {
        tracing::warn!("{}: {error}", selected[*package].name);
    }
    tracing::info!(
        "{} factions, {} talents, {} talent trees",
        factions.factions.len(),
        talents.talents.len(),
        talents.trees.len()
    );

    let level_objects = abyssal_content::level_objects::LevelObjectPrefabs::build_from_reports(
        &selected,
        &loaded,
        packages,
        &install.root,
        &resolver,
    );
    for (package, error) in &level_objects.errors {
        tracing::warn!("{}: {error}", selected[*package].name);
    }
    let background_creatures =
        abyssal_content::background_creatures::BackgroundCreatures::build_from_reports(
            &selected,
            &loaded,
            packages,
            &install.root,
            &resolver,
        );
    for (package, error) in &background_creatures.errors {
        tracing::warn!("{}: {error}", selected[*package].name);
    }
    let missions = abyssal_content::missions::build_from_reports(
        &selected,
        &loaded,
        packages,
        &install.root,
        &resolver,
    );
    for (package, error) in &missions.errors {
        tracing::warn!("{}: {error}", selected[*package].name);
    }
    tracing::info!("{} mission prefabs", missions.prefabs.len());
    let mut home_harbor = abyssal_content::home_harbor::HomeHarbor::from_reports(&loaded);
    let folders: Vec<&Path> = selected.iter().map(|p| p.dir.as_path()).collect();
    home_harbor.find_icons(&folders);
    for (package, error) in &home_harbor.errors {
        tracing::warn!("{}: {error}", selected[*package].name);
    }
    let map = abyssal_world::map::MapContent::from_reports(&loaded)
        .with_missions(missions)
        .with_home_harbor(home_harbor, &prefabs.items);
    for e in &map.errors {
        tracing::warn!("campaign map content: {e}");
    }
    let campaign_map = abyssal_content::campaign_map::build_from_reports(
        &selected,
        &loaded,
        packages,
        &install.root,
        &resolver,
    );
    let outposts = abyssal_content::outposts::build_from_reports(&loaded);
    for (package, error) in &outposts.errors {
        tracing::warn!("{}: {error}", selected[*package].name);
    }
    tracing::info!(
        "{} outpost modules, {} outpost parameter sets",
        outposts.modules.len(),
        outposts.params.len()
    );

    let events = abyssal_content::events::build_from_reports(&selected, &loaded);
    for (package, error) in &events.errors {
        tracing::warn!("{}: {error}", selected[*package].name);
    }
    tracing::info!(
        "{} event prefabs, {} event sets",
        events.all_prefabs().len(),
        events.sets.len()
    );

    milestone(95.0);
    let hashed: Vec<(&ContentPackage, abyssal_content::Md5Hash)> = loaded
        .iter()
        .filter_map(|r| Some((selected.get(r.package)?, r.hash)))
        .collect();
    let net_packages = abyssal_net::mods::describe(&hashed);
    let licences = { selected.iter() }
        .filter(|p| p.check_ownership)
        .filter_map(|p| p.steam_app_id)
        .collect();
    let net_mods = abyssal_net::mods::offered(&hashed);
    let hashes = { loaded.iter() }
        .filter_map(|r| Some((*order.get(r.package)?, r.hash)))
        .collect();
    // The parsed files have served. Letting go of them takes a third of a
    // second, which nobody has to wait for.
    rayon::spawn(move || {
        drop(loaded);
        crate::memory::hand_back();
    });
    Ok(Content {
        install_root: install.root.clone(),
        game_version: abyssal_core::GameVersion::to_play_as(vanilla_version),
        fonts,
        styles: Arc::new(styles),
        texts,
        container_tags,
        tutorials,
        credits,
        host,
        server_executables,
        packages: package_info,
        save_folders,
        new_game,
        install: install.clone(),
        mods,
        sounds,
        shared: flow::SharedPrefabs {
            prefabs: Arc::clone(&prefabs),
            characters: Arc::clone(&characters),
        },
        prefabs,
        particles,
        characters,
        map: Arc::new(map.with_skills(crew.skill_settings.clone())),
        campaign_map: Arc::new(campaign_map),
        slideshows,
        hints,
        factions: Arc::new(factions),
        level_objects: Arc::new(level_objects),
        background_creatures: Arc::new(background_creatures),
        crew: Arc::new(crew),
        levels: Arc::new(levels),
        talents,
        outposts: Arc::new(outposts),
        events: Arc::new(events),
        net_packages,
        licences,
        net_mods,
        hashes,
        for_session: false,
    })
}

/// Events sent to the main thread by the other threads.
#[derive(Debug)]
pub enum UserEvent {
    /// Close the window; with an error message if a thread failed.
    Exit(Option<String>),
    /// Settings were applied: change the window mode and frame pacing.
    ApplyGraphics(Box<abyssal_config::GraphicsSettings>),
}

/// The window and the threads working for it.
/// The GUI update rate shared by every client loop (menu, loading
/// screens, game view): the loops read it each update, so a vsync or frame
/// limit change from the settings applies at once (`settings.md` §7.3).
///
/// Without vsync and without a frame limit the game view does not wait at
/// all ([`Self::game_tick`]); menus and loading screens keep to the display.
#[derive(Debug, Clone)]
pub struct GuiRate {
    hz: Arc<std::sync::atomic::AtomicU32>,
    unlimited: Arc<std::sync::atomic::AtomicBool>,
}

impl GuiRate {
    /// A rate of `hz` updates per second (at least 1).
    pub fn new(hz: u32) -> Self {
        Self {
            hz: Arc::new(std::sync::atomic::AtomicU32::new(hz.max(1))),
            unlimited: Arc::default(),
        }
    }

    /// Changes the rate.
    pub fn set(&self, hz: u32) {
        self.hz
            .store(hz.max(1), std::sync::atomic::Ordering::Relaxed);
    }

    /// Updates per second.
    pub fn hz(&self) -> u32 {
        self.hz.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The time between two updates.
    pub fn tick(&self) -> std::time::Duration {
        std::time::Duration::from_secs_f64(1.0 / f64::from(self.hz()))
    }

    /// The game view runs as fast as it can.
    pub fn set_unlimited(&self, on: bool) {
        self.unlimited
            .store(on, std::sync::atomic::Ordering::Relaxed);
    }

    /// Does the game view run as fast as the renderer takes its frames?
    pub fn is_unlimited(&self) -> bool {
        self.unlimited.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// The time between two updates of the game view.
    pub fn game_tick(&self) -> std::time::Duration {
        if self.is_unlimited() {
            std::time::Duration::ZERO
        } else {
            self.tick()
        }
    }

    /// The rate for the given pacing settings: the display's refresh rate
    /// with vsync or without a frame limit, else the frame limit.
    pub fn for_settings(vsync: bool, frame_limit: u32, refresh: u32) -> u32 {
        if !vsync && frame_limit > 0 {
            frame_limit
        } else {
            refresh
        }
    }
}

struct Running {
    window: Arc<Window>,
    /// The shared GUI rate and the display refresh rate it falls back to.
    rate: GuiRate,
    refresh: u32,
    input: Sender<InputEvent>,
    render: Sender<render::RenderMsg>,
    threads: Vec<std::thread::JoinHandle<()>>,
    /// Set before joining: the loading screen, which may leave the input
    /// channel unread (scripted runs), stops on it.
    closing: Arc<std::sync::atomic::AtomicBool>,
}

impl Running {
    /// Stops the threads (dropping their channels) and waits for them.
    fn join(self) {
        let Self {
            window,
            input,
            render,
            threads,
            closing,
            ..
        } = self;
        closing.store(true, std::sync::atomic::Ordering::Relaxed);
        drop((input, render));
        for thread in threads {
            if thread.join().is_err() {
                tracing::error!("a client thread panicked");
            }
        }
        drop(window);
    }
}

struct App {
    proxy: EventLoopProxy<UserEvent>,
    settings: Settings,
    /// Moved to the client thread when the window opens; content loads
    /// there behind the loading screen.
    install: Option<GameInstall>,
    /// The debug console's `tracing` feed, moved to the client thread.
    console_log: Option<abyssal_core::logging::ConsoleLog>,
    /// Save a frame to this PNG and quit.
    screenshot: Option<PathBuf>,
    /// Scripted input sent once the GUI is up.
    script: TestInput,
    /// Where settings are saved.
    settings_path: PathBuf,
    running: Option<Running>,
    error: Option<String>,
}

impl App {
    fn create(&mut self, event_loop: &ActiveEventLoop) -> anyhow::Result<()> {
        let g = &self.settings.graphics;
        // `display` picks the monitor; an index out of range means display 0
        // (docs/specs/settings.md §7.2).
        let monitors: Vec<_> = event_loop.available_monitors().collect();
        let monitor = usize::try_from(g.display)
            .ok()
            .and_then(|i| monitors.get(i).cloned())
            .or_else(|| monitors.first().cloned())
            .or_else(|| event_loop.primary_monitor());
        let desktop = monitor
            .as_ref()
            .map_or((1920, 1080), |m| (m.size().width, m.size().height));
        let (width, height) = g.window_size(desktop);
        let mut attributes = Window::default_attributes()
            // A scripted run stands still and closes by itself: its window
            // must not be taken for a game that hangs.
            .with_title(if self.screenshot.is_some() {
                "Abyssal [automatic test]"
            } else {
                "Abyssal"
            })
            .with_window_icon(abyssal_launcher::window_icon())
            .with_inner_size(winit::dpi::PhysicalSize::new(width, height));
        // An automatic size in windowed mode fills the screen like the
        // original's desktop-sized window.
        attributes = match fullscreen(g.display_mode, monitor.as_ref(), (width, height)) {
            None => attributes.with_maximized(g.auto_size()),
            some => attributes.with_fullscreen(some),
        };
        let system = system_info(&monitors, monitor.as_ref());
        let window = Arc::new(event_loop.create_window(abyssal_launcher::named(attributes))?);
        // The GUI draws the style's cursor sprites (`gui-layout.md` §6); the
        // submarine view draws them through the character HUD
        // (`character-hud.md` §14).
        window.set_cursor_visible(false);
        let size = window.inner_size();
        let size = (size.width, size.height);

        // The GUI updates as often as the display shows frames; with vsync off
        // the frame limit decides. The simulation keeps the original's 60 Hz.
        let refresh = window
            .current_monitor()
            .or(monitor)
            .and_then(|m| m.refresh_rate_millihertz())
            .map_or(60, |mhz| ((mhz + 500) / 1000).max(1));
        // A frame limit of 0 or less means unlimited (docs/specs/settings.md).
        let frame_limit = u32::try_from(g.frame_limit).unwrap_or(0);
        let rate = GuiRate::new(GuiRate::for_settings(g.vsync, frame_limit, refresh));
        rate.set_unlimited(!g.vsync && frame_limit == 0);
        tracing::info!("display {refresh} Hz, GUI updates at {} Hz", rate.hz());
        let shared_rate = rate.clone();

        let install = self
            .install
            .take()
            .ok_or_else(|| anyhow::anyhow!("window created twice"))?;
        let console_log = self.console_log.take();
        let (frames_in, frames_out) = frames::frames();
        let (input_tx, input_rx) = crossbeam_channel::unbounded();
        let input_rx = input_queue::InputQueue::new(input_rx);
        let (render_tx, render_rx) = crossbeam_channel::unbounded();
        let setup = render::RenderSetup {
            window: Arc::clone(&window),
            options: GpuOptions {
                preferred_gpu: g.gpu.clone(),
                vulkan_validation: self.settings.diagnostics.vulkan_validation,
            },
            vsync: g.vsync,
            frame_limit,
            frames_in_flight: g.frames_in_flight,
            screenshot: self.screenshot.clone(),
            screenshot_frame: self.script.screenshot_frame.max(1),
            compress_textures: g.compress_textures,
            mipmaps: g.mipmaps,
            quality: render::image_quality(g),
        };
        let proxy = self.proxy.clone();
        let render = std::thread::Builder::new()
            .name("render".into())
            .spawn(move || render::run(setup, frames_out, render_rx, proxy))?;
        let proxy = self.proxy.clone();
        let settings = self.settings.clone();
        let setup = client::ClientSetup {
            settings: settings.clone(),
            settings_path: self.settings_path.clone(),
            system,
            size,
            rate_hz: rate.clone(),
            sound: None,
        };
        // `play --sub`: the test mode's round (ADR 0021 §8, `StartTest`).
        let test = self.script.sub.clone().map(|sub| TestRequest {
            sub,
            reactor_on: self.script.reactor_on,
            supplies: self.script.supplies,
            supplies_seed: self.script.supplies_seed,
            seed: self.script.seed,
            outpost: self.script.outpost.clone(),
            level: self.script.level.clone(),
        });
        let view_options = flow::ViewOptions {
            camera: self.script.camera,
            biome: self.script.biome.clone(),
            dev: self.script.dev,
            event: self.script.event.clone(),
            unattended: self.screenshot.is_some()
                || !self.script.click.is_empty()
                || !self.script.steps.is_empty()
                || self.script.hover.is_some(),
            editor: false,
        };
        let test_requested = test.is_some();
        let video_test = self.script.video_test.clone();
        // `play --save`: the Load Game panel's command (ADR 0021 §8).
        let start_save = self.script.save.clone();
        let join = self.script.join.clone();
        // The startup loading screen (`loading-screen.md` §2.2, §13): the
        // menu waits for a key, `play --sub` does not; runs with a
        // screenshot or scripted input never wait or ask and time out.
        let unattended = self.screenshot.is_some()
            || !self.script.click.is_empty()
            || !self.script.steps.is_empty()
            || self.script.hover.is_some();
        let options = loading::StartupOptions {
            wait_for_key: !test_requested && self.script.video_test.is_none(),
            unattended,
            start_sound: !test_requested,
            hold_for_screenshot: self.screenshot.is_some()
                && std::env::var_os("ABYSSAL_LOADING_SCREENSHOT").is_some(),
            skip_intro: self.script.skip_intro,
            quick_start: test_requested || start_save.is_some() || self.script.video_test.is_some(),
            intro_screenshot: self.screenshot.is_some()
                && std::env::var_os("ABYSSAL_INTRO_SCREENSHOT").is_some(),
        };
        let mut frames_in = frames_in;
        let closing = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let client_closing = Arc::clone(&closing);
        let client = std::thread::Builder::new()
            .name("client".into())
            .spawn(move || {
                let started = loading::startup(
                    install,
                    settings,
                    setup.settings_path.clone(),
                    size,
                    rate.clone(),
                    &input_rx,
                    &mut frames_in,
                    options,
                    &client_closing,
                );
                match started {
                    Ok(Some(started)) => {
                        let test = test.and_then(|t| {
                            t.into_setup(&started.content, &started.settings, &proxy)
                        });
                        if test.is_none() && test_requested {
                            return;
                        }
                        let screens = flow::Screens {
                            content: started.content,
                            settings: started.settings,
                            settings_path: setup.settings_path,
                            system: setup.system,
                            size: started.size,
                            rate_hz: rate,
                            sound: started.sound,
                            steam: steam::Seat::default(),
                            backdrop: None,
                            summary: None,
                            console_feed: console::ConsoleFeed {
                                log: console_log,
                                ..Default::default()
                            },
                            input: input_rx,
                            frames: frames_in,
                            proxy,
                            view: view_options,
                        };
                        if let Some(video_test) = video_test {
                            video_test::run(screens, video_test, &client_closing);
                            return;
                        }
                        flow::run(
                            screens,
                            test,
                            start_save,
                            join,
                            started.screen,
                            client_closing,
                        );
                    }
                    Ok(None) => {
                        let _ = proxy.send_event(UserEvent::Exit(None));
                    }
                    Err(e) => {
                        let _ = proxy.send_event(UserEvent::Exit(Some(format!("{e:#}"))));
                    }
                }
            })?;
        // Scripted input: each click is a press and a release in separate
        // GUI updates (the client applies one input batch per update).
        for point in &self.script.click {
            scripted_click(&input_tx, *point);
        }
        for step in &self.script.steps {
            scripted_step(&input_tx, step);
        }
        if let Some(point) = self.script.hover {
            let _ = input_tx.send(InputEvent::PointerMoved(point));
        }
        self.running = Some(Running {
            window,
            rate: shared_rate,
            refresh,
            input: input_tx,
            render: render_tx,
            threads: vec![client, render],
            closing,
        });
        Ok(())
    }

    /// Applies display mode, size, display and pacing without a restart
    /// (`settings.md` §7.3, `settings-menu.md` §11.5).
    fn apply_graphics(
        &mut self,
        event_loop: &ActiveEventLoop,
        g: &abyssal_config::GraphicsSettings,
    ) {
        let Some(running) = &self.running else { return };
        let monitors: Vec<_> = event_loop.available_monitors().collect();
        let monitor = usize::try_from(g.display)
            .ok()
            .and_then(|i| monitors.get(i).cloned())
            .or_else(|| monitors.first().cloned());
        let desktop = monitor
            .as_ref()
            .map_or((1920, 1080), |m| (m.size().width, m.size().height));
        let size = g.window_size(desktop);
        match fullscreen(g.display_mode, monitor.as_ref(), size) {
            None => {
                running.window.set_fullscreen(None);
                if g.auto_size() {
                    running.window.set_maximized(true);
                } else {
                    let _ = running
                        .window
                        .request_inner_size(winit::dpi::PhysicalSize::new(size.0, size.1));
                }
            }
            some => running.window.set_fullscreen(some),
        }
        let frame_limit = u32::try_from(g.frame_limit).unwrap_or(0);
        let _ = running.render.send(render::RenderMsg::Pacing {
            vsync: g.vsync,
            frame_limit,
        });
        // The client loops pace themselves too (they would otherwise keep
        // the rate chosen at start, so turning vsync off seemed to do
        // nothing).
        let hz = GuiRate::for_settings(g.vsync, frame_limit, running.refresh);
        running.rate.set(hz);
        running.rate.set_unlimited(!g.vsync && frame_limit == 0);
        tracing::info!("GUI updates at {hz} Hz");
        let _ = running.render.send(render::RenderMsg::Textures {
            compress: g.compress_textures,
            mipmaps: g.mipmaps,
        });
        let quality = render::image_quality(g);
        let _ = running.render.send(render::RenderMsg::Quality(quality));
        self.settings.graphics = g.clone();
    }

    /// Forwards a window event to the thread that handles it.
    fn forward(&self, event: WindowEvent) {
        let Some(running) = &self.running else {
            return;
        };
        let scripted = !self.script.click.is_empty()
            || !self.script.steps.is_empty()
            || self.script.hover.is_some();
        let input = match event {
            // A scripted test ignores the real mouse, in the menus and in
            // the submarine view alike: a pointer resting over the window
            // would otherwise move the scripted cursor, and the wheel the
            // zoom.
            WindowEvent::CursorMoved { .. }
            | WindowEvent::CursorLeft { .. }
            | WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. }
                if scripted =>
            {
                return;
            }
            WindowEvent::Resized(size) => {
                let _ = running
                    .render
                    .send(render::RenderMsg::Resized(size.width, size.height));
                InputEvent::Resized(size.width, size.height)
            }
            WindowEvent::CursorMoved { position, .. } => {
                InputEvent::PointerMoved([position.x as f32, position.y as f32])
            }
            WindowEvent::CursorLeft { .. } => InputEvent::PointerLeft,
            WindowEvent::MouseInput { state, button, .. } => InputEvent::Button {
                button: match button {
                    winit::event::MouseButton::Left => MouseButton::Left,
                    winit::event::MouseButton::Right => MouseButton::Right,
                    winit::event::MouseButton::Middle => MouseButton::Middle,
                    winit::event::MouseButton::Back => MouseButton::Other(3),
                    winit::event::MouseButton::Forward => MouseButton::Other(4),
                    winit::event::MouseButton::Other(n) => MouseButton::Other(n),
                },
                pressed: state == ElementState::Pressed,
            },
            WindowEvent::MouseWheel { delta, .. } => InputEvent::Wheel(match delta {
                MouseScrollDelta::LineDelta(_, y) => y,
                // Roughly one line per 40 pixels of touchpad scrolling.
                MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
            }),
            WindowEvent::KeyboardInput { event, .. } => {
                if event.state == ElementState::Pressed
                    && let Some(text) = event
                        .text
                        .as_ref()
                        .filter(|t| !t.chars().any(char::is_control))
                {
                    let _ = running.input.send(InputEvent::Text(text.to_string()));
                }
                InputEvent::Key {
                    key: key(&event.logical_key),
                    pressed: event.state == ElementState::Pressed,
                    repeat: event.repeat,
                    code: key_table_name(&event.logical_key, event.physical_key),
                }
            }
            WindowEvent::Focused(focused) => InputEvent::Focused(focused),
            WindowEvent::DroppedFile(path) => InputEvent::FileDropped(path),
            WindowEvent::ModifiersChanged(m) => {
                let state = m.state();
                InputEvent::Modifiers(Modifiers {
                    ctrl: state.control_key(),
                    shift: state.shift_key(),
                    alt: state.alt_key(),
                })
            }
            _ => return,
        };
        let _ = running.input.send(input);
    }
}

/// The fullscreen mode for a display mode; `None` = windowed.
fn fullscreen(
    mode: DisplayMode,
    monitor: Option<&winit::monitor::MonitorHandle>,
    (width, height): (u32, u32),
) -> Option<Fullscreen> {
    match mode {
        DisplayMode::Windowed => None,
        DisplayMode::BorderlessWindowed => Some(Fullscreen::Borderless(monitor.cloned())),
        DisplayMode::Fullscreen => {
            // Exclusive mode with the closest video mode of that size.
            let video = monitor.and_then(|m| {
                m.video_modes()
                    .filter(|v| v.size().width == width && v.size().height == height)
                    .max_by_key(|v| (v.bit_depth(), v.refresh_rate_millihertz()))
            });
            match video {
                Some(v) => Some(Fullscreen::Exclusive(v)),
                None => {
                    tracing::warn!("no {width}×{height} video mode; using borderless fullscreen");
                    Some(Fullscreen::Borderless(monitor.cloned()))
                }
            }
        }
    }
}

/// Resolutions and monitor names for the settings menu
/// (`settings.md` §7.1–7.2).
fn system_info(
    monitors: &[winit::monitor::MonitorHandle],
    current: Option<&winit::monitor::MonitorHandle>,
) -> client::System {
    let mut resolutions: Vec<(u32, u32)> = current
        .map(|m| {
            m.video_modes()
                .filter(|v| v.bit_depth() >= 24)
                .map(|v| (v.size().width, v.size().height))
                .filter(|(w, h)| *w >= 1024 && *h >= 540)
                .collect()
        })
        .unwrap_or_default();
    resolutions.sort_unstable();
    resolutions.dedup();
    let displays = monitors
        .iter()
        .enumerate()
        .map(|(i, m)| m.name().unwrap_or_else(|| format!("Display {i}")))
        .collect();
    client::System {
        resolutions,
        displays,
    }
}

/// The original's name of a key (`key-bindings.md` §8): letters by the
/// character the layout produces, other keys by their physical position.
fn key_table_name(logical: &Key, physical: winit::keyboard::PhysicalKey) -> Option<String> {
    use winit::keyboard::{KeyCode as C, PhysicalKey};
    if let Key::Character(c) = logical {
        let mut chars = c.chars();
        if let (Some(ch), None) = (chars.next(), chars.next())
            && ch.is_ascii_alphabetic()
        {
            return Some(ch.to_ascii_uppercase().to_string());
        }
    }
    let PhysicalKey::Code(code) = physical else {
        return None;
    };
    let name = format!("{code:?}");
    if let Some(d) = name.strip_prefix("Digit") {
        return Some(format!("D{d}"));
    }
    if let Some(l) = name.strip_prefix("Key") {
        return Some(l.to_owned());
    }
    if let Some(n) = name.strip_prefix("Numpad")
        && n.len() == 1
    {
        return Some(format!("NumPad{n}"));
    }
    if name.starts_with('F') && name[1..].parse::<u8>().is_ok() {
        return Some(name);
    }
    let mapped = match code {
        C::ShiftLeft => "LeftShift",
        C::ShiftRight => "RightShift",
        C::ControlLeft => "LeftControl",
        C::ControlRight => "RightControl",
        C::AltLeft => "LeftAlt",
        C::AltRight => "RightAlt",
        C::SuperLeft => "LeftWindows",
        C::SuperRight => "RightWindows",
        C::Space => "Space",
        C::Tab => "Tab",
        C::Enter | C::NumpadEnter => "Enter",
        C::Backspace => "Back",
        C::Escape => "Escape",
        C::Delete => "Delete",
        C::Insert => "Insert",
        C::Home => "Home",
        C::End => "End",
        C::PageUp => "PageUp",
        C::PageDown => "PageDown",
        C::ArrowUp => "Up",
        C::ArrowDown => "Down",
        C::ArrowLeft => "Left",
        C::ArrowRight => "Right",
        C::CapsLock => "CapsLock",
        C::NumLock => "NumLock",
        C::ScrollLock => "Scroll",
        C::PrintScreen => "PrintScreen",
        C::Pause => "Pause",
        C::ContextMenu => "Apps",
        C::Minus => "OemMinus",
        C::Equal => "OemPlus",
        C::BracketLeft => "OemOpenBrackets",
        C::BracketRight => "OemCloseBrackets",
        C::Backslash => "OemPipe",
        C::Semicolon => "OemSemicolon",
        C::Quote => "OemQuotes",
        C::Comma => "OemComma",
        C::Period => "OemPeriod",
        C::Slash => "OemQuestion",
        C::Backquote => "OemTilde",
        C::IntlBackslash => "OemBackslash",
        C::NumpadAdd => "Add",
        C::NumpadSubtract => "Subtract",
        C::NumpadMultiply => "Multiply",
        C::NumpadDivide => "Divide",
        C::NumpadDecimal => "Decimal",
        _ => return None,
    };
    Some(mapped.to_owned())
}

/// The GUI's name for a winit key.
fn key(key: &Key) -> abyssal_ui::Key {
    use abyssal_ui::Key as K;
    match key {
        Key::Named(NamedKey::Escape) => K::Escape,
        Key::Named(NamedKey::Enter) => K::Enter,
        Key::Named(NamedKey::Tab) => K::Tab,
        Key::Named(NamedKey::Backspace) => K::Backspace,
        Key::Named(NamedKey::Delete) => K::Delete,
        Key::Named(NamedKey::ArrowLeft) => K::Left,
        Key::Named(NamedKey::ArrowRight) => K::Right,
        Key::Named(NamedKey::ArrowUp) => K::Up,
        Key::Named(NamedKey::ArrowDown) => K::Down,
        Key::Named(NamedKey::Home) => K::Home,
        Key::Named(NamedKey::End) => K::End,
        Key::Character(c) => K::Character(c.to_lowercase()),
        other => K::Other(format!("{other:?}")),
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.running.is_none()
            && self.install.is_some()
            && let Err(e) = self.create(event_loop)
        {
            self.error = Some(format!("{e:#}"));
            event_loop.exit();
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Exit(error) => {
                if self.error.is_none() {
                    self.error = error;
                }
                event_loop.exit();
            }
            UserEvent::ApplyGraphics(g) => self.apply_graphics(event_loop, &g),
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            // The render thread draws continuously; nothing to do here.
            WindowEvent::RedrawRequested => {}
            event => self.forward(event),
        }
    }

    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(running) = self.running.take() {
            running.join();
        }
    }
}

#[cfg(test)]
mod gui_rate_tests {
    use super::GuiRate;

    #[test]
    fn a_settings_change_reaches_every_holder_of_the_rate() {
        // Vsync on: the display rate; off with a limit: the limit; off
        // without a limit: the display rate (`settings.md` §7.3).
        assert_eq!(GuiRate::for_settings(true, 300, 60), 60);
        assert_eq!(GuiRate::for_settings(false, 300, 60), 300);
        assert_eq!(GuiRate::for_settings(false, 0, 144), 144);
        let rate = GuiRate::new(60);
        let loop_copy = rate.clone();
        rate.set(GuiRate::for_settings(false, 300, 60));
        assert_eq!(loop_copy.hz(), 300);
        assert!((loop_copy.tick().as_secs_f64() - 1.0 / 300.0).abs() < 1e-9);
        rate.set(0);
        assert_eq!(loop_copy.hz(), 1, "never zero");
        // Unlimited: the game view does not wait, the menus still do.
        rate.set(60);
        assert_eq!(loop_copy.game_tick(), loop_copy.tick());
        rate.set_unlimited(true);
        assert!(loop_copy.game_tick().is_zero() && !loop_copy.tick().is_zero());
    }
}
