// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The pause menu: the global Escape chain's decision, the entries per game
//! mode, the framed button column with its verification prompts, and the
//! in-game settings overlay it opens.
//! Rules: docs/specs/pause-menu.md (overlay: docs/specs/settings-menu.md §1.2).
//!
//! Like the HUDs it knows nothing about the session: the client describes
//! the screen and the game mode in a [`MenuContext`], feeds window events,
//! and acts on the [`PauseOutput`] of each update.

use abyssal_config::Settings;

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::machines::frame::normalize;
use crate::input::InputEvent;
use crate::rect::{Anchor, ScaleBasis};
use crate::screens::main_menu::MenuTexts;
use crate::screens::message_box::MessageBox;
use crate::screens::settings_menu::{SettingsAction, SettingsContext, SettingsMenu, Tab};
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiResources, UiSound};

/// The selected screen (§6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuScreen {
    /// The main menu: the pause menu never opens there (§3.1 step 1).
    MainMenu,
    /// The game screen (rounds and test modes).
    Game,
    /// The submarine editor.
    SubEditor,
    /// The character editor.
    CharacterEditor,
    /// Any other screen (server lobby, server list, level editor, …).
    Other,
}

/// The running game mode with what its entries depend on (§6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionMode {
    /// Single-player campaign.
    SinglePlayerCampaign {
        /// The loaded level is a friendly outpost level.
        friendly_outpost: bool,
        /// The campaign's crew-dead flag.
        crew_dead: bool,
        /// The session forbids saving (a round mission says so).
        saving_disallowed: bool,
    },
    /// An editor's test mode.
    Test {
        /// An editor started the test and can be returned to (Abyssal's
        /// `play --sub` has none, `pause-menu.md` §12, D2).
        editor: bool,
    },
    /// A multiplayer session on this client (also the host's own client).
    Multiplayer {
        /// The mode is a campaign.
        campaign: bool,
        /// This client owns the server.
        server_owner: bool,
        /// This client has the `ManageRound` permission.
        manage_round: bool,
        /// The loaded level is a friendly outpost level.
        friendly_outpost: bool,
        /// The session forbids saving.
        saving_disallowed: bool,
    },
    /// Tutorials and other single-player modes.
    Other,
}

/// Where the menu is opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MenuContext {
    /// The selected screen.
    pub screen: MenuScreen,
    /// The game session's mode; `None` without a session.
    pub session: Option<SessionMode>,
}

/// A pause menu entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    /// `PauseMenuResume`.
    Resume,
    /// `PauseMenuSettings`.
    Settings,
    /// `PauseMenuRetry` (single-player campaign).
    Retry,
    /// `PauseMenuSaveQuit` (campaigns).
    SaveQuit,
    /// `PauseMenuReturnToEditor` (test mode).
    ReturnToEditor,
    /// `ReturnToServerlobby` (multiplayer).
    ServerLobby,
    /// `EndRound` (multiplayer).
    EndRound,
    /// `PauseMenuQuit`: back to the main menu.
    Quit,
    /// Abyssal: quit the game from the pause menu (user decision
    /// 2026-12-21; the original's pause menu only goes to the main menu).
    QuitGame,
}

/// One button of the menu: what it is, its text key, the text key of its
/// verification prompt, and whether it is red (§6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntrySpec {
    /// The entry.
    pub entry: Entry,
    /// Text key of the label.
    pub text: &'static str,
    /// Text key of the verification prompt; `None` = acts at once.
    pub verification: Option<&'static str>,
    /// Red normal, hover and pressed colours.
    pub red: bool,
}

const fn spec(
    entry: Entry,
    text: &'static str,
    verification: Option<&'static str>,
    red: bool,
) -> EntrySpec {
    EntrySpec {
        entry,
        text,
        verification,
        red,
    }
}

/// The entries in button order for a screen and game mode (§6.1).
pub fn entries(ctx: &MenuContext) -> Vec<EntrySpec> {
    let mut out = vec![
        spec(Entry::Resume, "PauseMenuResume", None, false),
        spec(Entry::Settings, "PauseMenuSettings", None, false),
    ];
    if ctx.screen == MenuScreen::Game {
        match ctx.session {
            Some(SessionMode::SinglePlayerCampaign {
                friendly_outpost,
                crew_dead,
                saving_disallowed,
            }) => {
                out.push(spec(
                    Entry::Retry,
                    "PauseMenuRetry",
                    Some("PauseMenuRetryVerification"),
                    false,
                ));
                if friendly_outpost && !crew_dead && !saving_disallowed {
                    out.push(spec(
                        Entry::SaveQuit,
                        "PauseMenuSaveQuit",
                        Some("PauseMenuSaveAndReturnToMainMenuVerification"),
                        false,
                    ));
                }
            }
            Some(SessionMode::Test { editor }) => {
                // Abyssal: without an editor there is nothing to return to
                // (§12, D2).
                if editor {
                    out.push(spec(
                        Entry::ReturnToEditor,
                        "PauseMenuReturnToEditor",
                        None,
                        false,
                    ));
                }
            }
            Some(SessionMode::Multiplayer {
                campaign,
                server_owner,
                manage_round,
                friendly_outpost,
                saving_disallowed,
            }) => {
                if !server_owner {
                    out.push(spec(
                        Entry::ServerLobby,
                        "ReturnToServerlobby",
                        Some("PauseMenuReturnToServerLobbyVerificationSelf"),
                        false,
                    ));
                }
                if manage_round {
                    if campaign && friendly_outpost && !saving_disallowed {
                        out.push(spec(
                            Entry::SaveQuit,
                            "PauseMenuSaveQuit",
                            Some("PauseMenuSaveAndReturnToServerLobbyVerification"),
                            true,
                        ));
                    }
                    let verification = if campaign {
                        "PauseMenuReturnToServerLobbyVerification"
                    } else {
                        "EndRoundSubNotAtLevelEnd"
                    };
                    out.push(spec(Entry::EndRound, "EndRound", Some(verification), true));
                }
            }
            Some(SessionMode::Other) | None => {}
        }
    }
    let editor_screen = matches!(
        ctx.screen,
        MenuScreen::SubEditor | MenuScreen::CharacterEditor
    );
    let verification = match ctx.session {
        Some(_) => Some("PauseMenuQuitVerification"),
        None if editor_screen => Some("PauseMenuQuitVerificationEditor"),
        None => None,
    };
    out.push(spec(Entry::Quit, "PauseMenuQuit", verification, false));
    // Abyssal deviation (`pause-menu.md` §6.1 note): quit the game directly.
    out.push(spec(
        Entry::QuitGame,
        "own:pause-menu-quit-game",
        Some("own:pause-menu-quit-game-verification"),
        false,
    ));
    out
}

/// A label or prompt text: `own:` keys are Abyssal's strings, the rest are
/// game texts.
fn text_of(t: &dyn MenuTexts, key: &str) -> String {
    match key.strip_prefix("own:") {
        Some(own) => t.own(own, &[]),
        None => t.game(key),
    }
}

/// What the global Escape chain sees (§2). The social overlay and code-mod
/// hooks are not modelled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EscapeState {
    /// A text box has keyboard focus.
    pub text_focus: bool,
    /// The visible message box is a verification prompt.
    pub verification_prompt: bool,
    /// The visible message box is a round summary with a visible continue
    /// button.
    pub summary_continue: bool,
    /// Tutorial content (video or popup) is running.
    pub tutorial_content: bool,
    /// The tab menu is open.
    pub tab_menu: bool,
    /// The visible message box is the bug reporter.
    pub bug_reporter: bool,
    /// The pause menu is open.
    pub pause_menu: bool,
    /// A campaign interface is shown and not forced.
    pub campaign_ui: bool,
    /// The controlled character has an active item interface.
    pub item_interface: bool,
    /// A health window is open.
    pub health_window: bool,
    /// The command interface is open.
    pub command_interface: bool,
    /// Sub editor, not wiring, and the controlled character has a selected
    /// item.
    pub editor_selected_item: bool,
}

/// What one Escape press does in the global chain (§2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EscapeStep {
    /// Release the keyboard focus.
    ReleaseFocus,
    /// Close the verification prompt.
    ClosePrompt,
    /// Remove the round summary.
    CloseSummary,
    /// Close the tutorial content.
    CloseTutorialContent,
    /// Close the tab menu.
    CloseTabMenu,
    /// Close the bug reporter box.
    CloseBugReporter,
    /// Toggle the open pause menu closed.
    ClosePauseMenu,
    /// Hide the campaign interface.
    HideCampaignUi,
    /// Toggle the pause menu (opens it; also closes the settings overlay).
    TogglePauseMenu,
    /// Nothing in the global chain: an open window closes in its own update.
    None,
}

/// The first matching case of the global Escape chain (§2).
pub fn escape_step(s: &EscapeState) -> EscapeStep {
    if s.text_focus {
        EscapeStep::ReleaseFocus
    } else if s.verification_prompt {
        EscapeStep::ClosePrompt
    } else if s.summary_continue {
        EscapeStep::CloseSummary
    } else if s.tutorial_content {
        EscapeStep::CloseTutorialContent
    } else if s.tab_menu {
        EscapeStep::CloseTabMenu
    } else if s.bug_reporter {
        EscapeStep::CloseBugReporter
    } else if s.pause_menu {
        EscapeStep::ClosePauseMenu
    } else if s.campaign_ui {
        EscapeStep::HideCampaignUi
    } else if !s.item_interface
        && !s.health_window
        && !s.command_interface
        && !s.editor_selected_item
    {
        EscapeStep::TogglePauseMenu
    } else {
        EscapeStep::None
    }
}

/// What an update reports.
#[derive(Debug, Default)]
pub struct PauseOutput {
    /// UI sounds.
    pub sounds: Vec<UiSound>,
    /// An entry was chosen (and confirmed if it asks); the menu is closed.
    pub chosen: Option<Entry>,
    /// Actions of the settings overlay. `Close` has already closed it.
    pub settings: Vec<SettingsAction>,
    /// A button of a box opened with [`PauseMenu::show_box`] was clicked:
    /// the box's tag and the button index. The box is closed.
    pub box_answer: Option<(u32, usize)>,
    /// Everything that happened to the menu's controls, for those that mods
    /// have added.
    pub events: Vec<crate::ui::UiEvent>,
}

/// The open part of the menu.
enum Shown {
    Closed,
    Menu {
        root: NodeId,
        /// The frame around the buttons, and their column.
        inner: NodeId,
        column: NodeId,
        buttons: Vec<(NodeId, EntrySpec)>,
    },
    Settings {
        root: NodeId,
        menu: Box<SettingsMenu>,
    },
}

/// The pause menu and the in-game settings overlay, with their own GUI
/// tree.
pub struct PauseMenu {
    ui: Ui,
    shown: Shown,
    context: MenuContext,
    /// The verification prompt and the entry it confirms.
    prompt: Option<(MessageBox, EntrySpec)>,
    /// A box of the overlay (settings confirmations) and its tag.
    other_box: Option<(MessageBox, u32)>,
    /// Toggling prevented by game code (§3.3).
    prevented: bool,
    /// The settings the overlay was built from (rebuilt on resize, SM §1.3).
    settings_source: Option<(Settings, SettingsContext)>,
    resized: bool,
}

impl std::fmt::Debug for PauseMenu {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PauseMenu")
            .field("open", &self.is_open())
            .field("settings_open", &self.settings_open())
            .finish_non_exhaustive()
    }
}

/// Space between the buttons at GUI scale 1 (§5.1 item 5).
const SPACING: f32 = 15.0;
/// The inner frame's minimum size (absolute pixels, §5.1 item 3).
const MIN_SIZE: [i32; 2] = [250, 300];
/// The settings overlay parent's minimum size (SM §1.2).
const OVERLAY_MIN: [i32; 2] = [640, 480];

impl PauseMenu {
    /// A closed menu for `context`.
    pub fn new(
        res: UiResources,
        screen: (u32, u32),
        context: MenuContext,
    ) -> Result<Self, abyssal_font::FontError> {
        Ok(Self {
            ui: Ui::new(res, screen)?,
            shown: Shown::Closed,
            context,
            prompt: None,
            other_box: None,
            prevented: false,
            settings_source: None,
            resized: false,
        })
    }

    /// The GUI tree (tests, measurements).
    pub fn ui(&self) -> &Ui {
        &self.ui
    }

    /// The GUI tree, for the controls mods add to the open menu.
    pub fn ui_mut(&mut self) -> &mut Ui {
        &mut self.ui
    }

    /// The open menu and its column of buttons, for the controls of mods.
    pub fn parts(&self) -> Option<(NodeId, NodeId)> {
        match &self.shown {
            Shown::Menu { root, column, .. } => Some((*root, *column)),
            _ => None,
        }
    }

    /// Makes the frame as high as the column needs it: mods have added buttons.
    pub fn grow(&mut self) {
        let Shown::Menu { inner, column, .. } = &self.shown else {
            return;
        };
        let (inner, ui) = (*inner, &mut self.ui);
        let spacing = (SPACING * ui.scale().scale) as i32;
        let children = ui.children(*column).to_vec();
        let sum: i32 = children.iter().map(|b| ui.rect(*b).h + spacing).sum();
        let least = ((sum as f32 / 0.8) as i32).max(ui.rect(inner).h);
        ui.set_limits(inner, [MIN_SIZE[0], least], [i32::MAX, i32::MAX]);
        ui.recompute();
    }

    /// Changes where the menu is opened next.
    pub fn set_context(&mut self, context: MenuContext) {
        self.context = context;
    }

    /// Prevents or allows toggling (§3.3).
    pub fn set_prevented(&mut self, prevented: bool) {
        self.prevented = prevented;
    }

    /// The pause menu is open (flag *P*).
    pub fn is_open(&self) -> bool {
        matches!(self.shown, Shown::Menu { .. })
    }

    /// The settings overlay is open (flag *S*).
    pub fn settings_open(&self) -> bool {
        matches!(self.shown, Shown::Settings { .. })
    }

    /// The menu or the overlay is shown: it takes the mouse and the keyboard
    /// (an input-blocking menu, §4).
    pub fn blocks_input(&self) -> bool {
        !matches!(self.shown, Shown::Closed)
    }

    /// The menu or the overlay pauses the world (§4): always, except in a
    /// running multiplayer round.
    pub fn pauses_game(&self) -> bool {
        self.blocks_input()
            && !matches!(self.context.session, Some(SessionMode::Multiplayer { .. }))
    }

    /// A verification prompt is open.
    pub fn prompt_open(&self) -> bool {
        self.prompt.is_some()
    }

    /// The buttons of the open menu (tests, scripted clicks).
    pub fn buttons(&self) -> Vec<(Entry, crate::rect::Rect)> {
        match &self.shown {
            Shown::Menu { buttons, .. } => buttons
                .iter()
                .map(|(id, s)| (s.entry, self.ui.rect(*id)))
                .collect(),
            _ => Vec::new(),
        }
    }

    /// The verification prompt's buttons (Yes, No), if one is open.
    pub fn prompt_buttons(&self) -> Vec<crate::rect::Rect> {
        self.prompt
            .as_ref()
            .map(|(mb, _)| mb.buttons().iter().map(|b| self.ui.rect(*b)).collect())
            .unwrap_or_default()
    }

    /// The inner frame of the open menu.
    pub fn frame_rect(&self) -> Option<crate::rect::Rect> {
        match &self.shown {
            Shown::Menu { root, .. } => {
                // Root → blocker, inner frame.
                let inner = *self.ui.children(*root).get(1)?;
                Some(self.ui.rect(inner))
            }
            _ => None,
        }
    }

    /// The pending settings of the open overlay (live volume preview).
    pub fn settings_pending(&self) -> Option<&Settings> {
        match &self.shown {
            Shown::Settings { menu, .. } => Some(menu.pending()),
            _ => None,
        }
    }

    /// Feeds one window event (all of them: the menu ignores what it does
    /// not need while closed).
    pub fn event(&mut self, ev: &InputEvent, t: &dyn MenuTexts) {
        if let InputEvent::Resized(w, h) = ev
            && *w > 0
            && *h > 0
            && self.ui.screen() != (*w, *h)
        {
            self.ui.resize((*w, *h));
            self.resized = true;
        }
        if let Shown::Settings { menu, .. } = &mut self.shown {
            menu.input(&mut self.ui, ev, t);
        }
        self.ui.input(ev);
    }

    /// Toggles the menu (§3.1). Returns whether it is open afterwards.
    pub fn toggle(&mut self, t: &dyn MenuTexts) -> bool {
        if self.context.screen == MenuScreen::MainMenu || self.prevented {
            return self.is_open();
        }
        let was_open = self.is_open();
        self.close_all();
        if !was_open {
            self.build(t);
        }
        self.is_open()
    }

    /// One Escape press reaching the pause menu while it or the overlay is
    /// shown (§2): `blocked` = a health window, item interface or command
    /// interface keeps Escape (case 11). Returns the step taken.
    pub fn escape(&mut self, blocked: bool, t: &dyn MenuTexts) -> EscapeStep {
        let step = escape_step(&EscapeState {
            text_focus: self.ui.keyboard_focus().is_some(),
            verification_prompt: self.prompt.is_some(),
            pause_menu: self.is_open(),
            item_interface: blocked,
            ..EscapeState::default()
        });
        match step {
            EscapeStep::ReleaseFocus => self.ui.release_focus(),
            EscapeStep::ClosePrompt => self.close_prompt(),
            EscapeStep::ClosePauseMenu | EscapeStep::TogglePauseMenu => {
                self.toggle(t);
            }
            _ => {}
        }
        step
    }

    /// Closes the verification prompt (= "No").
    pub fn close_prompt(&mut self) {
        if let Some((mb, _)) = self.prompt.take() {
            mb.close(&mut self.ui);
        }
    }

    /// Opens the settings overlay (the Settings entry, SM §1.2) on the
    /// Graphics tab, without the Extra Content tab.
    pub fn open_settings(
        &mut self,
        current: &Settings,
        context: SettingsContext,
        t: &dyn MenuTexts,
    ) {
        self.close_all();
        self.settings_source = Some((current.clone(), context));
        self.build_settings(t);
    }

    /// Makes applied settings the overlay's current ones (its rebuilds
    /// start from them).
    pub fn settings_applied(&mut self, settings: &Settings) {
        if let Some((s, _)) = &mut self.settings_source {
            *s = settings.clone();
        }
    }

    /// Rebuilds the overlay's audio page with new device lists.
    pub fn rebuild_audio(&mut self, t: &dyn MenuTexts, outputs: Vec<String>, inputs: Vec<String>) {
        if let Shown::Settings { menu, .. } = &mut self.shown {
            menu.rebuild_audio(&mut self.ui, t, outputs, inputs);
        }
    }

    /// Shows a message box over the overlay (settings confirmations); its
    /// answer comes back with `tag` in [`PauseOutput::box_answer`].
    pub fn show_box(&mut self, tag: u32, header: &str, body: &str, buttons: &[String]) {
        if let Some((mb, _)) = self.other_box.take() {
            mb.close(&mut self.ui);
        }
        let mb = MessageBox::build(&mut self.ui, header, body, buttons, None);
        self.other_box = Some((mb, tag));
    }

    /// Closes everything: the menu, the overlay and their boxes.
    pub fn close_all(&mut self) {
        self.close_prompt();
        if let Some((mb, _)) = self.other_box.take() {
            mb.close(&mut self.ui);
        }
        self.ui.close_context_menu();
        match std::mem::replace(&mut self.shown, Shown::Closed) {
            Shown::Closed => {}
            Shown::Menu { root, .. } | Shown::Settings { root, .. } => self.ui.remove(root),
        }
    }

    /// One frame: the menu's GUI update, its buttons and the overlay.
    pub fn update(&mut self, dt: f32, t: &dyn MenuTexts) -> PauseOutput {
        let mut out = PauseOutput::default();
        if std::mem::take(&mut self.resized) {
            // Rebuilt in place (pause-menu.md U4, SM §1.3).
            match self.shown {
                Shown::Menu { .. } => {
                    self.close_all();
                    self.build(t);
                }
                Shown::Settings { .. } => {
                    self.close_all();
                    self.build_settings(t);
                }
                Shown::Closed => {}
            }
        }
        let events = self.ui.update(dt);
        if let Some((mb, tag)) = &self.other_box
            && let Some(i) = mb.clicked(&events)
        {
            let tag = *tag;
            if let Some((mb, _)) = self.other_box.take() {
                mb.close(&mut self.ui);
            }
            out.box_answer = Some((tag, i));
        } else if let Some((mb, entry)) = &self.prompt
            && let Some(i) = mb.clicked(&events)
        {
            let entry = *entry;
            self.close_prompt();
            if i == 0 {
                // Yes: the menu closes, then the action (§7.2).
                self.close_all();
                out.chosen = Some(entry.entry);
            }
        } else if let Shown::Menu { buttons, .. } = &self.shown {
            let clicked = buttons.iter().find_map(|(id, s)| {
                events
                    .iter()
                    .any(|e| matches!(e, crate::ui::UiEvent::Clicked(c) if c == id))
                    .then_some(*s)
            });
            if let Some(s) = clicked {
                match s.verification {
                    None => {
                        self.close_all();
                        out.chosen = Some(s.entry);
                    }
                    Some(key) => {
                        let buttons = [t.game("Yes"), t.game("No")];
                        let mb =
                            MessageBox::build(&mut self.ui, "", &text_of(t, key), &buttons, None);
                        self.prompt = Some((mb, s));
                    }
                }
            }
        } else if let Shown::Settings { menu, .. } = &mut self.shown {
            let actions = menu.update(&mut self.ui, &events, t);
            if actions.contains(&SettingsAction::Close) {
                self.close_all();
            }
            out.settings = actions;
        }
        out.sounds = self.ui.take_sounds();
        out.events = events;
        out
    }

    /// Draws the menu or the overlay and their tool tips, without the
    /// cursor (drawn last by [`PauseMenu::draw_cursor`]).
    pub fn draw(&mut self, list: &mut UiDrawList) {
        if !self.blocks_input() {
            return;
        }
        self.ui.draw_layers(list, &mut |_, _, _| {});
        self.ui.draw_tooltip_layer(list);
    }

    /// Draws the cursor while the menu or the overlay is shown (§10).
    pub fn draw_cursor(&mut self, list: &mut UiDrawList) {
        if !self.blocks_input() {
            return;
        }
        let pos = self.ui.mouse_pos();
        let kind = self.ui.cursor_kind();
        self.ui.draw_cursor_at(list, pos, kind);
    }

    /// Builds the menu (§5, §6).
    fn build(&mut self, t: &dyn MenuTexts) {
        let ui = &mut self.ui;
        let canvas = ui.canvas();
        let root = ui.frame(
            Some(canvas),
            Layout::rel(1.0, 1.0).anchor(Anchor::Center),
            StyleRef::None,
        );
        let full_w = ui.screen().0 as f32 / ui.ui_rect().w.max(1) as f32;
        let blocker = ui.frame(
            Some(root),
            Layout::rel(full_w, 1.0).anchor(Anchor::Center),
            StyleRef::Named("GUIBackgroundBlocker"),
        );
        ui.set_focusable(blocker, true);
        let inner = ui.frame(
            Some(root),
            Layout::rel(0.13, 0.3)
                .anchor(Anchor::Center)
                .limits(MIN_SIZE, [i32::MAX, i32::MAX]),
            StyleRef::Default,
        );
        // The bug-report button (§9) waits for decision D1 (§12).
        let column = ui.group(
            Some(inner),
            Layout::rel(0.7, 0.8)
                .anchor(Anchor::BottomCenter)
                .rel_offset(0.0, 0.06),
            false,
            Anchor::TopLeft,
        );
        let spacing = (SPACING * ui.scale().scale) as i32;
        ui.set_group(column, spacing, 0.0, false);
        let red = ui.resources().styles.color("Red");
        let mut buttons = Vec::new();
        for s in entries(&self.context) {
            let b = ui.button(
                Some(column),
                Layout::rel(1.0, 0.1),
                &text_of(t, s.text),
                Alignment::CENTER,
                StyleRef::Default,
            );
            if s.red
                && let Some(red) = red
            {
                ui.set_button_colors(
                    b,
                    red,
                    red.lerp(Color::WHITE, 0.5),
                    red.lerp(Color::BLACK, 0.5),
                );
            }
            buttons.push((b, s));
        }
        ui.recompute();
        // §5.2: one text scale for all labels, then grow the frame.
        let ids: Vec<NodeId> = buttons.iter().map(|(b, _)| *b).collect();
        normalize(ui, &ids);
        let sum: i32 = ids.iter().map(|b| ui.rect(*b).h + spacing).sum();
        // Matches original behaviour: the second operand is the old min
        // width, not the old min height (§5.2 step 2 quirk).
        let min_h = ((sum as f32 / 0.8) as i32).max(MIN_SIZE[0]);
        ui.set_limits(inner, [MIN_SIZE[0], min_h], [i32::MAX, i32::MAX]);
        ui.recompute();
        self.shown = Shown::Menu {
            root,
            inner,
            column,
            buttons,
        };
    }

    /// Builds the settings overlay (SM §1.2).
    fn build_settings(&mut self, t: &dyn MenuTexts) {
        let Some((current, context)) = self.settings_source.clone() else {
            return;
        };
        let ui = &mut self.ui;
        let canvas = ui.canvas();
        let root = ui.frame(
            Some(canvas),
            Layout::rel(1.0, 1.0).anchor(Anchor::Center),
            StyleRef::None,
        );
        let full_w = ui.screen().0 as f32 / ui.ui_rect().w.max(1) as f32;
        let blocker = ui.frame(
            Some(root),
            Layout::rel(full_w, 1.0).anchor(Anchor::Center),
            StyleRef::Named("GUIBackgroundBlocker"),
        );
        ui.set_focusable(blocker, true);
        let parent = ui.frame(
            Some(root),
            Layout::rel(1.0, 0.8)
                .anchor(Anchor::Center)
                .basis(ScaleBasis::Smallest)
                .limits(OVERLAY_MIN, [i32::MAX, i32::MAX]),
            StyleRef::Default,
        );
        let menu = SettingsMenu::build(ui, parent, t, &current, context, false, Tab::Graphics);
        ui.recompute();
        self.shown = Shown::Settings {
            root,
            menu: Box::new(menu),
        };
    }
}

#[cfg(test)]
mod tests;
