// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The client thread: owns the GUI, updates it at the display's refresh rate
//! and publishes a draw list after every update. The simulation, once it
//! exists, steps at the original's fixed 60 Hz inside this loop
//! (`docs/adr/0005-client-threads-and-ui-draw-lists.md`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use abyssal_config::Settings;
use abyssal_font::FontDef;
use abyssal_l10n::fluent::Localizer;
use abyssal_l10n::{TextFile, TextStore};
use abyssal_ui::screens::main_menu::{MainMenu, MenuAction, MenuTexts, Panel};
use abyssal_ui::screens::settings_menu::{SettingsAction, SettingsContext, SettingsMenu, Tab};
use abyssal_ui::{InputEvent, StyleRegistry, Ui, UiDrawList, UiResources};
use crossbeam_channel::{Receiver, TryRecvError};
use winit::event_loop::EventLoopProxy;

use super::{Content, UserEvent};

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
    pub rate_hz: u32,
}

/// Game texts of the active language plus abyssal's own strings.
struct Texts {
    game: TextStore,
    own: Localizer,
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
}

/// The client's screens and the data to rebuild them.
struct Client {
    settings: Settings,
    settings_path: PathBuf,
    system: System,
    styles: Arc<StyleRegistry>,
    fonts: Arc<HashMap<&'static str, FontDef>>,
    install_root: Arc<Path>,
    text_files: Vec<TextFile>,
    texts: Texts,
    ui: Ui,
    menu: MainMenu,
    settings_menu: Option<SettingsMenu>,
    proxy: EventLoopProxy<UserEvent>,
}

impl Client {
    fn texts_for(settings: &Settings, files: &[TextFile]) -> (Texts, String) {
        let own = Localizer::new(settings.language.as_deref());
        let language = own.language().original.to_owned();
        (
            Texts {
                game: TextStore::build(files, &language),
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

    fn build_menu(ui: &mut Ui, texts: &Texts) -> MainMenu {
        ui.clear();
        MainMenu::build(
            ui,
            texts,
            abyssal_core::ENGINE_VERSION,
            &abyssal_core::version::SUPPORTED_GAME_VERSIONS[0].to_string(),
        )
    }

    /// Rebuilds every screen, keeping the open panel and settings tab
    /// (resolution, language or scale changes).
    fn rebuild(&mut self, size: (u32, u32), tab: Option<Tab>) -> anyhow::Result<()> {
        let (texts, language) = Self::texts_for(&self.settings, &self.text_files);
        self.texts = texts;
        self.ui = Ui::new(self.resources(language), size)?;
        let panel = self.menu.panel();
        self.menu = Self::build_menu(&mut self.ui, &self.texts);
        self.settings_menu = None;
        let mut ignored = Vec::new();
        self.menu.select(&mut self.ui, panel, &mut ignored);
        if panel == Panel::Settings {
            self.open_settings(tab.unwrap_or(Tab::Graphics));
        }
        Ok(())
    }

    fn open_settings(&mut self, tab: Tab) {
        self.close_settings();
        let languages = abyssal_l10n::languages(&self.text_files)
            .into_iter()
            .map(|(id, info)| (id, info.translated_name))
            .collect();
        let context = SettingsContext {
            resolutions: self.system.resolutions.clone(),
            displays: self.system.displays.clone(),
            languages,
            language: self.ui.resources().language.clone(),
            outputs: Vec::new(),
            inputs: Vec::new(),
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
    }

    fn close_settings(&mut self) {
        if let Some(old) = self.settings_menu.take() {
            self.ui.remove(old.root());
        }
    }

    /// Makes applied settings current: saves them and updates what depends
    /// on them (`settings-menu.md` §11.2).
    fn apply(&mut self, new: Settings) -> anyhow::Result<()> {
        let old = std::mem::replace(&mut self.settings, new);
        if let Err(e) = self.settings.save(&self.settings_path) {
            tracing::error!("{e}");
        }
        let (g, o) = (&self.settings.graphics, &old.graphics);
        if g.width != o.width
            || g.height != o.height
            || g.display_mode != o.display_mode
            || g.display != o.display
            || g.vsync != o.vsync
            || g.frame_limit != o.frame_limit
        {
            let _ = self
                .proxy
                .send_event(UserEvent::ApplyGraphics(Box::new(g.clone())));
        }
        let ui_changed = self.settings.language != old.language
            || g.hud_scale != o.hud_scale
            || g.inventory_scale != o.inventory_scale
            || g.text_scale != o.text_scale;
        if ui_changed {
            let size = self.ui.screen();
            self.rebuild(size, Some(Tab::Gameplay))?;
        }
        Ok(())
    }
}

/// Runs until the main thread drops its sender or the GUI asks to quit.
pub fn run(
    content: Content,
    setup: ClientSetup,
    input: Receiver<InputEvent>,
    mut frames: triple_buffer::Input<UiDrawList>,
    proxy: EventLoopProxy<UserEvent>,
) {
    let result = (|| -> anyhow::Result<()> {
        let tick = Duration::from_secs_f64(1.0 / f64::from(setup.rate_hz.max(1)));
        let (texts, language) = Client::texts_for(&setup.settings, &content.text_files);
        let styles = Arc::new(content.styles);
        let fonts = Arc::new(content.fonts);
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
        let menu = Client::build_menu(&mut ui, &texts);
        let mut client = Client {
            settings: setup.settings,
            settings_path: setup.settings_path,
            system: setup.system,
            styles,
            fonts,
            install_root,
            text_files: content.text_files,
            texts,
            ui,
            menu,
            settings_menu: None,
            proxy: proxy.clone(),
        };
        let mut next = Instant::now();
        let mut last = Instant::now();
        loop {
            loop {
                match input.try_recv() {
                    Ok(InputEvent::Resized(w, h))
                        if (w, h) != client.ui.screen() && w > 0 && h > 0 =>
                    {
                        // Screens rebuild on a resolution change
                        // (`main-menu.md` §7, `settings-menu.md` §1.3).
                        client.rebuild((w, h), None)?;
                    }
                    Ok(InputEvent::Barrier) => break,
                    Ok(event) => {
                        if let Some(m) = client.settings_menu.as_mut() {
                            m.input(&mut client.ui, &event, &client.texts);
                        }
                        client.ui.input(&event);
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(()),
                }
            }
            let now = Instant::now();
            let dt = now.duration_since(last).as_secs_f32();
            last = now;
            let events = client.ui.update(dt);
            for action in client.menu.update(&mut client.ui, &events, dt) {
                match action {
                    MenuAction::Quit => return Ok(()),
                    MenuAction::OpenLink(url) => {
                        tracing::info!("open link {url}: not implemented yet");
                    }
                    MenuAction::OpenSettings(tab) => {
                        client.open_settings(tab.and_then(Tab::from_id).unwrap_or(Tab::Graphics));
                    }
                    MenuAction::CloseSettings => client.close_settings(),
                }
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
                }
            }
            // Sounds are played once the audio engine exists.
            client.ui.take_sounds();
            let mut list = UiDrawList::new(client.ui.screen());
            client.menu.draw_background(&mut client.ui, &mut list);
            client.ui.draw(&mut list);
            frames.write(list);

            next += tick;
            let now = Instant::now();
            match next.checked_duration_since(now) {
                Some(wait) => std::thread::sleep(wait),
                // Fell behind (e.g. suspended): do not try to catch up.
                None => next = now,
            }
        }
    })();
    let _ = proxy.send_event(UserEvent::Exit(result.err().map(|e| format!("{e:#}"))));
}
