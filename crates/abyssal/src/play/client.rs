// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The client thread: owns the GUI, updates it at the display's refresh rate
//! and publishes a draw list after every update. The simulation, once it
//! exists, steps at the original's fixed 60 Hz inside this loop
//! (`docs/adr/0005-client-threads-and-ui-draw-lists.md`).

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use abyssal_config::Settings;
use abyssal_font::FontDef;
use abyssal_l10n::TextStore;
use abyssal_l10n::fluent::Localizer;
use abyssal_ui::screens::host_server::{HostAction, HostConfirm, HostServerPanel};
use abyssal_ui::screens::load_game::{LoadAction, LoadData, LoadGamePanel};
use abyssal_ui::screens::main_menu::{MainMenu, MenuAction, MenuData, MenuTexts, Panel};
use abyssal_ui::screens::message_box::MessageBox;
use abyssal_ui::screens::mods_menu::{ModsAction, ModsPage};
use abyssal_ui::screens::new_game::{NewGameAction, NewGamePanel, StartConfirm};
use abyssal_ui::screens::settings_menu::{
    Confirm, SettingsAction, SettingsContext, SettingsMenu, Tab,
};
use abyssal_ui::screens::tutorials::TutorialInfo;
use abyssal_ui::screens::workshop::WorkshopPage;
use abyssal_ui::screens::xml_layout::XmlContext;
use abyssal_ui::{Clipboard, InputEvent, StyleRegistry, Ui, UiDrawList, UiResources};
use crossbeam_channel::TryRecvError;
use winit::event_loop::EventLoopProxy;

use abyssal_content::EnablingAttempt;

use super::sound::SoundSystem;
use super::{Content, UserEvent, mods};
use crate::view::sub_preview::{PreviewSource, ScreenPreview, SubPreview};

/// What the main thread learned about the system.
#[derive(Debug, Clone, Default)]
pub struct System {
    /// Resolutions of the current monitor.
    pub resolutions: Vec<(u32, u32)>,
    /// Monitor names.
    pub displays: Vec<String>,
}

/// Everything the client thread starts with besides the content.
pub struct ClientSetup {
    pub settings: Settings,
    pub settings_path: PathBuf,
    pub system: System,
    pub size: (u32, u32),
    /// GUI updates per second, shared and changed by the settings.
    pub rate_hz: super::GuiRate,
    /// The sound system the loading screen started (menu music, §9).
    pub sound: Option<SoundSystem>,
}

/// Game texts of the active language plus Abyssal's own strings.
pub(crate) struct Texts {
    game: TextStore,
    own: Localizer,
}

impl Texts {
    /// The texts of the language the settings name.
    pub(crate) fn new(content: &Content, settings: &Settings) -> Self {
        let own = Localizer::new(settings.language.as_deref());
        let game = content.texts.store(own.language().original);
        Self { game, own }
    }

    /// The language's name in the game.
    pub(crate) fn language(&self) -> &str {
        self.own.language().original
    }
}

impl MenuTexts for Texts {
    fn game(&self, key: &str) -> String {
        self.game
            .get(key)
            .map_or_else(|| key.to_owned(), abyssal_l10n::unescape)
    }

    fn own(&self, key: &str, args: &[(&str, &str)]) -> String {
        self.own.tr_args(key, args)
    }

    fn game_opt(&self, key: &str) -> Option<String> {
        self.game.get(key).map(abyssal_l10n::unescape)
    }

    fn selected_variants(&self, key: &str) -> Vec<String> {
        if !self.game.has_in_selected(key) {
            return Vec::new();
        }
        self.game
            .variants(key)
            .into_iter()
            .map(abyssal_l10n::unescape)
            .collect()
    }
}

/// The machine's current UTC offset in seconds (`save-list.md` §2.8).
pub(crate) fn utc_offset() -> i64 {
    i64::from(
        jiff::tz::TimeZone::system()
            .to_offset(jiff::Timestamp::now())
            .seconds(),
    )
}

/// Reads the single-player saves of `folders` (`save-list.md` §3.1).
fn scan_saves(folders: &[PathBuf]) -> Vec<abyssal_formats::save::SaveRecord> {
    abyssal_formats::save::list_saves(folders)
        .into_iter()
        .filter_map(|path| {
            let record = abyssal_formats::save::SaveRecord::read(&path);
            if record.is_none() {
                tracing::error!(
                    "error reading save file {} (may be corrupted)",
                    path.display()
                );
            }
            record
        })
        .filter(|r| !r.multiplayer)
        .collect()
}

/// Why a message box is open.
#[derive(Debug, Clone, PartialEq)]
enum Purpose {
    /// Yes / No: open this URL in the system browser (`main-menu.md` §5.11).
    OpenLink(String),
    /// Skip tutorials / play tutorials (`main-menu.md` §5.4).
    TutorialWarning(Option<Panel>),
    /// Yes / No or Ok / Cancel of a settings action.
    Confirm(Confirm),
    /// A question of the Host Server panel.
    Host(HostConfirm),
    /// Delete this save? (`save-list.md` §3.9)
    DeleteSave(PathBuf, String),
    /// The save folder could not be opened (folder, error).
    ShowFolderError(String, String),
    /// A simple message (header key, text key).
    Message(String, String),
    /// A question before starting a campaign.
    StartConfirm(StartConfirm),
    /// A round could not be started (`round-flow.md` §25, ADR 0021 §6).
    RoundError(String),
    /// The player's server could not be started.
    ServerError(String),
}

/// The system clipboard for text boxes.
struct SystemClipboard(arboard::Clipboard);

impl Clipboard for SystemClipboard {
    fn get(&mut self) -> Option<String> {
        self.0.get_text().ok()
    }

    fn set(&mut self, text: &str) {
        if let Err(e) = self.0.set_text(text) {
            tracing::warn!("clipboard: {e}");
        }
    }
}

pub(crate) fn system_clipboard() -> Option<Box<dyn Clipboard>> {
    match arboard::Clipboard::new() {
        Ok(c) => Some(Box::new(SystemClipboard(c))),
        Err(e) => {
            tracing::warn!("no system clipboard: {e}");
            None
        }
    }
}

/// The client's screens and the data to rebuild them.
struct Client {
    settings: Settings,
    settings_path: PathBuf,
    system: System,
    styles: Arc<StyleRegistry>,
    fonts: Arc<HashMap<&'static str, FontDef>>,
    install_root: Arc<Path>,
    /// The whole content: the menu reads its parts, the game screen gets it
    /// back when a round starts (ADR 0021 §1: one client program).
    content: Content,
    texts: Texts,
    ui: Ui,
    menu: MainMenu,
    settings_menu: Option<SettingsMenu>,
    /// Open message boxes, oldest first; only the first is shown.
    boxes: Vec<(MessageBox, Purpose)>,
    host: Option<HostServerPanel>,
    load: Option<LoadGamePanel>,
    new_game: Option<NewGamePanel>,
    /// The full-screen preview of a submarine of the New Game panel.
    preview: Option<ScreenPreview>,
    /// Start commands for the round flow, taken by the menu loop.
    requests: Vec<super::flow::MenuRequest>,
    /// How the player goes online, taken by the menu loop.
    online: Option<super::online::Start>,
    /// Last enabling attempt per package manifest (`workshop-menu.md`
    /// §5.2).
    attempts: HashMap<PathBuf, EnablingAttempt>,
    /// The Mods tab while the settings menu is open.
    mods_page: Option<ModsPage>,
    dlcs: Option<super::dlc::Dlcs>,
    /// The Workshop in it, when there is a Steam library.
    workshop: Option<super::workshop::Workshop>,
    /// Output device, volumes, UI sounds and music.
    sound: SoundSystem,
    /// Microphone capture for the Audio tab's level meter, with the device
    /// name it was started for (`settings-menu.md` §5.1).
    capture: Option<(abyssal_audio::Capture, String)>,
    proxy: EventLoopProxy<UserEvent>,
}

impl Client {
    fn texts_for(settings: &Settings, texts: &abyssal_l10n::TextLibrary) -> (Texts, String) {
        let own = Localizer::new(settings.language.as_deref());
        let language = own.language().original.to_owned();
        (
            Texts {
                game: texts.store(&language),
                own,
            },
            language,
        )
    }

    fn resources(&self, language: String) -> UiResources {
        let g = &self.settings.graphics;
        UiResources {
            styles: Arc::clone(&self.styles),
            fonts: Arc::clone(&self.fonts),
            install_root: Arc::clone(&self.install_root),
            language,
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        }
    }

    fn build_menu(
        ui: &mut Ui,
        texts: &dyn MenuTexts,
        settings: &Settings,
        tutorials: &[TutorialInfo],
        credits: Option<&abyssal_xml::Element>,
        install_root: &Path,
    ) -> MainMenu {
        ui.clear();
        let resolver = abyssal_platform::CaseInsensitiveResolver::new();
        let resolve = |p: &str| resolver.resolve(&install_root.join(p)).map(|r| r.path);
        let v = abyssal_core::TARGET_GAME_VERSION;
        let language = ui.resources().language.clone();
        let data = MenuData {
            tutorials,
            completed: &settings.gameplay.completed_tutorials,
            credits,
            xml: XmlContext {
                language: &language,
                game_version: [v.major, v.minor, v.build, v.revision],
                dismissed: &[],
                resolve: &resolve,
            },
        };
        let mut menu = MainMenu::build(
            ui,
            texts,
            abyssal_core::ENGINE_VERSION,
            &v.to_string(),
            &data,
        );
        menu.tutorial_warning = settings.gameplay.tutorial_skip_warning;
        menu
    }

    /// Rebuilds every screen, keeping the open panel and settings tab
    /// (resolution, language or scale changes).
    fn rebuild(&mut self, size: (u32, u32), tab: Option<Tab>) -> anyhow::Result<()> {
        let (texts, language) = Self::texts_for(&self.settings, &self.content.texts);
        self.texts = texts;
        let pointer = self.ui.pointer();
        self.ui = Ui::new(self.resources(language), size)?;
        if let Some(p) = pointer {
            // The cursor stays where the mouse rests.
            self.ui.input(&InputEvent::PointerMoved(p));
        }
        let panel = self.menu.panel();
        self.menu = Self::build_menu(
            &mut self.ui,
            &self.texts,
            &self.settings,
            &self.content.tutorials,
            self.content.credits.as_ref(),
            &self.install_root,
        );
        if let Some(c) = system_clipboard() {
            self.ui.set_clipboard(c);
        }
        self.build_host();
        self.build_load();
        self.build_new_game();
        self.preview = None;
        let purposes: Vec<Purpose> = self.boxes.drain(..).map(|(_, p)| p).collect();
        self.settings_menu = None;
        let mut actions = Vec::new();
        self.menu.select(&mut self.ui, panel, &mut actions);
        self.menu_opened(&actions);
        if panel == Panel::Settings {
            self.open_settings(tab.unwrap_or(Tab::Graphics));
        }
        for purpose in purposes {
            self.show_box(purpose);
        }
        Ok(())
    }

    /// Builds the Host Server panel into its frame (`host-server-menu.md`).
    fn build_host(&mut self) {
        // Once a server has been started its settings are Abyssal's own.
        if let Some(defaults) = super::online::host_defaults(&self.settings_path) {
            self.content.host.defaults = defaults;
        }
        let Some(frame) = self.menu.panel_frame(Panel::HostServer) else {
            return;
        };
        let mut data = self.content.host.clone();
        data.ui_language = self.ui.resources().language.clone();
        self.host = Some(HostServerPanel::build(
            &mut self.ui,
            frame,
            &self.texts,
            &data,
        ));
    }

    fn load_data(&self, scan: bool) -> LoadData {
        LoadData {
            records: if scan {
                scan_saves(&self.content.save_folders)
            } else {
                Vec::new()
            },
            packages: self.content.packages.clone(),
            utc_offset: utc_offset(),
            folder: self
                .content
                .save_folders
                .first()
                .cloned()
                .unwrap_or_default(),
        }
    }

    /// Builds the Load Game panel (empty until it is opened).
    fn build_load(&mut self) {
        let Some(frame) = self.menu.panel_frame(Panel::LoadGame) else {
            return;
        };
        let data = self.load_data(false);
        self.load = Some(LoadGamePanel::build(&mut self.ui, frame, &self.texts, data));
    }

    /// Builds the New Game panel (`campaign-setup.md` §1.1).
    fn build_new_game(&mut self) {
        let Some(frame) = self.menu.panel_frame(Panel::NewGame) else {
            return;
        };
        let mut data = self.content.new_game.clone();
        data.settings = self.settings.campaign.clone();
        data.packages = self.content.packages.clone();
        data.save_folder = self
            .content
            .save_folders
            .first()
            .cloned()
            .unwrap_or_default();
        self.new_game = Some(NewGamePanel::build(&mut self.ui, frame, &self.texts, data));
    }

    fn handle_new_game(&mut self, actions: Vec<NewGameAction>) {
        for action in actions {
            match action {
                NewGameAction::SettingsChanged(s) => {
                    self.settings.campaign = *s;
                    if let Err(e) = self.settings.save(&self.settings_path) {
                        tracing::error!("{e}");
                    }
                }
                NewGameAction::Message(header, body) => {
                    self.show_box(Purpose::Message(header, body));
                }
                NewGameAction::Confirm(c) => self.show_box(Purpose::StartConfirm(c)),
                NewGameAction::Preview(index) => self.open_preview(index),
                NewGameAction::Start(request) => {
                    // The round flow continues (`campaign-setup.md` §7.2
                    // step 4, `round-flow.md` §2).
                    self.requests
                        .push(super::flow::MenuRequest::NewCampaign(request));
                }
            }
        }
    }

    /// Opens the full-screen preview of a submarine (`campaign-setup.md`
    /// §4.6).
    fn open_preview(&mut self, index: usize) {
        let Some(sub) = self.content.new_game.subs.get(index) else {
            return;
        };
        let source = PreviewSource {
            prefabs: Arc::clone(&self.content.prefabs),
            root: Arc::clone(&self.install_root),
        };
        let res = self.resources(self.ui.resources().language.clone());
        let size = self.ui.screen();
        match SubPreview::open(&source, res, size, &self.texts, &sub.info, sub.vanilla) {
            Ok(p) => {
                let mut p = ScreenPreview::new(p, &self.settings.controls);
                // The mouse may rest: the cursor shows at once.
                if let Some(at) = self.ui.pointer() {
                    p.event(&InputEvent::PointerMoved(at));
                }
                self.preview = Some(p);
            }
            Err(e) => tracing::error!("submarine preview: {e}"),
        }
    }

    /// One frame of the open preview.
    fn update_preview(&mut self, dt: f32) {
        let Some(p) = &mut self.preview else { return };
        let (closed, sounds) = p.update(&self.texts, dt);
        for s in sounds {
            self.sound.play_ui(s);
        }
        if closed {
            if let Some(at) = p.pointer() {
                self.ui.input(&InputEvent::PointerMoved(at));
            }
            self.preview = None;
        }
    }

    /// Opening steps the client runs for panels (`main-menu.md` §5.2).
    fn menu_opened(&mut self, actions: &[MenuAction]) {
        for action in actions {
            match action {
                MenuAction::HostServerOpened => self.refresh_host(),
                MenuAction::NewGameOpened => {
                    if let Some(n) = self.new_game.as_mut() {
                        n.open(&mut self.ui, &self.texts);
                    }
                }
                MenuAction::LoadGameOpened => {
                    let data = self.load_data(true);
                    if let Some(l) = self.load.as_mut() {
                        l.reload(&mut self.ui, &self.texts, data);
                    }
                }
                _ => {}
            }
        }
    }

    fn handle_load(&mut self, actions: Vec<LoadAction>) {
        for action in actions {
            match action {
                LoadAction::ShowFolder(folder) => {
                    if let Err(e) = open::that_detached(&folder) {
                        self.show_box(Purpose::ShowFolderError(
                            folder.display().to_string(),
                            e.to_string(),
                        ));
                    }
                }
                LoadAction::ConfirmDelete { path, name } => {
                    self.show_box(Purpose::DeleteSave(path, name));
                }
                LoadAction::Load { path, backup } => {
                    // `save-list.md` §3.12 step 2: read the backup, save to
                    // the main path; the round flow continues (`round-flow.md`
                    // §3).
                    let load = backup.map_or_else(
                        || path.clone(),
                        |n| abyssal_formats::save::write::backup_path(&path, n),
                    );
                    self.requests
                        .push(super::flow::MenuRequest::LoadSave { load, save: path });
                }
            }
        }
    }

    fn refresh_host(&mut self) {
        if let Some(h) = self.host.as_mut() {
            h.refresh_executables(&mut self.ui, &self.texts, &self.content.server_executables);
        }
    }

    fn handle_host(&mut self, actions: Vec<HostAction>) {
        for action in actions {
            match action {
                HostAction::Confirm(c) => self.show_box(Purpose::Host(c)),
                HostAction::Start(s) => {
                    self.online = Some(super::online::Start::Host(s));
                }
            }
        }
    }

    fn open_settings(&mut self, tab: Tab) {
        self.close_settings();
        let languages = self.content.texts.languages();
        let context = SettingsContext {
            resolutions: self.system.resolutions.clone(),
            displays: self.system.displays.clone(),
            languages,
            language: self.ui.resources().language.clone(),
            outputs: abyssal_audio::output_devices(),
            inputs: abyssal_audio::input_devices(),
        };
        self.settings_menu = Some(SettingsMenu::build(
            &mut self.ui,
            self.menu.settings_frame(),
            &self.texts,
            &self.settings,
            context,
            true,
            tab,
        ));
        self.build_mods_page();
        self.restart_capture();
    }

    /// (Re)starts the level meter's capture on the pending capture device;
    /// without a capture the pending voice mode becomes `Disabled`
    /// (`settings-menu.md` §5.1).
    fn restart_capture(&mut self) {
        self.capture = None;
        let Some(menu) = self.settings_menu.as_mut() else {
            return;
        };
        if abyssal_audio::input_devices().is_empty() {
            menu.capture_failed();
            return;
        }
        let device = menu.pending_capture_device().to_owned();
        match abyssal_audio::Capture::start(Some(&device)) {
            Ok(c) => self.capture = Some((c, device)),
            Err(e) => {
                tracing::warn!("audio capture: {e}");
                menu.capture_failed();
            }
        }
    }

    /// The Audio tab's level meter (`settings.md` §6.2).
    fn update_voice_meter(&mut self) {
        let Some(menu) = self.settings_menu.as_ref() else {
            return;
        };
        if self
            .capture
            .as_ref()
            .is_some_and(|(_, d)| d != menu.pending_capture_device())
        {
            self.restart_capture();
        }
        let Some(menu) = self.settings_menu.as_ref() else {
            return;
        };
        // UNVERIFIED: the meter is assumed to include the microphone volume.
        let gain = menu.pending().audio.microphone_volume.max(1e-6);
        let level = self
            .capture
            .as_ref()
            .map(|(c, _)| c.level_db() + 20.0 * gain.log10());
        menu.update_voice_meter(&mut self.ui, level);
    }

    /// Builds the Mods tab into its page (`workshop-menu.md` §3).
    fn build_mods_page(&mut self) {
        let Some(page) = self.settings_menu.as_ref().and_then(|m| m.page(Tab::Mods)) else {
            return;
        };
        let data = mods::mods_data(
            &self.content.mods,
            &self.attempts,
            &self.settings.game.mod_code,
            &self.ui.resources().styles.clone(),
            &self.texts,
        );
        // Without a library for this system the tab is that of a game without Steam (§10.2).
        let steam = self.settings.online.use_steam
            && super::steam::library(&self.content.install.root).is_some();
        self.workshop =
            steam.then(|| super::workshop::Workshop::new(&mut self.ui, page, &self.texts));
        let top = if steam {
            WorkshopPage::bar_height(&self.ui)
        } else {
            0
        };
        let mods = ModsPage::build_below(&mut self.ui, page, &self.texts, data, top);
        let place = self.settings_menu.as_ref().and_then(|m| m.page(Tab::Dlc));
        self.dlcs = place.map(|page| {
            super::dlc::Dlcs::build(
                (&mut self.ui, &self.texts),
                page,
                &self.content.install.root,
                &self.content.mods.packages,
                &mods,
            )
        });
        self.mods_page = Some(mods);
    }

    /// The Extra Content tab.
    fn update_dlcs(&mut self, events: &[abyssal_ui::UiEvent], seat: &super::steam::Seat, dt: f32) {
        let (Some(dlcs), Some(mods)) = (&mut self.dlcs, &mut self.mods_page) else {
            return;
        };
        let packages = &self.content.mods.packages;
        let at = (&mut self.ui, events, &self.texts as &dyn MenuTexts);
        if dlcs.update(at, seat, packages, mods, dt) {
            self.handle_mods(vec![ModsAction::Refresh]);
        }
    }

    /// Rebuilds the Mods tab's lists from the applied state (refresh).
    fn repopulate_mods(&mut self, after_apply: bool) {
        let data = mods::mods_data(
            &self.content.mods,
            &self.attempts,
            &self.settings.game.mod_code,
            &self.ui.resources().styles.clone(),
            &self.texts,
        );
        if let Some(page) = self.mods_page.as_mut() {
            page.populate(&mut self.ui, &self.texts, data, after_apply);
        }
    }

    /// The Workshop's part of the Mods tab; a mod that has come or gone is looked for on the disk.
    fn update_workshop(
        &mut self,
        events: &[abyssal_ui::UiEvent],
        seat: &mut super::steam::Seat,
        dt: f32,
    ) {
        let (Some(workshop), Some(mods)) = (&mut self.workshop, &self.mods_page) else {
            return;
        };
        let wanted = self.settings.online.use_steam;
        let root = &self.content.install.root;
        let changed = workshop.update(
            (&mut self.ui, events, &self.texts),
            mods.content(),
            seat,
            &|seat| seat.go_online(wanted, root),
            dt,
        );
        if changed {
            self.handle_mods(vec![ModsAction::Refresh]);
        }
    }

    fn handle_mods(&mut self, actions: Vec<ModsAction>) {
        for action in actions {
            match action {
                ModsAction::OpenFolder(folder) => {
                    if let Err(e) = open::that_detached(&folder) {
                        self.show_box(Purpose::ShowFolderError(
                            folder.display().to_string(),
                            e.to_string(),
                        ));
                    }
                }
                ModsAction::Refresh => {
                    // §5.1 step 2: rescan; vanished packages leave the
                    // applied set (not saved).
                    let stored = self
                        .content
                        .mods
                        .enabled
                        .stored_list(&self.content.install.root, &self.content.mods.packages);
                    match super::scan_mods(&self.content.install, &self.settings) {
                        Ok(mut state) => {
                            if let Some(e) = abyssal_content::EnabledSet::resolve(
                                Some(&stored),
                                &self.content.install.root,
                                &state.packages,
                            ) {
                                state.enabled = e;
                            }
                            // Load errors stay known for unchanged packages.
                            for (i, p) in state.packages.iter().enumerate() {
                                if let Some(old) = self
                                    .content
                                    .mods
                                    .packages
                                    .iter()
                                    .position(|o| o.manifest == p.manifest)
                                {
                                    state.fatal[i] = self.content.mods.fatal[old].clone();
                                }
                            }
                            self.content.mods = state;
                            self.repopulate_mods(false);
                        }
                        Err(e) => tracing::error!("rescanning packages: {e}"),
                    }
                }
                ModsAction::AutoOrder(on) => {
                    // §5.9: stored right away with the applied list.
                    self.content.mods.enabled.auto_order = on;
                    let stored = self
                        .content
                        .mods
                        .enabled
                        .stored_list(&self.content.install.root, &self.content.mods.packages);
                    self.settings.content_packages = Some(abyssal_launcher::to_settings(&stored));
                    if let Err(e) = self.settings.save(&self.settings_path) {
                        tracing::error!("{e}");
                    }
                }
                ModsAction::SavePreset {
                    name,
                    core,
                    regular,
                } => mods::save_preset(
                    &self.content.mods,
                    &self.content.install.root,
                    &name,
                    core,
                    &regular,
                ),
                ModsAction::ListPresets => {
                    let presets = mods::preset_infos(
                        &self.content.mods,
                        &self.content.install.root,
                        &self.texts,
                    );
                    if let Some(page) = self.mods_page.as_mut() {
                        page.open_load_dialog(&mut self.ui, &self.texts, presets);
                    }
                }
                ModsAction::DeletePreset(path) => {
                    mods::delete_preset(&path, &self.content.install.root)
                }
                ModsAction::DependencyInfo(index) => {
                    let rows = mods::dependency_rows(&self.content.mods, index);
                    if let Some(page) = self.mods_page.as_mut() {
                        page.open_dependency_info(&mut self.ui, &self.texts, index, rows);
                    }
                }
            }
        }
    }

    /// Applies the Mods tab's pending list (`workshop-menu.md` §7.2 step
    /// 5): sorts, refuses broken packages, stores the list and reloads the
    /// content. Returns true if the content was reloaded.
    fn apply_mods(&mut self) -> anyhow::Result<bool> {
        let Some(page) = self.mods_page.as_ref() else {
            return Ok(false);
        };
        if !page.has_changes(&self.ui) {
            return Ok(false);
        }
        let (core, regular) = page.pending(&self.ui);
        let auto_order = self.content.mods.enabled.auto_order;
        let fatal = self.content.mods.fatal.clone();
        let applied = abyssal_content::apply_mod_list(
            core,
            &regular,
            auto_order,
            &self.content.mods.packages,
            |i| fatal.get(i).cloned().unwrap_or_default(),
        );
        for (i, attempt) in &applied.attempts {
            if let Some(p) = self.content.mods.packages.get(*i) {
                self.attempts.insert(p.manifest.clone(), attempt.clone());
            }
        }
        for refused in &applied.refused {
            let name = self
                .content
                .mods
                .packages
                .get(refused.package)
                .map_or("?", |p| p.name.as_str());
            tracing::warn!(
                "package {name:?} refused: {:?} {:?}",
                refused.fatal_errors,
                refused.missing_dependencies
            );
        }
        for note in &applied.notes {
            tracing::warn!("{note}");
        }
        let stored = applied.stored_list(
            auto_order,
            &self.content.install.root,
            &self.content.mods.packages,
        );
        self.settings.content_packages = Some(abyssal_launcher::to_settings(&stored));
        if let Err(e) = self.settings.save(&self.settings_path) {
            tracing::error!("{e}");
        }
        self.reload_content()?;
        Ok(true)
    }

    /// Loads the content of the new enabled set and rebuilds every screen
    /// on the Mods tab.
    fn reload_content(&mut self) -> anyhow::Result<()> {
        let content = super::load_content(&self.content.install, &self.settings)?;
        self.styles = Arc::clone(&content.styles);
        self.fonts = Arc::clone(&content.fonts);
        self.install_root = Arc::from(content.install_root.as_path());
        self.sound.set_content(content.sounds.clone());
        self.content = content;
        let size = self.ui.screen();
        self.rebuild(size, Some(Tab::Mods))
    }

    /// Opens a message box for `purpose` (`gui-layout.md` §10.10).
    fn show_box(&mut self, purpose: Purpose) {
        let t = &self.texts;
        let (header, body, buttons, min) = match &purpose {
            Purpose::OpenLink(url) => {
                let mut body = t.game("openlinkinbrowserprompt").replace("[link]", url);
                if url.contains("wiki") {
                    body.push_str("\n\n");
                    body.push_str(&t.game("wikinotice"));
                }
                (String::new(), body, vec![t.game("Yes"), t.game("No")], None)
            }
            Purpose::TutorialWarning(_) => (
                String::new(),
                t.game("tutorialskipwarning"),
                vec![
                    t.game("tutorialwarningskiptutorials"),
                    t.game("tutorialwarningplaytutorials"),
                ],
                None,
            ),
            Purpose::Confirm(Confirm::ResetHints) => (
                t.game("ResetInGameHints"),
                t.game("ResetInGameHintsTooltip"),
                vec![t.game("Yes"), t.game("No")],
                None,
            ),
            Purpose::Confirm(Confirm::ClearServerFilters) => (
                t.game("clearserverlistfilters"),
                t.game("clearserverlistfiltersconfirmation"),
                vec![t.game("Ok"), t.game("Cancel")],
                Some([300, 175]),
            ),
            Purpose::Host(c) => {
                let (header, body, buttons) = c.texts(t);
                (header, body, buttons, None)
            }
            Purpose::ServerError(error) => (
                t.game("error"),
                t.own("server-start-failed", &[("error", error)]),
                vec![t.game("Ok")],
                None,
            ),
            Purpose::RoundError(error) => (
                t.game("error"),
                t.own("round-start-failed", &[("error", error)]),
                vec![t.game("Ok")],
                None,
            ),
            Purpose::DeleteSave(_, name) => (
                t.game("deletedialoglabel"),
                t.game("deletedialogquestion").replace("[file]", name),
                vec![t.game("Ok"), t.game("Cancel")],
                None,
            ),
            Purpose::Message(header, body) => {
                (t.game(header), t.game(body), vec![t.game("Ok")], None)
            }
            Purpose::StartConfirm(StartConfirm::MissingPackages(names)) => (
                t.game("ContentPackageMismatch"),
                t.game("ContentPackageMismatchWarning")
                    .replace("[requiredcontentpackages]", &names.join(", ")),
                vec![t.game("Yes"), t.game("No")],
                None,
            ),
            Purpose::StartConfirm(StartConfirm::Shuttle) => (
                t.game("ShuttleSelected"),
                t.game("ShuttleWarning"),
                vec![t.game("Yes"), t.game("No")],
                None,
            ),
            Purpose::ShowFolderError(folder, error) => (
                t.game("error"),
                t.game("showinfoldererror")
                    .replace("[folder]", folder)
                    .replace("[errormessage]", error),
                vec!["OK".to_owned()],
                None,
            ),
        };
        let mb = MessageBox::build(&mut self.ui, &header, &body, &buttons, min);
        mb.set_visible(&mut self.ui, self.boxes.is_empty());
        self.boxes.push((mb, purpose));
    }

    /// Handles a click on the shown message box.
    fn update_boxes(&mut self, events: &[abyssal_ui::UiEvent]) {
        let Some((mb, purpose)) = self.boxes.first() else {
            return;
        };
        let Some(button) = mb.clicked(events) else {
            return;
        };
        let purpose = purpose.clone();
        let (mb, _) = self.boxes.remove(0);
        mb.close(&mut self.ui);
        if let Some((next, _)) = self.boxes.first() {
            next.set_visible(&mut self.ui, true);
        }
        match purpose {
            Purpose::OpenLink(url) if button == 0 => {
                if let Err(e) = open::that_detached(&url) {
                    tracing::warn!("cannot open {url}: {e}");
                }
            }
            Purpose::OpenLink(_) => {}
            Purpose::TutorialWarning(target) => {
                // Either answer turns the warning off for good (§5.4).
                self.settings.gameplay.tutorial_skip_warning = false;
                self.menu.tutorial_warning = false;
                if let Err(e) = self.settings.save(&self.settings_path) {
                    tracing::error!("{e}");
                }
                let panel = if button == 0 {
                    target
                } else {
                    Some(Panel::Tutorials)
                };
                if panel.is_none() {
                    self.online = Some(super::online::Start::List);
                }
                if let Some(panel) = panel {
                    let mut actions = Vec::new();
                    self.menu.select(&mut self.ui, panel, &mut actions);
                    self.menu_opened(&actions);
                }
            }
            Purpose::Confirm(c) if button == 0 => {
                if c == Confirm::ResetHints {
                    self.settings.gameplay.ignored_hints.clear();
                    if let Err(e) = self.settings.save(&self.settings_path) {
                        tracing::warn!("cannot save the settings: {e}");
                    }
                } else {
                    // Abyssal keeps no server filter yet.
                    tracing::info!("{c:?}: nothing stored yet");
                }
            }
            Purpose::Confirm(_)
            | Purpose::RoundError(_)
            | Purpose::ServerError(_)
            | Purpose::ShowFolderError(..)
            | Purpose::Message(..) => {}
            Purpose::StartConfirm(_) => {
                let actions = match self.new_game.as_mut() {
                    Some(n) => n.answer(button == 0),
                    None => Vec::new(),
                };
                self.handle_new_game(actions);
            }
            Purpose::DeleteSave(path, _) if button == 0 => {
                if let Some(l) = self.load.as_mut() {
                    l.delete(&mut self.ui, &self.texts, &path);
                }
            }
            Purpose::DeleteSave(..) => {}
            Purpose::Host(c) => {
                let actions = match self.host.as_mut() {
                    Some(h) => h.answer(&mut self.ui, &c, button == 0),
                    None => Vec::new(),
                };
                self.handle_host(actions);
            }
        }
    }

    /// Escape closes an open-link prompt (`main-menu.md` §9).
    fn escape(&mut self) {
        // A focused text box only loses its focus (`host-server-menu.md`
        // §7.3).
        if self.ui.keyboard_focus().is_some() {
            self.ui.release_focus();
            return;
        }
        if matches!(self.boxes.first(), Some((_, Purpose::OpenLink(_)))) {
            let (mb, _) = self.boxes.remove(0);
            mb.close(&mut self.ui);
            if let Some((next, _)) = self.boxes.first() {
                next.set_visible(&mut self.ui, true);
            }
        }
    }

    fn close_settings(&mut self) {
        self.capture = None;
        // Undo a volume preview (audio.md §3.3).
        self.sound.apply(&self.settings.audio);
        // Pending mod-list changes are dropped (`workshop-menu.md` §7.4).
        self.mods_page = None;
        self.dlcs = None;
        self.workshop = None;
        self.ui.close_context_menu();
        if let Some(old) = self.settings_menu.take() {
            self.ui.remove(old.root());
        }
    }

    /// Makes applied settings current: saves them and updates what depends
    /// on them (`settings-menu.md` §11.2).
    fn apply(&mut self, mut new: Settings) -> anyhow::Result<()> {
        // The mod list belongs to the Mods tab, not to the menu's copy.
        new.content_packages = self.settings.content_packages.clone();
        let old = std::mem::replace(&mut self.settings, new);
        // Volumes always; the device only if its name changed (audio.md
        // §3.3, §6.4).
        self.sound.apply_new(&old.audio, &mut self.settings.audio);
        if let Err(e) = self.settings.save(&self.settings_path) {
            tracing::error!("{e}");
        }
        let (g, o) = (&self.settings.graphics, &old.graphics);
        if g.display_changed(o) {
            let _ = self
                .proxy
                .send_event(UserEvent::ApplyGraphics(Box::new(g.clone())));
        }
        let ui_changed = self.settings.language != old.language
            || g.hud_scale != o.hud_scale
            || g.inventory_scale != o.inventory_scale
            || g.text_scale != o.text_scale;
        if self.apply_mods()? {
            // Reloading rebuilt every screen already.
            return Ok(());
        }
        if ui_changed {
            let size = self.ui.screen();
            self.rebuild(size, Some(Tab::Gameplay))?;
        }
        Ok(())
    }
}

/// The main menu with nothing of it to be seen but its background, for the
/// screens that lie over it.
pub(crate) fn backdrop(
    ui: &mut Ui,
    texts: &dyn MenuTexts,
    settings: &Settings,
    install_root: &Path,
) -> MainMenu {
    let menu = Client::build_menu(ui, texts, settings, &[], None, install_root);
    menu.set_visible(ui, false);
    menu
}

/// What went wrong before the menu came back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// A round could not be started.
    Round(String),
    /// The player's server could not.
    Server(String),
}

/// Why the menu loop ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuExit {
    /// The round flow left the menu (a round loads).
    Flow,
    /// The player goes online ([`run`] puts how into `online`).
    Online,
    /// The submarine editor.
    SubEditor,
    /// The character editor.
    CharacterEditor,
    /// Quit was clicked.
    Quit,
    /// The window closed.
    Closed,
    /// The client failed.
    Failed(String),
}

/// Runs the main menu until the round flow leaves it, the window closes or
/// the GUI asks to quit. `error` is shown in a message box first (a round
/// that failed to start, ADR 0021 §6). The screens come back unless the
/// client failed before it was built.
pub fn run(
    screens: super::flow::Screens,
    flow: &mut super::flow::Flow,
    error: Option<Trouble>,
    online: &mut Option<super::online::Start>,
) -> (Option<super::flow::Screens>, MenuExit) {
    let super::flow::Screens {
        content,
        settings: start_settings,
        settings_path,
        system,
        size: start_size,
        rate_hz,
        sound: start_sound,
        mut steam,
        backdrop: _,
        summary: _,
        console_feed,
        input,
        mut frames,
        proxy,
        view,
    } = screens;
    let mut slot: Option<Client> = None;
    let result = (|| -> anyhow::Result<MenuExit> {
        let setup = ClientSetup {
            settings: start_settings,
            settings_path,
            system,
            size: start_size,
            rate_hz: rate_hz.clone(),
            sound: start_sound,
        };
        let rate = setup.rate_hz.clone();
        let (texts, language) = Client::texts_for(&setup.settings, &content.texts);
        // The debug console (`debug-console.md`): F3 on every screen.
        let items = super::console::item_list(&content, &texts.game);
        let mut console = super::console::build(
            &content,
            &setup.settings,
            &language,
            setup.size,
            false,
            &console_feed,
        )?;
        let mut overlay = super::console::Overlay::new(
            &content.fonts,
            &language,
            setup.size,
            &setup.settings,
            &content.install_root,
        );
        console_feed.recall_overlay(&mut overlay);
        let item_choices: Vec<String> = items
            .iter()
            .flat_map(|i| [i.name.clone(), i.identifier.clone()])
            .collect();
        let command_names: Vec<String> = console
            .core
            .commands()
            .iter()
            .map(|c| c.primary().to_owned())
            .collect();
        let styles = Arc::clone(&content.styles);
        let fonts = Arc::clone(&content.fonts);
        let install_root: Arc<Path> = Arc::from(Path::new(&content.install_root));
        let g = &setup.settings.graphics;
        let resources = UiResources {
            styles: Arc::clone(&styles),
            fonts: Arc::clone(&fonts),
            install_root: Arc::clone(&install_root),
            language,
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        };
        let mut ui = Ui::new(resources, setup.size)?;
        if let Some(c) = system_clipboard() {
            ui.set_clipboard(c);
        }
        let menu = Client::build_menu(
            &mut ui,
            &texts,
            &setup.settings,
            &content.tutorials,
            content.credits.as_ref(),
            &install_root,
        );
        let mut settings = setup.settings;
        let sound = match setup.sound {
            Some(mut s) => {
                s.set_game_music(None);
                s
            }
            None => SoundSystem::start(&mut settings.audio, content.sounds.clone()),
        };
        let client = slot.insert(Client {
            sound,
            settings,
            settings_path: setup.settings_path,
            system: setup.system,
            styles,
            fonts,
            install_root,
            content,
            texts,
            ui,
            menu,
            settings_menu: None,
            boxes: Vec::new(),
            host: None,
            load: None,
            new_game: None,
            preview: None,
            requests: Vec::new(),
            online: None,
            attempts: HashMap::default(),
            mods_page: None,
            dlcs: None,
            workshop: None,
            capture: None,
            proxy: proxy.clone(),
        });
        client.attempts = mods::initial_attempts(&client.content.mods);
        client.build_new_game();
        client.build_host();
        client.build_load();
        match error {
            Some(Trouble::Round(e)) => client.show_box(Purpose::RoundError(e)),
            Some(Trouble::Server(e)) => client.show_box(Purpose::ServerError(e)),
            None => {}
        }
        // The mouse may rest since the last screen: the cursor shows at
        // once.
        if let Some(ev) = input.pointer() {
            console.event(&ev);
            client.ui.input(&ev);
        }
        // The menu's textures and fonts, loaded in the background
        // (`play/warm.rs`).
        let language = client.ui.resources().language.clone();
        let menu_warm = super::warm::start(&client.content, &language, &mut client.ui, None);
        let mut next = Instant::now();
        let mut last = Instant::now();
        loop {
            // The round flow first (ADR 0021 §4: before anything else).
            flow.poll();
            if !matches!(
                flow.state(),
                super::flow::FlowState::MainMenu | super::flow::FlowState::PreparingSession
            ) {
                console_feed.keep(&console.core, &overlay);
                return Ok(MenuExit::Flow);
            }
            // While the session is prepared the menu stays drawn and
            // animated but ignores input (ADR 0021 decision 3).
            let blocked = flow.menu_input_blocked();
            loop {
                match input.try_recv() {
                    Ok(
                        InputEvent::Wheel(_)
                        | InputEvent::Text(_)
                        | InputEvent::Button { .. }
                        | InputEvent::Key { .. },
                    ) if blocked => {}
                    Ok(InputEvent::Resized(w, h))
                        if (w, h) != client.ui.screen() && w > 0 && h > 0 =>
                    {
                        // Screens rebuild on a resolution change
                        // (`main-menu.md` §7, `settings-menu.md` §1.3).
                        client.rebuild((w, h), None)?;
                        console.event(&InputEvent::Resized(w, h));
                    }
                    Ok(InputEvent::Barrier) => break,
                    Ok(event) => {
                        // The open console takes the keyboard and the mouse
                        // over its window; F3 always (§3.1).
                        if console.event(&event) {
                            continue;
                        }
                        if let InputEvent::Focused(focused) = event {
                            client.sound.set_focused(focused);
                        }
                        if let Some(p) = &mut client.preview {
                            p.event(&event);
                            continue;
                        }
                        if let InputEvent::Key {
                            key: abyssal_ui::Key::Escape,
                            pressed: true,
                            ..
                        } = &event
                        {
                            client.escape();
                        }
                        if let Some(m) = client.settings_menu.as_mut() {
                            m.input(&mut client.ui, &event, &client.texts);
                        }
                        client.ui.input(&event);
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(MenuExit::Closed),
                }
            }
            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f32();
            last = now;
            let events = client.ui.update(dt);
            client.update_boxes(&events);
            overlay.frame(dt);
            super::console::drain(&mut console, console_feed.log.as_ref());
            // The menu has no camera: no pause flag (§3.6).
            console.core.clear_pause();
            let provider = |command: &str| match command {
                "spawnitem" | "give" => Some(vec![item_choices.clone()]),
                "help" => Some(vec![command_names.clone()]),
                _ => None,
            };
            let out = console.update(dt, client.ui.keyboard_focus().is_some(), &provider);
            for sound in out.sounds {
                client.sound.play_ui(sound);
            }
            for inv in &out.invocations {
                super::console::run_menu(
                    &mut console,
                    &mut overlay,
                    inv,
                    &items,
                    &mut client.settings,
                    &client.settings_path,
                );
            }
            for action in client
                .menu
                .update(&mut client.ui, &events, dt, &client.texts)
            {
                match action {
                    MenuAction::Quit => return Ok(MenuExit::Quit),
                    MenuAction::SubEditor => return Ok(MenuExit::SubEditor),
                    MenuAction::CharacterEditor => return Ok(MenuExit::CharacterEditor),
                    MenuAction::OpenLink(url) => client.show_box(Purpose::OpenLink(url)),
                    MenuAction::TutorialWarning(target) => {
                        client.show_box(Purpose::TutorialWarning(target));
                    }
                    MenuAction::OpenSettings(tab) => {
                        client.open_settings(tab.and_then(Tab::from_id).unwrap_or(Tab::Graphics));
                    }
                    MenuAction::CloseSettings => client.close_settings(),
                    MenuAction::JoinServer => {
                        client.online = Some(super::online::Start::List);
                    }
                    MenuAction::HostServerOpened
                    | MenuAction::LoadGameOpened
                    | MenuAction::NewGameOpened => {
                        client.menu_opened(&[action]);
                    }
                }
            }
            let host_actions = match client.host.as_mut() {
                Some(h) => h.update(&mut client.ui, &events, &client.texts),
                None => Vec::new(),
            };
            client.handle_host(host_actions);
            let load_actions = match client.load.as_mut() {
                Some(l) => l.update(&mut client.ui, &events, &client.texts),
                None => Vec::new(),
            };
            client.handle_load(load_actions);
            let new_game_actions = match client.new_game.as_mut() {
                Some(n) => n.update(&mut client.ui, &events, dt, &client.texts),
                None => Vec::new(),
            };
            client.handle_new_game(new_game_actions);
            client.update_preview(dt);
            let mods_actions = match client.mods_page.as_mut() {
                Some(p) => p.update(&mut client.ui, &events, &client.texts),
                None => Vec::new(),
            };
            client.handle_mods(mods_actions);
            client.update_workshop(&events, &mut steam, dt);
            client.update_dlcs(&events, &steam, dt);
            if let (Some(menu), Some(page)) = (client.settings_menu.as_mut(), &client.mods_page) {
                menu.set_mods_changed(page.has_changes(&client.ui));
            }
            let actions = match client.settings_menu.as_mut() {
                Some(m) => m.update(&mut client.ui, &events, &client.texts),
                None => Vec::new(),
            };
            for action in actions {
                match action {
                    SettingsAction::Close => {
                        client.close_settings();
                        let mut ignored = Vec::new();
                        client
                            .menu
                            .select(&mut client.ui, Panel::None, &mut ignored);
                    }
                    SettingsAction::Apply(settings) => client.apply(*settings)?,
                    SettingsAction::Confirm(c) => client.show_box(Purpose::Confirm(c)),
                    SettingsAction::RefreshAudioDevices => {
                        if let Some(m) = client.settings_menu.as_mut() {
                            m.rebuild_audio(
                                &mut client.ui,
                                &client.texts,
                                abyssal_audio::output_devices(),
                                abyssal_audio::input_devices(),
                            );
                        }
                        client.restart_capture();
                    }
                }
            }
            if client.sound.check_device(&mut client.settings.audio) {
                let name = client.settings.audio.output_device.clone();
                if let Some(m) = client.settings_menu.as_mut() {
                    m.output_device_replaced(
                        &mut client.ui,
                        &client.texts,
                        &name,
                        abyssal_audio::output_devices(),
                        abyssal_audio::input_devices(),
                    );
                }
            }
            client.update_voice_meter();
            // Live volume preview while the settings menu is open.
            if let Some(m) = client.settings_menu.as_ref() {
                let audio = m.pending().audio.clone();
                client.sound.apply(&audio);
            }
            for sound in client.ui.take_sounds() {
                client.sound.play_ui(sound);
            }
            client.sound.update(dt);
            if let Some(start) = client.online.take() {
                console_feed.keep(&console.core, &overlay);
                *online = Some(start);
                return Ok(MenuExit::Online);
            }
            // Start commands go to the round flow (`campaign-setup.md` §7.2
            // step 4, `save-list.md` §3.12).
            for request in std::mem::take(&mut client.requests) {
                super::flow::send_menu_request(flow, request, &client.content, &client.settings);
            }
            let mut list = UiDrawList::new(client.ui.screen());
            list.warm = menu_warm.clone();
            client.menu.draw_background(&mut client.ui, &mut list);
            // Custom components: the New Game crew portraits and swatches
            // (`campaign-setup.md` §6.3.1, §6.6).
            let new_game = &client.new_game;
            let mut part = |ui: &mut Ui, id: abyssal_ui::NodeId, list: &mut UiDrawList| {
                if let Some(n) = new_game {
                    n.draw_custom(ui, id, list);
                }
            };
            match &mut client.preview {
                // It draws the cursor.
                Some(p) => {
                    client.ui.draw_layers(&mut list, &mut part);
                    p.draw(&mut list);
                }
                None => client.ui.draw_with(&mut list, &mut part),
            }
            overlay.draw(&mut list);
            console.draw(&mut list);
            frames.write(super::render::Frame {
                ui: list,
                world: None,
                loading: false,
                videos: Vec::new(),
            });

            next += rate.tick();
            let now = Instant::now();
            match next.checked_duration_since(now) {
                Some(wait) => std::thread::sleep(wait),
                // Fell behind (e.g. suspended): do not try to catch up.
                None => next = now,
            }
        }
    })();
    let exit = result.unwrap_or_else(|e| MenuExit::Failed(format!("{e:#}")));
    let screens = slot.map(|client| super::flow::Screens {
        size: client.ui.screen(),
        content: client.content,
        settings: client.settings,
        settings_path: client.settings_path,
        system: client.system,
        rate_hz,
        // The menu's music plays on until the game screen's fits better.
        sound: Some(client.sound),
        steam,
        backdrop: None,
        summary: None,
        console_feed,
        input,
        frames,
        proxy,
        view,
    });
    (screens, exit)
}

#[cfg(test)]
#[path = "preview_tests.rs"]
mod preview_tests;
#[cfg(test)]
#[path = "settings_tests.rs"]
mod settings_tests;
