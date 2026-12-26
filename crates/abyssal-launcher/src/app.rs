// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Launcher state (independent of the window and renderer).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use abyssal_config::Settings;
use abyssal_l10n::fluent::Localizer;
use abyssal_platform::{DiscoveryError, GameInstall};
use abyssal_render::GpuInfo;

use crate::scan::{self, ScanResult};

/// Launcher tabs, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// Start the game.
    Play,
    /// Install folder.
    Install,
    /// Content packages.
    Mods,
    /// Graphics settings.
    Graphics,
    /// Threads.
    Performance,
    /// Volumes.
    Audio,
    /// UI language.
    Language,
    /// Logs, validation, report.
    Diagnostics,
    /// Version and licence.
    About,
}

impl Tab {
    /// All tabs.
    pub const ALL: [Tab; 9] = [
        Tab::Play,
        Tab::Install,
        Tab::Mods,
        Tab::Graphics,
        Tab::Performance,
        Tab::Audio,
        Tab::Language,
        Tab::Diagnostics,
        Tab::About,
    ];

    /// Fluent message id of the tab title.
    pub fn message_id(self) -> &'static str {
        match self {
            Tab::Play => "tab-play",
            Tab::Install => "tab-install",
            Tab::Mods => "tab-mods",
            Tab::Graphics => "tab-graphics",
            Tab::Performance => "tab-performance",
            Tab::Audio => "tab-audio",
            Tab::Language => "tab-language",
            Tab::Diagnostics => "tab-diagnostics",
            Tab::About => "tab-about",
        }
    }
}

/// A connected monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorInfo {
    /// Name reported by the window system.
    pub name: String,
    /// Current size in pixels.
    pub size: (u32, u32),
    /// Resolutions offered like the original's list: 32-bit modes of at
    /// least 1024×540, refresh rates merged, smallest first, the current size
    /// added if missing.
    pub resolutions: Vec<(u32, u32)>,
}

/// The sound devices of the computer, the system's own choice first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SoundDevices {
    /// What sound comes out of.
    pub outputs: Vec<String>,
    /// Microphones.
    pub inputs: Vec<String>,
}

/// Everything the launcher shows and edits.
pub struct LauncherState {
    /// Where settings are saved.
    pub settings_path: PathBuf,
    /// Current settings.
    pub settings: Settings,
    /// Settings as last saved (to detect changes).
    saved: Settings,
    /// Set if the settings file was broken.
    pub broken_settings: Option<String>,
    /// Translations for the current language.
    pub l10n: Localizer,
    /// Selected tab.
    pub tab: Tab,
    /// Detected install, or why there is none.
    pub install: Result<GameInstall, String>,
    /// Package scan in progress.
    pending_scan: Option<Receiver<ScanResult>>,
    /// Last scan result.
    pub scan: Option<ScanResult>,
    /// Vulkan GPUs, filled by a background thread.
    pub gpus: Option<Vec<GpuInfo>>,
    pending_gpus: Option<Receiver<Vec<GpuInfo>>>,
    /// Sound devices, looked for in the background when they are first shown.
    pub sound_devices: Option<SoundDevices>,
    pending_devices: Option<Receiver<SoundDevices>>,
    /// Transient message (e.g. "copied").
    pub status: Option<String>,
    /// The Abyssal executable (for starting the game).
    pub exe: PathBuf,
    /// Set when the launcher should close.
    pub quit: bool,
    /// Size of the monitor the launcher opened on, in pixels.
    pub monitor_size: Option<(u32, u32)>,
    /// Connected monitors, in the window system's order.
    pub monitors: Vec<MonitorInfo>,
    /// The game's own texts in the current language (from the scan).
    game_texts: Option<abyssal_l10n::TextStore>,
    /// What is known of newer versions of Abyssal.
    pub updates: crate::updates::Updates,
    /// The dedicated server started here.
    pub server: crate::server::Server,
    /// The boat's picture: loaded or not decodable.
    picture: Option<Option<egui::TextureHandle>>,
}

impl LauncherState {
    /// Loads settings and starts background work.
    pub fn new(settings_path: &Path, exe: PathBuf) -> Self {
        let loaded = Settings::load(settings_path);
        let mut settings = loaded.settings;
        let install = GameInstall::discover(settings.game.install_dir.as_deref()).map_err(describe);
        if let Ok(install) = &install
            && settings.import_original_config(&install.root)
        {
            tracing::info!("imported settings from the original's config");
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(abyssal_render::list_gpus());
        });
        let mut state = Self {
            settings_path: settings_path.to_path_buf(),
            saved: Settings::default(),
            l10n: Localizer::new(settings.language.as_deref()),
            settings,
            broken_settings: loaded.broken,
            tab: Tab::Play,
            install,
            pending_scan: None,
            scan: None,
            gpus: None,
            pending_gpus: Some(receiver),
            sound_devices: None,
            pending_devices: None,
            status: None,
            exe,
            quit: false,
            monitor_size: None,
            monitors: Vec::new(),
            game_texts: None,
            updates: crate::updates::Updates::default(),
            server: crate::server::Server::default(),
            picture: None,
        };
        state.rescan();
        state.save();
        state
    }

    /// A state without an install, files or background work.
    #[cfg(test)]
    pub(crate) fn for_tests(language: &str) -> Self {
        Self {
            settings_path: PathBuf::from("/nowhere/config.toml"),
            saved: Settings::default(),
            l10n: Localizer::new(Some(language)),
            settings: Settings::default(),
            broken_settings: None,
            tab: Tab::Play,
            install: Err("/a/rather/long/path/to/a/folder/that/is/not/the/game".to_owned()),
            pending_scan: None,
            scan: None,
            gpus: Some(Vec::new()),
            pending_gpus: None,
            sound_devices: Some(SoundDevices::default()),
            pending_devices: None,
            status: None,
            exe: PathBuf::new(),
            quit: false,
            monitor_size: None,
            monitors: Vec::new(),
            game_texts: None,
            updates: crate::updates::Updates::default(),
            server: crate::server::Server::default(),
            picture: None,
        }
    }

    /// Shows a finished scan.
    #[cfg(test)]
    pub(crate) fn show_scan(&mut self, scan: ScanResult) {
        self.scan = Some(scan);
        self.rebuild_game_texts();
    }

    /// Re-detects the install from the settings and rescans packages.
    pub fn redetect(&mut self) {
        self.install =
            GameInstall::discover(self.settings.game.install_dir.as_deref()).map_err(describe);
        self.rescan();
    }

    /// Starts a package scan if an install is known.
    pub fn rescan(&mut self) {
        self.scan = None;
        self.pending_scan = self.install.as_ref().ok().map(|i| {
            scan::start(
                i.clone(),
                self.settings.game.mod_dirs(),
                self.settings
                    .content_packages
                    .as_ref()
                    .map(scan::stored_list),
            )
        });
    }

    /// Looks for the sound devices anew. The sound server may take its time, so this waits elsewhere.
    pub fn look_for_devices(&mut self) {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(SoundDevices {
                outputs: abyssal_audio::output_devices(),
                inputs: abyssal_audio::input_devices(),
            });
        });
        self.sound_devices = None;
        self.pending_devices = Some(receiver);
    }

    /// Looks for them if nobody has yet.
    pub fn want_devices(&mut self) {
        if self.sound_devices.is_none() && self.pending_devices.is_none() {
            self.look_for_devices();
        }
    }

    /// True while background work is running (keep repainting).
    pub fn busy(&self) -> bool {
        self.pending_scan.is_some() || self.pending_gpus.is_some() || self.pending_devices.is_some()
    }

    /// Collects finished background work.
    pub fn poll(&mut self) {
        if let Some(rx) = &self.pending_scan
            && let Ok(result) = rx.try_recv()
        {
            self.scan = Some(result);
            self.pending_scan = None;
            self.rebuild_game_texts();
        }
        if let Some(rx) = &self.pending_gpus
            && let Ok(gpus) = rx.try_recv()
        {
            self.gpus = Some(gpus);
            self.pending_gpus = None;
        }
        if let Some(rx) = &self.pending_devices {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                // A search that has failed found nothing.
                found => {
                    self.sound_devices = Some(found.unwrap_or_default());
                    self.pending_devices = None;
                }
            }
        }
    }

    /// The boat's picture, loaded once.
    pub fn picture(&mut self, ctx: &egui::Context) -> Option<egui::TextureHandle> {
        self.picture
            .get_or_insert_with(|| {
                crate::theme::picture()
                    .map(|image| ctx.load_texture("boat", image, egui::TextureOptions::LINEAR))
            })
            .clone()
    }

    /// Sets the UI language (the original's identifier), or `None` to follow
    /// the system language.
    pub fn set_language(&mut self, original: Option<&str>) {
        self.settings.language = original.map(str::to_owned);
        self.l10n = Localizer::new(original);
        self.rebuild_game_texts();
    }

    fn rebuild_game_texts(&mut self) {
        self.game_texts = self
            .scan
            .as_ref()
            .filter(|s| !s.texts.is_empty())
            .map(|s| abyssal_l10n::TextStore::build(&s.texts, self.l10n.language().original));
    }

    /// The game's own text for `key` in the current language (English if the
    /// language lacks it), or `None` without an install. Duplicate keys are
    /// random variants in the original; settings labels have one variant.
    pub fn game_text(&self, key: &str) -> Option<String> {
        let store = self.game_texts.as_ref()?;
        store.variants(key).first().map(|t| (*t).to_owned())
    }

    /// Saves settings if they changed.
    pub fn save(&mut self) {
        if self.settings == self.saved {
            return;
        }
        match self.settings.save(&self.settings_path) {
            Ok(()) => self.saved = self.settings.clone(),
            Err(e) => tracing::error!("{e}"),
        }
    }

    /// Saves settings and starts `abyssal play`; the launcher then closes, unless it has a server
    /// to look after.
    pub fn play(&mut self) {
        self.save();
        let result = std::process::Command::new(&self.exe)
            .arg("play")
            .arg("--config")
            .arg(&self.settings_path)
            .spawn();
        match result {
            Ok(_) => self.quit = !self.server.running(),
            Err(e) => self.status = Some(format!("{}: {e}", self.exe.display())),
        }
    }

    /// Starts the dedicated server, or tells the one that runs to stop.
    pub fn toggle_server(&mut self) {
        if self.server.running() {
            self.server.stop();
            return;
        }
        self.save();
        if let Err(e) = self.server.start(&self.exe, &self.settings_path) {
            self.status = Some(format!("{}: {e}", self.exe.display()));
        }
    }

    /// Plain-text report for bug reports.
    pub fn system_report(&self) -> String {
        let mut report = format!(
            "Abyssal {}\nOS: {} {}\nSettings: {}\n",
            abyssal_core::ENGINE_VERSION,
            std::env::consts::OS,
            std::env::consts::ARCH,
            self.settings_path.display()
        );
        match &self.install {
            Ok(i) => report.push_str(&format!("Install: {} ({:?})\n", i.root.display(), i.source)),
            Err(e) => report.push_str(&format!("Install: not found ({e})\n")),
        }
        if let Some(scan) = &self.scan {
            report.push_str(&format!(
                "Game version: {}\nPackages: {} ({} would be refused)\n",
                scan.game_version
                    .map_or_else(|| "?".to_owned(), |v| v.to_string()),
                scan.packages.len(),
                scan.refused()
            ));
            for p in &scan.packages {
                report.push_str(&format!(
                    "  {} [{:?}] {}{}\n",
                    p.name,
                    p.origin,
                    p.hash,
                    if p.enabled { " enabled" } else { "" }
                ));
            }
        }
        for gpu in self.gpus.iter().flatten() {
            report.push_str(&format!(
                "GPU: {} ({}, {})\n",
                gpu.name, gpu.kind, gpu.driver
            ));
        }
        report.push_str(&format!("Language: {}\n", self.l10n.language().original));
        report
    }
}

fn describe(error: DiscoveryError) -> String {
    match error {
        DiscoveryError::Invalid { reason, .. } => reason,
        other => other.to_string(),
    }
}

/// Folder for Abyssal's logs.
pub fn logs_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("abyssal").join("logs"))
}
