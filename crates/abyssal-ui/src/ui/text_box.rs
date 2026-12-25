// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Text boxes: keyboard focus, caret, editing keys, mouse selection, undo
//! history, length limit, masking and keeping the caret in view.
//! Rules: `docs/specs/host-server-menu.md` §8.1, `docs/specs/gui-layout.md`
//! §10.9. IME composition is not supported yet (typed text arrives
//! committed).

use super::*;

/// Access to the system clipboard.
pub trait Clipboard: Send {
    /// The clipboard's text, if it holds text.
    fn get(&mut self) -> Option<String>;
    /// Puts text on the clipboard.
    fn set(&mut self, text: &str);
}

/// A clipboard that lives only inside the GUI (tests, or when the system
/// clipboard is unavailable).
#[derive(Debug, Default)]
pub struct MemoryClipboard(Option<String>);

impl Clipboard for MemoryClipboard {
    fn get(&mut self) -> Option<String> {
        self.0.clone()
    }

    fn set(&mut self, text: &str) {
        self.0 = Some(text.to_owned());
    }
}

/// Undo history: past texts, the current one and undone ones.
#[derive(Debug, Clone, Default)]
struct History {
    undo: Vec<String>,
    redo: Vec<String>,
    current: Option<String>,
}

impl History {
    fn record(&mut self, text: &str) {
        if let Some(old) = self.current.replace(text.to_owned()) {
            self.undo.push(old);
        }
        self.redo.clear();
    }

    fn undo(&mut self) -> Option<String> {
        let back = self.undo.pop()?;
        if let Some(old) = self.current.replace(back.clone()) {
            self.redo.push(old);
        }
        Some(back)
    }

    fn redo(&mut self) -> Option<String> {
        let next = self.redo.pop()?;
        if let Some(old) = self.current.replace(next.clone()) {
            self.undo.push(old);
        }
        Some(next)
    }
}

/// A text box's editing state.
#[derive(Debug, Clone)]
pub(super) struct TextBox {
    /// The styled frame (flashes for the box).
    pub(super) frame: NodeId,
    block: NodeId,
    icon: Option<NodeId>,
    /// The cross that empties it.
    cross: Option<NodeId>,
    text: String,
    /// Caret position in characters of `text`.
    caret: usize,
    /// Selection anchor in characters; the selection runs to the caret.
    anchor: Option<usize>,
    mouse_selecting: bool,
    press_inside: bool,
    masked: bool,
    /// Enter begins a new line.
    multiline: bool,
    /// Limit in UTF-16 units.
    max_len: Option<usize>,
    blink: f32,
    history: History,
    skip_update: bool,
    last_press: f64,
    /// The text shown last update (to relayout only on change).
    shown: String,
}

/// Number of characters.
fn char_len(s: &str) -> usize {
    s.chars().count()
}

/// Byte offset of a character index (clamped to the end).
fn byte_at(s: &str, index: usize) -> usize {
    s.char_indices().nth(index).map_or(s.len(), |(b, _)| b)
}

/// Keeps the first `max` UTF-16 units (never splitting a character).
fn cut_utf16(s: &str, max: usize) -> String {
    let mut units = 0;
    let mut out = String::new();
    for c in s.chars() {
        units += c.len_utf16();
        if units > max {
            break;
        }
        out.push(c);
    }
    out
}

/// Masked text: one bullet per UTF-16 unit.
fn mask(s: &str) -> String {
    s.chars()
        .flat_map(|c| std::iter::repeat_n('\u{2022}', c.len_utf16()))
        .collect()
}

/// Where the lines of a wrapped text begin in the text itself: wrapping adds
/// line breaks that are not in it.
fn line_starts(text: &str, lines: &[String]) -> Vec<usize> {
    let mut rest = text.chars();
    let mut at = 0;
    let starts = lines.iter().map(|line| {
        let start = at;
        let n = char_len(line);
        if n > 0 {
            rest.nth(n - 1);
        }
        at += n;
        let mut next = rest.clone();
        if next.next() == Some('\n') {
            rest = next;
            at += 1;
        }
        start
    });
    starts.collect()
}

impl TextBox {
    fn shown_text(&self) -> String {
        if self.masked {
            mask(&self.text)
        } else {
            self.text.clone()
        }
    }

    /// A character index of `text` as an index into the shown text.
    fn shown_index(&self, index: usize) -> usize {
        if self.masked {
            self.text.chars().take(index).map(char::len_utf16).sum()
        } else {
            index
        }
    }

    /// A shown-text index as a character index of `text`.
    fn text_index(&self, shown: usize) -> usize {
        if !self.masked {
            return shown;
        }
        let mut units = 0;
        for (i, c) in self.text.chars().enumerate() {
            if units >= shown {
                return i;
            }
            units += c.len_utf16();
        }
        char_len(&self.text)
    }

    fn selection(&self) -> Option<(usize, usize)> {
        let a = self.anchor?;
        (a != self.caret).then(|| (a.min(self.caret), a.max(self.caret)))
    }

    fn selected_text(&self) -> Option<String> {
        let (a, b) = self.selection()?;
        Some(self.text[byte_at(&self.text, a)..byte_at(&self.text, b)].to_owned())
    }

    fn delete_selection(&mut self) -> bool {
        let Some((a, b)) = self.selection() else {
            self.anchor = None;
            return false;
        };
        let (ba, bb) = (byte_at(&self.text, a), byte_at(&self.text, b));
        self.text.replace_range(ba..bb, "");
        self.caret = a;
        self.anchor = None;
        true
    }

    fn limit(&mut self) {
        if let Some(max) = self.max_len
            && self.text.encode_utf16().count() > max
        {
            // Matches original behaviour: the end is cut, wherever the
            // insertion happened.
            self.text = cut_utf16(&self.text, max);
        }
        self.caret = self.caret.min(char_len(&self.text));
    }

    fn insert(&mut self, s: &str) {
        self.delete_selection();
        let at = byte_at(&self.text, self.caret);
        self.text.insert_str(at, s);
        self.caret += char_len(s);
        self.limit();
    }
}

impl Ui {
    /// A text box (`host-server-menu.md` §8.1): the box, a styled frame, a
    /// text block styled by the style's `GUITextBlock` child, an optional
    /// pen icon (`TextBoxIcon` child) and a caret layer.
    pub fn text_box(
        &mut self,
        parent: Option<NodeId>,
        layout: Layout,
        text: &str,
        align: Alignment,
        style: StyleRef<'_>,
    ) -> NodeId {
        let none = NodeId(u32::MAX);
        let id = self.add(
            parent,
            layout,
            Kind::TextBox(Box::new(TextBox {
                frame: none,
                block: none,
                icon: None,
                cross: None,
                text: String::new(),
                caret: 0,
                anchor: None,
                mouse_selecting: false,
                press_inside: false,
                masked: false,
                multiline: false,
                max_len: None,
                blink: 0.0,
                history: History::default(),
                skip_update: false,
                last_press: f64::NEG_INFINITY,
                shown: String::new(),
            })),
        );
        let style = self.style_for(style, "GUITextBox");
        self.apply_style(id, style.clone());
        if let Some(n) = self.node_mut(id) {
            // The box's own colour is forced to white.
            n.colors[0] = Color::WHITE;
            n.blended = Color::WHITE;
        }
        let frame = self.add(
            Some(id),
            Layout::rel(1.0, 1.0).anchor(Anchor::Center),
            Kind::Frame,
        );
        self.apply_style(frame, style.clone());
        let block_style = style
            .as_ref()
            .and_then(|s| s.child("GUITextBlock").cloned())
            .map(Arc::new);
        let block = self.add(
            Some(frame),
            Layout::rel(1.0, 1.0).anchor(Anchor::CenterLeft),
            Kind::Text(Box::new(TextBlock {
                raw: String::new(),
                params: TextParams {
                    text: String::new(),
                    align,
                    wrap: false,
                    padding: [0.0; 4],
                    auto_scale_horizontal: false,
                    auto_scale_vertical: false,
                },
                font: "Font",
                force_uppercase: None,
                colors: [Color::BLACK; 6],
                layout: None,
                scale: 1.0,
                rich: Vec::new(),
                shift: 0.0,
                strike: None,
            })),
        );
        self.apply_text_style(block, block_style.as_deref());
        self.apply_style(block, block_style);
        let icon = style
            .as_ref()
            .and_then(|s| s.child("TextBoxIcon").cloned())
            .map(|icon_style| {
                let icon = self.add(
                    Some(frame),
                    Layout::rel(0.6, 0.6)
                        .anchor(Anchor::CenterRight)
                        .offset(5, 0)
                        .basis(ScaleBasis::BothHeight),
                    Kind::Image(None),
                );
                self.apply_style(icon, Some(Arc::new(icon_style)));
                icon
            });
        let caret = self.add(Some(id), Layout::rel(1.0, 1.0), Kind::Caret(id));
        for part in [Some(frame), Some(block), Some(caret), icon]
            .into_iter()
            .flatten()
        {
            if let Some(n) = self.node_mut(part) {
                n.focusable = false;
            }
        }
        if let Some(tb) = self.text_box_mut(id) {
            tb.frame = frame;
            tb.block = block;
            tb.icon = icon;
        }
        self.fit_text_box_block(id);
        self.set_text_box_text(id, text);
        id
    }

    fn text_box_mut(&mut self, id: NodeId) -> Option<&mut TextBox> {
        match self.node_mut(id).map(|n| &mut n.kind) {
            Some(Kind::TextBox(tb)) => Some(tb),
            _ => None,
        }
    }

    fn text_box_ref(&self, id: NodeId) -> Option<&TextBox> {
        match self.node(id).map(|n| &n.kind) {
            Some(Kind::TextBox(tb)) => Some(tb),
            _ => None,
        }
    }

    /// The text of a text box (the real text, also when masked).
    pub fn text_box_text(&self, id: NodeId) -> String {
        self.text_box_ref(id)
            .map(|tb| tb.text.clone())
            .unwrap_or_default()
    }

    /// Sets a text box's text from code: the length limit applies, the
    /// selection is cleared and the caret goes to the end; no undo step.
    pub fn set_text_box_text(&mut self, id: NodeId, text: &str) {
        let Some(tb) = self.text_box_mut(id) else {
            return;
        };
        tb.text = text.to_owned();
        tb.anchor = None;
        tb.caret = usize::MAX;
        tb.limit();
        self.show_text_box_text(id);
    }

    /// Draws every character as a bullet (passwords).
    pub fn set_text_box_masked(&mut self, id: NodeId, masked: bool) {
        if let Some(tb) = self.text_box_mut(id) {
            tb.masked = masked;
        }
        self.show_text_box_text(id);
    }

    /// Several lines: the text wraps, starts at the top left, and Enter
    /// begins a new line instead of reporting [`UiEvent::Submitted`].
    pub fn set_text_box_multiline(&mut self, id: NodeId) {
        let Some(tb) = self.text_box_mut(id) else {
            return;
        };
        tb.multiline = true;
        let block = tb.block;
        self.set_text_align(block, Alignment::TOP_LEFT);
        self.set_text_options(block, None, true, None);
    }

    /// The height a text box needs to show all its lines.
    pub fn text_box_height(&self, id: NodeId) -> i32 {
        let block = self.text_box_ref(id).map(|tb| tb.block);
        block.map_or(0, |b| self.text_height(b).ceil() as i32)
    }

    /// Where the caret of the focused text box is: its top and bottom on the
    /// screen.
    pub fn caret_line(&mut self) -> Option<[f32; 2]> {
        let tb = self.text_box_ref(self.focus?)?;
        let (block, caret) = (tb.block, tb.shown_index(tb.caret));
        let frame = self.caret_frame(block)?;
        let top = self.caret_pos(&frame, caret)[1];
        Some([top, top + frame.line_h * frame.scale])
    }

    /// Maximum length in UTF-16 units; longer text is cut at the end.
    pub fn set_text_box_max_len(&mut self, id: NodeId, max: Option<usize>) {
        if let Some(tb) = self.text_box_mut(id) {
            tb.max_len = max;
            tb.limit();
        }
        self.show_text_box_text(id);
    }

    /// A text box's styled frame and pen icon (to add a clear button or a
    /// placeholder).
    pub fn text_box_parts(&self, id: NodeId) -> Option<(NodeId, Option<NodeId>)> {
        self.text_box_ref(id).map(|tb| (tb.frame, tb.icon))
    }

    /// Modifier keys held now.
    pub fn modifiers(&self) -> Modifiers {
        self.mods
    }

    /// Replaces the clipboard used by Ctrl+C/X/V.
    pub fn set_clipboard(&mut self, clipboard: Box<dyn Clipboard>) {
        self.clipboard = clipboard;
    }

    /// Puts text on the clipboard (copy buttons).
    pub fn copy_to_clipboard(&mut self, text: &str) {
        self.clipboard.set(text);
    }

    /// The text box that has keyboard focus.
    pub fn keyboard_focus(&self) -> Option<NodeId> {
        self.focus
    }

    /// Gives a text box keyboard focus.
    pub fn focus_text_box(&mut self, id: NodeId) {
        if self.focus == Some(id) || self.text_box_ref(id).is_none() {
            return;
        }
        self.release_focus();
        self.focus = Some(id);
        if let Some(n) = self.node_mut(id) {
            n.selected = true;
        }
        if let Some(tb) = self.text_box_mut(id) {
            if tb.history.current.is_none() {
                let text = tb.text.clone();
                tb.history.record(&text);
            }
            tb.skip_update = true;
        }
    }

    /// Takes keyboard focus away from the focused text box, if any.
    pub fn release_focus(&mut self) {
        if let Some(id) = self.focus.take() {
            self.lose_focus(id);
        }
    }

    fn lose_focus(&mut self, id: NodeId) {
        if self.focus == Some(id) {
            self.focus = None;
        }
        if let Some(n) = self.node_mut(id) {
            n.selected = false;
        }
        if let Some(tb) = self.text_box_mut(id) {
            tb.history = History::default();
            tb.mouse_selecting = false;
            tb.press_inside = false;
        }
        self.events.push(UiEvent::FocusLost(id));
    }

    /// Pushes the shown (possibly masked) text into the text block.
    fn show_text_box_text(&mut self, id: NodeId) {
        let Some(tb) = self.text_box_mut(id) else {
            return;
        };
        let shown = tb.shown_text();
        if shown == tb.shown {
            return;
        }
        tb.shown.clone_from(&shown);
        let block = tb.block;
        if let Some(Node {
            kind: Kind::Text(b),
            ..
        }) = self.node_mut(block)
        {
            b.raw = shown;
        }
        self.relayout_text(block);
    }

    /// Adds the cross that empties a text box to its right end; the pen
    /// moves left of it. A click on it reports [`UiEvent::TextChanged`].
    pub fn add_text_box_cross(&mut self, id: NodeId) {
        let Some(frame) = self.text_box_ref(id).map(|tb| tb.frame) else {
            return;
        };
        // Matches original behaviour: 0.6 of the box's height, 5 px from its
        // end.
        let cross = self.button(
            Some(frame),
            Layout::rel(0.6, 0.6)
                .anchor(Anchor::CenterRight)
                .offset(5, 0)
                .basis(ScaleBasis::BothHeight),
            "",
            Alignment::CENTER,
            StyleRef::Named("GUICancelButton"),
        );
        if let Some(tb) = self.text_box_mut(id) {
            tb.cross = Some(cross);
        }
        self.recompute();
        self.fit_text_box_block(id);
    }

    /// The cross of a text box.
    pub fn text_box_cross(&self, id: NodeId) -> Option<NodeId> {
        self.text_box_ref(id)?.cross
    }

    /// Empties the text boxes whose cross was clicked.
    pub(super) fn crossed_text_boxes(&mut self) {
        let mut emptied = Vec::new();
        for e in &self.events {
            let UiEvent::Clicked(b) = e else { continue };
            let up = |id: NodeId| self.node(id).and_then(|n| n.t.parent);
            let owner = up(*b).and_then(up);
            if let Some(o) = owner.filter(|o| self.text_box_cross(*o) == Some(*b)) {
                emptied.push(o);
            }
        }
        for id in emptied {
            self.set_text_box_text(id, "");
            self.flash(id, Some(Color::WHITE));
            self.events.push(UiEvent::TextChanged(id));
        }
    }

    /// With a pen icon the text block is narrower: frame width − icon
    /// height − 2 × 5 px; with a cross by the cross too, and the pen stands
    /// left of that.
    fn fit_text_box_block(&mut self, id: NodeId) {
        let Some(tb) = self.text_box_ref(id) else {
            return;
        };
        let (frame, block, icon, cross) = (tb.frame, tb.block, tb.icon, tb.cross);
        let taken = cross.map_or(0, |c| (self.rect(c).w as f32 * 1.2) as i32);
        if let Some(icon) = icon.filter(|_| cross.is_some()) {
            self.set_offset(icon, [5 + taken, 0]);
            self.compute(icon);
        }
        let Some(last) = icon.or(cross) else { return };
        let both = if icon.is_some() { 2 * taken } else { 0 };
        let width = self.rect(frame).w - self.rect(last).h - 10 - both;
        let changed = match self.node_mut(block) {
            Some(n) if n.t.max[0] != width => {
                n.t.max[0] = width;
                true
            }
            _ => false,
        };
        if changed {
            self.compute(block);
            self.relayout_text(block);
        }
    }

    /// Text-block geometry for caret maths: draw origin, scale, line
    /// height, alignment and the shown lines.
    fn caret_frame(&mut self, block: NodeId) -> Option<CaretFrame> {
        let node = self.node(block)?;
        let Kind::Text(b) = &node.kind else {
            return None;
        };
        let layout = b.layout.clone()?;
        let rect = node.t.rect;
        let font_slot = b.font;
        let shift = b.shift;
        let padding = b.params.padding;
        let lines: Vec<String> = layout.wrapped.split('\n').map(str::to_owned).collect();
        let starts = line_starts(&b.params.text, &lines);
        let font = self.font(font_slot)?;
        let line_h = self.text.measure(&font, "A").map(|(_, h)| h).unwrap_or(0.0);
        Some(CaretFrame {
            origin: [
                (rect.x as f32 + layout.offset[0] + shift).trunc(),
                (rect.y as f32 + layout.offset[1]).round(),
            ],
            scale: layout.scale,
            line_h,
            align: layout.line_align,
            lines,
            starts,
            font,
            rect,
            padding,
        })
    }

    fn width_of(&mut self, font: &ResolvedFont, s: &str) -> f32 {
        if s.is_empty() {
            return 0.0;
        }
        self.text.measure(font, s).map_or(0.0, |(w, _)| w)
    }

    /// Screen position (x, line top) of a shown-text index.
    fn caret_pos(&mut self, f: &CaretFrame, index: usize) -> [f32; 2] {
        let line = f.starts.iter().rposition(|s| *s <= index).unwrap_or(0);
        let start = f.starts.get(line).copied().unwrap_or(0);
        self.place_on(f, line, index.saturating_sub(start))
    }

    /// Screen position (x, line top) of a column of a line.
    fn place_on(&mut self, f: &CaretFrame, line: usize, col: usize) -> [f32; 2] {
        let text = f.lines.get(line).cloned().unwrap_or_default();
        let col = col.min(char_len(&text));
        let line_w = self.width_of(&f.font, &text) * f.scale;
        let prefix = self.width_of(&f.font, &text[..byte_at(&text, col)]) * f.scale;
        let align = match f.align {
            abyssal_font::LineAlign::Left => 0.0,
            abyssal_font::LineAlign::Center => -line_w / 2.0,
            abyssal_font::LineAlign::Right => -line_w,
        };
        [
            f.origin[0] + align + prefix,
            f.origin[1] + (line as f32 * f.line_h * f.scale).ceil(),
        ]
    }

    /// The shown-text index nearest to a screen point (nearest line, then
    /// nearest x).
    fn nearest_index(&mut self, f: &CaretFrame, pos: [f32; 2]) -> usize {
        let lh = (f.line_h * f.scale).max(1.0);
        let line = (((pos[1] - f.origin[1]) / lh).floor().max(0.0) as usize)
            .min(f.lines.len().saturating_sub(1));
        let start = f.starts.get(line).copied().unwrap_or(0);
        let mut len = f.lines.get(line).map_or(0, |l| char_len(l));
        // The end of a wrapped line is the beginning of the next one.
        if f.starts.get(line + 1) == Some(&(start + len)) {
            len = len.saturating_sub(1);
        }
        let mut best = (start, f32::INFINITY);
        for col in 0..=len {
            let x = self.caret_pos(f, start + col)[0];
            let d = (x - pos[0]).abs();
            if d < best.1 {
                best = (start + col, d);
            }
        }
        best.0
    }

    /// One text box update (`host-server-menu.md` §8.1).
    pub(super) fn update_text_box(&mut self, id: NodeId, dt: f32) {
        let Some(node) = self.node(id) else { return };
        let Kind::TextBox(tb) = &node.kind else {
            return;
        };
        let mut tb = (**tb).clone();
        let enabled = node.enabled;
        let was_selected = node.selected;
        let rect = self.hit_rect(id);
        let block = tb.block;

        // Lost the focus slot to someone else, or got disabled.
        if was_selected && self.focus != Some(id) {
            self.put_box(id, tb);
            self.lose_focus(id);
            return self.finish_text_box(id, dt);
        }
        if !enabled && self.focus == Some(id) {
            self.put_box(id, tb);
            self.lose_focus(id);
            return self.finish_text_box(id, dt);
        }
        let focused_before = self.focus == Some(id);
        let skip = std::mem::take(&mut tb.skip_update);

        let inside = rect.contains(self.mouse.pos);
        let over_other_button = self.mouse_on.is_some_and(|m| {
            m != id && matches!(self.node(m).map(|n| &n.kind), Some(Kind::Button { .. }))
        });
        let hover =
            inside && (self.mouse_on.is_none() || (self.mouse_is_on(id) && !over_other_button));
        let frame = self.caret_frame(block);

        if hover && self.mouse.down && enabled {
            if !focused_before {
                self.release_focus();
                self.focus = Some(id);
                if let Some(n) = self.node_mut(id) {
                    n.selected = true;
                }
                if tb.history.current.is_none() {
                    tb.history.record(&tb.text.clone());
                }
                tb.skip_update = true;
                self.sounds.push(UiSound::Select);
            }
            let at = frame.as_ref().map_or(char_len(&tb.text), |f| {
                self.nearest_index(f, self.mouse.pos)
            });
            tb.caret = tb.text_index(at);
            tb.anchor = Some(tb.caret);
            tb.mouse_selecting = true;
            tb.press_inside = true;
            tb.blink = 0.0;
            if self.time - tb.last_press < 0.5 {
                // Double click: select all.
                tb.anchor = Some(0);
                tb.caret = char_len(&tb.text);
                tb.mouse_selecting = false;
            }
            tb.last_press = self.time;
        } else if self.mouse.held
            && tb.mouse_selecting
            && self.mouse.pos[0] != self.mouse.last_pos[0]
            && let Some(f) = frame.as_ref()
        {
            let at = self.nearest_index(f, self.mouse.pos);
            tb.caret = tb.text_index(at);
        }
        if self.mouse.clicked {
            if self.focus == Some(id) && !inside && !tb.press_inside {
                self.put_box(id, tb);
                self.lose_focus(id);
                return self.finish_text_box(id, dt);
            }
            tb.mouse_selecting = false;
            tb.press_inside = false;
            if tb.anchor == Some(tb.caret) {
                tb.anchor = None;
            }
        }

        if focused_before && !skip {
            self.edit_text_box(id, &mut tb, frame.as_ref());
        }
        tb.blink = (tb.blink + dt) % 1.0;
        let state = if hover || tb.mouse_selecting {
            State::Hover
        } else if self.focus == Some(id) {
            State::Selected
        } else {
            State::None
        };
        self.put_box(id, tb);
        self.set_state(id, state);
        self.set_state(block, state);
        self.finish_text_box(id, dt);
    }

    fn put_box(&mut self, id: NodeId, tb: TextBox) {
        if let Some(slot) = self.text_box_mut(id) {
            *slot = tb;
        }
    }

    /// After an update: refresh the shown text, the block width and the
    /// view shift that keeps the caret inside the padded area.
    fn finish_text_box(&mut self, id: NodeId, _dt: f32) {
        self.fit_text_box_block(id);
        self.show_text_box_text(id);
        let Some(tb) = self.text_box_ref(id) else {
            return;
        };
        let (block, caret) = (tb.block, tb.shown_index(tb.caret));
        let overflow = match self.node(block).map(|n| &n.kind) {
            Some(Kind::Text(b)) => b.layout.as_ref().is_some_and(|l| l.overflow),
            _ => false,
        };
        let shift = if overflow {
            let Some(f) = self.caret_frame(block) else {
                return;
            };
            let x = self.caret_pos(&f, caret)[0];
            let left = f.rect.x as f32 + f.padding[0];
            let right = f.rect.right() as f32 - f.padding[2];
            let current = match self.node(block).map(|n| &n.kind) {
                Some(Kind::Text(b)) => b.shift,
                _ => 0.0,
            };
            if x < left {
                current + (left - x)
            } else if x > right {
                current - (x - right)
            } else {
                current
            }
        } else {
            0.0
        };
        if let Some(Node {
            kind: Kind::Text(b),
            ..
        }) = self.node_mut(block)
        {
            b.shift = shift;
        }
    }

    /// Applies this update's keys and typed text to a focused box.
    fn edit_text_box(&mut self, id: NodeId, tb: &mut TextBox, frame: Option<&CaretFrame>) {
        let keys = std::mem::take(&mut self.keys);
        let command = self.mods.ctrl && !self.mods.alt;
        let before = tb.text.clone();
        for key in &keys {
            match key {
                Key::Left | Key::Right | Key::Up | Key::Down => {
                    let len = char_len(&tb.text);
                    tb.caret = match key {
                        Key::Left => tb.caret.saturating_sub(1),
                        Key::Right => (tb.caret + 1).min(len),
                        _ => match frame {
                            Some(f) => {
                                let pos = self.caret_pos(f, tb.shown_index(tb.caret));
                                let lh = f.line_h * f.scale;
                                let line = ((pos[1] - f.origin[1]) / lh.max(1.0)).round() as usize;
                                let last = f.lines.len().saturating_sub(1);
                                if *key == Key::Up && line == 0 {
                                    0
                                } else if *key == Key::Down && line >= last {
                                    len
                                } else {
                                    let dy = if *key == Key::Up { -0.5 } else { 1.5 };
                                    let at = self.nearest_index(f, [pos[0], pos[1] + lh * dy]);
                                    tb.text_index(at)
                                }
                            }
                            None => tb.caret,
                        },
                    };
                    if !tb.mouse_selecting {
                        tb.anchor = None;
                    }
                    tb.blink = 0.0;
                }
                Key::Delete => {
                    if !tb.delete_selection() && tb.caret < char_len(&tb.text) {
                        let a = byte_at(&tb.text, tb.caret);
                        let b = byte_at(&tb.text, tb.caret + 1);
                        tb.text.replace_range(a..b, "");
                    }
                    let text = tb.text.clone();
                    tb.history.record(&text);
                }
                Key::Backspace if command => {
                    // Clears everything, without an undo step.
                    tb.text.clear();
                    tb.caret = 0;
                    tb.anchor = None;
                }
                Key::Backspace => {
                    if !tb.delete_selection() && tb.caret > 0 {
                        let a = byte_at(&tb.text, tb.caret - 1);
                        let b = byte_at(&tb.text, tb.caret);
                        tb.text.replace_range(a..b, "");
                        tb.caret -= 1;
                    }
                    let text = tb.text.clone();
                    tb.history.record(&text);
                }
                Key::Enter if tb.multiline => {
                    tb.insert("\n");
                    let text = tb.text.clone();
                    tb.history.record(&text);
                }
                Key::Enter => self.events.push(UiEvent::Submitted(id)),
                Key::Character(c) if command => match c.as_str() {
                    "c" => {
                        if let Some(s) = tb.selected_text() {
                            self.clipboard.set(&s);
                        }
                    }
                    "x" => {
                        if let Some(s) = tb.selected_text() {
                            self.clipboard.set(&s);
                            tb.delete_selection();
                            let text = tb.text.clone();
                            tb.history.record(&text);
                        }
                    }
                    "v" => {
                        if let Some(s) = self.clipboard.get() {
                            tb.insert(&s);
                            let text = tb.text.clone();
                            tb.history.record(&text);
                        }
                    }
                    "a" => {
                        tb.anchor = Some(0);
                        tb.caret = char_len(&tb.text);
                    }
                    "z" | "r" => {
                        let changed = if c == "z" {
                            tb.history.undo()
                        } else {
                            tb.history.redo()
                        };
                        if let Some(text) = changed {
                            tb.text = text;
                            tb.anchor = None;
                            tb.caret = char_len(&tb.text);
                        }
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        if !command {
            for s in std::mem::take(&mut self.typed) {
                let s: String = s.chars().filter(|c| !c.is_control()).collect();
                if s.is_empty() {
                    continue;
                }
                tb.insert(&s);
                let text = tb.text.clone();
                tb.history.record(&text);
            }
        }
        self.keys = keys;
        if tb.text != before {
            self.events.push(UiEvent::TextChanged(id));
        }
    }

    /// The caret and selection of a focused text box
    /// (`gui-layout.md` §10.9).
    pub(super) fn draw_caret(&mut self, owner: NodeId, list: &mut UiDrawList) {
        if self.focus != Some(owner) {
            return;
        }
        let Some(tb) = self.text_box_ref(owner) else {
            return;
        };
        let (block, caret, blink) = (tb.block, tb.shown_index(tb.caret), tb.blink);
        let selection = tb
            .selection()
            .map(|(a, b)| (tb.shown_index(a), tb.shown_index(b)));
        let box_left = self.rect(owner).x as f32;
        let Some(f) = self.caret_frame(block) else {
            return;
        };
        let color = match self.node(block) {
            Some(Node {
                kind: Kind::Text(b),
                state,
                ..
            }) => {
                let [normal, hover, pressed, selected, _, hover_selected] = b.colors;
                match state {
                    State::Hover => hover,
                    State::Pressed => pressed,
                    State::Selected => selected,
                    State::HoverSelected => hover_selected,
                    State::None => normal,
                }
            }
            _ => Color::WHITE,
        };
        let lh = f.line_h * f.scale;
        if let Some((a, b)) = selection {
            let min_w = (5.0 * self.scale.scale).trunc();
            for (i, &start) in f.starts.iter().enumerate() {
                let end = start + f.lines.get(i).map_or(0, |l| char_len(l));
                let (s, e) = (a.max(start), b.min(end));
                if s < e || (s == e && a < start && b > end) {
                    let p0 = self.place_on(&f, i, s - start);
                    let p1 = self.place_on(&f, i, e - start);
                    let x0 = p0[0].max(box_left);
                    let w = (p1[0] - x0).max(min_w);
                    list.rect(
                        [x0, p0[1], w, lh],
                        Color {
                            r: 255,
                            g: 255,
                            b: 255,
                            a: 63,
                        }
                        .to_f32(),
                    );
                }
            }
        }
        if blink < 0.5 {
            let p = self.caret_pos(&f, caret);
            list.rect(
                [p[0] + 2.0, p[1] + 3.0, 1.0, (lh - 6.0).max(1.0)],
                color.with_own_alpha().to_f32(),
            );
        }
    }
}

/// Geometry of a text box's text block for caret maths.
pub(super) struct CaretFrame {
    origin: [f32; 2],
    scale: f32,
    line_h: f32,
    align: abyssal_font::LineAlign,
    lines: Vec<String>,
    /// The index of each line's first character in the text.
    starts: Vec<usize>,
    font: Arc<ResolvedFont>,
    rect: Rect,
    padding: [f32; 4],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_know_where_they_begin_in_the_text() {
        let lines = |s: &str| s.split('\n').map(str::to_owned).collect::<Vec<_>>();
        // "one two" wrapped after the space, then a real line break.
        assert_eq!(line_starts("one two\nx", &lines("one \ntwo\nx")), [0, 4, 8]);
        assert_eq!(line_starts("a\n\nb", &lines("a\n\nb")), [0, 2, 3]);
        assert_eq!(line_starts("", &lines("")), [0]);
        assert_eq!(line_starts("é\n", &lines("é\n")), [0, 2]);
    }

    fn tb(text: &str) -> TextBox {
        TextBox {
            frame: NodeId(0),
            block: NodeId(0),
            icon: None,
            cross: None,
            text: text.to_owned(),
            caret: char_len(text),
            anchor: None,
            mouse_selecting: false,
            press_inside: false,
            masked: false,
            multiline: false,
            max_len: None,
            blink: 0.0,
            history: History::default(),
            skip_update: false,
            last_press: 0.0,
            shown: String::new(),
        }
    }

    #[test]
    fn max_length_cuts_the_end() {
        let mut b = tb("abcdef");
        b.max_len = Some(6);
        b.caret = 2;
        b.insert("XY");
        assert_eq!(b.text, "abXYcd");
        assert_eq!(b.caret, 4);
        assert_eq!(cut_utf16("a😀b", 2), "a");
    }

    #[test]
    fn selection_replaced_by_typing() {
        let mut b = tb("hello");
        b.anchor = Some(1);
        b.caret = 4;
        assert_eq!(b.selected_text().as_deref(), Some("ell"));
        b.insert("i");
        assert_eq!(b.text, "hio");
        assert_eq!(b.caret, 2);
    }

    #[test]
    fn masking_counts_utf16_units() {
        let mut b = tb("a😀");
        b.masked = true;
        assert_eq!(b.shown_text(), "\u{2022}\u{2022}\u{2022}");
        assert_eq!(b.shown_index(2), 3);
        assert_eq!(b.text_index(1), 1);
        assert_eq!(b.text_index(3), 2);
    }

    #[test]
    fn undo_redo() {
        let mut h = History::default();
        h.record("");
        h.record("a");
        h.record("ab");
        assert_eq!(h.undo().as_deref(), Some("a"));
        assert_eq!(h.undo().as_deref(), Some(""));
        assert_eq!(h.undo(), None);
        assert_eq!(h.redo().as_deref(), Some("a"));
        h.record("ax");
        assert_eq!(h.redo(), None);
    }
}
