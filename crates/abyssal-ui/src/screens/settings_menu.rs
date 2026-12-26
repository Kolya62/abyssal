// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The settings menu.
//! Rules: `docs/specs/settings-menu.md`, values `docs/specs/settings.md`.
//! Abyssal deviations: the analytics row is replaced by the remote-content
//! opt-in (`docs/adr/0006-remote-content-opt-in.md`).

use abyssal_config::keys::{INPUT_TYPES, INVENTORY_DEFAULTS};
use abyssal_config::{
    AntiAliasing, DisplayMode, EnemyHealthBars, InteractionLabels, LosMode, Settings,
    UNLIMITED_LIGHTS, VoiceMode, WorldResolution,
};

use crate::color::Color;
use crate::input::{InputEvent, MouseButton};
use crate::rect::{Anchor, ScaleBasis};
use crate::screens::main_menu::MenuTexts;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent};

/// Lists the menu offers that come from the system, not from settings.
#[derive(Debug, Clone, Default)]
pub struct SettingsContext {
    /// Resolutions of the current monitor (already filtered and sorted,
    /// `settings.md` §7.1).
    pub resolutions: Vec<(u32, u32)>,
    /// Monitor names, index 0 first.
    pub displays: Vec<String>,
    /// Languages: identifier and translated name.
    pub languages: Vec<(String, String)>,
    /// The language in use (shown when the settings name none).
    pub language: String,
    /// Audio output devices.
    pub outputs: Vec<String>,
    /// Audio capture devices.
    pub inputs: Vec<String>,
}

/// The tabs, in the original's order (`settings-menu.md` §2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    /// Graphics.
    Graphics,
    /// Audio and voice chat.
    AudioAndVC,
    /// Controls.
    Controls,
    /// Gameplay and UI.
    Gameplay,
    /// Mods.
    Mods,
    /// Mod settings.
    ModSettings,
    /// Extra content (main menu only).
    Dlc,
}

impl Tab {
    fn id(self) -> &'static str {
        match self {
            Self::Graphics => "Graphics",
            Self::AudioAndVC => "AudioAndVC",
            Self::Controls => "Controls",
            Self::Gameplay => "Gameplay",
            Self::Mods => "Mods",
            Self::ModSettings => "ModSettings",
            Self::Dlc => "DLC",
        }
    }

    /// Parses a tab id (`"Mods"`, `"DLC"`, …).
    pub fn from_id(id: &str) -> Option<Self> {
        [
            Self::Graphics,
            Self::AudioAndVC,
            Self::Controls,
            Self::Gameplay,
            Self::Mods,
            Self::ModSettings,
            Self::Dlc,
        ]
        .into_iter()
        .find(|t| t.id().eq_ignore_ascii_case(id))
    }
}

/// What the menu asks the client to do.
#[derive(Debug, Clone, PartialEq)]
pub enum SettingsAction {
    /// Make these settings current and save them.
    Apply(Box<Settings>),
    /// Close the menu.
    Close,
    /// Ask for confirmation of an immediate action (§7).
    Confirm(Confirm),
    /// "RefreshAudioDevices": read the device lists again and call
    /// [`SettingsMenu::rebuild_audio`] (§5.1).
    RefreshAudioDevices,
}

/// Immediate actions behind a confirmation box (`settings-menu.md` §7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    /// `ResetInGameHints`.
    ResetHints,
    /// `clearserverlistfilters`.
    ClearServerFilters,
}

/// A slider row: value range, positions and label format.
#[derive(Debug, Clone, Copy)]
struct SliderSpec {
    min: f32,
    max: f32,
    positions: u32,
    label: Label,
    field: Field,
}

#[derive(Debug, Clone, Copy)]
enum Label {
    Percent,
    Integer,
    Lights,
    Millis,
    None,
}

/// A setting a control edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Field {
    Resolution,
    DisplayMode,
    Display,
    VSync,
    CompressTextures,
    Los,
    LightMapScale,
    LightLimit,
    RadialDistortion,
    ChromaticAberration,
    AntiAliasing,
    WorldResolution,
    Mipmaps,
    Particles,
    Output,
    Input,
    SoundVolume,
    MusicVolume,
    UiVolume,
    MuteOnFocusLost,
    DynamicRange,
    VoiceVolume,
    DirectionalVoice,
    VoipAttenuation,
    VoiceMode,
    NoiseGate,
    MicVolume,
    Cutoff,
    AimAssist,
    MouseLook,
    Language,
    PauseOnFocusLost,
    DisableHints,
    SpeechBubbles,
    HealthBars,
    InteractionLabels,
    HudScale,
    InventoryScale,
    TextScale,
    RemoteContent,
    UseSteam,
    Achievements,
}

impl Field {
    fn get(self, s: &Settings) -> f32 {
        let g = &s.graphics;
        let a = &s.audio;
        match self {
            Self::LightMapScale => g.lightmap_scale,
            Self::LightLimit => g.visible_light_limit as f32,
            Self::Particles => g.particle_limit as f32,
            Self::SoundVolume => a.sound_volume,
            Self::MusicVolume => a.music_volume,
            Self::UiVolume => a.ui_volume,
            Self::VoiceVolume => a.voice_chat_volume,
            Self::MicVolume => a.microphone_volume,
            Self::Cutoff => a.voice_chat_cutoff_prevention as f32,
            // Shown as the slider position p, threshold = −100 + 100·√p
            // (`settings.md` §6.2).
            Self::NoiseGate => ((a.noise_gate_threshold + 100.0) / 100.0).powi(2),
            Self::AimAssist => s.gameplay.aim_assist,
            Self::HudScale => g.hud_scale,
            Self::InventoryScale => g.inventory_scale,
            Self::TextScale => g.text_scale,
            _ => 0.0,
        }
    }

    fn set(self, s: &mut Settings, v: f32) {
        let g = &mut s.graphics;
        let a = &mut s.audio;
        match self {
            Self::LightMapScale => g.lightmap_scale = v,
            Self::LightLimit => {
                // Matches original behaviour: the last position means
                // unlimited.
                g.visible_light_limit = if v > 500.0 {
                    UNLIMITED_LIGHTS
                } else {
                    v.round_ties_even() as i32
                };
            }
            Self::Particles => g.particle_limit = v.round_ties_even() as i32,
            Self::SoundVolume => a.sound_volume = v,
            Self::MusicVolume => a.music_volume = v,
            Self::UiVolume => a.ui_volume = v,
            Self::VoiceVolume => a.voice_chat_volume = v,
            Self::MicVolume => a.microphone_volume = v,
            Self::Cutoff => a.voice_chat_cutoff_prevention = v.round_ties_even() as i32,
            Self::NoiseGate => a.noise_gate_threshold = -100.0 + 100.0 * v.max(0.0).sqrt(),
            Self::AimAssist => s.gameplay.aim_assist = v,
            Self::HudScale => g.hud_scale = v,
            Self::InventoryScale => g.inventory_scale = v,
            Self::TextScale => g.text_scale = v,
            _ => {}
        }
    }

    fn get_bool(self, s: &Settings) -> bool {
        match self {
            Self::VSync => s.graphics.vsync,
            Self::CompressTextures => s.graphics.compress_textures,
            Self::RadialDistortion => s.graphics.radial_distortion,
            Self::ChromaticAberration => s.graphics.chromatic_aberration,
            Self::Mipmaps => s.graphics.mipmaps,
            Self::MuteOnFocusLost => s.audio.mute_on_focus_lost,
            Self::DynamicRange => s.audio.dynamic_range_compression,
            Self::DirectionalVoice => s.audio.directional_voice_chat,
            Self::VoipAttenuation => s.audio.voip_attenuation,
            Self::MouseLook => s.gameplay.enable_mouse_look,
            Self::PauseOnFocusLost => s.gameplay.pause_on_focus_lost,
            Self::DisableHints => s.gameplay.disable_in_game_hints,
            Self::SpeechBubbles => s.gameplay.chat_speech_bubbles,
            Self::RemoteContent => s.gameplay.remote_content,
            Self::UseSteam => s.online.use_steam,
            Self::Achievements => s.online.achievements,
            _ => false,
        }
    }

    fn set_bool(self, s: &mut Settings, v: bool) {
        match self {
            Self::VSync => s.graphics.vsync = v,
            Self::CompressTextures => s.graphics.compress_textures = v,
            Self::RadialDistortion => s.graphics.radial_distortion = v,
            Self::ChromaticAberration => s.graphics.chromatic_aberration = v,
            Self::Mipmaps => s.graphics.mipmaps = v,
            Self::MuteOnFocusLost => s.audio.mute_on_focus_lost = v,
            Self::DynamicRange => s.audio.dynamic_range_compression = v,
            Self::DirectionalVoice => s.audio.directional_voice_chat = v,
            Self::VoipAttenuation => s.audio.voip_attenuation = v,
            Self::MouseLook => s.gameplay.enable_mouse_look = v,
            Self::PauseOnFocusLost => s.gameplay.pause_on_focus_lost = v,
            Self::DisableHints => s.gameplay.disable_in_game_hints = v,
            Self::SpeechBubbles => s.gameplay.chat_speech_bubbles = v,
            Self::RemoteContent => s.gameplay.remote_content = v,
            Self::UseSteam => s.online.use_steam = v,
            Self::Achievements => s.online.achievements = v,
            _ => {}
        }
    }
}

/// What a binding button binds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Binding {
    /// An input type (index into the input table).
    Input(usize),
    /// An inventory slot 0–9.
    Slot(usize),
}

/// Display name of a binding (`settings-menu.md` §6.5, `key-bindings.md` §6).
fn binding_name(value: &str, texts: &dyn MenuTexts) -> String {
    match value {
        "PrimaryMouse" => texts.game("Input.LeftMouse"),
        "SecondaryMouse" => texts.game("Input.RightMouse"),
        "MiddleMouse" | "MouseButton4" | "MouseButton5" | "MouseWheelUp" | "MouseWheelDown" => {
            texts.game(&format!("Input.{value}"))
        }
        v if v.len() == 2 && v.starts_with('D') && v[1..].chars().all(|c| c.is_ascii_digit()) => {
            v[1..].to_owned()
        }
        v => v.to_owned(),
    }
}

#[derive(Debug, Clone)]
enum Control {
    Slider { spec: SliderSpec, label: NodeId },
    Tick(Field),
    Choice(Field),
}

/// The settings menu.
#[derive(Debug)]
pub struct SettingsMenu {
    current: Settings,
    pending: Settings,
    context: SettingsContext,
    main: NodeId,
    tabs: Vec<(Tab, NodeId, NodeId)>,
    close: NodeId,
    apply: NodeId,
    controls: Vec<(NodeId, Control)>,
    /// Key binding buttons and what they bind.
    bindings: Vec<(NodeId, Binding)>,
    /// The binding button waiting for a key or mouse button.
    waiting: Option<NodeId>,
    /// A binding was changed or reset since the last apply.
    bindings_touched: bool,
    /// Buttons that ask for confirmation.
    confirms: Vec<(NodeId, Confirm)>,
    /// Controls tab: Reset button and the aim-assist slider.
    reset: Option<NodeId>,
    /// Labels of the close button: `Close` and `Cancel`.
    close_texts: [String; 2],
    shows_cancel: bool,
    /// The Mods page has unsaved mod-list changes (`workshop-menu.md` §7.1).
    mods_changed: bool,
    /// Extra Content tab's refresh button.
    dlc_refresh: Option<NodeId>,
    /// Keys held down (names), for "lowest key code" binding (§6.3).
    held: Vec<String>,
    /// The "RefreshAudioDevices" buttons.
    refresh_audio: Vec<NodeId>,
    /// Noise-gate label and slider, and the level meter (§5.3).
    noise_gate: Option<(NodeId, NodeId, NodeId)>,
}

fn percent(texts: &dyn MenuTexts, v: f32) -> String {
    let n = (v * 100.0).round_ties_even() as i64;
    texts
        .game("percentageformat")
        .replace("[value]", &n.to_string())
}

impl SettingsMenu {
    /// Builds the menu into `parent` from the current settings.
    /// `with_dlc_tab`: the Extra Content tab exists only in the main menu.
    pub fn build(
        ui: &mut Ui,
        parent: NodeId,
        texts: &dyn MenuTexts,
        current: &Settings,
        context: SettingsContext,
        with_dlc_tab: bool,
        open_tab: Tab,
    ) -> Self {
        let main = ui.frame(Some(parent), Layout::rel(1.0, 1.0), StyleRef::Default);
        let column = ui.group(
            Some(main),
            Layout::rel(0.95, 0.95).anchor(Anchor::Center),
            false,
            Anchor::TopRight,
        );
        let title = ui.text(
            Some(column),
            Layout::rel(1.0, 0.07),
            &texts.game("Settings"),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(title, Some("LargeFont"), false, None);
        let row = ui.group(Some(column), Layout::rel(1.0, 0.86), true, Anchor::TopLeft);
        let pad = ui.frame(Some(row), Layout::rel(0.01, 1.0), StyleRef::None);
        ui.set_focusable(pad, false);
        let bar = ui.group(Some(row), Layout::rel(0.06, 1.0), false, Anchor::TopLeft);
        let spacing = (5.0 * ui.scale().scale) as i32;
        ui.set_group(bar, spacing, 0.0, false);
        let pad = ui.frame(Some(row), Layout::rel(0.01, 1.0), StyleRef::None);
        ui.set_focusable(pad, false);
        let content = ui.frame(
            Some(row),
            Layout::rel(0.92, 1.0),
            StyleRef::Named("InnerFrame"),
        );
        let bottom = ui.group(Some(column), Layout::rel(0.92, 0.04), true, Anchor::TopLeft);
        ui.set_group(bottom, 0, 0.01, true);
        let close_texts = [texts.game("Close"), texts.game("Cancel")];
        let close = ui.button(
            Some(bottom),
            Layout::rel(1.0, 1.0),
            &close_texts[0],
            Alignment::CENTER,
            StyleRef::Default,
        );
        let apply = ui.button(
            Some(bottom),
            Layout::rel(1.0, 1.0),
            &texts.game("applysettingsbutton"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_enabled(apply, false);

        let mut menu = Self {
            current: current.clone(),
            pending: current.clone(),
            context,
            main,
            tabs: Vec::new(),
            close,
            apply,
            controls: Vec::new(),
            bindings: Vec::new(),
            confirms: Vec::new(),
            waiting: None,
            bindings_touched: false,
            reset: None,
            close_texts,
            shows_cancel: false,
            mods_changed: false,
            dlc_refresh: None,
            held: Vec::new(),
            refresh_audio: Vec::new(),
            noise_gate: None,
        };
        let mut all = vec![
            Tab::Graphics,
            Tab::AudioAndVC,
            Tab::Controls,
            Tab::Gameplay,
            Tab::Mods,
            Tab::ModSettings,
        ];
        if with_dlc_tab {
            all.push(Tab::Dlc);
        }
        for tab in all {
            let style = format!("SettingsMenuTab.{}", tab.id());
            let button = ui.button(
                Some(bar),
                Layout::rel(1.0, 1.0)
                    .basis(ScaleBasis::Smallest)
                    .limits([0, 0], [i32::MAX, i32::MAX]),
                "",
                Alignment::CENTER,
                StyleRef::Named(&style),
            );
            ui.set_tooltip(
                button,
                Some(texts.game(&format!("SettingsTab.{}", tab.id()))),
            );
            let size = if tab == Tab::Mods { 1.0 } else { 0.95 };
            let page = ui.frame(
                Some(content),
                Layout::rel(size, size).anchor(Anchor::Center),
                StyleRef::None,
            );
            ui.set_focusable(page, false);
            match tab {
                Tab::Graphics => menu.graphics(ui, page, texts),
                Tab::AudioAndVC => menu.audio(ui, page, texts),
                Tab::Controls => menu.controls_page(ui, page, texts),
                Tab::Gameplay => menu.gameplay(ui, page, texts),
                // Built by the client (`workshop-menu.md`).
                Tab::Mods => {}
                Tab::ModSettings => Self::mod_settings_page(ui, page, button, texts),
                Tab::Dlc => {
                    menu.dlc_refresh = Some(Self::dlc_page(ui, page, texts));
                }
            }
            menu.tabs.push((tab, button, page));
        }
        menu.select_tab(ui, open_tab);
        menu
    }

    /// Shows a tab's page.
    pub fn select_tab(&mut self, ui: &mut Ui, tab: Tab) {
        for (t, button, page) in &self.tabs {
            ui.set_visible(*page, *t == tab);
            ui.set_selected(*button, *t == tab);
        }
    }

    /// The Mod Settings tab without plugin settings: the empty frame
    /// (`settings-menu.md` §9).
    fn mod_settings_page(ui: &mut Ui, page: NodeId, tab_button: NodeId, texts: &dyn MenuTexts) {
        let column = ui.group(Some(page), Layout::rel(1.0, 1.0), false, Anchor::TopLeft);
        let heading = ui.text(
            Some(column),
            Layout::rel(1.0, 0.05),
            &texts.game("settingstab.modsettings"),
            Alignment::BOTTOM_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(heading, Some("SubHeadingFont"), false, None);
        ui.set_text_padding(heading, [25.0, 0.0, 0.0, 5.0]);
        let row = ui.group(Some(column), Layout::rel(1.0, 1.0), true, Anchor::TopLeft);
        let left = ui.frame(Some(row), Layout::rel(0.3, 1.0), StyleRef::None);
        let right = ui.frame(Some(row), Layout::rel(0.7, 1.0), StyleRef::None);
        for frame in [left, right] {
            ui.set_focusable(frame, false);
        }
        let left_group = ui.group(Some(left), Layout::rel(1.0, 0.9), false, Anchor::TopLeft);
        ui.list_box(Some(left_group), Layout::rel(1.0, 1.0), StyleRef::Default);
        let right_group = ui.group(Some(right), Layout::rel(1.0, 0.9), false, Anchor::TopCenter);
        let settings = ui.list_box(Some(right_group), Layout::rel(1.0, 1.0), StyleRef::Default);
        ui.set_list_select_mode(settings, crate::ui::SelectMode::None);
        let gap = ui.frame(Some(right_group), Layout::rel(1.0, 0.015), StyleRef::None);
        ui.set_focusable(gap, false);
        let reset = ui.button(
            Some(right_group),
            Layout::rel(0.4, 0.03),
            &texts.game("settingstab.modsettings.resetsettings"),
            Alignment::CENTER,
            StyleRef::Named("GUIButtonSmall"),
        );
        ui.set_visible(reset, false);
        // New-settings badge on the tab button, hidden until plugins exist.
        let badge = ui.button(
            Some(tab_button),
            Layout::rel(0.5, 0.5)
                .basis(ScaleBasis::BothHeight)
                .anchor(Anchor::BottomRight),
            "",
            Alignment::CENTER,
            StyleRef::Named("TalentPointNotification"),
        );
        ui.set_tooltip(
            badge,
            Some(texts.game("settingstab.modsettings.newsettingsavailable")),
        );
        ui.set_visible(badge, false);
    }

    /// The Extra Content tab without Steam (`settings-menu.md` §10).
    /// Returns the refresh button.
    fn dlc_page(ui: &mut Ui, page: NodeId, texts: &dyn MenuTexts) -> NodeId {
        let layout = ui.group(Some(page), Layout::rel(1.0, 1.0), false, Anchor::Center);
        let refresh = ui.button(
            Some(page),
            Layout::rel(0.066, 0.066)
                .basis(ScaleBasis::BothHeight)
                .anchor(Anchor::TopRight),
            "",
            Alignment::CENTER,
            StyleRef::Named("GUIReloadButton"),
        );
        ui.set_tooltip(refresh, Some(texts.game("RefreshModLists")));
        let main = ui.group(Some(layout), Layout::rel(0.5, 0.8), false, Anchor::Center);
        let error = ui.group(Some(main), Layout::rel(1.0, 0.4), false, Anchor::TopLeft);
        let heading = ui.text(
            Some(error),
            Layout::rel(1.0, 0.4),
            &texts.game("dlcnodlcs"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(heading, Some("SubHeadingFont"), false, None);
        let red = ui.resources().styles.color("Red").unwrap_or(Color::WHITE);
        ui.set_text_color(heading, red);
        let body = ui.text(
            Some(error),
            Layout::rel(1.0, 0.4),
            &texts.game("dlcnodlcsdescription"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(body, None, true, None);
        refresh
    }

    /// Rebuilds the Audio page from the pending settings with new device
    /// lists (§5.1).
    pub fn rebuild_audio(
        &mut self,
        ui: &mut Ui,
        texts: &dyn MenuTexts,
        outputs: Vec<String>,
        inputs: Vec<String>,
    ) {
        self.context.outputs = outputs;
        self.context.inputs = inputs;
        let Some(page) = self.page(Tab::AudioAndVC) else {
            return;
        };
        for child in ui.children(page) {
            ui.remove(child);
        }
        self.refresh_audio.clear();
        self.noise_gate = None;
        self.audio(ui, page, texts);
    }

    /// The output device was replaced after a loss: the current and
    /// pending settings take the new name and the Audio page is rebuilt
    /// (§5.1, `audio.md` §6.5).
    pub fn output_device_replaced(
        &mut self,
        ui: &mut Ui,
        texts: &dyn MenuTexts,
        name: &str,
        outputs: Vec<String>,
        inputs: Vec<String>,
    ) {
        self.current.audio.output_device = name.to_owned();
        self.pending.audio.output_device = name.to_owned();
        self.rebuild_audio(ui, texts, outputs, inputs);
    }

    /// The pending capture device (the level meter's capture follows it).
    pub fn pending_capture_device(&self) -> &str {
        &self.pending.audio.capture_device
    }

    /// No capture could be started: the pending voice mode becomes
    /// `Disabled` (§5.1).
    pub fn capture_failed(&mut self) {
        self.pending.audio.voice_setting = VoiceMode::Disabled;
    }

    /// Updates the level meter and shows the noise-gate controls in
    /// Activity mode (§5.3, `settings.md` §6.2). `level_db`: the latest
    /// captured peak, `None` without a capture.
    pub fn update_voice_meter(&self, ui: &mut Ui, level_db: Option<f32>) {
        let Some((label, gate, meter)) = self.noise_gate else {
            return;
        };
        let a = &self.pending.audio;
        let activity = a.voice_setting == VoiceMode::Activity;
        ui.set_visible(label, activity);
        ui.set_visible(gate, activity);
        let db = level_db.unwrap_or(-100.0).clamp(-100.0, 0.0);
        let fill = ((db + 100.0) / 100.0).powi(2);
        let named = |ui: &Ui, n: &str| ui.resources().styles.color(n).unwrap_or(Color::WHITE);
        let color = match a.voice_setting {
            VoiceMode::Activity if db > a.noise_gate_threshold => named(ui, "Green"),
            VoiceMode::Activity => named(ui, "Orange"),
            VoiceMode::PushToTalk => named(ui, "Green"),
            VoiceMode::Disabled => Color::rgba(211, 211, 211, 255),
        };
        ui.set_progress(
            meter,
            if level_db.is_some() { fill } else { 0.0 },
            Some(color),
        );
    }

    /// A tab's page frame.
    pub fn page(&self, tab: Tab) -> Option<NodeId> {
        self.tabs
            .iter()
            .find(|(t, _, _)| *t == tab)
            .map(|(_, _, p)| *p)
    }

    /// Texts of a page that stick out of their place, and rows that stick out
    /// of the page or lie over the one above (tests, `AGENTS.md` §5).
    pub fn layout_problems(&self, ui: &Ui, tab: Tab) -> Vec<String> {
        let mut out = Vec::new();
        let Some(page) = self.page(tab) else {
            return out;
        };
        let whole = ui.rect(page);
        for column in ui.children(page).iter().flat_map(|&row| ui.children(row)) {
            let mut above = whole.y;
            for id in ui.children(column) {
                let r = ui.rect(id);
                let w = ui.text_width(id);
                if w > r.w as f32 + 1.0 {
                    out.push(format!("{w} px of text in {r:?}"));
                }
                if r.y < above || r.bottom() > whole.bottom() {
                    out.push(format!("{r:?} outside {whole:?} or over {above}"));
                }
                above = r.bottom();
            }
        }
        out
    }

    /// Tells the menu whether the Mods page has unsaved changes (they
    /// count as pending changes, `settings-menu.md` §11.1).
    pub fn set_mods_changed(&mut self, changed: bool) {
        self.mods_changed = changed;
    }

    /// The main frame (removed by the caller when the menu closes).
    pub fn root(&self) -> NodeId {
        self.main
    }

    /// The settings being edited.
    pub fn pending(&self) -> &Settings {
        &self.pending
    }

    // ---- rows -----------------------------------------------------------

    /// Left, gap and right columns (`settings-menu.md` §3).
    fn columns(ui: &mut Ui, page: NodeId, line: bool) -> (NodeId, NodeId) {
        let row = ui.group(Some(page), Layout::rel(1.0, 1.0), true, Anchor::TopLeft);
        let left = ui.group(Some(row), Layout::rel(0.4875, 1.0), false, Anchor::TopLeft);
        let gap = ui.frame(Some(row), Layout::rel(0.025, 1.0), StyleRef::None);
        ui.set_focusable(gap, false);
        if line {
            let h = ui.rect(page).h;
            let color = ui
                .resources()
                .styles
                .color("TextColorDim")
                .unwrap_or(Color::WHITE);
            let rule = ui.frame(
                Some(gap),
                Layout::abs(2, h).anchor(Anchor::Center),
                StyleRef::None,
            );
            ui.set_color(rule, color);
            ui.set_focusable(rule, false);
        }
        let right = ui.group(Some(row), Layout::rel(0.4875, 1.0), false, Anchor::TopLeft);
        (left, right)
    }

    fn label(ui: &mut Ui, col: NodeId, texts: &dyn MenuTexts, key: &str, tooltip: Option<&str>) {
        let t = ui.text(
            Some(col),
            Layout::rel(1.0, 0.06).anchor(Anchor::CenterLeft),
            &texts.game(key),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(t, Some("SubHeadingFont"), false, None);
        if let Some(tip) = tooltip {
            ui.set_tooltip(t, Some(texts.game(tip)));
        }
    }

    /// A label of our own with its tooltip (`<key>-tooltip`), on one line.
    fn own_label(ui: &mut Ui, col: NodeId, texts: &dyn MenuTexts, key: &str) {
        let t = ui.text(
            Some(col),
            Layout::rel(1.0, 0.06).anchor(Anchor::CenterLeft),
            &texts.own(key, &[]),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(t, Some("SubHeadingFont"), false, None);
        ui.set_tooltip(t, Some(texts.own(&format!("{key}-tooltip"), &[])));
    }

    fn spacer(ui: &mut Ui, col: NodeId) {
        let s = ui.frame(Some(col), Layout::rel(1.0, 0.03), StyleRef::None);
        ui.set_focusable(s, false);
    }

    fn tick(
        &mut self,
        ui: &mut Ui,
        col: NodeId,
        label: &str,
        tooltip: Option<String>,
        field: Field,
    ) {
        let t = ui.tick_box(Some(col), Layout::rel(1.0, 0.06), label, StyleRef::Default);
        ui.set_ticked(t, field.get_bool(&self.pending));
        ui.set_tooltip(t, tooltip);
        self.controls.push((t, Control::Tick(field)));
    }

    fn choice(
        &mut self,
        ui: &mut Ui,
        col: NodeId,
        entries: &[String],
        selected: Option<usize>,
        field: Field,
    ) {
        let d = ui.drop_down(
            Some(col),
            Layout::rel(1.0, 0.06),
            entries,
            selected,
            StyleRef::Default,
        );
        self.controls.push((d, Control::Choice(field)));
    }

    fn slider(
        &mut self,
        ui: &mut Ui,
        col: NodeId,
        texts: &dyn MenuTexts,
        spec: SliderSpec,
        tooltip: Option<&str>,
    ) {
        let row = ui.group(Some(col), Layout::rel(1.0, 0.06), true, Anchor::TopLeft);
        let step = 1.0 / (spec.positions.max(2) - 1) as f32;
        let s = ui.scroll_bar(
            Some(row),
            Layout::rel(0.72, 1.0),
            StyleRef::Named("GUISlider"),
            true,
            0.05,
            step,
        );
        let raw = spec.field.get(&self.pending);
        // Position from the value, clamped and snapped; the label shows the
        // raw value (`settings.md` §6.1).
        let position = match spec.field {
            Field::NoiseGate => raw,
            _ => (raw - spec.min) / (spec.max - spec.min),
        };
        ui.set_scroll_value(s, position);
        if let Some(tip) = tooltip {
            ui.set_tooltip(s, Some(texts.game(tip)));
        }
        let label = ui.text(
            Some(row),
            Layout::rel(0.28, 1.0),
            &Self::format(texts, spec, raw),
            Alignment::CENTER,
            StyleRef::Default,
        );
        self.controls.push((s, Control::Slider { spec, label }));
    }

    fn format(texts: &dyn MenuTexts, spec: SliderSpec, v: f32) -> String {
        match spec.label {
            Label::Percent => percent(texts, v),
            Label::Integer => format!("{}", v.round_ties_even() as i64),
            Label::Lights => {
                if v > 500.0 {
                    texts.game("unlimited")
                } else {
                    format!("{}", v.round_ties_even() as i64)
                }
            }
            Label::Millis => format!("{} ms", v.round_ties_even() as i64),
            Label::None => String::new(),
        }
    }

    fn spec(min: f32, max: f32, positions: u32, label: Label, field: Field) -> SliderSpec {
        SliderSpec {
            min,
            max,
            positions,
            label,
            field,
        }
    }

    // ---- pages ----------------------------------------------------------

    /// Graphics tab (`settings-menu.md` §4).
    fn graphics(&mut self, ui: &mut Ui, page: NodeId, texts: &dyn MenuTexts) {
        let (left, right) = Self::columns(ui, page, false);
        let g = self.pending.graphics.clone();
        Self::label(ui, left, texts, "Resolution", None);
        let mut sizes: Vec<(u32, u32)> = self.context.resolutions.clone();
        // A size of 0 means the monitor's size (`settings.md` §3): show the
        // size in use.
        let current = if g.width <= 0 || g.height <= 0 {
            ui.screen()
        } else {
            (g.width as u32, g.height as u32)
        };
        if !sizes.contains(&current) {
            sizes.push(current);
        }
        let entries: Vec<String> = sizes.iter().map(|(w, h)| format!("{w}x{h}")).collect();
        let selected = sizes.iter().position(|s| *s == current);
        self.context.resolutions = sizes;
        self.choice(ui, left, &entries, selected, Field::Resolution);
        Self::spacer(ui, left);
        Self::label(ui, left, texts, "DisplayMode", None);
        let modes: Vec<String> = DisplayMode::ALL
            .iter()
            .map(|m| texts.game(m.name()))
            .collect();
        let selected = DisplayMode::ALL.iter().position(|m| *m == g.display_mode);
        self.choice(ui, left, &modes, selected, Field::DisplayMode);
        Self::spacer(ui, left);
        Self::label(
            ui,
            left,
            texts,
            "TargetDisplay",
            Some("TargetDisplay.Tooltip"),
        );
        let displays: Vec<String> = self
            .context
            .displays
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let key = if i == 0 {
                    "PrimaryDisplayFormat"
                } else {
                    "SecondaryDisplayFormat"
                };
                texts
                    .game(key)
                    .replace("[num]", &i.to_string())
                    .replace("[name]", name)
            })
            .collect();
        let selected = usize::try_from(g.display)
            .ok()
            .filter(|i| *i < displays.len());
        self.choice(ui, left, &displays, selected, Field::Display);
        Self::spacer(ui, left);
        self.tick(
            ui,
            left,
            &texts.game("EnableVSync"),
            Some(texts.game("EnableVSyncTooltip")),
            Field::VSync,
        );
        self.tick(
            ui,
            left,
            // The original warns of artifacts; its format shows them, ours
            // does not (ADR 0023).
            &texts.own(
                "settings-recommended",
                &[("name", &texts.game("EnableTextureCompression"))],
            ),
            Some(texts.own("settings-texture-compression-tooltip", &[])),
            Field::CompressTextures,
        );
        self.image_quality(ui, left, texts);

        Self::spacer(ui, right);
        Self::label(ui, right, texts, "LOSEffect", None);
        let los: Vec<String> = LosMode::ALL
            .iter()
            .map(|m| texts.game(&format!("LosMode{}", m.name())))
            .collect();
        let selected = LosMode::ALL.iter().position(|m| *m == g.los_mode);
        self.choice(ui, right, &los, selected, Field::Los);
        Self::spacer(ui, right);
        Self::label(ui, right, texts, "LightMapScale", None);
        self.slider(
            ui,
            right,
            texts,
            Self::spec(0.5, 1.0, 11, Label::Percent, Field::LightMapScale),
            Some("LightMapScaleTooltip"),
        );
        Self::spacer(ui, right);
        Self::label(ui, right, texts, "VisibleLightLimit", None);
        self.slider(
            ui,
            right,
            texts,
            Self::spec(10.0, 510.0, 21, Label::Lights, Field::LightLimit),
            Some("VisibleLightLimitTooltip"),
        );
        Self::spacer(ui, right);
        self.tick(
            ui,
            right,
            &texts.game("RadialDistortion"),
            Some(texts.game("RadialDistortionTooltip")),
            Field::RadialDistortion,
        );
        self.tick(
            ui,
            right,
            &texts.game("ChromaticAberration"),
            Some(texts.game("ChromaticAberrationTooltip")),
            Field::ChromaticAberration,
        );
        Self::label(ui, right, texts, "ParticleLimit", None);
        self.slider(
            ui,
            right,
            texts,
            Self::spec(100.0, 1500.0, 15, Label::Integer, Field::Particles),
            None,
        );
        Self::spacer(ui, right);
    }

    /// Abyssal's own image quality settings, off by default (ADR 0026).
    fn image_quality(&mut self, ui: &mut Ui, col: NodeId, texts: &dyn MenuTexts) {
        let g = self.pending.graphics.clone();
        let own = |key: &str| texts.own(key, &[]);
        Self::spacer(ui, col);
        Self::own_label(ui, col, texts, "gfx-anti-aliasing");
        let kinds = AntiAliasing::ALL.map(|k| own(k.text()));
        let selected = AntiAliasing::ALL.iter().position(|k| *k == g.anti_aliasing);
        self.choice(ui, col, &kinds, selected, Field::AntiAliasing);
        Self::spacer(ui, col);
        Self::own_label(ui, col, texts, "gfx-world-resolution");
        let window = own("gfx-world-resolution-window");
        let sizes = WorldResolution::ALL.map(|r| r.label(&window));
        let of = |r: &WorldResolution| *r == g.world_resolution;
        let selected = WorldResolution::ALL.iter().position(of);
        self.choice(ui, col, &sizes, selected, Field::WorldResolution);
        let tip = own("gfx-mipmaps-tooltip");
        self.tick(ui, col, &own("gfx-mipmaps"), Some(tip), Field::Mipmaps);
    }

    /// Audio and voice chat tab (`settings-menu.md` §5). Device lists come
    /// from the audio engine once it exists.
    fn audio(&mut self, ui: &mut Ui, page: NodeId, texts: &dyn MenuTexts) {
        let (left, right) = Self::columns(ui, page, true);
        let a = self.pending.audio.clone();
        let device_list = |list: &[String], current: &str| {
            let mut entries = list.to_vec();
            if entries.is_empty() {
                entries.push(current.to_owned());
            }
            // Empty or unknown → the first entry, the default device
            // (`settings.md` §4, `audiooutputdevice`).
            let selected = entries
                .iter()
                .position(|d| d.eq_ignore_ascii_case(current))
                .or((!entries.is_empty()).then_some(0));
            (entries, selected)
        };
        Self::label(ui, left, texts, "AudioOutputDevice", None);
        let (entries, selected) = device_list(&self.context.outputs, &a.output_device);
        self.choice(ui, left, &entries, selected, Field::Output);
        let refresh = self.small_button(
            ui,
            left,
            texts,
            "RefreshAudioDevices",
            "RefreshAudioDevicesToolTip",
        );
        self.refresh_audio.push(refresh);
        Self::spacer(ui, left);
        for (key, field) in [
            ("SoundVolume", Field::SoundVolume),
            ("MusicVolume", Field::MusicVolume),
            ("UiSoundVolume", Field::UiVolume),
        ] {
            Self::label(ui, left, texts, key, None);
            self.slider(
                ui,
                left,
                texts,
                Self::spec(0.0, 1.0, 101, Label::Percent, field),
                None,
            );
        }
        self.tick(
            ui,
            left,
            &texts.game("MuteOnFocusLost"),
            Some(texts.game("MuteOnFocusLostTooltip")),
            Field::MuteOnFocusLost,
        );
        self.tick(
            ui,
            left,
            &texts.game("DynamicRangeCompression"),
            Some(texts.game("DynamicRangeCompressionTooltip")),
            Field::DynamicRange,
        );
        Self::spacer(ui, left);
        Self::label(ui, left, texts, "VoiceChatVolume", None);
        self.slider(
            ui,
            left,
            texts,
            Self::spec(0.0, 2.0, 201, Label::Percent, Field::VoiceVolume),
            None,
        );
        self.tick(
            ui,
            left,
            &texts.game("DirectionalVoiceChat"),
            Some(texts.game("DirectionalVoiceChatTooltip")),
            Field::DirectionalVoice,
        );
        self.tick(
            ui,
            left,
            &texts.game("VoipAttenuation"),
            Some(texts.game("VoipAttenuationTooltip")),
            Field::VoipAttenuation,
        );

        Self::label(ui, right, texts, "AudioInputDevice", None);
        let (entries, selected) = device_list(&self.context.inputs, &a.capture_device);
        self.choice(ui, right, &entries, selected, Field::Input);
        let refresh = self.small_button(
            ui,
            right,
            texts,
            "RefreshAudioDevices",
            "RefreshAudioDevicesToolTip",
        );
        self.refresh_audio.push(refresh);
        Self::spacer(ui, right);
        Self::label(ui, right, texts, "VCInputMode", None);
        let modes: Vec<String> = VoiceMode::ALL
            .iter()
            .map(|m| texts.game(&format!("VoiceMode.{}", m.name())))
            .collect();
        let selected = VoiceMode::ALL.iter().position(|m| *m == a.voice_setting);
        self.choice(ui, right, &modes, selected, Field::VoiceMode);
        Self::spacer(ui, right);
        // §5.3: the label, then the level meter with the noise-gate slider
        // over it; label and slider only in Activity mode.
        let gate_label = ui.text(
            Some(right),
            Layout::rel(1.0, 0.06).anchor(Anchor::CenterLeft),
            &texts.game("NoiseGateThreshold"),
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(gate_label, Some("SubHeadingFont"), false, None);
        let row = ui.frame(Some(right), Layout::rel(1.0, 0.06), StyleRef::None);
        ui.set_focusable(row, false);
        let meter = ui.progress_bar(Some(row), Layout::rel(1.0, 1.0), StyleRef::Default);
        let gate = ui.scroll_bar(
            Some(row),
            Layout::rel(1.0, 1.0),
            StyleRef::Named("GUISlider"),
            true,
            0.03,
            0.01,
        );
        ui.set_color(gate, Color::WHITE);
        if let Some(track) = ui.scroll_track(gate) {
            ui.set_color(track, Color::TRANSPARENT);
        }
        let spec = Self::spec(0.0, 1.0, 101, Label::None, Field::NoiseGate);
        ui.set_scroll_value(gate, spec.field.get(&self.pending));
        // The slider has no value label; a hidden one keeps the control
        // shape.
        let none = ui.text(
            Some(row),
            Layout::abs(0, 0),
            "",
            Alignment::CENTER,
            StyleRef::None,
        );
        ui.set_visible(none, false);
        self.controls
            .push((gate, Control::Slider { spec, label: none }));
        self.noise_gate = Some((gate_label, gate, meter));
        Self::spacer(ui, right);
        Self::label(ui, right, texts, "MicrophoneVolume", None);
        self.slider(
            ui,
            right,
            texts,
            Self::spec(0.0, 10.0, 101, Label::Percent, Field::MicVolume),
            None,
        );
        Self::spacer(ui, right);
        Self::label(ui, right, texts, "CutoffPrevention", None);
        self.slider(
            ui,
            right,
            texts,
            Self::spec(0.0, 500.0, 26, Label::Millis, Field::Cutoff),
            Some("CutoffPreventionTooltip"),
        );
    }

    fn small_button(
        &mut self,
        ui: &mut Ui,
        col: NodeId,
        texts: &dyn MenuTexts,
        key: &str,
        tooltip: &str,
    ) -> NodeId {
        let b = ui.button(
            Some(col),
            Layout::rel(1.0, 1.0),
            &texts.game(key),
            Alignment::CENTER,
            StyleRef::Named("GUIButtonSmall"),
        );
        ui.set_tooltip(b, Some(texts.game(tooltip)));
        b
    }

    /// Controls tab (`settings-menu.md` §6). The binding list follows once
    /// the key-binding spec exists.
    fn controls_page(&mut self, ui: &mut Ui, page: NodeId, texts: &dyn MenuTexts) {
        let col = ui.group(
            Some(page),
            Layout::rel(0.5, 1.0).anchor(Anchor::TopCenter),
            false,
            Anchor::TopCenter,
        );
        Self::label(ui, col, texts, "AimAssist", None);
        self.slider(
            ui,
            col,
            texts,
            Self::spec(0.0, 1.0, 101, Label::Percent, Field::AimAssist),
            Some("AimAssistTooltip"),
        );
        self.tick(
            ui,
            col,
            &texts.game("EnableMouseLook"),
            Some(texts.game("EnableMouseLookTooltip")),
            Field::MouseLook,
        );
        Self::spacer(ui, col);
        let list = ui.list_box(
            Some(col),
            Layout::rel(2.0, 0.7).anchor(Anchor::TopCenter),
            StyleRef::Default,
        );
        ui.set_focusable(list, false);
        ui.set_list_selectable(list, false);
        let content = ui.list_content(list);
        // Column-major: the first 20 inputs on the left, the rest on the
        // right, then the inventory slots in pairs (§6.2).
        let inputs: Vec<Binding> = (0..INPUT_TYPES.len()).map(Binding::Input).collect();
        let (left, right) = inputs.split_at(20);
        let mut rows: Vec<[Option<Binding>; 2]> = (0..left.len())
            .map(|i| [left.get(i).copied(), right.get(i).copied()])
            .collect();
        for pair in 0..5 {
            rows.push([
                Some(Binding::Slot(pair * 2)),
                Some(Binding::Slot(pair * 2 + 1)),
            ]);
        }
        let styles = std::sync::Arc::clone(&ui.resources().styles);
        let text_style = styles.style("GUITextBlock");
        let half = |a: Color, b: Color| a.lerp(b, 0.5);
        for row_items in rows {
            let row = ui.frame(Some(content), Layout::rel(1.0, 0.1), StyleRef::None);
            ui.set_focusable(row, false);
            for (cell_index, item) in row_items.into_iter().enumerate() {
                let Some(item) = item else { continue };
                let cell = ui.frame(
                    Some(row),
                    Layout::rel(0.5, 1.0).rel_offset(0.5 * cell_index as f32, 0.0),
                    StyleRef::None,
                );
                ui.set_focusable(cell, false);
                let (label_text, legacy) = match item {
                    Binding::Input(i) => {
                        let (name, _, legacy) = INPUT_TYPES[i];
                        let label = texts.game(&format!("InputType.{name}"));
                        if legacy {
                            (
                                texts.game("legacyitemformat").replace("[name]", &label),
                                true,
                            )
                        } else {
                            (label, false)
                        }
                    }
                    Binding::Slot(i) => (
                        texts
                            .game("inventoryslotkeybind")
                            .replace("[slotnumber]", &(i + 1).to_string()),
                        false,
                    ),
                };
                let label = ui.text(
                    Some(cell),
                    Layout::rel(0.6, 1.0),
                    &label_text,
                    Alignment::CENTER_LEFT,
                    StyleRef::Default,
                );
                ui.set_text_options(label, Some("SmallFont"), false, Some(true));
                ui.set_focusable(label, false);
                let value = self.binding_value(item);
                let button = ui.button(
                    Some(cell),
                    Layout::rel(0.4, 1.0).anchor(Anchor::TopRight),
                    &binding_name(&value, texts),
                    Alignment::CENTER,
                    StyleRef::Named("GUITextBoxNoIcon"),
                );
                if legacy && let Some(style) = text_style {
                    // Legacy rows are drawn halfway to disabled (§6.2).
                    ui.set_text_color(label, half(style.text_color, style.disabled_text_color));
                }
                self.bindings.push((button, item));
            }
        }
        Self::spacer(ui, col);
        let reset_row = ui.group(
            Some(col),
            Layout::rel(1.75, 0.1).anchor(Anchor::TopCenter),
            true,
            Anchor::TopCenter,
        );
        let reset = ui.button(
            Some(reset_row),
            Layout::rel(0.45, 1.0),
            &texts.game("Reset"),
            Alignment::CENTER,
            StyleRef::Named("GUIButtonSmall"),
        );
        ui.set_tooltip(reset, Some(texts.game("SetDefaultBindingsTooltip")));
        self.reset = Some(reset);
    }

    fn binding_value(&self, item: Binding) -> String {
        match item {
            Binding::Input(i) => self.pending.controls.binding(INPUT_TYPES[i].0),
            Binding::Slot(i) => self
                .pending
                .controls
                .inventory
                .get(i)
                .cloned()
                .unwrap_or_else(|| INVENTORY_DEFAULTS[i].to_owned()),
        }
    }

    fn set_binding(&mut self, item: Binding, value: String) {
        match item {
            Binding::Input(i) => {
                self.pending
                    .controls
                    .keymapping
                    .insert(INPUT_TYPES[i].0.to_owned(), value);
            }
            Binding::Slot(i) => {
                if let Some(slot) = self.pending.controls.inventory.get_mut(i) {
                    *slot = value;
                }
            }
        }
    }

    /// Raw input while a binding button waits (`settings-menu.md` §6.3).
    pub fn input(&mut self, ui: &mut Ui, event: &InputEvent, texts: &dyn MenuTexts) {
        match event {
            InputEvent::Key {
                pressed: true,
                code: Some(name),
                ..
            } if !self.held.contains(name) => self.held.push(name.clone()),
            InputEvent::Key {
                pressed: false,
                code: Some(name),
                ..
            } => self.held.retain(|h| h != name),
            InputEvent::Focused(false) => self.held.clear(),
            _ => {}
        }
        let Some(button) = self.waiting else { return };
        let value = match event {
            InputEvent::Key {
                pressed: true,
                repeat: false,
                code,
                ..
            } => match code.as_deref() {
                Some("Escape") => {
                    self.stop_waiting(ui);
                    return;
                }
                // The key with the lowest code among those down (§6.3).
                Some(name) => self
                    .held
                    .iter()
                    .min_by_key(|k| abyssal_config::keys::key_code(k).unwrap_or(i32::MAX))
                    .cloned()
                    .unwrap_or_else(|| name.to_owned()),
                None => return,
            },
            InputEvent::Button {
                button: b,
                pressed: false,
            } => match b {
                // Not over a button outside the binding list (§6.3 step 3).
                MouseButton::Left
                    if ui
                        .hovered_button()
                        .is_some_and(|h| !self.bindings.iter().any(|(b, _)| *b == h)) =>
                {
                    return;
                }
                MouseButton::Left => "PrimaryMouse".to_owned(),
                MouseButton::Right => "SecondaryMouse".to_owned(),
                MouseButton::Middle => "MiddleMouse".to_owned(),
                MouseButton::Other(3) => "MouseButton4".to_owned(),
                MouseButton::Other(4) => "MouseButton5".to_owned(),
                MouseButton::Other(_) => return,
            },
            InputEvent::Wheel(lines) if *lines > 0.0 => "MouseWheelUp".to_owned(),
            InputEvent::Wheel(lines) if *lines < 0.0 => "MouseWheelDown".to_owned(),
            _ => return,
        };
        if let Some((_, item)) = self.bindings.iter().find(|(b, _)| *b == button).copied() {
            ui.set_text(button, &binding_name(&value, texts));
            self.set_binding(item, value);
            // Matches original behaviour: the tables compare by identity, so
            // any rebinding counts as a change (§11.1).
            self.bindings_touched = true;
        }
        self.stop_waiting(ui);
    }

    fn stop_waiting(&mut self, ui: &mut Ui) {
        if let Some(b) = self.waiting.take() {
            ui.set_selected(b, false);
        }
    }

    /// Gameplay and UI tab (`settings-menu.md` §7).
    fn gameplay(&mut self, ui: &mut Ui, page: NodeId, texts: &dyn MenuTexts) {
        let (left, right) = Self::columns(ui, page, true);
        let gp = self.pending.gameplay.clone();
        Self::label(ui, left, texts, "Language", None);
        let mut languages = self.context.languages.clone();
        languages.sort_by_key(|(_, name)| name.to_lowercase());
        let current = self
            .pending
            .language
            .clone()
            .unwrap_or_else(|| self.context.language.clone());
        let entries: Vec<String> = languages.iter().map(|(_, n)| n.clone()).collect();
        let selected = languages
            .iter()
            .position(|(id, _)| id.eq_ignore_ascii_case(&current));
        self.context.languages = languages;
        self.choice(ui, left, &entries, selected, Field::Language);
        Self::spacer(ui, left);
        self.tick(
            ui,
            left,
            &texts.game("PauseOnFocusLost"),
            Some(texts.game("PauseOnFocusLostTooltip")),
            Field::PauseOnFocusLost,
        );
        Self::spacer(ui, left);
        self.tick(
            ui,
            left,
            &texts.game("DisableInGameHints"),
            Some(texts.game("DisableInGameHintsTooltip")),
            Field::DisableHints,
        );
        let hints = self.small_button(
            ui,
            left,
            texts,
            "ResetInGameHints",
            "ResetInGameHintsTooltip",
        );
        self.confirms.push((hints, Confirm::ResetHints));
        Self::spacer(ui, left);
        self.tick(
            ui,
            left,
            &texts.game("ChatSpeechBubbles"),
            Some(texts.game("ChatSpeechBubbles.Tooltip")),
            Field::SpeechBubbles,
        );
        Self::label(ui, left, texts, "ShowEnemyHealthBars", None);
        let bars: Vec<String> = EnemyHealthBars::ALL
            .iter()
            .map(|m| texts.game(&format!("ShowEnemyHealthBars.{}", m.name())))
            .collect();
        let selected = EnemyHealthBars::ALL
            .iter()
            .position(|m| *m == gp.show_enemy_health_bars);
        self.choice(ui, left, &bars, selected, Field::HealthBars);
        Self::spacer(ui, left);
        Self::label(ui, left, texts, "InteractionLabels", None);
        let labels: Vec<String> = InteractionLabels::ALL
            .iter()
            .map(|m| texts.game(&format!("InteractionLabels.{}", m.name())))
            .collect();
        let selected = InteractionLabels::ALL
            .iter()
            .position(|m| *m == gp.interaction_labels);
        self.choice(ui, left, &labels, selected, Field::InteractionLabels);

        for (key, field) in [
            ("HUDScale", Field::HudScale),
            ("InventoryScale", Field::InventoryScale),
            ("TextScale", Field::TextScale),
        ] {
            Self::label(ui, right, texts, key, None);
            self.slider(
                ui,
                right,
                texts,
                Self::spec(0.75, 1.25, 51, Label::Percent, field),
                None,
            );
        }
        Self::spacer(ui, right);
        let filters = self.small_button(
            ui,
            right,
            texts,
            "clearserverlistfilters",
            "clearserverlistfilters",
        );
        self.confirms.push((filters, Confirm::ClearServerFilters));
        Self::spacer(ui, right);
        Self::spacer(ui, right);
        // Abyssal: the remote-content opt-in replaces the analytics row
        // (ADR 0006).
        self.tick(
            ui,
            right,
            &texts.own("settings-remote-content", &[]),
            Some(texts.own("settings-remote-content-tooltip", &[])),
            Field::RemoteContent,
        );
        // Abyssal: whoever does not want to be seen playing at Steam can do without it
        // (net-steam.md §11).
        self.tick(
            ui,
            right,
            &texts.own("settings-use-steam", &[]),
            Some(texts.own("settings-use-steam-tooltip", &[])),
            Field::UseSteam,
        );
        // Abyssal: achievements.md §7.
        self.tick(
            ui,
            right,
            &texts.own("settings-achievements", &[]),
            Some(texts.own("settings-achievements-tooltip", &[])),
            Field::Achievements,
        );
    }

    // ---- events ---------------------------------------------------------

    /// Handles this update's events and refreshes the buttons.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        events: &[UiEvent],
        texts: &dyn MenuTexts,
    ) -> Vec<SettingsAction> {
        let mut actions = Vec::new();
        for event in events {
            match *event {
                UiEvent::Clicked(id) if id == self.close => actions.push(SettingsAction::Close),
                UiEvent::Clicked(id) if id == self.apply => {
                    // §11.2 step 5: the frame flashes green.
                    let green = ui.resources().styles.color("Green");
                    ui.flash(self.main, green.or(Some(Color::rgba(0, 255, 0, 255))));
                    actions.push(SettingsAction::Apply(Box::new(self.pending.clone())));
                    self.current = self.pending.clone();
                    self.bindings_touched = false;
                }
                UiEvent::Clicked(id) if Some(id) == self.reset => self.reset_bindings(ui, texts),
                UiEvent::Clicked(id) if self.refresh_audio.contains(&id) => {
                    actions.push(SettingsAction::RefreshAudioDevices);
                }
                UiEvent::Clicked(id) if self.confirms.iter().any(|(b, _)| *b == id) => {
                    if let Some((_, c)) = self.confirms.iter().find(|(b, _)| *b == id) {
                        actions.push(SettingsAction::Confirm(*c));
                    }
                }
                UiEvent::Clicked(id) => {
                    if let Some((tab, _, _)) = self.tabs.iter().find(|(_, b, _)| *b == id) {
                        let tab = *tab;
                        self.select_tab(ui, tab);
                    } else if self.bindings.iter().any(|(b, _)| *b == id) {
                        // Select this binding button; clicking it again
                        // deselects it.
                        let again = self.waiting == Some(id);
                        self.stop_waiting(ui);
                        if !again {
                            ui.set_selected(id, true);
                            self.waiting = Some(id);
                        }
                    }
                }
                UiEvent::Toggled(id, value) => {
                    if let Some((_, Control::Tick(field))) =
                        self.controls.iter().find(|(c, _)| *c == id)
                    {
                        field.set_bool(&mut self.pending, value);
                    }
                }
                UiEvent::Moved(id, position) => {
                    if let Some((_, Control::Slider { spec, label })) =
                        self.controls.iter().find(|(c, _)| *c == id).cloned()
                    {
                        let value = match spec.field {
                            Field::NoiseGate => position,
                            _ => spec.min + position * (spec.max - spec.min),
                        };
                        spec.field.set(&mut self.pending, value);
                        ui.set_text(label, &Self::format(texts, spec, value));
                    }
                }
                UiEvent::Chosen(id, index) => {
                    if let Some((_, Control::Choice(field))) =
                        self.controls.iter().find(|(c, _)| *c == id).cloned()
                    {
                        self.choose(field, index);
                    }
                }
                _ => {}
            }
        }
        // Re-evaluated every frame (`settings-menu.md` §11.1).
        let changed = self.pending != self.current || self.bindings_touched || self.mods_changed;
        if changed != self.shows_cancel {
            self.shows_cancel = changed;
            ui.set_text(self.close, &self.close_texts[usize::from(changed)]);
        }
        ui.set_enabled(self.apply, changed);
        actions
    }

    fn reset_bindings(&mut self, ui: &mut Ui, texts: &dyn MenuTexts) {
        let defaults = abyssal_config::ControlSettings::default();
        self.pending.controls = defaults;
        self.bindings_touched = true;
        for (button, item) in self.bindings.clone() {
            let value = self.binding_value(item);
            ui.set_text(button, &binding_name(&value, texts));
        }
        // Matches original behaviour: the aim-assist slider and label move
        // to 5 % without changing the pending value (§6.4).
        if let Some((slider, Control::Slider { spec, label })) = self
            .controls
            .iter()
            .find(|(_, c)| matches!(c, Control::Slider { spec, .. } if spec.field == Field::AimAssist))
            .cloned()
        {
            ui.set_scroll_value(slider, 0.05);
            ui.set_text(label, &Self::format(texts, spec, 0.05));
        }
        self.select_tab(ui, Tab::Controls);
    }

    fn choose(&mut self, field: Field, index: usize) {
        let s = &mut self.pending;
        match field {
            Field::Resolution => {
                if let Some((w, h)) = self.context.resolutions.get(index) {
                    s.graphics.width = *w as i32;
                    s.graphics.height = *h as i32;
                }
            }
            Field::DisplayMode => {
                if let Some(m) = DisplayMode::ALL.get(index) {
                    s.graphics.display_mode = *m;
                }
            }
            Field::Display => s.graphics.display = index as i32,
            Field::Los => {
                if let Some(m) = LosMode::ALL.get(index) {
                    s.graphics.los_mode = *m;
                }
            }
            Field::AntiAliasing => {
                if let Some(k) = AntiAliasing::ALL.get(index) {
                    s.graphics.anti_aliasing = *k;
                }
            }
            Field::WorldResolution => {
                if let Some(r) = WorldResolution::ALL.get(index) {
                    s.graphics.world_resolution = *r;
                }
            }
            Field::Output => {
                if let Some(d) = self.context.outputs.get(index) {
                    s.audio.output_device = d.clone();
                }
            }
            Field::Input => {
                if let Some(d) = self.context.inputs.get(index) {
                    s.audio.capture_device = d.clone();
                }
            }
            Field::VoiceMode => {
                if let Some(m) = VoiceMode::ALL.get(index) {
                    s.audio.voice_setting = *m;
                }
            }
            Field::Language => {
                if let Some((id, _)) = self.context.languages.get(index) {
                    s.language = Some(id.clone());
                }
            }
            Field::HealthBars => {
                if let Some(m) = EnemyHealthBars::ALL.get(index) {
                    s.gameplay.show_enemy_health_bars = *m;
                }
            }
            Field::InteractionLabels => {
                if let Some(m) = InteractionLabels::ALL.get(index) {
                    s.gameplay.interaction_labels = *m;
                }
            }
            _ => {}
        }
    }
}
