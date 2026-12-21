// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The console window: frame, title, close button, message list, input
//! box; F3/Escape, Tab, Enter, Up/Down and Ctrl handling; copy menu.
//! Rules: docs/specs/debug-console.md §2–§4, §9, §12.

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::input::{InputEvent, Key, MouseButton};
use crate::rect::Anchor;
use crate::text::Alignment;
use crate::ui::{Layout, MenuOption, NodeId, StyleRef, Ui, UiEvent, UiResources, UiSound};

use super::complete::ArgProvider;
use super::message::colors;
use super::{ConsoleCore, Invocation, Row};

/// Rows the list keeps before the oldest is removed (more than 300 → one
/// is removed before adding, §2.4).
pub const MAX_ROWS: usize = 300;

/// Input length limit (release build, §2.1).
pub const MAX_INPUT: usize = 1000;

/// Texts of the window that come from the install.
#[derive(Debug, Clone, Default)]
pub struct WindowTexts {
    /// `DebugConsoleHelpText`.
    pub title: String,
    /// `editor.copytoclipboard`.
    pub copy: String,
}

/// What a frame of the console produced.
#[derive(Debug, Default)]
pub struct ConsoleOutput {
    /// Commands for the screen to run, in order.
    pub invocations: Vec<Invocation>,
    /// UI sounds to play.
    pub sounds: Vec<UiSound>,
}

/// The console with its window.
pub struct ConsoleWindow {
    /// The console's state.
    pub core: ConsoleCore,
    ui: Ui,
    frame: NodeId,
    list: NodeId,
    input: NodeId,
    close: NodeId,
    /// Message rows and their raw texts (help and prompt rows have none).
    rows: Vec<(NodeId, Option<String>)>,
    prompt: Option<NodeId>,
    menu: Option<(NodeId, String)>,
    copy_label: String,
    /// Keys hit since the last update (key-table names).
    hits: Vec<String>,
    /// UI keys hit since the last update.
    keys: Vec<Key>,
    ctrl: bool,
    left_shift: bool,
    shown: bool,
}

impl std::fmt::Debug for ConsoleWindow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConsoleWindow")
            .field("core", &self.core)
            .finish_non_exhaustive()
    }
}

/// Key-table name of a mouse button (`key-bindings.md` §3.1).
fn mouse_name(button: MouseButton) -> Option<&'static str> {
    Some(match button {
        MouseButton::Left => "PrimaryMouse",
        MouseButton::Right => "SecondaryMouse",
        MouseButton::Middle => "MiddleMouse",
        MouseButton::Other(3) => "MouseButton4",
        MouseButton::Other(4) => "MouseButton5",
        MouseButton::Other(_) => return None,
    })
}

impl ConsoleWindow {
    /// Builds the window (closed) for a screen of `size`.
    pub fn new(
        core: ConsoleCore,
        resources: UiResources,
        size: (u32, u32),
        texts: WindowTexts,
    ) -> Result<Self, abyssal_font::FontError> {
        let mut ui = Ui::new(resources, size)?;
        let frame = ui.frame(
            None,
            Layout::rel(0.5, 0.45)
                .limits([400, 300], [i32::MAX, i32::MAX])
                .offset(10, 10),
            StyleRef::Default,
        );
        ui.set_color(frame, Color::rgba(102, 102, 102, 204));
        let group = ui.group(
            Some(frame),
            Layout::rel(0.95, 0.9).anchor(Anchor::Center),
            false,
            Anchor::TopLeft,
        );
        ui.set_group(group, 0, 0.01, false);
        let title = ui.text(
            Some(group),
            Layout::rel(1.0, 0.05),
            &texts.title,
            Alignment::CENTER_LEFT,
            StyleRef::None,
        );
        ui.set_text_options(title, Some("SmallFont"), false, None);
        ui.set_text_color(title, colors::GREEN_YELLOW);
        let close = ui.button(
            Some(title),
            Layout::rel(0.025, 1.0).anchor(Anchor::TopRight),
            "X",
            Alignment::CENTER,
            StyleRef::None,
        );
        ui.set_state_colors(
            close,
            [
                colors::DARK_RED,
                colors::RED,
                colors::RED,
                colors::RED,
                colors::DARK_RED,
            ],
        );
        ui.set_text_color(close, Color::WHITE);
        let g = ui.rect(group);
        let list = ui.list_box(
            Some(group),
            Layout::abs(g.w, (g.h - 60).max(10)),
            StyleRef::Default,
        );
        ui.set_list_selectable(list, false);
        let input = ui.text_box(
            Some(group),
            Layout::abs(g.w, 30),
            "",
            Alignment::CENTER_LEFT,
            StyleRef::Default,
        );
        ui.set_text_box_max_len(input, Some(MAX_INPUT));
        ui.relayout_group(group);
        Ok(Self {
            core,
            ui,
            frame,
            list,
            input,
            close,
            rows: Vec::new(),
            prompt: None,
            menu: None,
            copy_label: texts.copy,
            hits: Vec::new(),
            keys: Vec::new(),
            ctrl: false,
            left_shift: false,
            shown: false,
        })
    }

    /// Is the console open?
    pub fn is_open(&self) -> bool {
        self.core.is_open()
    }

    /// Does the input box have keyboard focus?
    pub fn has_focus(&self) -> bool {
        self.core.is_open() && self.ui.keyboard_focus() == Some(self.input)
    }

    /// The window's frame on screen (mouse blocking).
    pub fn frame_rect(&self) -> crate::rect::Rect {
        self.ui.rect(self.frame)
    }

    /// Feeds an input event. Returns true when the console takes it: the
    /// keyboard while open, the mouse over the open window, and F3 always.
    pub fn event(&mut self, ev: &InputEvent) -> bool {
        let open = self.core.is_open();
        let mut taken = false;
        match ev {
            InputEvent::Key {
                key, pressed, code, ..
            } => {
                if code.as_deref() == Some("LeftShift") {
                    self.left_shift = *pressed;
                }
                if *pressed {
                    if let Some(c) = code {
                        self.hits.push(c.clone());
                    }
                    self.keys.push(key.clone());
                }
                taken = open || code.as_deref() == Some("F3");
            }
            InputEvent::Modifiers(m) => self.ctrl = m.ctrl,
            InputEvent::Text(_) => taken = open,
            InputEvent::Button { button, pressed } => {
                if !*pressed && let Some(name) = mouse_name(*button) {
                    self.hits.push(name.to_owned());
                }
                taken = open && self.over_window();
            }
            InputEvent::Wheel(_) => taken = open && self.over_window(),
            _ => {}
        }
        // The window's own GUI sees everything while open (hover, typing),
        // and resizes always.
        if open || matches!(ev, InputEvent::Resized(..) | InputEvent::Modifiers(_)) {
            if let InputEvent::Resized(w, h) = ev
                && *w > 0
                && *h > 0
            {
                self.ui.resize((*w, *h));
            }
            self.ui.input(ev);
        } else if let InputEvent::PointerMoved(_) = ev {
            self.ui.input(ev);
        }
        taken
    }

    fn over_window(&self) -> bool {
        let p = self.ui.mouse_pos();
        let r = self.ui.rect(self.frame);
        p[0] >= r.x as f32
            && p[1] >= r.y as f32
            && p[0] < (r.x + r.w) as f32
            && p[1] < (r.y + r.h) as f32
    }

    /// Opens or closes the console like F3 (focus, sound).
    pub fn toggle(&mut self, out: &mut ConsoleOutput) {
        let open = !self.core.is_open();
        self.set_open(open);
        out.sounds.push(UiSound::Select);
    }

    fn set_open(&mut self, open: bool) {
        self.core.set_open(open);
        self.shown = open;
        if open {
            self.ui.focus_text_box(self.input);
        } else {
            self.ui.release_focus();
            self.ui.close_context_menu();
        }
    }

    /// One frame (§3.1). `text_focus` = another text input has keyboard
    /// focus (bindings do not fire then); `provider` lists valid arguments
    /// for completion.
    pub fn update(
        &mut self,
        dt: f32,
        text_focus: bool,
        provider: &ArgProvider<'_>,
    ) -> ConsoleOutput {
        let mut out = ConsoleOutput::default();
        let hits = std::mem::take(&mut self.hits);
        let keys = std::mem::take(&mut self.keys);
        // 1. New messages become rows.
        self.add_rows();
        // An error opened the console: shown without focus or sound (§3.4).
        if self.core.is_open() && !self.shown {
            self.shown = true;
        } else if !self.core.is_open() && self.shown {
            // Closed by an error catcher's end.
            self.set_open(false);
        }
        // 2. Bindings while closed and no text input has focus.
        if !self.core.is_open() && !text_focus {
            out.invocations.extend(self.core.fire_bindings(&hits));
        }
        // 4. Toggle with F3 (not with Ctrl), else Escape closes.
        let f3 = hits.iter().any(|h| h == "F3");
        if f3 && !self.ctrl {
            self.toggle(&mut out);
        } else if self.core.is_open() && keys.contains(&Key::Escape) {
            self.set_open(false);
            out.sounds.push(UiSound::Select);
        }
        if !self.core.is_open() {
            return out;
        }
        // 5. The window, Tab, Ctrl+C/D/Z and Enter.
        let events = self.ui.update(dt);
        out.sounds.extend(self.ui.take_sounds());
        for e in &events {
            match e {
                UiEvent::Clicked(id) if *id == self.close => {
                    self.set_open(false);
                }
                UiEvent::SecondaryClicked(Some(on)) => {
                    if let Some((_, Some(raw))) = self.rows.iter().find(|(r, _)| r == on) {
                        let raw = raw.clone();
                        let menu = self
                            .ui
                            .open_context_menu("", vec![MenuOption::new(self.copy_label.clone())]);
                        self.menu = Some((menu, raw));
                    }
                }
                UiEvent::MenuChosen(menu, 0) => {
                    if let Some((m, raw)) = self.menu.take()
                        && m == *menu
                    {
                        self.ui.copy_to_clipboard(&raw);
                        out.sounds.push(UiSound::Select);
                    }
                }
                _ => {}
            }
        }
        let focused = self.ui.keyboard_focus() == Some(self.input);
        for key in &keys {
            match key {
                Key::Tab => {
                    let text = self.ui.text_box_text(self.input);
                    let names = self.core.names();
                    if let Some(new) =
                        self.core
                            .completion
                            .complete(&text, self.left_shift, &names, provider)
                    {
                        self.ui.set_text_box_text(self.input, &new);
                    }
                }
                Key::Up | Key::Down if focused => {
                    let text = self.ui.text_box_text(self.input);
                    if let Some(new) = self.core.history.navigate(&text, *key == Key::Up) {
                        self.ui.set_text_box_text(self.input, &new);
                    }
                    self.core.completion.reset();
                }
                Key::Character(c)
                    if self.ctrl
                        && self.core.question().is_some()
                        && matches!(c.as_str(), "c" | "d" | "z") =>
                {
                    self.core.cancel_question();
                    self.prompt = None;
                }
                Key::Enter => {
                    let text = self.ui.text_box_text(self.input);
                    self.ui.set_text_box_text(self.input, "");
                    self.core.completion.reset();
                    out.invocations.extend(self.core.submit(&text));
                }
                _ if focused => self.core.completion.reset(),
                _ => {}
            }
        }
        // Left Shift alone keeps the completion cycle.
        self.add_rows();
        out
    }

    /// Moves new rows from the core into the list (§2.2–§2.4).
    fn add_rows(&mut self) {
        let rows = self.core.take_rows();
        if rows.is_empty() {
            return;
        }
        // The prompt row stays last: take it out while adding.
        let prompt_text = self.core.question().map(str::to_owned);
        if let Some(p) = self.prompt.take() {
            self.remove_row(p);
        }
        for row in rows {
            match row {
                Row::Message(m) => {
                    let id = self.text_row(&m.text, m.color, StyleRef::None, None, true);
                    self.rows.push((id, Some(m.text)));
                }
                Row::Help { name, text } => {
                    let id = self.help_row(&name, &text);
                    self.rows.push((id, None));
                }
                // The current question is re-added at the end below.
                Row::Prompt(_) => {}
            }
        }
        if let Some(q) = prompt_text {
            let text = format!("   >>{q}");
            let id = self.text_row(&text, colors::CYAN, StyleRef::None, None, false);
            self.rows.push((id, None));
            self.prompt = Some(id);
        }
        self.ui.set_list_scroll(self.list, 1.0);
    }

    fn remove_row(&mut self, id: NodeId) {
        self.rows.retain(|(r, _)| *r != id);
        self.ui.remove(id);
    }

    fn make_room(&mut self) {
        let content = self.ui.list_content(self.list);
        let children = self.ui.children(content);
        if children.len() > MAX_ROWS
            && let Some(&oldest) = children.first()
        {
            self.remove_row(oldest);
        }
    }

    /// A message (or prompt) row: a container with a wrapped `SmallFont`
    /// text at (2, 2); height = text height + 5.
    fn text_row(
        &mut self,
        text: &str,
        color: Color,
        style: StyleRef<'_>,
        tint: Option<Color>,
        focusable: bool,
    ) -> NodeId {
        self.make_room();
        let content = self.ui.list_content(self.list);
        let w = self.ui.rect(content).w;
        let row = self.ui.frame(Some(content), Layout::abs(w, 20), style);
        self.ui.set_fixed_size(row, true);
        self.ui
            .set_color(row, tint.unwrap_or(Color::rgba(0, 0, 0, 0)));
        self.ui.set_focusable(row, focusable);
        let t = self.ui.text(
            Some(row),
            Layout::abs((w - 5).max(1), 0).offset(2, 2),
            "",
            Alignment::TOP_LEFT,
            StyleRef::None,
        );
        self.ui.set_text_options(t, Some("SmallFont"), true, None);
        self.ui.set_text(t, text);
        self.ui.set_text_color(t, color);
        self.ui.set_focusable(t, false);
        let h = self.ui.fit_text_height(t);
        self.ui.set_abs_size(row, [w, h + 5]);
        row
    }

    /// A help row: `InnerFrame` at white × 0.6, the name (150 px, default
    /// font) and the help text (`SmallFont`, white, wrapped, 20 px from
    /// the right edge).
    fn help_row(&mut self, name: &str, help: &str) -> NodeId {
        self.make_room();
        let content = self.ui.list_content(self.list);
        let w = self.ui.rect(content).w;
        let row = self.ui.frame(
            Some(content),
            Layout::abs(w, 20),
            StyleRef::Named("InnerFrame"),
        );
        self.ui.set_fixed_size(row, true);
        self.ui.set_color(row, Color::rgba(153, 153, 153, 153));
        self.ui.set_focusable(row, false);
        let n = self.ui.text(
            Some(row),
            Layout::abs(150, 0),
            name,
            Alignment::TOP_LEFT,
            StyleRef::Default,
        );
        self.ui.set_focusable(n, false);
        let t = self.ui.text(
            Some(row),
            Layout::abs((w - 170).max(1), 0)
                .anchor(Anchor::TopRight)
                .offset(20, 0),
            "",
            Alignment::TOP_LEFT,
            StyleRef::None,
        );
        self.ui.set_text_options(t, Some("SmallFont"), true, None);
        self.ui.set_text(t, help);
        self.ui.set_text_color(t, Color::WHITE);
        self.ui.set_focusable(t, false);
        let h = self.ui.fit_text_height(t);
        self.ui.set_abs_size(row, [w, h.max(1) + 5]);
        row
    }

    /// Every row of the message list with the rectangles of its texts
    /// (their laid-out size at their place), in list order. For layout
    /// tests: a row must hold all of its text (AGENTS.md §5).
    pub fn row_layout(&self) -> Vec<(crate::rect::Rect, Vec<crate::rect::Rect>)> {
        let content = self.ui.list_content(self.list);
        self.ui
            .children(content)
            .into_iter()
            .map(|row| {
                let texts = self
                    .ui
                    .children(row)
                    .into_iter()
                    .map(|t| {
                        let r = self.ui.rect(t);
                        crate::rect::Rect::new(
                            r.x,
                            r.y,
                            self.ui.text_width(t).ceil() as i32,
                            self.ui.text_height(t).ceil() as i32,
                        )
                    })
                    .collect();
                (self.ui.rect(row), texts)
            })
            .collect()
    }

    /// Draws the window when open, with the GUI cursor on top.
    pub fn draw(&mut self, list: &mut UiDrawList) {
        if self.core.is_open() {
            self.ui.draw(list);
        }
    }
}
