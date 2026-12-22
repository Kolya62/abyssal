// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The main menu's Host Server panel: initial values from
//! `serversettings.xml`, the play-style selector, the fields, the server
//! executable list, the Start checks and the dedicated server's arguments.
//! Rules: `docs/specs/host-server-menu.md`. Launching the server and
//! connecting to it belong to the networking work; Start ends in
//! [`HostAction::Start`].

use abyssal_core::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use abyssal_xml::{Element, values};

use crate::color::Color;
use crate::paint;
use crate::rect::{Anchor, ScaleBasis};
use crate::screens::main_menu::MenuTexts;
use crate::style::{SpriteDef, State};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, ScaleMode, StyleRef, Ui, UiEvent, UiSound};

/// The protocol's player limit (§5.2).
pub const MAX_PLAYERS: i32 = 16;
/// The protocol's server name limit in UTF-16 units (§3.5).
pub const SERVER_NAME_MAX_LEN: usize = 60;

/// Server play styles, in protocol order (§4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayStyle {
    /// 0.
    Serious,
    /// 1.
    Casual,
    /// 2.
    Roleplay,
    /// 3.
    Rampage,
    /// 4.
    SomethingDifferent,
}

impl PlayStyle {
    /// All styles, in cycling order.
    pub const ALL: [Self; 5] = [
        Self::Serious,
        Self::Casual,
        Self::Roleplay,
        Self::Rampage,
        Self::SomethingDifferent,
    ];

    /// The enum name (style, text keys and the `-playstyle` argument).
    pub fn name(self) -> &'static str {
        match self {
            Self::Serious => "Serious",
            Self::Casual => "Casual",
            Self::Roleplay => "Roleplay",
            Self::Rampage => "Rampage",
            Self::SomethingDifferent => "SomethingDifferent",
        }
    }

    fn index(self) -> usize {
        Self::ALL.iter().position(|s| *s == self).unwrap_or(1)
    }

    /// Parses `playstyle`: a name ignoring case or a raw value; values
    /// outside the enum become `Casual` (Abyssal; the original crashes).
    pub fn parse(value: &str) -> Self {
        let v = value.trim();
        if let Some(s) = Self::ALL.iter().find(|s| s.name().eq_ignore_ascii_case(v)) {
            return *s;
        }
        match v.parse::<i64>() {
            Ok(n) => match usize::try_from(n).ok().and_then(|i| Self::ALL.get(i)) {
                Some(s) => *s,
                None => {
                    tracing::warn!("serversettings.xml: playstyle {n} is out of range");
                    Self::Casual
                }
            },
            Err(_) => {
                tracing::error!("serversettings.xml: invalid playstyle {v:?}");
                Self::Casual
            }
        }
    }
}

/// Initial panel values (§2.2).
#[derive(Debug, Clone, PartialEq)]
pub struct HostDefaults {
    /// `ServerName`.
    pub name: String,
    /// `password`.
    pub password: String,
    /// `IsPublic`.
    pub public: bool,
    /// `banafterwrongpassword`.
    pub ban_after_wrong_password: bool,
    /// `maxplayers`, clamped.
    pub max_players: i32,
    /// `karmaenabled`.
    pub karma: bool,
    /// `playstyle`.
    pub play_style: PlayStyle,
    /// `language` as written (checked against the language list later).
    pub language: Option<String>,
}

impl Default for HostDefaults {
    fn default() -> Self {
        Self {
            name: String::new(),
            password: String::new(),
            public: true,
            ban_after_wrong_password: false,
            max_players: 8,
            karma: false,
            play_style: PlayStyle::Casual,
            language: None,
        }
    }
}

/// The settings bool getter: `true`/`false` only; anything else is false.
fn settings_bool(e: &Element, name: &str, default: bool) -> bool {
    let Some(v) = e.attr(name) else {
        return default;
    };
    match v.trim().to_lowercase().as_str() {
        "true" => true,
        "false" => false,
        other => {
            tracing::error!("serversettings.xml: {name}={other:?} is not a bool");
            false
        }
    }
}

impl HostDefaults {
    /// Reads the root of `serversettings.xml`; `None` (missing or broken
    /// file) gives the defaults.
    pub fn parse(root: Option<&Element>) -> Self {
        let mut d = Self::default();
        let Some(e) = root else { return d };
        d.name = e.attr("ServerName").unwrap_or_default().to_owned();
        d.password = e.attr("password").unwrap_or_default().to_owned();
        d.public = settings_bool(e, "IsPublic", true);
        d.ban_after_wrong_password = settings_bool(e, "banafterwrongpassword", false);
        d.karma = settings_bool(e, "karmaenabled", false);
        if let Some(v) = e.attr("maxplayers") {
            // Matches original behaviour: a failed parse reads as 0.
            let n = values::parse_i32(v).unwrap_or_else(|_| {
                tracing::error!("serversettings.xml: invalid maxplayers {v:?}");
                0
            });
            if n > MAX_PLAYERS {
                tracing::warn!("maxplayers {n} is above the limit {MAX_PLAYERS}");
            }
            d.max_players = n.clamp(1, MAX_PLAYERS);
        }
        if let Some(v) = e.attr("playstyle") {
            d.play_style = PlayStyle::parse(v);
        }
        d.language = e
            .attr("language")
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned);
        d
    }
}

/// The max-players box rule: a plain integer (failure → 0), clamped
/// (§5.2).
pub fn parse_max_players(text: &str) -> i32 {
    text.trim()
        .parse::<i32>()
        .unwrap_or(0)
        .clamp(1, MAX_PLAYERS)
}

/// One server language option (`texts.md` §5.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerLanguage {
    /// Shown name (endonym).
    pub label: String,
    /// Identifier (`-language` argument).
    pub identifier: String,
    /// Game languages mapping to it.
    pub maps_from: Vec<String>,
}

/// Reads `Data/languageoptions.xml`: duplicates and blank entries dropped,
/// sorted by label in UTF-16 order.
pub fn parse_server_languages(root: &Element) -> Vec<ServerLanguage> {
    let mut out: Vec<ServerLanguage> = Vec::new();
    for o in root.children_named("option") {
        let label = o.attr("label").unwrap_or_default().trim().to_owned();
        let Some(identifier) = o
            .attr("identifier")
            .map(str::trim)
            .filter(|i| !i.is_empty())
        else {
            continue;
        };
        if label.is_empty()
            || out
                .iter()
                .any(|l| l.identifier.eq_ignore_ascii_case(identifier))
        {
            continue;
        }
        out.push(ServerLanguage {
            label,
            identifier: identifier.to_owned(),
            maps_from: o
                .attr("mapsFrom")
                .map(|m| values::string_list(m).map(str::to_owned).collect())
                .unwrap_or_default(),
        });
    }
    out.sort_by(|a, b| a.label.encode_utf16().cmp(b.label.encode_utf16()));
    out
}

/// The server language of a game language; none → `English`.
pub fn default_server_language(list: &[ServerLanguage], ui_language: &str) -> String {
    list.iter()
        .find(|l| {
            l.identifier.eq_ignore_ascii_case(ui_language)
                || l.maps_from
                    .iter()
                    .any(|m| m.eq_ignore_ascii_case(ui_language))
        })
        .map_or_else(|| "English".to_owned(), |l| l.identifier.clone())
}

/// The forbidden server-name filter (§6.2).
#[derive(Debug, Clone, Default)]
pub struct ForbiddenWords {
    entries: Vec<String>,
}

impl ForbiddenWords {
    /// One entry per line, lower-cased; duplicates collapse, empty lines
    /// are ignored (Abyssal, §9).
    pub fn parse(text: &str) -> Self {
        let mut seen = HashSet::default();
        let entries = text
            .lines()
            .map(|l| l.trim_end_matches('\r').to_lowercase())
            .filter(|l| !l.trim().is_empty())
            .filter(|l| seen.insert(l.clone()))
            .collect();
        Self { entries }
    }

    /// The first entry the name contains, trimmed.
    pub fn check(&self, name: &str) -> Option<String> {
        let lower = name.to_lowercase();
        let mut words = HashSet::default();
        for delim in [' ', '-', '.', '_', ':', ';', '\''] {
            for piece in name.split(delim) {
                words.insert(piece.to_lowercase());
            }
        }
        self.entries
            .iter()
            .find(|e| {
                if e.contains(' ') {
                    words.contains(e.trim())
                } else {
                    lower.contains(e.as_str())
                }
            })
            .map(|e| e.trim().to_owned())
    }
}

/// A `ServerExecutable` file of an enabled package (§5.5).
#[derive(Debug, Clone, PartialEq)]
pub struct ServerExecutable {
    /// Package name.
    pub package: String,
    /// Resolved file path.
    pub path: PathBuf,
    /// `(package game version, vanilla game version)` when the package is
    /// older than vanilla.
    pub outdated: Option<(String, String)>,
}

impl ServerExecutable {
    fn label(&self) -> String {
        let stem = self
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        format!("{} - {stem}", self.package)
    }
}

/// What the dedicated server is started with (§6.3).
#[derive(Debug, Clone, PartialEq)]
pub struct LaunchSettings {
    /// Name box text, unchanged.
    pub name: String,
    /// Public tick box.
    pub public: bool,
    /// Play style.
    pub play_style: PlayStyle,
    /// Ban tick box.
    pub ban_after_wrong_password: bool,
    /// Karma tick box.
    pub karma: bool,
    /// Max players box text.
    pub max_players: String,
    /// Selected language identifier.
    pub language: String,
    /// Password text.
    pub password: String,
    /// Host's Steam P2P endpoint, when available.
    pub endpoint: Option<String>,
    /// Random owner key (at least 1).
    pub owner_key: i32,
    /// Debug switch.
    pub lenient_handshake: bool,
    /// The chosen mod executable (`None` = vanilla).
    pub executable: Option<ServerExecutable>,
}

fn dotnet_bool(b: bool) -> &'static str {
    if b { "True" } else { "False" }
}

impl LaunchSettings {
    /// The arguments, in the original's order (the relay's `-pipes` come
    /// later).
    pub fn args(&self) -> Vec<String> {
        let mut a: Vec<String> = vec![
            "-name".into(),
            self.name.clone(),
            "-public".into(),
            dotnet_bool(self.public).into(),
            "-playstyle".into(),
            self.play_style.name().into(),
            "-banafterwrongpassword".into(),
            dotnet_bool(self.ban_after_wrong_password).into(),
            "-karmaenabled".into(),
            dotnet_bool(self.karma).into(),
            "-maxplayers".into(),
            self.max_players.clone(),
            "-language".into(),
            self.language.clone(),
        ];
        if self.password.trim().is_empty() {
            a.push("-nopassword".into());
        } else {
            a.push("-password".into());
            a.push(self.password.clone());
        }
        if let Some(e) = &self.endpoint {
            a.push("-endpoint".into());
            a.push(e.clone());
        }
        a.push("-ownerkey".into());
        a.push(self.owner_key.to_string());
        if self.lenient_handshake {
            a.push("-lenienthandshake".into());
        }
        a
    }

    /// The executable, relative to the working directory.
    pub fn executable_path(&self, windows: bool) -> PathBuf {
        match &self.executable {
            Some(exe) => {
                let stem = exe.path.with_extension("");
                if windows {
                    stem.with_extension("exe")
                } else {
                    stem
                }
            }
            None if windows => PathBuf::from("DedicatedServer.exe"),
            None => PathBuf::from("./DedicatedServer"),
        }
    }
}

/// A question the client asks in a message box before going on.
#[derive(Debug, Clone, PartialEq)]
pub enum HostConfirm {
    /// A mod executable was picked (§5.5); No selects `Vanilla`.
    ModExecutable(String),
    /// The public server's name has a forbidden word (§6.1 step 2).
    ForbiddenName {
        /// The matched entry.
        word: String,
        /// The server name.
        name: String,
    },
    /// The mod executable is older than the game (§6.1 step 3).
    OutdatedExecutable(ServerExecutable),
}

impl HostConfirm {
    /// Header, body and buttons of the message box.
    pub fn texts(&self, t: &dyn MenuTexts) -> (String, String, Vec<String>) {
        match self {
            Self::ModExecutable(exe) => (
                t.game("Warning"),
                t.game("ModServerExesAtYourOwnRisk")
                    .replace("[exename]", exe),
                vec![t.game("Yes"), t.game("No")],
            ),
            Self::ForbiddenName { word, name } => (
                String::new(),
                t.game("forbiddenservernameverification")
                    .replace("[forbiddenword]", word)
                    .replace("[servername]", name),
                vec![t.game("yes"), t.game("no")],
            ),
            Self::OutdatedExecutable(exe) => {
                let (game, vanilla) = exe.outdated.clone().unwrap_or_default();
                let warning = t
                    .game("versionmismatchwarning")
                    .replace("[gameversion]", &game)
                    .replace("[contentversion]", &vanilla);
                let verify = t
                    .game("versionmismatch.verifylaunch")
                    .replace("[exename]", &exe.package);
                (
                    String::new(),
                    format!("{warning}\n\n{verify}"),
                    vec![t.game("yes"), t.game("no")],
                )
            }
        }
    }
}

/// What the panel asks the client to do.
#[derive(Debug, Clone, PartialEq)]
pub enum HostAction {
    /// Ask this; answer with [`HostServerPanel::answer`].
    Confirm(HostConfirm),
    /// Every check passed: start the dedicated server with these settings.
    Start(Box<LaunchSettings>),
}

/// Data the panel is built from.
#[derive(Debug, Clone, Default)]
pub struct HostData {
    /// Initial values.
    pub defaults: HostDefaults,
    /// Server language list.
    pub languages: Vec<ServerLanguage>,
    /// UI language identifier (for the default server language).
    pub ui_language: String,
    /// Forbidden server names.
    pub forbidden: Arc<ForbiddenWords>,
}

/// The Host Server panel's content.
#[derive(Debug)]
pub struct HostServerPanel {
    banner: NodeId,
    name_tag: NodeId,
    description: NodeId,
    prev: NodeId,
    next: NodeId,
    play_style: PlayStyle,
    name: NodeId,
    max_players: NodeId,
    minus: NodeId,
    plus: NodeId,
    password: NodeId,
    language: NodeId,
    languages: Vec<ServerLanguage>,
    exe_row: NodeId,
    exe_drop: NodeId,
    executables: Vec<ServerExecutable>,
    exe_selected: Option<usize>,
    content: NodeId,
    public: NodeId,
    ban: NodeId,
    karma: NodeId,
    start: NodeId,
    forbidden: Arc<ForbiddenWords>,
}

/// The first `None`-state sprite of a play style's banner style.
fn banner_sprite(ui: &Ui, style: PlayStyle) -> Option<crate::style::UiSprite> {
    let name = format!("PlayStyleBanner.{}", style.name());
    let found = ui
        .resources()
        .styles
        .style(&name)
        .and_then(|s| s.sprites_for(State::None).next().cloned());
    if found.is_none() {
        tracing::error!("UI style {name} has no banner sprite");
    }
    found
}

impl HostServerPanel {
    /// Builds the content into the panel frame (§3).
    pub fn build(ui: &mut Ui, frame: NodeId, texts: &dyn MenuTexts, data: &HostData) -> Self {
        let scale = ui.scale().scale;
        let d = &data.defaults;
        let content = ui.group(
            Some(frame),
            Layout::rel(0.7, 0.95).anchor(Anchor::Center),
            false,
            Anchor::TopCenter,
        );
        ui.set_group(content, 0, 0.01, true);

        // §3.2 Header.
        let header = ui.text(
            Some(content),
            Layout::rel(1.0, 0.05),
            &texts.game("HostServerButton"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_text_options(header, Some("LargeFont"), false, Some(true));
        ui.set_fixed_size(header, true);

        // §3.3 Play-style container.
        let container = ui.frame(Some(content), Layout::rel(1.35, 0.1), StyleRef::None);
        ui.set_color(container, Color::BLACK);
        let cw = ui.rect(container).w;
        let serious = banner_sprite(ui, PlayStyle::Serious);
        let aspect = serious
            .as_ref()
            .and_then(|s| {
                let language = ui.resources().language.clone();
                paint::resolve(&s.sprite, &language, ui.textures())
            })
            .map_or(2.5, |r| r.source.w as f32 / r.source.h.max(1) as f32);
        let banner = ui.image_sprite(
            Some(container),
            Layout::rel(1.0, 0.1),
            serious.map(|s| s.sprite).unwrap_or_else(empty_sprite),
            ScaleMode::SmallestExtent,
        );
        let banner_h = (cw as f32 / aspect) as i32;
        ui.set_abs_size(banner, [cw, banner_h]);
        ui.set_fixed_size(banner, true);
        let glow = ui.frame(
            Some(banner),
            Layout::abs(cw + 1, banner_h + 1).anchor(Anchor::Center),
            StyleRef::Named("InnerGlow"),
        );
        ui.set_color(glow, Color::BLACK);
        ui.set_focusable(glow, false);
        let name_tag = ui.text(
            Some(banner),
            Layout::rel(0.15, 0.05).rel_offset(0.01, 0.03),
            "",
            Alignment::CENTER,
            StyleRef::Named("GUISlopedHeader"),
        );
        ui.set_text_options(name_tag, Some("SmallFont"), false, None);
        ui.set_text_color(name_tag, Color::WHITE);
        let arrow_max = (150.0 * scale) as i32;
        let arrow = |ui: &mut Ui, anchor: Anchor| {
            ui.button(
                Some(container),
                Layout::rel(0.05, 1.0)
                    .anchor(anchor)
                    .rel_offset(0.02, 0.0)
                    .limits([0, 0], [i32::MAX, arrow_max]),
                "",
                Alignment::CENTER,
                StyleRef::Named("UIToggleButton"),
            )
        };
        let prev = arrow(ui, Anchor::CenterLeft);
        for part in ui.children(prev) {
            ui.set_flip_horizontal(part, true);
        }
        let next = arrow(ui, Anchor::CenterRight);
        let longest = PlayStyle::ALL
            .iter()
            .map(|s| texts.game(&format!("servertagdescription.{}", s.name())))
            .max_by_key(|t| t.encode_utf16().count())
            .unwrap_or_default();
        let description = ui.text(
            Some(container),
            Layout::rel(1.0, 0.05).anchor(Anchor::BottomCenter),
            &longest,
            Alignment::CENTER,
            StyleRef::None,
        );
        ui.set_text_options(description, Some("Font"), true, None);
        ui.set_color(
            description,
            Color {
                a: 204,
                ..Color::BLACK
            },
        );
        let text_color = ui
            .resources()
            .styles
            .style("GUITextBlock")
            .map_or(Color::WHITE, |s| s.text_color);
        ui.set_text_color(description, text_color);
        let pad = 10.0 * scale;
        ui.set_text_padding(description, [pad; 4]);
        let text_h = ui.fit_text_height(description);
        let desc_h = text_h + (15.0 * scale) as i32;
        ui.set_abs_size(description, [cw, desc_h]);
        ui.set_fixed_size(description, true);
        ui.set_abs_size(container, [cw, banner_h + desc_h]);
        ui.set_fixed_size(container, true);

        // §3.1 row 3: spacer.
        ui.frame(Some(content), Layout::rel(1.0, 0.025), StyleRef::None);

        // §3.4 Row template.
        let row = |ui: &mut Ui, key: &str, fixed: bool| {
            let label = ui.text(
                Some(content),
                Layout::rel(1.0, 0.05),
                &texts.game(key),
                Alignment::CENTER_LEFT,
                StyleRef::Default,
            );
            ui.set_fixed_size(label, fixed);
            label
        };
        let field = Layout::rel(0.5, 1.0).anchor(Anchor::CenterRight);

        let name_row = row(ui, "ServerName", true);
        let name = ui.text_box(
            Some(name_row),
            field,
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_box_max_len(name, Some(SERVER_NAME_MAX_LEN));
        ui.set_text_box_text(name, &d.name);

        let max_row = row(ui, "MaxPlayers", true);
        let stepper = ui.group(Some(max_row), field, true, Anchor::CenterLeft);
        ui.set_group(stepper, 0, 0.1, true);
        let square = Layout::rel(1.0, 1.0).basis(ScaleBasis::BothHeight);
        let minus = ui.button(
            Some(stepper),
            square,
            "",
            Alignment::CENTER,
            StyleRef::Named("GUIMinusButton"),
        );
        ui.set_click_sound(minus, UiSound::Decrease);
        let max_players = ui.text_box(
            Some(stepper),
            Layout::rel(0.6, 1.0),
            &d.max_players.to_string(),
            Alignment::CENTER,
            StyleRef::Default,
        );
        let plus = ui.button(
            Some(stepper),
            square,
            "",
            Alignment::CENTER,
            StyleRef::Named("GUIPlusButton"),
        );
        ui.set_click_sound(plus, UiSound::Increase);

        let password_row = row(ui, "Password", true);
        let password = ui.text_box(
            Some(password_row),
            field,
            &d.password,
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_box_masked(password, true);

        // The language row is the one field row left stretchable (§3.9).
        let language_row = row(ui, "Language", false);
        let default_language = default_server_language(&data.languages, &data.ui_language);
        let wanted = d
            .language
            .clone()
            .unwrap_or_else(|| default_language.clone());
        let selected = data
            .languages
            .iter()
            .position(|l| l.identifier.eq_ignore_ascii_case(&wanted))
            .or_else(|| {
                data.languages
                    .iter()
                    .position(|l| l.identifier == default_language)
            });
        let labels: Vec<String> = data.languages.iter().map(|l| l.label.clone()).collect();
        let language = ui.drop_down(
            Some(language_row),
            field,
            &labels,
            selected,
            StyleRef::Default,
        );

        let exe_row = row(ui, "ServerExecutable", true);
        let exe_drop = ui.drop_down(
            Some(exe_row),
            field,
            &["Vanilla".to_owned()],
            None,
            StyleRef::Default,
        );

        // §3.11 Tick boxes.
        let tick_row = |ui: &mut Ui| {
            let r = ui.group(Some(content), Layout::rel(1.0, 0.04), true, Anchor::TopLeft);
            ui.set_group(r, 0, 0.0, false);
            ui.set_fixed_size(r, true);
            r
        };
        let upper = tick_row(ui);
        let public = ui.tick_box(
            Some(upper),
            Layout::rel(0.5, 1.0),
            &texts.game("PublicServer"),
            StyleRef::Default,
        );
        ui.set_tooltip(public, Some(texts.game("PublicServerToolTip")));
        ui.set_ticked(public, d.public);
        let ban = ui.tick_box(
            Some(upper),
            Layout::rel(0.5, 1.0),
            &texts.game("ServerSettingsBanAfterWrongPassword"),
            StyleRef::Default,
        );
        ui.set_ticked(ban, d.ban_after_wrong_password);
        let lower = tick_row(ui);
        let karma = ui.tick_box(
            Some(lower),
            Layout::rel(0.5, 1.0),
            &texts.game("HostServerKarmaSetting"),
            StyleRef::Default,
        );
        ui.set_tooltip(karma, Some(texts.game("hostserverkarmasettingtooltip")));
        ui.set_ticked(karma, d.karma);

        ui.frame(Some(content), Layout::rel(1.0, 0.05), StyleRef::None);
        let start = ui.button(
            Some(content),
            Layout::rel(0.4, 0.07),
            &texts.game("StartServerButton"),
            Alignment::CENTER,
            StyleRef::Named("GUIButtonLarge"),
        );
        // Abyssal (§9): without a language list Start cannot work.
        if data.languages.is_empty() {
            tracing::error!("Data/languageoptions.xml is missing or empty");
            ui.set_enabled(start, false);
        }

        let mut panel = Self {
            banner,
            name_tag,
            description,
            prev,
            next,
            play_style: d.play_style,
            name,
            max_players,
            minus,
            plus,
            password,
            language,
            languages: data.languages.clone(),
            exe_row,
            exe_drop,
            executables: Vec::new(),
            exe_selected: None,
            content,
            public,
            ban,
            karma,
            start,
            forbidden: Arc::clone(&data.forbidden),
        };
        panel.apply_play_style(ui, texts, d.play_style);
        panel
    }

    /// §4.2: banner, name tag, description.
    fn apply_play_style(&mut self, ui: &mut Ui, texts: &dyn MenuTexts, style: PlayStyle) {
        let sprite = banner_sprite(ui, style);
        let color = sprite
            .as_ref()
            .and_then(|s| s.banner_color)
            .unwrap_or(Color::WHITE);
        ui.set_image_sprite(self.banner, sprite.map(|s| s.sprite));
        self.play_style = style;
        let joiner = if ui.resources().language == "French" {
            "\u{a0}: "
        } else {
            ": "
        };
        let tag = format!(
            "{}{joiner}{}",
            texts.game("serverplaystyle"),
            texts.game(&format!("servertag.{}", style.name()))
        );
        ui.set_text(self.name_tag, &tag);
        ui.set_normal_color(self.name_tag, color);
        let scale = ui.scale().scale;
        let w = ui.text_width(self.name_tag);
        let h = ui.fit_text_height(self.name_tag) as f32;
        ui.set_abs_size(
            self.name_tag,
            [(w + 25.0 * scale) as i32, (h + 10.0 * scale) as i32],
        );
        ui.set_text(
            self.description,
            &texts.game(&format!("servertagdescription.{}", style.name())),
        );
        let align = if ui.text_line_count(self.description) <= 1 {
            Alignment::CENTER
        } else {
            Alignment::CENTER_LEFT
        };
        ui.set_text_align(self.description, align);
    }

    /// Opening the panel refreshes the executable list from the enabled
    /// packages (§5.5).
    pub fn refresh_executables(
        &mut self,
        ui: &mut Ui,
        texts: &dyn MenuTexts,
        executables: &[ServerExecutable],
    ) {
        let was_pickable = !self.executables.is_empty();
        if executables != self.executables.as_slice() {
            let keep = self
                .exe_selected
                .and_then(|i| self.executables.get(i))
                .and_then(|old| executables.iter().position(|e| e == old));
            self.executables = executables.to_vec();
            self.exe_selected = keep;
            // Rebuilt with the new items; a removed selection falls back to
            // `Vanilla` (Abyssal, §9).
            let entries: Vec<String> = std::iter::once("Vanilla".to_owned())
                .chain(self.executables.iter().map(ServerExecutable::label))
                .collect();
            let selected = Some(keep.map_or(0, |i| i + 1));
            ui.remove(self.exe_drop);
            self.exe_drop = ui.drop_down(
                Some(self.exe_row),
                Layout::rel(0.5, 1.0).anchor(Anchor::CenterRight),
                &entries,
                selected,
                StyleRef::Default,
            );
            for (i, exe) in self.executables.iter().enumerate() {
                if let Some((game, vanilla)) = &exe.outdated {
                    let tip = texts
                        .game("versionmismatchwarning")
                        .replace("[gameversion]", game)
                        .replace("[contentversion]", vanilla);
                    let red = ui.resources().styles.color("Red");
                    ui.set_drop_down_item_style(self.exe_drop, i + 1, Some(tip), red);
                }
            }
        }
        let pickable = !self.executables.is_empty();
        if pickable != was_pickable || !pickable {
            ui.set_visible(self.exe_row, pickable);
            ui.set_ignore_layout(self.exe_row, !pickable);
            ui.relayout_group(self.content);
        }
    }

    /// Handles this update's events.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        events: &[UiEvent],
        texts: &dyn MenuTexts,
    ) -> Vec<HostAction> {
        let mut actions = Vec::new();
        for event in events {
            match *event {
                UiEvent::Clicked(id) if id == self.prev || id == self.next => {
                    let n = PlayStyle::ALL.len();
                    let i = self.play_style.index();
                    let i = if id == self.prev {
                        (i + n - 1) % n
                    } else {
                        (i + 1) % n
                    };
                    self.apply_play_style(ui, texts, PlayStyle::ALL[i]);
                }
                UiEvent::Clicked(id) if id == self.minus || id == self.plus => {
                    let delta = if id == self.plus { 1 } else { -1 };
                    let current = ui
                        .text_box_text(self.max_players)
                        .trim()
                        .parse::<i32>()
                        .unwrap_or(0);
                    let value = current.saturating_add(delta).clamp(1, MAX_PLAYERS);
                    ui.set_text_box_text(self.max_players, &value.to_string());
                }
                UiEvent::Submitted(id) if id == self.max_players => {
                    ui.release_focus();
                    self.validate_max_players(ui);
                }
                UiEvent::FocusLost(id) if id == self.max_players => {
                    self.validate_max_players(ui);
                }
                UiEvent::Chosen(id, index) if id == self.exe_drop => {
                    self.exe_selected = index.checked_sub(1);
                    if let Some(exe) = self.exe_selected.and_then(|i| self.executables.get(i)) {
                        actions.push(HostAction::Confirm(HostConfirm::ModExecutable(exe.label())));
                    }
                }
                UiEvent::Clicked(id) if id == self.start => {
                    actions.extend(self.start_checks(ui, 1));
                }
                _ => {}
            }
        }
        actions
    }

    fn validate_max_players(&self, ui: &mut Ui) {
        let value = parse_max_players(&ui.text_box_text(self.max_players));
        ui.set_text_box_text(self.max_players, &value.to_string());
    }

    /// Runs the Start checks from `step` on (§6.1).
    fn start_checks(&self, ui: &mut Ui, step: u8) -> Option<HostAction> {
        let name = ui.text_box_text(self.name);
        if step <= 1 && name.is_empty() {
            ui.flash(self.name, None);
            return None;
        }
        if step <= 2
            && ui.ticked(self.public)
            && let Some(word) = self.forbidden.check(&name)
        {
            return Some(HostAction::Confirm(HostConfirm::ForbiddenName {
                word,
                name,
            }));
        }
        let exe = self
            .exe_selected
            .and_then(|i| self.executables.get(i))
            .cloned();
        if step <= 3
            && let Some(exe) = exe.as_ref().filter(|e| e.outdated.is_some())
        {
            return Some(HostAction::Confirm(HostConfirm::OutdatedExecutable(
                exe.clone(),
            )));
        }
        // Step 4 (waiting for submarine hashes) needs the submarine list.
        let language = ui
            .drop_down_selected(self.language)
            .and_then(|i| self.languages.get(i))
            .map(|l| l.identifier.clone())?;
        Some(HostAction::Start(Box::new(LaunchSettings {
            name,
            public: ui.ticked(self.public),
            play_style: self.play_style,
            ban_after_wrong_password: ui.ticked(self.ban),
            karma: ui.ticked(self.karma),
            max_players: ui.text_box_text(self.max_players),
            language,
            password: ui.text_box_text(self.password),
            endpoint: None,
            owner_key: owner_key(),
            lenient_handshake: false,
            executable: exe,
        })))
    }

    /// The answer to a [`HostConfirm`]: `yes` = the first button.
    pub fn answer(&mut self, ui: &mut Ui, confirm: &HostConfirm, yes: bool) -> Vec<HostAction> {
        match confirm {
            HostConfirm::ModExecutable(_) => {
                if !yes {
                    self.exe_selected = None;
                    ui.select_drop_down(self.exe_drop, 0);
                }
                Vec::new()
            }
            HostConfirm::ForbiddenName { .. } if yes => {
                self.start_checks(ui, 3).into_iter().collect()
            }
            HostConfirm::OutdatedExecutable(_) if yes => {
                self.start_checks(ui, 4).into_iter().collect()
            }
            _ => Vec::new(),
        }
    }
}

/// A random positive owner key (`-ownerkey`), at least 1.
fn owner_key() -> i32 {
    use std::hash::{BuildHasher, RandomState};
    let n = RandomState::new().hash_one(std::time::SystemTime::now());
    i32::try_from(n % (i32::MAX as u64)).unwrap_or(0).max(1)
}

fn empty_sprite() -> SpriteDef {
    SpriteDef {
        texture: None,
        source: None,
        size: [1.0, 1.0],
        overrides: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn root(xml: &str) -> Element {
        Document::parse(xml).expect("fixture parses").root
    }

    #[test]
    fn settings_file_values() {
        let d = HostDefaults::parse(None);
        assert_eq!(d, HostDefaults::default());
        assert!(d.public && !d.ban_after_wrong_password && d.max_players == 8);
        let d = HostDefaults::parse(Some(&root(
            r#"<x servername="My sub" ISPUBLIC="yes" maxplayers="20" playstyle="rampage" karmaenabled=" TRUE "/>"#,
        )));
        assert_eq!(d.name, "My sub");
        assert!(!d.public, "a bad bool reads as false");
        assert_eq!(d.max_players, 16);
        assert_eq!(d.play_style, PlayStyle::Rampage);
        assert!(d.karma);
        for (v, want) in [("0", 1), ("-5", 1), ("7.9", 7), ("abc", 1)] {
            let d = HostDefaults::parse(Some(&root(&format!(r#"<x maxplayers="{v}"/>"#))));
            assert_eq!(d.max_players, want, "{v}");
        }
        assert_eq!(PlayStyle::parse("3"), PlayStyle::Rampage);
        assert_eq!(PlayStyle::parse("7"), PlayStyle::Casual);
        assert_eq!(PlayStyle::parse("nope"), PlayStyle::Casual);
    }

    #[test]
    fn max_players_box_rule() {
        for (t, want) in [
            ("abc", 1),
            ("99", 16),
            ("-3", 1),
            ("07", 7),
            (" 5 ", 5),
            ("+4", 4),
            ("99999999999", 1),
        ] {
            assert_eq!(parse_max_players(t), want, "{t:?}");
        }
    }

    #[test]
    fn server_languages() {
        let list = parse_server_languages(&root(
            r#"<options>
                <option label="Русский" identifier="Russian"/>
                <option label="English" identifier="English"/>
                <option label="中文" identifier="Chinese" mapsFrom="Simplified Chinese, Traditional Chinese"/>
                <option label="Čeština" identifier="Czech"/>
                <option label="Español" identifier="Spanish" mapsFrom="Castilian Spanish"/>
                <option label="Dup" identifier="english"/>
                <option label=" " identifier="Blank"/>
                <option label="NoId"/>
            </options>"#,
        ));
        let labels: Vec<&str> = list.iter().map(|l| l.label.as_str()).collect();
        assert_eq!(labels, ["English", "Español", "Čeština", "Русский", "中文"]);
        assert_eq!(
            default_server_language(&list, "Traditional Chinese"),
            "Chinese"
        );
        assert_eq!(default_server_language(&list, "Russian"), "Russian");
        assert_eq!(default_server_language(&list, "Japanese"), "English");
    }

    #[test]
    fn forbidden_words() {
        let f = ForbiddenWords::parse("bad\n ab \nfoo bar\n\nBAD\n");
        assert_eq!(f.entries.len(), 3);
        assert_eq!(f.check("a Badger").as_deref(), Some("bad"));
        assert_eq!(f.check("ab-cd").as_deref(), Some("ab"));
        assert_eq!(f.check("tabby"), None, "whole-word entries need a word");
        assert_eq!(f.check("x_foo bar").as_deref(), Some("foo bar"));
        assert_eq!(f.check("clean"), None);
    }

    #[test]
    fn launch_arguments() {
        let mut s = LaunchSettings {
            name: " Sub ".into(),
            public: true,
            play_style: PlayStyle::SomethingDifferent,
            ban_after_wrong_password: false,
            karma: true,
            max_players: "8".into(),
            language: "English".into(),
            password: "  ".into(),
            endpoint: None,
            owner_key: 42,
            lenient_handshake: false,
            executable: None,
        };
        assert_eq!(
            s.args(),
            [
                "-name",
                " Sub ",
                "-public",
                "True",
                "-playstyle",
                "SomethingDifferent",
                "-banafterwrongpassword",
                "False",
                "-karmaenabled",
                "True",
                "-maxplayers",
                "8",
                "-language",
                "English",
                "-nopassword",
                "-ownerkey",
                "42",
            ]
        );
        s.password = "pw".into();
        s.endpoint = Some("STEAM_1".into());
        s.lenient_handshake = true;
        let a = s.args();
        assert_eq!(
            &a[14..],
            [
                "-password",
                "pw",
                "-endpoint",
                "STEAM_1",
                "-ownerkey",
                "42",
                "-lenienthandshake"
            ]
        );
        assert_eq!(s.executable_path(false), PathBuf::from("./DedicatedServer"));
        assert_eq!(
            s.executable_path(true),
            PathBuf::from("DedicatedServer.exe")
        );
        s.executable = Some(ServerExecutable {
            package: "Mod".into(),
            path: PathBuf::from("Mods/X/Server.dll"),
            outdated: None,
        });
        assert_eq!(s.executable_path(true), PathBuf::from("Mods/X/Server.exe"));
        assert_eq!(s.executable_path(false), PathBuf::from("Mods/X/Server"));
    }
}
