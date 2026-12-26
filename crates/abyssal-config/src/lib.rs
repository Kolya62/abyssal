// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Abyssal's own settings, shared by the launcher and the game.
//! Design: `docs/adr/0004-settings.md`.
//!
//! Every field has a default, so partial or older files load fine and unknown
//! keys are ignored. The original's `config_player.xml` is only read (once,
//! on first run), never written.

pub mod campaign;
pub mod creatures;
pub mod keys;
mod original;

pub use campaign::{
    CampaignPresets, CampaignSettings, DEFAULT_INITIAL_MONEY, FLOAT_SETTINGS, FloatSetting,
    PatdownProbability, StartingBalance, WorldHostility,
};

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// File name inside the config folder.
pub const FILE_NAME: &str = "config.toml";

/// All settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Settings {
    /// Game install and extra mod folders.
    pub game: GameSettings,
    /// UI language chosen by the user, as the original's identifier (e.g.
    /// `"Russian"`); `None` = follow the system language (English if the
    /// system language is not supported).
    pub language: Option<String>,
    /// Graphics.
    pub graphics: GraphicsSettings,
    /// Threads and loading.
    pub performance: PerformanceSettings,
    /// Audio.
    pub audio: AudioSettings,
    /// Gameplay, UI and controls.
    pub gameplay: GameplaySettings,
    /// Key bindings.
    pub controls: ControlSettings,
    /// Single-player campaign settings last used in the New Game panel.
    pub campaign: CampaignSettings,
    /// What the player is like on servers.
    pub online: OnlineSettings,
    /// Logging and validation.
    pub diagnostics: DiagnosticsSettings,
    /// The applied mod list (`[content_packages]`). `None` = follow the
    /// original's `<install>/config_player.xml` (read-only); once Abyssal
    /// applies a list it is stored here and used from then on
    /// (`docs/specs/workshop-menu.md` §12). Never imported by
    /// [`Settings::import_original_config`].
    pub content_packages: Option<ContentPackageList>,
    /// True once values were imported from the original's config.
    pub imported_original_config: bool,
}

/// The player on servers, and the servers they know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OnlineSettings {
    /// Steam may be used. While this is off its library is not even loaded
    /// (`docs/specs/net-steam.md` §11).
    pub use_steam: bool,
    /// Steam is told what the player achieves (`docs/specs/achievements.md` §7).
    pub achievements: bool,
    /// The name; empty: "Player".
    pub name: String,
    /// The tags of the chosen head; empty: none is chosen yet.
    pub head_tags: Vec<String>,
    /// Hair, beard, moustache and face attachment by their place in the lists.
    pub attachments: [u8; 4],
    /// The colours of skin, hair and beard.
    pub colors: [[u8; 3]; 3],
    /// Preferred jobs with their variants, best first.
    pub jobs: Vec<(String, u8)>,
    /// Favourite servers: address and name.
    pub favorites: Vec<(String, String)>,
    /// The servers joined last: address and name, the last one first.
    pub recent: Vec<(String, String)>,
}

impl Default for OnlineSettings {
    fn default() -> Self {
        Self {
            use_steam: true,
            achievements: true,
            name: String::new(),
            head_tags: Vec::new(),
            attachments: [0; 4],
            colors: [[0; 3]; 3],
            jobs: Vec::new(),
            favorites: Vec::new(),
            recent: Vec::new(),
        }
    }
}

/// The enabled content packages as Abyssal stores them: the core package and
/// the regular packages from the top of the mod list (highest priority
/// first), each with the same `path` string the original writes plus the
/// package name, so the original's lookup rules (path first, then name)
/// apply unchanged (`docs/specs/workshop-menu.md` §12,
/// `docs/specs/content-packages.md` §3.3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContentPackageList {
    /// The enabled core package.
    pub core: StoredPackage,
    /// Enabled regular packages, top of the mod list first.
    pub regular: Vec<StoredPackage>,
    /// The original's `autoordermodlist`: sort the mod list by the packages'
    /// order constraints on apply and at startup.
    pub auto_order: bool,
}

impl Default for ContentPackageList {
    fn default() -> Self {
        Self {
            core: StoredPackage::default(),
            regular: Vec::new(),
            // Matches original behaviour: auto ordering is on by default.
            auto_order: true,
        }
    }
}

/// One stored package reference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct StoredPackage {
    /// The manifest path as the original writes it: relative to the install
    /// root for packages inside the install, absolute otherwise, `/`
    /// separators.
    pub path: Option<String>,
    /// The package name (used when the path no longer matches).
    pub name: Option<String>,
}

/// Abyssal's folder for the player's own content packages: what the editors save goes there, never into the game's
/// `LocalMods`.
pub fn own_mods_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("abyssal").join("LocalMods"))
}

/// Game install settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GameSettings {
    /// Install folder chosen by the user; `None` = detect automatically.
    pub install_dir: Option<PathBuf>,
    /// Extra folders with one mod per subfolder.
    pub extra_mod_dirs: Vec<PathBuf>,
    /// The mods whose code may run: their numbers in the Workshop, else their
    /// names (`docs/ARCHITECTURE.md` §7.5). None unless the player says so.
    pub mod_code: Vec<String>,
}

impl GameSettings {
    /// The folders mods are looked for in besides the game's own: the player's packages and the extra folders.
    #[must_use]
    pub fn mod_dirs(&self) -> Vec<PathBuf> {
        let own = own_mods_dir().filter(|d| d.is_dir());
        own.into_iter()
            .chain(self.extra_mod_dirs.iter().cloned())
            .collect()
    }
}

/// Window mode, as the original's `WindowMode` (same names and order).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum DisplayMode {
    /// A normal window (width/height capped at the desktop size).
    Windowed,
    /// Exclusive fullscreen at width × height.
    Fullscreen,
    /// A borderless window covering the monitor (always the desktop size).
    #[default]
    BorderlessWindowed,
}

impl DisplayMode {
    /// All modes in the original's menu order.
    pub const ALL: [Self; 3] = [Self::Windowed, Self::Fullscreen, Self::BorderlessWindowed];

    /// The member name, which is also the game text key of its label.
    pub fn name(self) -> &'static str {
        match self {
            Self::Windowed => "Windowed",
            Self::Fullscreen => "Fullscreen",
            Self::BorderlessWindowed => "BorderlessWindowed",
        }
    }
}

/// Enemy health bars, as the original's `EnemyHealthBarMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum EnemyHealthBars {
    /// All enemies.
    #[default]
    ShowAll,
    /// Bosses only.
    BossHealthBarsOnly,
    /// None.
    HideAll,
}

impl EnemyHealthBars {
    /// All values in the original's order.
    pub const ALL: [Self; 3] = [Self::ShowAll, Self::BossHealthBarsOnly, Self::HideAll];

    /// The member name.
    pub fn name(self) -> &'static str {
        match self {
            Self::ShowAll => "ShowAll",
            Self::BossHealthBarsOnly => "BossHealthBarsOnly",
            Self::HideAll => "HideAll",
        }
    }
}

/// Interaction labels, as the original's `InteractionLabelDisplayMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum InteractionLabels {
    /// Every label.
    #[default]
    Everything,
    /// Only where an interaction is available.
    InteractionAvailable,
    /// Only loose items.
    LooseItems,
}

impl InteractionLabels {
    /// All values in the original's order.
    pub const ALL: [Self; 3] = [
        Self::Everything,
        Self::InteractionAvailable,
        Self::LooseItems,
    ];

    /// The member name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Everything => "Everything",
            Self::InteractionAvailable => "InteractionAvailable",
            Self::LooseItems => "LooseItems",
        }
    }
}

/// Gameplay, UI and control settings (`docs/specs/settings.md` §5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameplaySettings {
    /// `pauseonfocuslost`.
    pub pause_on_focus_lost: bool,
    /// `aimassistamount`.
    pub aim_assist: f32,
    /// `enablemouselook`.
    pub enable_mouse_look: bool,
    /// `showenemyhealthbars`.
    pub show_enemy_health_bars: EnemyHealthBars,
    /// `chatspeechbubbles`.
    pub chat_speech_bubbles: bool,
    /// `chatopen`: the chat box's remembered open state.
    pub chat_open: bool,
    /// `crewmenuopen`: the crew list's remembered open state.
    pub crew_menu_open: bool,
    /// `interactionlabeldisplaymode`.
    pub interaction_labels: InteractionLabels,
    /// `disableingamehints`.
    pub disable_in_game_hints: bool,
    /// Hints that were ticked "don't show again" (`<ignoredhints>`,
    /// `docs/specs/hints.md` §4), lower case.
    pub ignored_hints: Vec<String>,
    /// `tutorialskipwarning`.
    pub tutorial_skip_warning: bool,
    /// Completed tutorials (`<tutorials>`; names like `tutorial.basic`).
    pub completed_tutorials: Vec<String>,
    /// Abyssal: load the main menu news and the server spam list from the
    /// game's website (off by default, `docs/adr/0006-remote-content-opt-in.md`).
    pub remote_content: bool,
}

impl Default for GameplaySettings {
    fn default() -> Self {
        Self {
            pause_on_focus_lost: true,
            aim_assist: 0.05,
            enable_mouse_look: true,
            show_enemy_health_bars: EnemyHealthBars::ShowAll,
            chat_speech_bubbles: true,
            chat_open: true,
            crew_menu_open: true,
            interaction_labels: InteractionLabels::Everything,
            disable_in_game_hints: false,
            ignored_hints: Vec::new(),
            tutorial_skip_warning: true,
            completed_tutorials: Vec::new(),
            remote_content: false,
        }
    }
}

/// Key bindings as written in the original's file
/// (`docs/specs/key-bindings.md` §5): input name → binding.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ControlSettings {
    /// `<keymapping>`: one entry per input type.
    pub keymapping: std::collections::BTreeMap<String, String>,
    /// `<inventorykeymapping>`: slots 0–9.
    pub inventory: Vec<String>,
}

impl Default for ControlSettings {
    fn default() -> Self {
        Self {
            keymapping: keys::INPUT_TYPES
                .iter()
                .map(|(name, default, _)| ((*name).to_owned(), (*default).to_owned()))
                .collect(),
            inventory: keys::INVENTORY_DEFAULTS
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
        }
    }
}

impl ControlSettings {
    /// The binding of an input type (default when missing).
    pub fn binding(&self, input: &str) -> String {
        self.keymapping.get(input).cloned().unwrap_or_else(|| {
            keys::INPUT_TYPES
                .iter()
                .find(|(n, _, _)| *n == input)
                .map_or_else(|| "None".to_owned(), |(_, d, _)| (*d).to_owned())
        })
    }
}

/// Abyssal: edge smoothing of the world image
/// (`docs/adr/0026-anti-aliasing-and-mipmaps.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AntiAliasing {
    /// None, like the original.
    #[default]
    Off,
    /// Fast approximate anti-aliasing.
    Fxaa,
    /// Subpixel morphological anti-aliasing.
    Smaa,
}

impl AntiAliasing {
    /// All kinds in menu order.
    pub const ALL: [Self; 3] = [Self::Off, Self::Fxaa, Self::Smaa];

    /// The key of its name in our own strings.
    pub fn text(self) -> &'static str {
        match self {
            Self::Off => "gfx-anti-aliasing-off",
            Self::Fxaa => "gfx-anti-aliasing-fxaa",
            Self::Smaa => "gfx-anti-aliasing-smaa",
        }
    }
}

/// Abyssal: how large the world is drawn before it is scaled to the window
/// (`docs/adr/0026-anti-aliasing-and-mipmaps.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum WorldResolution {
    /// As the window, like the original.
    #[default]
    Window,
    /// 1.5 times per axis.
    OneAndHalf,
    /// Twice per axis.
    Double,
}

impl WorldResolution {
    /// All sizes in menu order.
    pub const ALL: [Self; 3] = [Self::Window, Self::OneAndHalf, Self::Double];

    /// World image ÷ window, per axis.
    pub fn factor(self) -> f32 {
        match self {
            Self::Window => 1.0,
            Self::OneAndHalf => 1.5,
            Self::Double => 2.0,
        }
    }

    /// Its name for a menu; `window` is the text of the first.
    pub fn label(self, window: &str) -> String {
        match self {
            Self::Window => window.to_owned(),
            _ => format!("×{}", self.factor()),
        }
    }
}

/// Line-of-sight effect, as the original's `LosMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum LosMode {
    /// See through walls.
    None,
    /// Dim view of the environment through walls.
    #[default]
    Transparent,
    /// Walls block the view.
    Opaque,
}

impl LosMode {
    /// All modes in the original's menu order.
    pub const ALL: [Self; 3] = [Self::None, Self::Transparent, Self::Opaque];

    /// The member name.
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Transparent => "Transparent",
            Self::Opaque => "Opaque",
        }
    }
}

/// Voice chat input mode, as the original's `VoiceMode`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum VoiceMode {
    /// No voice capture.
    Disabled,
    /// Send while a key is held.
    #[default]
    PushToTalk,
    /// Send when the level is above the noise gate.
    Activity,
}

impl VoiceMode {
    /// All modes in the original's menu order.
    pub const ALL: [Self; 3] = [Self::Disabled, Self::PushToTalk, Self::Activity];

    /// The member name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Disabled => "Disabled",
            Self::PushToTalk => "PushToTalk",
            Self::Activity => "Activity",
        }
    }
}

/// Value of [`GraphicsSettings::visible_light_limit`] meaning "unlimited".
pub const UNLIMITED_LIGHTS: i32 = i32::MAX;

/// Graphics settings: the original's `<graphicssettings>` (same meaning,
/// defaults and units; `docs/specs/settings.md` §3) plus Abyssal's own
/// `gpu` and `frames_in_flight`. Values are not clamped on load, like the
/// original.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphicsSettings {
    /// Monitor index (0 = first/primary).
    pub display: i32,
    /// Back buffer width; ≤ 0 = the monitor's size.
    pub width: i32,
    /// Back buffer height; ≤ 0 = the monitor's size.
    pub height: i32,
    /// Window mode.
    pub display_mode: DisplayMode,
    /// Vertical sync (also disables the frame limiter).
    pub vsync: bool,
    /// Compress textures in GPU memory.
    pub compress_textures: bool,
    /// Frame limit when vsync is off; ≤ 0 = unlimited (the default; the
    /// original's is 300).
    pub frame_limit: i32,
    /// Maximum live particles.
    pub particle_limit: i32,
    /// Kept for round trips; unused by the original in this version.
    pub specularity: bool,
    /// Base chromatic aberration in post-processing.
    pub chromatic_aberration: bool,
    /// Line-of-sight effect.
    pub los_mode: LosMode,
    /// HUD scale multiplier.
    pub hud_scale: f32,
    /// Inventory scale multiplier.
    pub inventory_scale: f32,
    /// Light map resolution relative to the window.
    pub lightmap_scale: f32,
    /// Maximum shadow-casting lights per frame ([`UNLIMITED_LIGHTS`] = no limit).
    pub visible_light_limit: i32,
    /// Text scale multiplier.
    pub text_scale: f32,
    /// Affliction-driven radial distortion ("fisheye").
    pub radial_distortion: bool,
    /// Abyssal: Vulkan adapter name; `None` = automatic.
    pub gpu: Option<String>,
    /// Abyssal: frames the CPU may prepare ahead of the GPU.
    pub frames_in_flight: u32,
    /// Abyssal: edge smoothing of the world image.
    pub anti_aliasing: AntiAliasing,
    /// Abyssal: size of the world image.
    pub world_resolution: WorldResolution,
    /// Abyssal: smaller copies of textures for a distant camera.
    pub mipmaps: bool,
}

impl Default for GraphicsSettings {
    fn default() -> Self {
        Self {
            display: 0,
            width: 0,
            height: 0,
            display_mode: DisplayMode::default(),
            vsync: true,
            compress_textures: true,
            frame_limit: 0,
            particle_limit: 1500,
            specularity: true,
            chromatic_aberration: true,
            los_mode: LosMode::default(),
            hud_scale: 1.0,
            inventory_scale: 1.0,
            lightmap_scale: 1.0,
            visible_light_limit: 100,
            text_scale: 1.0,
            radial_distortion: true,
            gpu: None,
            frames_in_flight: 2,
            anti_aliasing: AntiAliasing::default(),
            world_resolution: WorldResolution::default(),
            mipmaps: false,
        }
    }
}

impl GraphicsSettings {
    /// The window, its pacing or how the world is drawn differs from
    /// `other`: what the render thread has to hear about.
    pub fn display_changed(&self, other: &Self) -> bool {
        let of = |g: &Self| {
            (
                (g.width, g.height, g.display_mode, g.display),
                (g.vsync, g.frame_limit, g.compress_textures),
                (g.anti_aliasing, g.world_resolution, g.mipmaps),
            )
        };
        of(self) != of(other)
    }

    /// True if the size follows the monitor (width or height ≤ 0).
    pub fn auto_size(&self) -> bool {
        self.width <= 0 || self.height <= 0
    }

    /// The back buffer size for a monitor of `desktop` pixels, following the
    /// original: auto size → desktop; borderless → always desktop; windowed →
    /// capped at the desktop; fullscreen → as configured.
    pub fn window_size(&self, desktop: (u32, u32)) -> (u32, u32) {
        if self.auto_size() || self.display_mode == DisplayMode::BorderlessWindowed {
            return desktop;
        }
        let (w, h) = (self.width as u32, self.height as u32);
        match self.display_mode {
            DisplayMode::Windowed => (w.min(desktop.0), h.min(desktop.1)),
            _ => (w, h),
        }
    }
}

/// Audio and voice settings: the original's `<audio>`
/// (`docs/specs/settings.md` §4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioSettings {
    /// Music volume, 0–1.
    pub music_volume: f32,
    /// Sound effects volume, 0–1.
    pub sound_volume: f32,
    /// UI sound volume, 0–1.
    pub ui_volume: f32,
    /// Other players' voices, 0–2.
    pub voice_chat_volume: f32,
    /// Milliseconds still sent after push-to-talk ends.
    pub voice_chat_cutoff_prevention: i32,
    /// Microphone gain, 0–10.
    pub microphone_volume: f32,
    /// Mute while the window is not focused.
    pub mute_on_focus_lost: bool,
    /// Automatic master gain reduction.
    pub dynamic_range_compression: bool,
    /// Position voices in the world.
    pub directional_voice_chat: bool,
    /// Duck other sounds while someone speaks.
    pub voip_attenuation: bool,
    /// Voice input mode.
    pub voice_setting: VoiceMode,
    /// Output device name; empty = system default.
    pub output_device: String,
    /// Microphone name; empty = system default.
    pub capture_device: String,
    /// Activity-mode gate in dB (≤ 0).
    pub noise_gate_threshold: f32,
    /// Turn off radio and muffle filters on voices.
    pub disable_voice_chat_filters: bool,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            music_volume: 0.3,
            sound_volume: 0.5,
            ui_volume: 0.3,
            voice_chat_volume: 0.5,
            voice_chat_cutoff_prevention: 200,
            microphone_volume: 5.0,
            mute_on_focus_lost: false,
            dynamic_range_compression: true,
            directional_voice_chat: true,
            voip_attenuation: true,
            voice_setting: VoiceMode::default(),
            output_device: String::new(),
            capture_device: String::new(),
            noise_gate_threshold: 0.0,
            disable_voice_chat_filters: false,
        }
    }
}

/// Threading and loading settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PerformanceSettings {
    /// Worker threads; `None` = automatic ([`default_worker_threads`]).
    pub worker_threads: Option<usize>,
    /// Load assets in the background.
    pub async_loading: bool,
}

impl Default for PerformanceSettings {
    fn default() -> Self {
        Self {
            worker_threads: None,
            async_loading: true,
        }
    }
}

impl PerformanceSettings {
    /// The worker thread count to use.
    pub fn effective_worker_threads(&self) -> usize {
        self.worker_threads
            .filter(|n| *n > 0)
            .unwrap_or_else(default_worker_threads)
    }
}

/// Default worker threads: every logical core (hardware thread). The main,
/// client and render threads mostly wait (for events, the next update or
/// vsync), so the worker pool may use all cores; at least two.
pub fn default_worker_threads() -> usize {
    std::thread::available_parallelism()
        .map_or(2, usize::from)
        .max(2)
}

/// Diagnostics settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DiagnosticsSettings {
    /// Enable Vulkan validation layers (if installed).
    pub vulkan_validation: bool,
    /// Log filter (`tracing` syntax, e.g. `"info"`).
    pub log_level: String,
    /// `verboselogging`: extra console messages, also saved to the console
    /// log file (`debug-console.md` §6.1, §7).
    pub verbose_logging: bool,
    /// `savedebugconsolelogs`: write the console log file (§7).
    pub save_debug_console_logs: bool,
    /// `<debugconsolemapping>`: key → console command bindings (§9).
    pub debug_console_mapping: Vec<ConsoleBinding>,
    /// `enablesplashscreen`: play the intro videos at startup
    /// (`video-playback.md` §7; the launcher's Play tab switch).
    pub enable_splash_screen: bool,
}

/// One `<Keybind key="…" command="…"/>` of `<debugconsolemapping>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ConsoleBinding {
    /// Key name as written.
    pub key: String,
    /// Console command line.
    pub command: String,
}

impl Default for DiagnosticsSettings {
    fn default() -> Self {
        Self {
            vulkan_validation: false,
            log_level: "info".to_owned(),
            verbose_logging: false,
            save_debug_console_logs: false,
            debug_console_mapping: Vec::new(),
            enable_splash_screen: true,
        }
    }
}

/// Outcome of [`Settings::load`].
#[derive(Debug)]
pub struct Loaded {
    /// The settings (defaults if the file was missing or broken).
    pub settings: Settings,
    /// Set if the file was broken; it was renamed to `config.toml.broken`.
    pub broken: Option<String>,
}

/// Error while saving settings.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    /// Writing failed.
    #[error("cannot write {path}: {source}")]
    Io {
        /// Target path.
        path: PathBuf,
        /// Underlying error.
        source: std::io::Error,
    },
    /// Serialization failed (should not happen).
    #[error("cannot serialize settings: {0}")]
    Serialize(#[from] toml::ser::Error),
}

impl Settings {
    /// Default location of the settings file, if the OS has a config folder.
    pub fn default_path() -> Option<PathBuf> {
        dirs::config_dir().map(|d| d.join("abyssal").join(FILE_NAME))
    }

    /// Loads settings from `path`. A missing file gives defaults; a broken
    /// file is renamed to `<name>.broken` and defaults are used.
    pub fn load(path: &Path) -> Loaded {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(_) => {
                return Loaded {
                    settings: Self::default(),
                    broken: None,
                };
            }
        };
        match toml::from_str(&text) {
            Ok(settings) => Loaded {
                settings,
                broken: None,
            },
            Err(e) => {
                let backup = path.with_extension("toml.broken");
                if let Err(rename) = std::fs::rename(path, &backup) {
                    tracing::warn!("cannot move broken settings aside: {rename}");
                }
                Loaded {
                    settings: Self::default(),
                    broken: Some(e.to_string()),
                }
            }
        }
    }

    /// Saves settings to `path`, creating the folder. Writes to a temporary
    /// file first so a crash never leaves a half-written config.
    pub fn save(&self, path: &Path) -> Result<(), SaveError> {
        let io = |source| SaveError::Io {
            path: path.to_path_buf(),
            source,
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(io)?;
        }
        let text = toml::to_string_pretty(self)?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text).map_err(io)?;
        std::fs::rename(&tmp, path).map_err(io)
    }

    /// Imports the original's graphics, audio, gameplay, control and
    /// campaign settings from `config_player.xml` in the install, once (first
    /// run). The language is not imported: it follows the system unless the
    /// user picks one.
    /// Returns true if this was the first import.
    pub fn import_original_config(&mut self, install_root: &Path) -> bool {
        if self.imported_original_config {
            return false;
        }
        self.imported_original_config = true;
        let Some(root) = std::fs::read(install_root.join("config_player.xml"))
            .ok()
            .and_then(|bytes| abyssal_xml::Document::parse_bytes(&bytes).ok())
            .map(|doc| doc.root)
        else {
            return true;
        };
        if let Some(g) = root
            .child("graphicssettings")
            .or_else(|| root.child("graphicsmode"))
        {
            original::read_graphics(g, &mut self.graphics);
        }
        if let Some(a) = root.child("audio") {
            original::read_audio(a, &mut self.audio);
        }
        original::read_gameplay(&root, &mut self.gameplay);
        original::read_controls(&root, &mut self.controls);
        original::read_debug(&root, &mut self.diagnostics);
        if let Some(c) = root.child("campaignsettings") {
            self.campaign = CampaignSettings::from_element(c);
        }
        true
    }
}

#[cfg(test)]
mod tutorial_tests {
    use super::*;

    #[test]
    fn completed_tutorials_are_imported() {
        let doc = abyssal_xml::Document::parse(
            r#"<config><tutorials><Tutorial name="tutorial.basic"/><Other name="TUTORIAL.BASIC"/><x/></tutorials></config>"#,
        )
        .unwrap();
        let mut g = GameplaySettings::default();
        original::read_gameplay(&doc.root, &mut g);
        assert_eq!(g.completed_tutorials, ["tutorial.basic", ""]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("abyssal-config-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn round_trip_and_partial_files() {
        let dir = temp("rt");
        let path = dir.join(FILE_NAME);
        let mut s = Settings {
            language: Some("Russian".into()),
            ..Settings::default()
        };
        s.graphics.vsync = false;
        s.graphics.anti_aliasing = AntiAliasing::Smaa;
        s.graphics.world_resolution = WorldResolution::OneAndHalf;
        s.campaign.preset_name = String::new();
        s.campaign.world_hostility = WorldHostility::Hellish;
        s.campaign.set_float("ShopPriceMultiplier", 1.3000001);
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).settings, s);

        std::fs::write(
            &path,
            "language = \"German\"\n[graphics]\nwidth = 1920\nunknown = 1\n",
        )
        .unwrap();
        let loaded = Settings::load(&path).settings;
        assert_eq!(loaded.language.as_deref(), Some("German"));
        assert_eq!(loaded.graphics.width, 1920);
        assert_eq!(
            loaded.graphics.height, 0,
            "missing fields use defaults (0 = monitor size)"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn content_package_list_round_trips_and_defaults_to_none() {
        let dir = temp("packages");
        let path = dir.join(FILE_NAME);
        Settings::default().save(&path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains("content_packages"), "absent while None");
        assert_eq!(Settings::load(&path).settings.content_packages, None);

        let s = Settings {
            content_packages: Some(ContentPackageList {
                core: StoredPackage {
                    path: Some("Content/ContentPackages/Vanilla.xml".into()),
                    name: Some("Vanilla".into()),
                },
                regular: vec![
                    StoredPackage {
                        path: Some("LocalMods/A/filelist.xml".into()),
                        name: Some("Mod A".into()),
                    },
                    StoredPackage {
                        path: None,
                        name: Some("Mod B".into()),
                    },
                ],
                auto_order: false,
            }),
            ..Settings::default()
        };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).settings, s);

        std::fs::write(
            &path,
            "[content_packages]\n[content_packages.core]\nname = \"Vanilla\"\n",
        )
        .unwrap();
        let list = Settings::load(&path).settings.content_packages.unwrap();
        assert!(list.auto_order, "auto order defaults to true");
        assert!(list.regular.is_empty());
        assert_eq!(list.core.path, None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn broken_file_is_moved_aside() {
        let dir = temp("broken");
        let path = dir.join(FILE_NAME);
        std::fs::write(&path, "this is = = not toml").unwrap();
        let loaded = Settings::load(&path);
        assert!(loaded.broken.is_some());
        assert_eq!(loaded.settings, Settings::default());
        assert!(dir.join("config.toml.broken").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn imports_original_settings_once() {
        let dir = temp("import");
        std::fs::write(
            dir.join("config_player.xml"),
            "\u{feff}<config language=\"Polish\"><graphicssettings particlelimit=\"800\" displaymode=\"Windowed\"/><audio musicvolume=\"0.9\"/><campaignsettings PresetName=\"Hard\" StartingBalanceAmount=\"Low\"/></config>",
        )
        .unwrap();
        let mut s = Settings::default();
        assert!(s.import_original_config(&dir));
        assert_eq!(s.graphics.particle_limit, 800);
        assert_eq!(s.graphics.display_mode, DisplayMode::Windowed);
        assert!((s.audio.music_volume - 0.9).abs() < 1e-6);
        assert!(s.language.is_none(), "language follows the system");
        assert_eq!(s.campaign.preset_name, "Hard");
        assert_eq!(s.campaign.starting_balance, StartingBalance::Low);
        assert_eq!(s.campaign.start_item_set, "normal", "missing → default");
        assert_eq!(s.content_packages, None, "the mod list is never imported");
        s.graphics.particle_limit = 100;
        assert!(!s.import_original_config(&dir), "only once");
        assert_eq!(s.graphics.particle_limit, 100);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
