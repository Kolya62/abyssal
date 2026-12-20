// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The main menu screen.
//! Rules: `docs/specs/main-menu.md` (Abyssal deviations: §11,
//! `docs/adr/0006-remote-content-opt-in.md`).

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::paint;
use crate::rect::Anchor;
use crate::screens::support::SupportBlock;
use crate::screens::tutorials::TutorialInfo;
use crate::screens::xml_layout::{XmlContext, load_children};
use crate::style::{State, UiSprite};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, ScaleMode, StyleRef, Ui, UiEvent};
use abyssal_core::perlin::noise01;

/// Content the panels show.
pub struct MenuData<'a> {
    /// Tutorials in list order.
    pub tutorials: &'a [TutorialInfo],
    /// Completed tutorial names (`tutorial.<id>`).
    pub completed: &'a [String],
    /// Root of `Content/Texts/Credits.xml`.
    pub credits: Option<&'a abyssal_xml::Element>,
    /// Conditions and paths for XML layouts.
    pub xml: XmlContext<'a>,
}

/// The Tutorials panel's parts (`main-menu.md` §5.5).
#[derive(Debug)]
struct TutorialsPanel {
    list: NodeId,
    banner: NodeId,
    header: NodeId,
    description: NodeId,
    start: NodeId,
    entries: Vec<TutorialInfo>,
}

/// The Credits panel's scrolling list.
#[derive(Debug)]
struct Credits {
    list: NodeId,
    speed: f32,
}

/// Texts the menu shows.
pub trait MenuTexts {
    /// A game text by key, in the active language (with the original's
    /// fallbacks).
    fn game(&self, key: &str) -> String;
    /// One of Abyssal's own strings (`i18n/<lang>/game.ftl`).
    fn own(&self, key: &str, args: &[(&str, &str)]) -> String;
    /// A game text, or `None` when neither the language nor English has it.
    fn game_opt(&self, key: &str) -> Option<String> {
        let text = self.game(key);
        (text != key).then_some(text)
    }
    /// Every text with `key` in the active language only (no English
    /// fallback), in registry order.
    fn selected_variants(&self, _key: &str) -> Vec<String> {
        Vec::new()
    }
}

/// What the menu asks the client to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuAction {
    /// Quit the game.
    Quit,
    /// Open the settings panel (the client builds the settings menu into
    /// [`MainMenu::settings_frame`]); with a tab name for the Mods and
    /// Extra Content shortcuts.
    OpenSettings(Option<&'static str>),
    /// Close the settings menu (another panel was selected).
    CloseSettings,
    /// Ask before opening a URL.
    OpenLink(String),
    /// Show the tutorial warning before opening this panel
    /// (`main-menu.md` §5.4); `None` = the server browser.
    TutorialWarning(Option<Panel>),
    /// The Host Server panel was opened: refresh its executable list
    /// (`host-server-menu.md` §5.5).
    HostServerOpened,
    /// The Load Game panel was opened: rebuild its save list
    /// (`save-list.md` §3.1).
    LoadGameOpened,
    /// The New Game panel was opened (`campaign-setup.md` §1.2).
    NewGameOpened,
}

/// The panel shown on the right (`main-menu.md` §5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    /// None.
    None,
    /// Settings menu.
    Settings,
    /// Single-player campaign setup.
    NewGame,
    /// Saved games.
    LoadGame,
    /// Host a server.
    HostServer,
    /// Tutorials.
    Tutorials,
    /// Credits.
    Credits,
}

/// Wiki root, used because no language defines `EditorDisclaimerWikiUrl`
/// (`main-menu.md` §4.3).
const WIKI_URL: &str = "https://barotraumagame.com/wiki";

/// The main menu: built once per screen size and language.
#[derive(Debug)]
pub struct MainMenu {
    root: NodeId,
    column: NodeId,
    footers: [NodeId; 2],
    titles: [NodeId; 2],
    buttons: Vec<(NodeId, Button)>,
    panels: Vec<(Panel, NodeId)>,
    settings_frame: NodeId,
    credits_close: NodeId,
    panel: Panel,
    background: Option<UiSprite>,
    vignette: Option<UiSprite>,
    credits: Option<Credits>,
    tutorials: Option<TutorialsPanel>,
    /// "Support the author" block (ADR 0008).
    support: SupportBlock,
    /// Game time in seconds (drives the background drift).
    time: f64,
    /// `tutorialskipwarning`: warn before the first game is started.
    pub tutorial_warning: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Button {
    Tutorials,
    LoadGame,
    NewGame,
    JoinServer,
    HostServer,
    Mods,
    ExtraContent,
    SubEditor,
    CharacterEditor,
    Settings,
    Wiki,
    Credits,
    Quit,
}

/// Picks a pseudo-random index from the clock (not synchronised, like the
/// original's choice of the background).
fn random_index(len: usize) -> usize {
    use std::hash::{BuildHasher, RandomState};
    if len == 0 {
        return 0;
    }
    (RandomState::new().hash_one(std::time::SystemTime::now()) % len as u64) as usize
}

impl MainMenu {
    /// Builds the menu into `ui` (which should be empty).
    pub fn build(
        ui: &mut Ui,
        texts: &dyn MenuTexts,
        version: &str,
        game_version: &str,
        data: &MenuData<'_>,
    ) -> Self {
        let canvas = ui.canvas();
        let ui_rect = ui.ui_rect();
        let full_w = ui.screen().0 as f32 / ui_rect.w.max(1) as f32;
        let root = ui.frame(Some(canvas), Layout::rel(full_w, 1.0), StyleRef::None);
        ui.set_focusable(root, false);

        // §3.1 Footers: lines stack upward; the line created last is lowest.
        let footer_color = Color::WHITE.mul_alpha(0.7);
        let footer = |ui: &mut Ui, lines: &[String], align: Alignment| {
            let group = ui.group(
                Some(root),
                Layout::rel(1.0, 0.06).anchor(Anchor::BottomCenter),
                false,
                Anchor::BottomLeft,
            );
            for line in lines {
                let text = ui.text(
                    Some(group),
                    Layout::rel(1.0, 0.3),
                    line,
                    align,
                    StyleRef::Default,
                );
                ui.set_text_options(text, Some("SmallFont"), false, None);
                ui.set_text_color(text, footer_color);
                ui.move_to_first(text);
            }
            group
        };
        let left = footer(
            ui,
            &[texts.own(
                "menu-version",
                &[("version", version), ("game", game_version)],
            )],
            Alignment::BOTTOM_LEFT,
        );
        let right = footer(
            ui,
            &[texts.own("menu-disclaimer", &[])],
            Alignment::BOTTOM_RIGHT,
        );

        // Abyssal: "Support the author" block in the top-right corner
        // (`main-menu.md` §11 item 8, ADR 0008).
        let support = SupportBlock::build(ui, root, texts);

        // §3.3 Title and its shadow.
        let title_layout = Layout::rel(0.4, 0.25)
            .anchor(Anchor::BottomRight)
            .rel_offset(0.08, 0.05);
        let shadow = ui.image(
            Some(root),
            // Offsets point away from a bottom-right anchor, so −8 moves the
            // shadow right and down.
            title_layout.offset(-8, -8),
            StyleRef::Named("TitleText"),
        );
        ui.set_color(shadow, Color::BLACK.mul_alpha(0.5));
        ui.set_focusable(shadow, false);
        let title = ui.image(Some(root), title_layout, StyleRef::Named("TitleText"));

        // §4 Navigation column.
        let column = ui.group(
            Some(root),
            Layout::rel(0.3, 0.85)
                .anchor(Anchor::CenterLeft)
                .offset(50, 0),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(column, 0, 0.02, true);
        let mut buttons = Vec::new();
        #[allow(clippy::type_complexity)]
        let groups: [(&str, Option<&str>, f32, f32, &[(&str, Button)]); 4] = [
            (
                "MainMenuCampaignIcon",
                Some("CampaignLabel"),
                1.0,
                0.10,
                &[
                    ("TutorialButton", Button::Tutorials),
                    ("LoadGameButton", Button::LoadGame),
                    ("NewGameButton", Button::NewGame),
                ],
            ),
            (
                "MainMenuMultiplayerIcon",
                Some("MultiplayerLabel"),
                1.0,
                0.05,
                &[
                    ("JoinServerButton", Button::JoinServer),
                    ("HostServerButton", Button::HostServer),
                ],
            ),
            (
                "MainMenuCustomizeIcon",
                Some("CustomizeLabel"),
                1.0,
                0.15,
                &[
                    ("settingstab.mods", Button::Mods),
                    ("settingstab.dlc", Button::ExtraContent),
                    ("SubEditorButton", Button::SubEditor),
                    ("CharacterEditorButton", Button::CharacterEditor),
                ],
            ),
            (
                "MainMenuOptionIcon",
                None,
                0.8,
                0.0,
                &[
                    ("SettingsButton", Button::Settings),
                    ("EditorDisclaimerWikiLink", Button::Wiki),
                    ("CreditsButton", Button::Credits),
                    ("QuitButton", Button::Quit),
                ],
            ),
        ];
        for (icon, header, height, indent, items) in groups {
            let row = ui.group(
                Some(column),
                Layout::rel(0.9, height).rel_offset(indent, 0.0),
                true,
                Anchor::TopLeft,
            );
            let list = if let Some(header) = header {
                let icon = ui.image(Some(row), Layout::rel(0.2, 0.7), StyleRef::Named(icon));
                ui.set_focusable(icon, false);
                ui.frame(Some(row), Layout::rel(0.02, 0.0), StyleRef::None);
                let block = ui.group(
                    Some(row),
                    Layout::rel(0.75, 0.75).rel_offset(0.0, 0.25),
                    false,
                    Anchor::TopLeft,
                );
                let head = ui.text(
                    Some(block),
                    Layout::rel(1.0, 0.18),
                    &texts.game(header),
                    Alignment::LEFT,
                    StyleRef::Named("MainMenuGUITextBlock"),
                );
                ui.set_text_options(head, Some("LargeFont"), false, Some(true));
                ui.set_text_color(head, Color::BLACK);
                let plate = ui.frame(
                    Some(block),
                    Layout::rel(1.0, 1.0),
                    StyleRef::Named("MainMenuGUIFrame"),
                );
                let list = ui.group(Some(plate), Layout::rel(0.8, 0.2), false, Anchor::TopLeft);
                ui.set_group(list, 0, 0.035, false);
                list
            } else {
                let icon = ui.image(Some(row), Layout::rel(0.15, 0.6), StyleRef::Named(icon));
                ui.set_focusable(icon, false);
                ui.frame(Some(row), Layout::rel(0.01, 0.0), StyleRef::None);
                let block = ui.group(Some(row), Layout::rel(0.8, 1.0), false, Anchor::TopLeft);
                let list = ui.group(Some(block), Layout::rel(0.8, 0.25), false, Anchor::TopLeft);
                ui.set_group(list, 0, 0.035, false);
                list
            };
            for (key, action) in items {
                // Mods, Extra Content and Settings sit in a container that
                // would also hold their badge (§4.3–4.4).
                let parent = if matches!(
                    action,
                    Button::Mods | Button::ExtraContent | Button::Settings
                ) {
                    let holder = ui.frame(Some(list), Layout::rel(1.0, 1.0), StyleRef::None);
                    ui.set_focusable(holder, false);
                    holder
                } else {
                    list
                };
                let button = ui.button(
                    Some(parent),
                    Layout::rel(1.0, 1.0),
                    &texts.game(key),
                    Alignment::LEFT,
                    StyleRef::Named("MainMenuGUIButton"),
                );
                ui.set_text_options(button, None, false, Some(true));
                buttons.push((button, *action));
            }
        }

        // §5.3 Panel frames.
        let ultrawide = ui.screen().0 as f32 / ui.screen().1.max(1) as f32 > 2.3;
        let limits = ([600, 400], [2000, 1500]);
        #[allow(clippy::type_complexity)]
        let specs: [(Panel, f32, f32, ([i32; 2], [i32; 2]), StyleRef<'_>); 6] = [
            (Panel::Settings, 0.6, 0.8, limits, StyleRef::None),
            (Panel::NewGame, 0.6, 0.65 * 1.15, limits, StyleRef::Default),
            (Panel::LoadGame, 0.6, 0.65, limits, StyleRef::Default),
            (
                Panel::HostServer,
                0.6 * 0.7,
                0.65 * 1.2,
                ([420, 480], [1400, 1800]),
                StyleRef::Default,
            ),
            (Panel::Tutorials, 0.6, 0.65, limits, StyleRef::Default),
            (
                Panel::Credits,
                1.0,
                1.0,
                ([0, 0], [i32::MAX, i32::MAX]),
                StyleRef::None,
            ),
        ];
        let mut panels = Vec::new();
        let mut settings_frame = root;
        let mut credits_close = root;
        let mut credits = None;
        let mut tutorials = None;
        for (panel, w, h, (min, max), style) in specs {
            let mut layout = Layout::rel(w, h).limits(min, max);
            layout = if ultrawide {
                layout.anchor(Anchor::Center)
            } else {
                layout.anchor(Anchor::CenterRight).rel_offset(0.05, 0.0)
            };
            let frame = ui.frame(Some(root), layout, style);
            if matches!(style, StyleRef::None) {
                ui.set_focusable(frame, false);
            }
            ui.set_visible(frame, false);
            match panel {
                Panel::Settings => settings_frame = frame,
                Panel::Credits => {
                    let (list, speed) = Self::build_credits(ui, frame, ultrawide, data);
                    credits = Some(Credits { list, speed });
                    credits_close = ui.button(
                        Some(frame),
                        Layout::rel(0.1, 0.05)
                            .anchor(Anchor::BottomRight)
                            .rel_offset(0.02, 0.02),
                        &texts.game("close"),
                        Alignment::CENTER,
                        StyleRef::Default,
                    );
                }
                Panel::Tutorials => {
                    tutorials = Some(Self::build_tutorials(ui, frame, texts, data));
                }
                // Built by the client (`host-server-menu.md`, `save-list.md`).
                Panel::HostServer | Panel::LoadGame | Panel::NewGame => {}
                _ => {
                    // Abyssal: panels whose contents are not ported yet say so.
                    let note = ui.text(
                        Some(frame),
                        Layout::rel(0.9, 0.2).anchor(Anchor::Center),
                        &texts.own("menu-not-implemented", &[]),
                        Alignment::CENTER,
                        StyleRef::Default,
                    );
                    ui.set_text_options(note, Some("SubHeadingFont"), true, None);
                }
            }
            panels.push((panel, frame));
        }

        let styles = std::sync::Arc::clone(&ui.resources().styles);
        let background = styles.style("MainMenuBackground").and_then(|style| {
            let candidates: Vec<&UiSprite> = style.sprites_for(State::None).collect();
            candidates
                .get(random_index(candidates.len()))
                .map(|s| (*s).clone())
        });
        let vignette = styles
            .style("mainmenuvignette")
            .and_then(|s| s.sprites_for(State::None).next().cloned());
        if vignette.is_none() {
            tracing::error!("UI style MainMenuVignette is missing");
        }

        Self {
            root,
            column,
            footers: [left, right],
            titles: [shadow, title],
            buttons,
            panels,
            settings_frame,
            credits_close,
            panel: Panel::None,
            background,
            vignette,
            credits,
            tutorials,
            support,
            time: 0.0,
            tutorial_warning: false,
        }
    }

    /// The frame the settings menu is built into.
    pub fn settings_frame(&self) -> NodeId {
        self.settings_frame
    }

    /// The frame of a panel.
    pub fn panel_frame(&self, panel: Panel) -> Option<NodeId> {
        self.panels
            .iter()
            .find(|(p, _)| *p == panel)
            .map(|(_, f)| *f)
    }

    /// Credits (`main-menu.md` §5.7): a darkening blocker, a glow and a
    /// style-less list filled from `Credits.xml` that scrolls by itself.
    fn build_credits(
        ui: &mut Ui,
        frame: NodeId,
        ultrawide: bool,
        data: &MenuData<'_>,
    ) -> (NodeId, f32) {
        let full_w = ui.screen().0 as f32 / ui.ui_rect().w.max(1) as f32;
        let mut blocker = Layout::rel(full_w, 1.0).anchor(Anchor::Center);
        if !ultrawide {
            blocker = blocker.rel_offset(0.05, 0.0);
        }
        let blocker = ui.frame(
            Some(frame),
            blocker,
            StyleRef::Named("GUIBackgroundBlocker"),
        );
        ui.set_focusable(blocker, false);
        let glow = ui.frame(
            Some(frame),
            Layout::rel(0.75, 1.5).anchor(Anchor::CenterRight),
            StyleRef::Named("OuterGlow"),
        );
        ui.set_color(glow, Color::rgba(0, 0, 0, 204));
        ui.set_focusable(glow, false);
        let list = ui.list_box(Some(glow), Layout::rel(1.0, 1.0), StyleRef::None);
        ui.hide_list_scroll_bar(list);
        ui.set_list_selectable(list, false);
        let mut speed = 100.0;
        if let Some(root) = data.credits {
            speed = root
                .attr("scrollspeed")
                .and_then(|v| abyssal_xml::values::parse_f32(v).ok())
                .unwrap_or(100.0);
            let spacing = root
                .attr("spacing")
                .and_then(|v| abyssal_xml::values::parse_i32(v).ok())
                .unwrap_or(0);
            ui.set_list_spacing(list, spacing);
            let content = ui.list_content(list);
            load_children(ui, content, root, &data.xml);
            for item in ui.children(content) {
                ui.set_focusable(item, false);
            }
        }
        (list, speed)
    }

    /// Tutorials (`main-menu.md` §5.5, `tutorials.md`).
    fn build_tutorials(
        ui: &mut Ui,
        frame: NodeId,
        texts: &dyn MenuTexts,
        data: &MenuData<'_>,
    ) -> TutorialsPanel {
        let inner = ui.frame(
            Some(frame),
            Layout::rel(0.9, 0.9).anchor(Anchor::Center),
            StyleRef::Named("InnerFrame"),
        );
        let row = ui.group(
            Some(inner),
            Layout::rel(0.95, 0.95).anchor(Anchor::Center),
            true,
            Anchor::TopLeft,
        );
        ui.set_group(row, 0, 0.02, true);
        let list = ui.list_box(Some(row), Layout::rel(0.4, 1.0), StyleRef::Default);
        let right = ui.group(Some(row), Layout::rel(0.6, 1.0), false, Anchor::TopLeft);
        ui.set_group(right, 0, 0.05, true);
        let holder = ui.frame(
            Some(right),
            Layout::rel(1.0, 0.5),
            StyleRef::Named("InnerFrame"),
        );
        let banner = ui.image_sprite(
            Some(holder),
            Layout::rel(1.0, 1.0),
            crate::style::SpriteDef {
                texture: None,
                source: None,
                size: [1.0, 1.0],
                overrides: Vec::new(),
            },
            ScaleMode::SmallestExtent,
        );
        ui.set_image_sprite(banner, None);
        let info = ui.frame(
            Some(right),
            Layout::rel(1.0, 0.5),
            StyleRef::Named("GUIFrameListBox"),
        );
        let column = ui.group(
            Some(info),
            Layout::rel(0.95, 0.9).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(column, (10.0 * ui.scale().scale) as i32, 0.0, false);
        let header = ui.text(
            Some(column),
            Layout::rel(1.0, 0.0),
            "",
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(header, Some("SubHeadingFont"), true, None);
        let description = ui.text(
            Some(column),
            Layout::rel(1.0, 0.0),
            "",
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        ui.set_text_options(description, None, true, None);
        let start = ui.button(
            Some(column),
            Layout::rel(0.5, 0.15).anchor(Anchor::BottomRight),
            &texts.game("startgamebutton"),
            Alignment::CENTER,
            StyleRef::Default,
        );
        ui.set_ignore_layout(start, true);
        let content = ui.list_content(list);
        let pad = 30.0 * ui.scale().scale;
        for t in data.tutorials {
            let entry = ui.text(
                Some(content),
                Layout::rel(1.0, 0.0),
                &texts.game(&t.name_key()),
                Alignment::CENTER_LEFT,
                StyleRef::Named("ListBoxElement"),
            );
            ui.set_text_padding(entry, [pad, 0.0, 0.0, 0.0]);
            let h = ui.fit_text_height(entry);
            // At least twice the text height (§5.5).
            ui.set_abs_size(entry, [ui.rect(content).w, h * 2]);
            ui.set_fixed_size(entry, true);
            if data
                .completed
                .iter()
                .any(|c| c.eq_ignore_ascii_case(&t.name_key()))
            {
                let side = (pad * 0.8) as i32;
                let mark = ui.image(
                    Some(entry),
                    Layout::abs(side, side).anchor(Anchor::CenterLeft),
                    StyleRef::Named("ObjectiveIndicatorCompleted"),
                );
                ui.set_focusable(mark, false);
            }
        }
        let mut panel = TutorialsPanel {
            list,
            banner,
            header,
            description,
            start,
            entries: data.tutorials.to_vec(),
        };
        panel.show(ui, texts, 0);
        panel
    }

    /// The navigation column.
    pub fn column(&self) -> NodeId {
        self.column
    }

    /// The root component.
    pub fn root(&self) -> NodeId {
        self.root
    }

    /// The open panel.
    pub fn panel(&self) -> Panel {
        self.panel
    }

    /// Selects a panel (`main-menu.md` §5.1).
    pub fn select(&mut self, ui: &mut Ui, panel: Panel, actions: &mut Vec<MenuAction>) {
        if self.panel == Panel::Settings && panel != Panel::Settings {
            actions.push(MenuAction::CloseSettings);
        }
        self.panel = panel;
        let credits = panel == Panel::Credits;
        for id in self.titles.into_iter().chain(self.footers) {
            ui.set_visible(id, !credits);
        }
        for (p, frame) in &self.panels {
            ui.set_visible(*frame, *p == panel);
        }
        self.support.set_visible(ui, panel == Panel::None);
        match panel {
            Panel::HostServer => actions.push(MenuAction::HostServerOpened),
            Panel::LoadGame => actions.push(MenuAction::LoadGameOpened),
            Panel::NewGame => actions.push(MenuAction::NewGameOpened),
            _ => {}
        }
    }

    /// Advances time and handles this update's events.
    pub fn update(
        &mut self,
        ui: &mut Ui,
        events: &[UiEvent],
        dt: f32,
        texts: &dyn MenuTexts,
    ) -> Vec<MenuAction> {
        self.time += f64::from(dt);
        let mut actions = Vec::new();
        if self.panel == Panel::Credits
            && let Some(c) = &self.credits
        {
            // Scroll at `scrollspeed` px/s and start over at the end (§5.7).
            let (pos, hidden) = ui.list_scroll(c.list);
            if hidden > 0 {
                let mut next = pos + c.speed * dt / hidden as f32;
                if next >= 1.0 {
                    next = 0.0;
                }
                ui.set_list_scroll(c.list, next);
            }
        }
        if let Some(t) = &mut self.tutorials {
            for event in events {
                match *event {
                    UiEvent::Chosen(list, index) if list == t.list => {
                        ui.push_sound(crate::ui::UiSound::Select);
                        t.show(ui, texts, index);
                    }
                    UiEvent::Clicked(b) if b == t.start => {
                        tracing::info!("starting tutorials is not implemented yet");
                    }
                    _ => {}
                }
            }
        }
        self.support.update(ui, events);
        for event in events {
            let UiEvent::Clicked(id) = event else {
                continue;
            };
            if *id == self.credits_close {
                self.select(ui, Panel::None, &mut actions);
                continue;
            }
            let Some((_, button)) = self.buttons.iter().find(|(b, _)| b == id) else {
                continue;
            };
            match button {
                Button::Tutorials => self.select(ui, Panel::Tutorials, &mut actions),
                Button::LoadGame => self.select(ui, Panel::LoadGame, &mut actions),
                Button::NewGame | Button::HostServer | Button::JoinServer
                    if self.tutorial_warning =>
                {
                    // The warning replaces the panel; the current panel
                    // becomes none (§5.1–5.2).
                    self.panel = Panel::None;
                    let target = match button {
                        Button::NewGame => Some(Panel::NewGame),
                        Button::HostServer => Some(Panel::HostServer),
                        _ => None,
                    };
                    actions.push(MenuAction::TutorialWarning(target));
                }
                Button::NewGame => self.select(ui, Panel::NewGame, &mut actions),
                Button::HostServer => self.select(ui, Panel::HostServer, &mut actions),
                Button::Credits => {
                    self.restart_credits(ui);
                    self.select(ui, Panel::Credits, &mut actions);
                }
                Button::Settings => {
                    self.select(ui, Panel::Settings, &mut actions);
                    actions.push(MenuAction::OpenSettings(None));
                }
                Button::Mods => {
                    self.select(ui, Panel::Settings, &mut actions);
                    actions.push(MenuAction::OpenSettings(Some("Mods")));
                }
                Button::ExtraContent => {
                    self.select(ui, Panel::Settings, &mut actions);
                    actions.push(MenuAction::OpenSettings(Some("DLC")));
                }
                Button::Wiki => actions.push(MenuAction::OpenLink(WIKI_URL.to_owned())),
                Button::Quit => actions.push(MenuAction::Quit),
                // Screens not ported yet.
                Button::JoinServer | Button::SubEditor | Button::CharacterEditor => {
                    tracing::info!("{button:?}: not implemented yet");
                }
            }
        }
        actions
    }

    /// Restarts the credits from the top (`main-menu.md` §5.2).
    fn restart_credits(&self, ui: &mut Ui) {
        if let Some(c) = &self.credits {
            ui.set_list_scroll(c.list, 0.0);
        }
    }

    /// Draws the background and the vignette (`main-menu.md` §2), before
    /// the GUI.
    pub fn draw_background(&self, ui: &mut Ui, list: &mut UiDrawList) {
        let (sw, sh) = ui.screen();
        let (sw, sh) = (sw as f32, sh as f32);
        let language = ui.resources().language.clone();
        let mut vignette_width = 0.0;
        let vignette = self
            .vignette
            .as_ref()
            .and_then(|v| paint::resolve(&v.sprite, &language, ui.textures()));
        if let Some(v) = &vignette {
            let scale = (sw / v.source.w as f32).min(sh / v.source.h as f32);
            vignette_width = v.source.w as f32 * scale;
        }
        if let Some(bg) = self
            .background
            .as_ref()
            .and_then(|b| paint::resolve(&b.sprite, &language, ui.textures()))
        {
            let area_x = (vignette_width / 2.0).trunc();
            let area = [area_x, 0.0, sw - area_x, sh];
            let (src_w, src_h) = (bg.source.w as f32, bg.source.h as f32);
            // Matches original behaviour: cover the area, then 10 % more.
            let scale = (area[2] / src_w).max(area[3] / src_h) * 1.1;
            let pad = [src_w * scale - area[2], src_h * scale - area[3]];
            let t = 0.02 * self.time;
            let nx = noise01(t, t, 0.0) as f32;
            let ny = noise01(t, t, 0.5) as f32;
            let center = [
                area[0] + area[2] / 2.0 + (nx - 0.5) * pad[0],
                area[1] + area[3] / 2.0 + (ny - 0.5) * pad[1],
            ];
            let w = src_w * scale;
            let h = src_h * scale;
            list.quad(
                crate::draw::TextureKey::File(bg.texture.clone()),
                [center[0] - w / 2.0, center[1] - h / 2.0, w, h],
                Some(bg.source.to_f32()),
                Color::WHITE.to_f32(),
            );
        }
        if let Some(v) = vignette {
            let scale = (sw / v.source.w as f32).min(sh / v.source.h as f32);
            list.quad(
                crate::draw::TextureKey::File(v.texture.clone()),
                [
                    0.0,
                    0.0,
                    v.source.w as f32 * scale,
                    v.source.h as f32 * scale,
                ],
                Some(v.source.to_f32()),
                Color::WHITE.to_f32(),
            );
        }
    }
}

impl TutorialsPanel {
    /// Shows a tutorial's banner, name and description and selects it.
    fn show(&mut self, ui: &mut Ui, texts: &dyn MenuTexts, index: usize) {
        let Some(t) = self.entries.get(index) else {
            ui.set_enabled(self.start, false);
            return;
        };
        ui.select_list_item(self.list, index);
        ui.set_image_sprite(self.banner, t.banner.clone());
        ui.set_text(self.header, &texts.game(&t.name_key()));
        ui.fit_text_height(self.header);
        ui.set_text(self.description, &texts.game(&t.description_key()));
        ui.fit_text_height(self.description);
    }
}
