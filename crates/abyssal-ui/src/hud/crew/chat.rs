// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The single-player chat box: messages, pop-ups while closed, the slide,
//! the open preference, the input field with its prefix colouring and
//! history, and the chat mode.
//! Rules: docs/specs/chat.md §4.1, §5–§8.

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::character::paint;
use crate::hud::inventory::layout::smooth_step;
use crate::rect::Rect;
use crate::style::State;
use crate::text::Alignment;
use crate::ui::{Layout, NodeId, StyleRef, Ui, UiEvent, UiSound};

use super::layout::ChatLayout;
use super::{CrewAction, Tip, draw_style};

/// Most entries kept before adding (§6.1 step 1).
pub const MAX_ENTRIES: usize = 60;
/// Pop-up life of the first pop-up (s, §6.3).
pub const POPUP_LIFE: f32 = 5.0;

/// The type colours the input uses (`chat.md` §2, §8.2).
pub const RADIO_COLOR: Color = Color::rgba(238, 208, 0, 255);
/// Default type colour.
pub const DEFAULT_COLOR: Color = Color::rgba(190, 198, 205, 255);
/// Dead type colour.
pub const DEAD_COLOR: Color = Color::rgba(136, 177, 255, 255);

/// A message for the chat box (the client resolves texts and colours).
#[derive(Debug, Clone, PartialEq)]
pub struct ChatLine {
    /// Sender name (may be empty).
    pub sender: String,
    /// The sender character's job colour (white without one).
    pub sender_job_color: Option<Color>,
    /// Displayed text.
    pub text: String,
    /// Message colour.
    pub color: Color,
    /// `[HH:mm] ` timestamp.
    pub time: String,
    /// The UI sound of the type (§12).
    pub sound: UiSound,
}

impl ChatLine {
    /// The sender colour: lerp(job colour, white, 0.25), white without a
    /// job (§6.1 step 2).
    pub fn sender_color(&self) -> Color {
        self.sender_job_color
            .map_or(Color::WHITE, |c| c.lerp(Color::WHITE, 0.25))
    }
}

/// One entry of the message list (§6.1).
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The message.
    pub line: ChatLine,
    /// Wrapped text.
    pub wrapped: String,
    /// Height of the timestamp line.
    pub time_h: i32,
    /// Height of the whole entry.
    pub height: i32,
    /// Odd stripe (black × 0.1 background).
    pub stripe: bool,
    /// Seconds since added (wobble, flash).
    pub age: f32,
}

/// A pop-up shown while the box is closed (§6.3).
#[derive(Debug, Clone, PartialEq)]
pub struct Popup {
    /// The message.
    pub line: ChatLine,
    /// Timer (s).
    pub timer: f32,
    /// Screen-space x offset.
    pub x: i32,
    /// Screen-space y offset.
    pub y: i32,
    /// Size.
    pub size: [i32; 2],
    /// Wrapped text.
    pub wrapped: String,
}

/// Steps the pop-ups (§6.3); returns the pop-ups still alive.
pub fn step_popups(popups: &mut Vec<Popup>, dt: f32, offset: i32, spacing: i32) {
    let count = popups.len();
    let mut y = 0;
    for (i, p) in popups.iter_mut().enumerate() {
        let target = (p.y as f32 + (y as f32 - p.y as f32) * (10.0 * dt).min(1.0)) as i32;
        if i == 0 {
            p.timer += dt * ((count / 2).max(1)) as f32;
        }
        if i == 0 && p.timer > POPUP_LIFE {
            let t = ((p.timer - POPUP_LIFE) * 5.0).clamp(0.0, 1.0);
            p.x = (offset as f32 + (10.0 - offset as f32) * smooth_step(t)) as i32;
        } else {
            if i > 0 {
                p.timer = (p.timer + dt).min(1.0);
            }
            p.x = (offset as f32 * smooth_step(p.timer * 5.0)) as i32;
            p.y = target;
        }
        y += p.size[1] + spacing;
    }
    popups.retain(|p| p.timer <= POPUP_LIFE + 0.2);
}

/// Splits a typed text into (prefix, message) (§4.1): the prefix is the
/// trimmed text before the first `;`; the message has leading spaces
/// removed.
pub fn split_prefix(text: &str) -> (Option<String>, String) {
    match text.split_once(';') {
        Some((p, m)) => (Some(p.trim().to_owned()), m.trim_start().to_owned()),
        None => (None, text.to_owned()),
    }
}

/// Is the prefix a radio prefix (`r`, `radio`)?
pub fn is_radio_prefix(prefix: Option<&str>) -> bool {
    prefix.is_some_and(|p| p.eq_ignore_ascii_case("r") || p.eq_ignore_ascii_case("radio"))
}

/// The input's text colour while typing (§8.2).
pub fn input_color(text: &str, radio_mode: bool, dead_or_mute: bool) -> Color {
    let (prefix, _) = split_prefix(text);
    if is_radio_prefix(prefix.as_deref()) {
        RADIO_COLOR
    } else if dead_or_mute {
        DEAD_COLOR
    } else if radio_mode {
        RADIO_COLOR
    } else {
        DEFAULT_COLOR
    }
}

/// Does a sent line go out over the radio (§4.1 step 3; the caller checks
/// that C can use a radio)?
pub fn wants_radio(text: &str, radio_mode: bool) -> bool {
    let (prefix, _) = split_prefix(text);
    (radio_mode && prefix.is_none()) || is_radio_prefix(prefix.as_deref())
}

/// Input history (§8.4): entry 0 is the "current" slot, then up to 9
/// stored messages, newest first.
#[derive(Debug, Clone, PartialEq)]
pub struct History {
    entries: Vec<String>,
    edits: Vec<Option<String>>,
    index: usize,
}

impl Default for History {
    fn default() -> Self {
        Self {
            entries: vec![String::new()],
            edits: vec![None],
            index: 0,
        }
    }
}

impl History {
    /// Stores a sent text.
    pub fn store(&mut self, text: &str) {
        self.reset();
        let (_, message) = split_prefix(text);
        if message.trim().is_empty() || self.entries.get(1).is_some_and(|e| e == text) {
            return;
        }
        self.entries.insert(1, text.to_owned());
        self.entries.truncate(10);
        self.edits = vec![None; self.entries.len()];
    }

    /// Leaves browsing: the state and edits reset.
    pub fn reset(&mut self) {
        self.index = 0;
        self.edits = vec![None; self.entries.len()];
    }

    /// Up (older) or Down (newer) with the current text; returns the text
    /// to show, if it changes.
    pub fn browse(&mut self, current: &str, up: bool) -> Option<String> {
        self.edits[self.index] = Some(current.to_owned());
        let shown = |s: &Self, i: usize| s.edits[i].clone().unwrap_or_else(|| s.entries[i].clone());
        let mut i = self.index;
        loop {
            if up {
                if i + 1 >= self.entries.len() {
                    return None;
                }
                i += 1;
            } else {
                if i == 0 {
                    return self.edits[0].clone();
                }
                i -= 1;
            }
            let text = shown(self, i);
            if text != current || self.index == 0 || i == 0 {
                self.index = i;
                return Some(text);
            }
        }
    }
}

/// The chat box state.
#[derive(Debug)]
pub struct ChatBox {
    /// Entries, oldest first.
    pub entries: Vec<Entry>,
    /// Pop-ups while closed.
    pub popups: Vec<Popup>,
    /// Open.
    pub open: bool,
    /// The remembered open preference (`chatopen`).
    pub preference: bool,
    /// Slide amount 0…1.
    pub amount: f32,
    /// Opened by a chat key just for one message.
    pub close_after_send: bool,
    /// Scroll offset from the top (px).
    pub scroll: i32,
    /// "Show new messages" visible.
    pub show_new: bool,
    /// Chat mode Radio (else Local).
    pub radio_mode: bool,
    /// The input field (a text box in the HUD's GUI tree).
    pub input: Option<NodeId>,
    /// The chat mode dropdown (GUI tree).
    pub mode_drop: Option<NodeId>,
    /// The radio channel panel (§9).
    pub channel: super::channel::ChannelPanel,
    /// Input history.
    pub history: History,
    /// Flash of the frame (colour, seconds left).
    pub flash: Option<(Color, f32)>,
}

impl ChatBox {
    /// A chat box with the open preference.
    pub fn new(open: bool) -> Self {
        Self {
            entries: Vec::new(),
            popups: Vec::new(),
            open,
            preference: open,
            amount: if open { 1.0 } else { 0.0 },
            close_after_send: false,
            scroll: 0,
            show_new: false,
            radio_mode: true,
            input: None,
            mode_drop: None,
            channel: super::channel::ChannelPanel::default(),
            history: History::default(),
            flash: None,
        }
    }

    /// The frame's slide offset (§7.1).
    pub fn slide(&self, l: &ChatLayout) -> i32 {
        (-(l.frame.w as f32) * (1.0 - smooth_step(self.amount))) as i32
    }

    /// Where the toggle button is now: it slides with the box.
    pub fn toggle_rect(&self, l: &ChatLayout) -> Rect {
        Rect::new(
            l.toggle.x + self.slide(l),
            l.toggle.y,
            l.toggle.w,
            l.toggle.h,
        )
    }

    /// Toggles the box (toggle button, `ChatBox` key, §7.2).
    pub fn toggle(&mut self) {
        self.open = !self.open;
        self.preference = self.open;
        self.close_after_send = false;
        if self.open {
            self.popups.clear();
        }
    }

    /// Auto-hide (closes without touching the preference) or reset to the
    /// preference (§7.2).
    pub fn auto_hide(&mut self, hide: bool) {
        self.open = if hide { false } else { self.preference };
        if self.open {
            self.popups.clear();
        }
    }

    fn content_height(&self) -> i32 {
        self.entries.iter().map(|e| e.height).sum()
    }

    /// Adds a message (§6.1).
    pub fn add(&mut self, ui: &mut Ui, l: &ChatLayout, line: ChatLine) -> UiSound {
        let g = ui.scale().scale;
        let was_bottom = self.scroll >= self.max_scroll(l);
        let fit_before = self.content_height() <= l.list.h;
        while self.entries.len() > MAX_ENTRIES {
            self.entries.remove(0);
        }
        let stripe = self.entries.len() % 2 == 1;
        let width = (0.95 * l.list.w as f32) as i32;
        let x_text = (10.0 * g) as i32;
        let wrapped = paint::font(ui, "SmallFont")
            .and_then(|f| {
                ui.text_renderer()
                    .wrap(&f, &line.text, (width - x_text) as f32)
                    .ok()
            })
            .unwrap_or_else(|| line.text.clone());
        let time_h = paint::measure(ui, "SmallFont", &line.time)[1] as i32;
        let text_h = paint::measure(ui, "SmallFont", &wrapped)[1] as i32;
        let height = time_h + text_h + (10.0 * g) as i32;
        let sound = line.sound;
        if !self.open {
            let sender_size = paint::measure(ui, "SmallFont", &line.sender);
            let pw = paint::font(ui, "SmallFont")
                .and_then(|f| {
                    ui.text_renderer()
                        .wrap(&f, &line.text, l.frame.w as f32 * 0.9)
                        .ok()
                })
                .unwrap_or_else(|| line.text.clone());
            let msg = paint::measure(ui, "SmallFont", &pw);
            let text_w = msg[0].max(sender_size[0]) + 10.0;
            self.popups.push(Popup {
                line: line.clone(),
                timer: 0.0,
                x: 0,
                y: 0,
                size: [
                    (text_w / 0.95) as i32,
                    ((sender_size[1] + msg[1]) / 0.9) as i32,
                ],
                wrapped: pw,
            });
        }
        self.entries.push(Entry {
            line,
            wrapped,
            time_h,
            height,
            stripe,
            age: 0.0,
        });
        let max = self.max_scroll(l);
        if was_bottom || (fit_before && max > 0) {
            self.scroll = max;
        } else if max > 0 {
            self.show_new = true;
        }
        sound
    }

    fn max_scroll(&self, l: &ChatLayout) -> i32 {
        (self.content_height() - l.list.h).max(0)
    }

    /// Opens the box for typing (`ActiveChat`, §8.1): the input gets the
    /// focus, the frame flashes.
    pub fn start_typing(&mut self, ui: &mut Ui, radio: bool) {
        self.radio_mode = radio;
        self.flash = Some((
            if radio {
                Color::rgba(173, 255, 47, 255)
            } else {
                Color::rgba(0, 100, 0, 255)
            },
            0.5,
        ));
        if !self.open {
            self.open = true;
            self.preference = true;
            self.close_after_send = true;
            self.popups.clear();
        }
        if let Some(input) = self.input {
            ui.focus_text_box(input);
        }
    }

    /// Does the input have the keyboard focus?
    pub fn typing(&self, ui: &Ui) -> bool {
        self.input.is_some() && ui.keyboard_focus() == self.input
    }

    /// Per update (§6.2, §6.3, §7.1, §8): the slide, pop-ups, input
    /// events, the toggle and send buttons, scrolling.
    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        ui: &mut Ui,
        l: &ChatLayout,
        events: &[UiEvent],
        input: &super::CrewInput,
        controlled: bool,
        dead_or_mute: bool,
        mode_names: &[String; 2],
        radio: Option<&super::channel::RadioModel>,
        actions: &mut Vec<CrewAction>,
        mouse_on: &mut bool,
    ) {
        let dt = input.dt;
        self.amount = if self.open {
            (self.amount + 5.0 * dt).min(1.0)
        } else {
            (self.amount - 5.0 * dt).max(0.0)
        };
        if let Some((_, t)) = &mut self.flash {
            *t -= dt;
            if *t <= 0.0 {
                self.flash = None;
            }
        }
        for e in &mut self.entries {
            e.age += dt;
        }
        if !self.open {
            let offset = l.popup_offset;
            step_popups(
                &mut self.popups,
                dt,
                offset,
                (10.0 * ui.scale().scale) as i32,
            );
        }
        let slide = self.slide(l);
        // The input lives in the GUI tree; it slides with the frame.
        let input_rect = Rect::new(l.input.x + slide, l.input.y, l.input.w, l.input.h);
        let tb = match self.input {
            Some(id) => id,
            None => {
                let id = ui.text_box(
                    None,
                    Layout::abs(input_rect.w, input_rect.h),
                    "",
                    Alignment::parse("CenterLeft", false).unwrap_or_default(),
                    StyleRef::Named("ChatTextBox"),
                );
                ui.set_text_box_max_len(id, Some(200));
                self.input = Some(id);
                id
            }
        };
        ui.set_offset(tb, [input_rect.x, input_rect.y]);
        ui.set_abs_size(tb, [input_rect.w, input_rect.h]);
        ui.set_visible(tb, controlled && self.amount > 0.0);
        // The chat mode dropdown (§5): Local, Radio; it drops above.
        let mode_rect = Rect::new(l.mode.x + slide, l.mode.y, l.mode.w, l.mode.h);
        let dd = match self.mode_drop {
            Some(d) => d,
            None => {
                let d = ui.drop_down(
                    None,
                    Layout::abs(mode_rect.w, mode_rect.h),
                    mode_names,
                    Some(usize::from(self.radio_mode)),
                    StyleRef::Default,
                );
                if let Some(&list) = ui.children(d).get(1) {
                    ui.set_anchor(
                        list,
                        crate::rect::Anchor::TopCenter,
                        crate::rect::Anchor::BottomCenter,
                    );
                }
                self.mode_drop = Some(d);
                d
            }
        };
        ui.set_offset(dd, [mode_rect.x, mode_rect.y]);
        ui.set_visible(dd, controlled && self.amount > 0.0);
        if ui.drop_down_selected(dd) != Some(usize::from(self.radio_mode)) {
            ui.select_drop_down(dd, usize::from(self.radio_mode));
        }
        for ev in events {
            if let UiEvent::Chosen(id, index) = *ev
                && id == dd
            {
                self.set_mode(ui, index == 1);
            }
        }
        // The radio channel panel above the holder (§9).
        let panel = Rect::new(l.channel.x + slide, l.channel.y, l.channel.w, l.channel.h);
        self.channel.update(
            ui,
            panel,
            controlled && self.amount > 0.0,
            radio,
            events,
            input,
            actions,
            mouse_on,
        );
        let frame = Rect::new(l.frame.x + slide, l.frame.y, l.frame.w, l.frame.h);
        if self.amount > 0.0 && frame.contains(input.mouse) {
            *mouse_on = true;
        }
        let toggle = self.toggle_rect(l);
        if toggle.contains(input.mouse) {
            *mouse_on = true;
            if input.primary_clicked {
                self.toggle();
                actions.push(CrewAction::Sound(UiSound::Select));
            }
        }
        for ev in events {
            match *ev {
                UiEvent::TextChanged(id) if id == tb => {
                    let text = ui.text_box_text(tb);
                    let color = input_color(&text, self.radio_mode, dead_or_mute);
                    if let Some(block) = super::text_box_block(ui, tb) {
                        ui.set_text_color(block, color);
                    }
                }
                UiEvent::Submitted(id) if id == tb => self.send(ui, tb, actions),
                UiEvent::FocusLost(id) if id == tb => {
                    self.history.reset();
                    let text = ui.text_box_text(tb);
                    let (_, message) = split_prefix(&text);
                    if frame.contains(input.mouse) {
                        self.close_after_send = false;
                    } else if message.is_empty() && self.close_after_send {
                        self.open = false;
                        self.close_after_send = false;
                    }
                }
                _ => {}
            }
        }
        if self.typing(ui) && (input.keys.up || input.keys.down) {
            let current = ui.text_box_text(tb);
            if let Some(t) = self.history.browse(&current, input.keys.up) {
                ui.set_text_box_text(tb, &t);
            }
        }
        if self.amount > 0.0 {
            // The send button and the mode switch (§5).
            let send = Rect::new(l.send.x + slide, l.send.y, l.send.w, l.send.h);
            let mode = Rect::new(l.mode.x + slide, l.mode.y, l.mode.w, l.mode.h);
            if input.primary_clicked && send.contains(input.mouse) {
                actions.push(CrewAction::Sound(UiSound::Select));
                self.send(ui, tb, actions);
            }
            let _ = mode;
            let list = Rect::new(l.list.x + slide, l.list.y, l.list.w, l.list.h);
            if list.contains(input.mouse) && input.wheel != 0.0 {
                self.scroll =
                    (self.scroll - (input.wheel * 40.0) as i32).clamp(0, self.max_scroll(l));
            }
            let nm = Rect::new(
                l.new_messages.x + slide,
                l.new_messages.y,
                l.new_messages.w,
                l.new_messages.h,
            );
            if self.show_new && input.primary_clicked && nm.contains(input.mouse) {
                actions.push(CrewAction::Sound(UiSound::Select));
                self.scroll = self.max_scroll(l);
            }
            if self.scroll >= self.max_scroll(l) {
                self.show_new = false;
            }
        }
    }

    /// Sets the chat mode (dropdown, `ToggleChatMode`); switching to Local
    /// removes a leading `r; ` from the input.
    pub fn set_mode(&mut self, ui: &mut Ui, radio: bool) {
        self.radio_mode = radio;
        if let Some(dd) = self.mode_drop
            && ui.drop_down_selected(dd) != Some(usize::from(radio))
        {
            ui.select_drop_down(dd, usize::from(radio));
        }
        if !radio && let Some(tb) = self.input {
            let text = ui.text_box_text(tb);
            if let Some(rest) = text.strip_prefix("r; ") {
                ui.set_text_box_text(tb, rest);
            }
        }
    }

    fn send(&mut self, ui: &mut Ui, tb: NodeId, actions: &mut Vec<CrewAction>) {
        let text = ui.text_box_text(tb);
        if let Some(block) = super::text_box_block(ui, tb) {
            ui.set_text_color(block, DEFAULT_COLOR);
        }
        if !text.trim().is_empty() {
            let (_, message) = split_prefix(&text);
            self.history.store(&text);
            actions.push(CrewAction::SendChat {
                message,
                typed: text.clone(),
                radio: wants_radio(&text, self.radio_mode),
            });
        }
        ui.set_text_box_text(tb, "");
        ui.release_focus();
        if self.close_after_send {
            self.open = false;
            self.preference = false;
            self.close_after_send = false;
        }
    }

    /// Draws the send button over the input field (after the GUI tree).
    pub fn draw_send(&self, ui: &mut Ui, list: &mut UiDrawList, l: &ChatLayout, mouse: [f32; 2]) {
        if self.amount <= 0.0 {
            return;
        }
        let slide = self.slide(l);
        let send = Rect::new(l.send.x + slide, l.send.y, l.send.w, l.send.h);
        let state = if send.contains(mouse) {
            State::Hover
        } else {
            State::None
        };
        draw_style(ui, list, "GUIButtonToggleRight", state, send, None);
    }

    /// Draws the box, its toggle button and pop-ups (§5, §6).
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        l: &ChatLayout,
        radio: Option<&super::channel::RadioModel>,
        channel_texts: &super::channel::ChannelTexts,
        tip: &mut Option<Tip>,
        mouse: [f32; 2],
        toggle_tip: &str,
        new_messages: &str,
    ) {
        let slide = self.slide(l);
        let at = |r: Rect| Rect::new(r.x + slide, r.y, r.w, r.h);
        let g = ui.scale().scale;
        if self.amount > 0.0 {
            draw_style(ui, list, "ChatBox", State::None, at(l.holder), None);
            if let Some((c, t)) = self.flash {
                let mut fc = c;
                fc.a = (255.0 * (t / 0.5).clamp(0.0, 1.0)) as u8 / 2;
                list.rect(at(l.frame).to_f32(), fc.to_f32());
            }
            let lr = at(l.list);
            list.clip(Some(lr.to_f32()));
            let mut y = lr.y - self.scroll;
            let width = (0.95 * l.list.w as f32) as i32;
            let x0 = lr.x + (l.list.w - width) / 2;
            for e in &self.entries {
                if y + e.height >= lr.y && y <= lr.bottom() {
                    let wobble = if e.age < 0.5 {
                        ((std::f32::consts::TAU * e.age / 0.5).sin() * (1.0 - e.age / 0.5) * 50.0)
                            as i32
                    } else {
                        0
                    };
                    let x = x0 + wobble;
                    if e.stripe {
                        list.rect(
                            [x as f32, y as f32, width as f32, e.height as f32],
                            Color::BLACK.mul_alpha(0.1).to_f32(),
                        );
                    }
                    if e.age < 1.5 {
                        let mut f = Color::rgba(255, 255, 0, 255).mul_alpha(0.6);
                        f.a = (f32::from(f.a) * (1.0 - e.age / 1.5)) as u8;
                        list.rect(
                            [x as f32, y as f32, width as f32, e.height as f32],
                            f.to_f32(),
                        );
                    }
                    let tx = x + (5.0 * g) as i32;
                    paint::text(
                        ui,
                        list,
                        "SmallFont",
                        &e.line.time,
                        [tx as f32, y as f32],
                        Color::rgba(211, 211, 211, 255),
                        1.0,
                    );
                    let tw = paint::measure(ui, "SmallFont", &e.line.time)[0];
                    paint::text(
                        ui,
                        list,
                        "SmallFont",
                        &e.line.sender,
                        [tx as f32 + tw, y as f32],
                        e.line.sender_color(),
                        1.0,
                    );
                    paint::text(
                        ui,
                        list,
                        "SmallFont",
                        &e.wrapped,
                        [(x + (10.0 * g) as i32) as f32, (y + e.time_h) as f32],
                        e.line.color,
                        1.0,
                    );
                }
                y += e.height;
            }
            list.clip(None);
            if self.show_new {
                let nm = at(l.new_messages);
                draw_style(
                    ui,
                    list,
                    "GUIButton",
                    if nm.contains(mouse) {
                        State::Hover
                    } else {
                        State::None
                    },
                    nm,
                    None,
                );
                let s = paint::measure(ui, "SmallFont", new_messages);
                paint::text(
                    ui,
                    list,
                    "SmallFont",
                    new_messages,
                    [
                        nm.x as f32 + (nm.w as f32 - s[0]) / 2.0,
                        nm.y as f32 + (nm.h as f32 - s[1]) / 2.0,
                    ],
                    Color::WHITE,
                    1.0,
                );
            }
            if let Some(r) = radio {
                self.channel
                    .draw(ui, list, at(l.channel), r, channel_texts, tip, mouse);
            }
        }
        // Pop-ups (inside the chat frame, base = the hidden frame's
        // top-left).
        for p in &self.popups {
            let r = Rect::new(
                l.frame.x + slide + p.x,
                l.frame.y + p.y,
                p.size[0],
                p.size[1],
            );
            draw_style(ui, list, "GUIChatMessage", State::None, r, None);
            let pad_x = r.x as f32 + r.w as f32 * 0.025;
            let mut y = r.y as f32 + r.h as f32 * 0.05;
            if !p.line.sender.is_empty() {
                paint::text(
                    ui,
                    list,
                    "SmallFont",
                    &p.line.sender,
                    [pad_x, y],
                    p.line.sender_color(),
                    1.0,
                );
                y += paint::measure(ui, "SmallFont", &p.line.sender)[1];
            }
            paint::text(
                ui,
                list,
                "SmallFont",
                &p.wrapped,
                [pad_x, y],
                p.line.color,
                1.0,
            );
        }
        let toggle = at(l.toggle);
        let state = match (toggle.contains(mouse), self.open) {
            (true, true) => State::HoverSelected,
            (true, false) => State::Hover,
            (false, true) => State::Selected,
            _ => State::None,
        };
        draw_style(ui, list, "ChatToggleButton", state, toggle, None);
        if toggle.contains(mouse) {
            *tip = Some(Tip(toggle, toggle_tip.to_owned()));
        }
    }
}
