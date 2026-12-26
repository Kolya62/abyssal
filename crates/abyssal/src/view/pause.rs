// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The game screen's pause menu: the entries of the round's mode (the
//! editor test mode or the single-player campaign), the in-game settings
//! overlay with its apply path, UI sounds, and the exits.
//! Rules: docs/specs/pause-menu.md (§12 for what the view does differently),
//! docs/specs/settings-menu.md §1.2 and §11, docs/specs/round-flow.md §14.

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_config::Settings;
use abyssal_l10n::TextStore;
use abyssal_l10n::fluent::Localizer;
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::pause_menu::{
    Entry, EscapeStep, MenuContext, MenuScreen, PauseMenu, SessionMode,
};
use abyssal_ui::screens::settings_menu::{Confirm, SettingsAction, SettingsContext};
use abyssal_ui::{InputEvent, NodeId, Ui, UiDrawList, UiEvent, UiResources};
use winit::event_loop::EventLoopProxy;

use crate::play::UserEvent;
use crate::play::client::System;
use crate::play::sound::SoundSystem;

/// Game texts (pinned, `texts.md` §3.2) and Abyssal's own strings.
struct Texts {
    game: TextStore,
    own: Localizer,
}

impl MenuTexts for Texts {
    fn game(&self, key: &str) -> String {
        self.game
            .get_pinned(key)
            .map_or_else(|| key.to_owned(), abyssal_l10n::unescape)
    }

    fn own(&self, key: &str, args: &[(&str, &str)]) -> String {
        self.own.tr_args(key, args)
    }

    fn game_opt(&self, key: &str) -> Option<String> {
        self.game.get_pinned(key).map(abyssal_l10n::unescape)
    }
}

/// `play --sub` is the editor test mode without an editor to return to
/// (`pause-menu.md` §12, D2).
#[cfg(test)]
pub const TEST_MODE: SessionMode = SessionMode::Test { editor: false };

/// Tags of the settings confirmation boxes.
const RESET_HINTS: u32 = 0;
const CLEAR_FILTERS: u32 = 1;

/// What a frame of the pause menu tells the view.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PauseFrame {
    /// "Main Menu" was confirmed: leave the view for the main menu
    /// (`round-flow.md` §14.3).
    pub quit_to_menu: bool,
    /// "Quit the game" was confirmed (Abyssal deviation).
    pub quit_game: bool,
    /// "Retry" was confirmed (`round-flow.md` §14.2).
    pub retry: bool,
    /// "Save and Quit" was confirmed (`round-flow.md` §14.1).
    pub save_quit: bool,
    /// "Return to server lobby" was confirmed: the round goes on without
    /// this player.
    pub server_lobby: bool,
    /// Back to the editor that this round is a test of.
    pub to_editor: bool,
    /// "End round" was confirmed (multiplayer).
    pub end_round: bool,
    /// What happened to the menu's controls, for those of mods.
    pub events: Vec<UiEvent>,
}

/// The pause menu of the submarine view.
pub struct PauseView {
    menu: PauseMenu,
    texts: Texts,
    /// The settings in effect (changed by the overlay's Apply).
    settings: Settings,
    settings_path: Option<PathBuf>,
    system: System,
    languages: Vec<(String, String)>,
}

impl PauseView {
    /// A closed menu.
    pub fn new(
        content: &crate::play::Content,
        settings: &Settings,
        settings_path: Option<PathBuf>,
        system: System,
        size: (u32, u32),
        session: SessionMode,
    ) -> anyhow::Result<Self> {
        let context = MenuContext {
            screen: MenuScreen::Game,
            session: Some(session),
        };
        Self::with(content, settings, settings_path, system, size, context)
    }

    /// The menu of the submarine editor (`sub-editor/01-screen.md` §21).
    pub fn for_editor(
        content: &crate::play::Content,
        settings: &Settings,
        settings_path: Option<PathBuf>,
        system: System,
        size: (u32, u32),
    ) -> anyhow::Result<Self> {
        let context = MenuContext {
            screen: MenuScreen::SubEditor,
            session: None,
        };
        Self::with(content, settings, settings_path, system, size, context)
    }

    fn with(
        content: &crate::play::Content,
        settings: &Settings,
        settings_path: Option<PathBuf>,
        system: System,
        size: (u32, u32),
        context: MenuContext,
    ) -> anyhow::Result<Self> {
        let own = Localizer::new(settings.language.as_deref());
        let language = own.language().original.to_owned();
        let texts = Texts {
            game: content.texts.store(&language),
            own,
        };
        let g = &settings.graphics;
        let resources = UiResources {
            styles: Arc::clone(&content.styles),
            fonts: Arc::clone(&content.fonts),
            install_root: Arc::from(content.install_root.as_path()),
            language,
            hud_scale: g.hud_scale,
            inventory_scale: g.inventory_scale,
            text_scale: g.text_scale,
        };
        let languages = content.texts.languages();
        Ok(Self {
            menu: PauseMenu::new(resources, size, context)?,
            texts,
            settings: settings.clone(),
            settings_path,
            system,
            languages,
        })
    }

    /// The round's mode as it is now: missions can forbid saving
    /// (`missions.md` §3.5) until they are completed.
    pub fn set_session(&mut self, session: SessionMode) {
        self.menu.set_context(MenuContext {
            screen: MenuScreen::Game,
            session: Some(session),
        });
    }

    /// The settings in effect.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The menu or the settings overlay is shown and takes the input
    /// (`pause-menu.md` §4).
    pub fn blocks_input(&self) -> bool {
        self.menu.blocks_input()
    }

    /// The menu itself is open.
    pub fn menu_open(&self) -> bool {
        self.menu.is_open()
    }

    /// The open menu and its column of buttons ([`PauseMenu::parts`]).
    pub fn menu_parts(&self) -> Option<(NodeId, NodeId)> {
        self.menu.parts()
    }

    /// The menu's GUI tree.
    pub fn ui(&self) -> &Ui {
        self.menu.ui()
    }

    /// The menu's GUI tree, for controls of mods.
    pub fn ui_mut(&mut self) -> &mut Ui {
        self.menu.ui_mut()
    }

    /// Mods have added buttons to the menu.
    pub fn grow_menu(&mut self) {
        self.menu.grow();
    }

    /// The settings overlay is open.
    pub fn settings_open(&self) -> bool {
        self.menu.settings_open()
    }

    /// The world is paused (§4; the test mode is single player).
    pub fn pauses_game(&self) -> bool {
        self.menu.pauses_game()
    }

    /// Whether `ev` belongs to the menu only: while it is shown, presses,
    /// typing and mouse movement do not reach the HUDs and the world;
    /// releases still do, so nothing stays held.
    pub fn captures(&self, ev: &InputEvent) -> bool {
        self.blocks_input()
            && matches!(
                ev,
                InputEvent::PointerMoved(_)
                    | InputEvent::Wheel(_)
                    | InputEvent::Text(_)
                    | InputEvent::Button { pressed: true, .. }
                    | InputEvent::Key { pressed: true, .. }
            )
    }

    /// Feeds one window event.
    pub fn event(&mut self, ev: &InputEvent) {
        self.menu.event(ev, &self.texts);
    }

    /// Escape after the view's own chain found nothing to close
    /// (`pause-menu.md` §2 case 11): opens the menu.
    pub fn toggle(&mut self) {
        self.menu.toggle(&self.texts);
    }

    /// Escape while the menu or the overlay is shown (§2): `blocked` = a
    /// health window or an item interface keeps Escape.
    pub fn escape(&mut self, blocked: bool) -> EscapeStep {
        self.menu.escape(blocked, &self.texts)
    }

    /// The window lost the focus (§3.2): release builds open the menu when
    /// the setting asks for it and nothing pauses the game yet.
    pub fn focus_lost(&mut self, already_paused: bool) {
        if !cfg!(debug_assertions)
            && self.settings.gameplay.pause_on_focus_lost
            && !already_paused
            && !self.blocks_input()
        {
            self.menu.toggle(&self.texts);
        }
    }

    /// One frame: the menu's buttons and the overlay's actions.
    pub fn update(
        &mut self,
        dt: f32,
        sound: &mut SoundSystem,
        proxy: &EventLoopProxy<UserEvent>,
    ) -> PauseFrame {
        let mut frame = PauseFrame::default();
        let mut out = self.menu.update(dt, &self.texts);
        frame.events = std::mem::take(&mut out.events);
        for s in &out.sounds {
            sound.play_ui(*s);
        }
        match out.chosen {
            Some(Entry::Settings) => {
                let context = self.settings_context();
                self.menu
                    .open_settings(&self.settings, context, &self.texts);
            }
            Some(Entry::Quit) => frame.quit_to_menu = true,
            Some(Entry::QuitGame) => frame.quit_game = true,
            Some(Entry::Retry) => frame.retry = true,
            Some(Entry::SaveQuit) => frame.save_quit = true,
            Some(Entry::ServerLobby) => frame.server_lobby = true,
            Some(Entry::EndRound) => frame.end_round = true,
            Some(Entry::ReturnToEditor) => frame.to_editor = true,
            Some(Entry::Resume) | None => {}
        }
        for action in out.settings {
            match action {
                // Undo a volume preview (SM §11.3).
                SettingsAction::Close => sound.apply(&self.settings.audio),
                SettingsAction::Apply(new) => self.apply(*new, sound, proxy),
                SettingsAction::Confirm(c) => self.confirm(c),
                SettingsAction::RefreshAudioDevices => self.menu.rebuild_audio(
                    &self.texts,
                    abyssal_audio::output_devices(),
                    abyssal_audio::input_devices(),
                ),
            }
        }
        if let Some((tag, 0)) = out.box_answer {
            if tag == RESET_HINTS {
                self.change_gameplay(|g| g.ignored_hints.clear());
            } else {
                // Abyssal keeps no server filters yet.
                tracing::info!("settings confirmation {tag}: nothing stored yet");
            }
        }
        // Live volume preview while the overlay is open (SM §11.4).
        if let Some(pending) = self.menu.settings_pending() {
            sound.apply(&pending.audio);
        }
        frame
    }

    /// The gameplay settings in effect.
    pub fn gameplay(&self) -> &abyssal_config::GameplaySettings {
        &self.settings.gameplay
    }

    /// Changes and saves gameplay settings outside the settings overlay
    /// (the tick boxes of a hint).
    pub fn change_gameplay(&mut self, change: impl FnOnce(&mut abyssal_config::GameplaySettings)) {
        change(&mut self.settings.gameplay);
        if let Some(path) = &self.settings_path
            && let Err(e) = self.settings.save(path)
        {
            tracing::warn!("cannot save the settings: {e}");
        }
    }

    /// Draws the menu or the overlay (above the HUD, `pause-menu.md` §10).
    pub fn draw(&mut self, list: &mut UiDrawList) {
        self.menu.draw(list);
    }

    /// Draws the cursor while the menu or the overlay is shown.
    pub fn draw_cursor(&mut self, list: &mut UiDrawList) {
        self.menu.draw_cursor(list);
    }

    fn settings_context(&self) -> SettingsContext {
        SettingsContext {
            resolutions: self.system.resolutions.clone(),
            displays: self.system.displays.clone(),
            languages: self.languages.clone(),
            language: self.menu.ui().resources().language.clone(),
            outputs: abyssal_audio::output_devices(),
            inputs: abyssal_audio::input_devices(),
        }
    }

    fn confirm(&mut self, c: Confirm) {
        let t = &self.texts;
        let (tag, header, body, buttons) = match c {
            Confirm::ResetHints => (
                RESET_HINTS,
                t.game("ResetInGameHints"),
                t.game("ResetInGameHintsTooltip"),
                [t.game("Yes"), t.game("No")],
            ),
            Confirm::ClearServerFilters => (
                CLEAR_FILTERS,
                t.game("clearserverlistfilters"),
                t.game("clearserverlistfiltersconfirmation"),
                [t.game("Ok"), t.game("Cancel")],
            ),
        };
        self.menu.show_box(tag, &header, &body, &buttons);
    }

    /// Makes applied settings current (SM §11.2) as far as the view can
    /// without rebuilding its HUDs (`pause-menu.md` §12).
    fn apply(
        &mut self,
        mut new: Settings,
        sound: &mut SoundSystem,
        proxy: &EventLoopProxy<UserEvent>,
    ) {
        // The mod list belongs to the Mods tab, which the overlay does not
        // edit.
        new.content_packages = self.settings.content_packages.clone();
        let old = std::mem::replace(&mut self.settings, new);
        sound.apply_new(&old.audio, &mut self.settings.audio);
        if let Some(path) = &self.settings_path
            && let Err(e) = self.settings.save(path)
        {
            tracing::warn!("cannot save the settings: {e}");
        }
        let (g, o) = (&self.settings.graphics, &old.graphics);
        if g.display_changed(o) {
            let _ = proxy.send_event(UserEvent::ApplyGraphics(Box::new(g.clone())));
        }
        if self.settings.language != old.language
            || g.hud_scale != o.hud_scale
            || g.inventory_scale != o.inventory_scale
            || g.text_scale != o.text_scale
            || self.settings.controls != old.controls
        {
            tracing::info!(
                "language, scale and key binding changes apply the next time the view starts"
            );
        }
        self.menu.settings_applied(&self.settings);
    }
}
