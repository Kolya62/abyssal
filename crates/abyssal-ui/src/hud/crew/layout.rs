// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Code-built geometry of the crew HUD: the top-left buttons, the crew
//! list rows, the chat box, the report buttons, the command interface
//! circles and the objective rows.
//! Rules: docs/specs/crew-and-orders.md §3, §4.2, §4.3, §7.3–§7.9, §8.1;
//! docs/specs/chat.md §5; docs/specs/objectives-hud.md §3.1.

use crate::hud::character::HudLayout;
use crate::hud::character::layout::int;
use crate::rect::Rect;

/// Scroll-bar thickness of a list box of height `h` (`gui-layout.md`
/// §10.7).
pub fn scroll_thickness(g: f32, h: i32) -> i32 {
    ((25.0 + 25.0 * g) / 2.0).min((h / 3) as f32) as i32
}

/// The three top-left buttons (§3): crew list, command, tab menu.
/// `sprite` = the `CrewListToggleButton` default sprite size.
pub fn top_buttons(l: &HudLayout, sprite: [i32; 2]) -> [Rect; 3] {
    let h = int(40.0 * l.g);
    let w = if sprite[1] > 0 {
        (h as f32 / sprite[1] as f32 * sprite[0] as f32) as i32
    } else {
        h
    };
    let area = l.top_buttons;
    let y = area.y + (area.h - h) / 2;
    let mut out = [Rect::default(); 3];
    let mut x = area.x;
    for r in &mut out {
        *r = Rect::new(x, y, w, h);
        x += w + l.p;
    }
    out
}

/// The line of text beside the top buttons, the last of which is `last` (`net-respawn.md` §7).
pub fn notice(l: &HudLayout, last: Rect) -> Rect {
    let area = l.top_buttons;
    let w = (area.w / 2).min(area.w / 3) / 2;
    Rect::new(last.x + last.w + l.p, area.y, w, area.h)
}

/// Size of a crew list row (§4.2): width and height.
pub fn row_size(content_w: i32, content_h: i32, p: i32, g: f32) -> (i32, i32) {
    let sp = int(10.0 * g);
    let rw = content_w - p;
    let h0 = 32.max(rw / 8);
    let n = content_h as f32 / (h0 + sp) as f32;
    let mut rh = (content_h as f32 / n.round_ties_even()).ceil() as i32 - sp;
    if rh < 32 {
        rh = (content_h as f32 / n.floor()).ceil() as i32 - sp;
    }
    (rw, rh)
}

/// The crew list's geometry at one screen and scale (§4.1–§4.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CrewListLayout {
    /// The crew area.
    pub area: Rect,
    /// The scroll bar on the left edge.
    pub scroll_bar: Rect,
    /// The content area (rows are right-aligned in it).
    pub content: Rect,
    /// Row width.
    pub row_w: i32,
    /// Row height.
    pub row_h: i32,
    /// Spacing between rows.
    pub spacing: i32,
}

impl CrewListLayout {
    /// The layout of a HUD layout's crew area.
    pub fn new(l: &HudLayout) -> Self {
        let area = l.crew;
        let t = scroll_thickness(l.g, area.h);
        let content = Rect::new(area.x + t, area.y, area.w - t, area.h);
        let (row_w, row_h) = row_size(content.w, content.h, l.p, l.g);
        Self {
            area,
            scroll_bar: Rect::new(area.x, area.y, t, area.h),
            content,
            row_w,
            row_h,
            spacing: int(10.0 * l.g),
        }
    }

    /// The same with a heading of this height above the list; the rows stay as they are.
    #[must_use]
    pub fn below(mut self, heading: i32) -> Self {
        for r in [&mut self.area, &mut self.scroll_bar, &mut self.content] {
            r.y += heading;
            r.h -= heading;
        }
        self
    }

    /// Row `i` at scroll offset `scroll` (px), without the slide.
    pub fn row(&self, i: usize, scroll: i32) -> Rect {
        Rect::new(
            self.content.right() - self.row_w,
            self.content.y + i as i32 * (self.row_h + self.spacing) - scroll,
            self.row_w,
            self.row_h,
        )
    }

    /// The scroll extent: total rows (spacing after the last one counted)
    /// minus the content height.
    pub fn max_scroll(&self, rows: usize) -> i32 {
        (rows as i32 * (self.row_h + self.spacing) - self.content.h).max(0)
    }
}

/// The elements of one row, relative to the row's top-left (§4.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowLayout {
    /// The command button.
    pub command: Rect,
    /// The left padding.
    pub padding: Rect,
    /// The job disc and icon (`None` when the row is narrower than 220).
    pub job: Option<Rect>,
    /// The name.
    pub name: Rect,
    /// The vertical line.
    pub line: Rect,
    /// The order group (current and previous order icons).
    pub orders: Rect,
    /// The extra icons frame.
    pub extra: Rect,
    /// The speaking icon.
    pub speaking: Rect,
    /// The objective icon (bots).
    pub objective: Rect,
    /// Width of one order icon.
    pub icon_w: i32,
}

impl RowLayout {
    /// The tick box that accuses a player: at the right of the extra icons.
    #[must_use]
    pub fn accuse(&self) -> Rect {
        let side = self.objective.w;
        Rect::new(self.extra.right() - side, self.objective.y, side, side)
    }

    /// The row elements for a row of `rw`×`rh`; `line_w` is the
    /// `VerticalLine` style's width (2 in vanilla).
    pub fn new(rw: i32, rh: i32, line_w: i32) -> Self {
        let rwf = rw as f32;
        let rhf = rh as f32;
        let r = rhf / rwf;
        let b = 40.0_f32.min(0.67 * rhf);
        let spacing = (0.1 * r * rwf).round() as i32;
        let centred = |x: i32, w: i32, h: i32| Rect::new(x, (rh - h) / 2, w, h);
        let mut x = 0;
        let pad_w = int(0.35 * b / rwf * rwf);
        let padding = Rect::new(0, 0, pad_w, rh);
        x += pad_w + spacing;
        let show_job = rw >= 220;
        let job = show_job.then(|| {
            let s = int(0.8 * r * rwf);
            let rect = centred(x, s, int(0.8 * rhf));
            x += s + spacing;
            rect
        });
        let k = if show_job { 6.0 } else { 5.0 };
        let name_rel = (1.0 - 0.35 * b / rwf - k * 0.8 * r - 0.1 * r - 7.0 * 0.1 * r).max(0.25);
        let name_w = int(name_rel * rwf).min(150);
        let name = Rect::new(x, 0, name_w, rh.min(rh));
        x += name_w + spacing;
        let line = centred(x, line_w, int(0.5 * rhf));
        x += line_w + spacing;
        let orders = centred(x, int(3.0 * 0.8 * r * rwf), int(0.8 * rhf));
        x += orders.w + spacing;
        let extra = centred(x, int(2.0 * 0.8 * r * rwf), int(0.8 * rhf));
        let small = extra.w.min(extra.h);
        let sp = int(0.8 * small as f32);
        let speaking = Rect::new(extra.x, extra.y + (extra.h - sp) / 2, sp, sp);
        let objective = Rect::new(extra.x, extra.y + (extra.h - small) / 2, small, small);
        Self {
            command: Rect::new(0, 0, b as i32, b as i32),
            padding,
            job,
            name,
            line,
            icon_w: orders.w / 3 - 2 * 2,
            orders,
            extra,
            speaking,
            objective,
        }
    }
}

/// The width of the current-order list for `count` icons (§6.1 step 7).
pub fn order_list_width(count: usize, group_w: i32) -> i32 {
    (count as f32 / 3.0 * group_w as f32 + count as f32 * 2.0) as i32
}

/// The chat box rectangles, open (`chat.md` §5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChatLayout {
    /// The chat frame.
    pub frame: Rect,
    /// The chat holder (`ChatBox` style).
    pub holder: Rect,
    /// The message list.
    pub list: Rect,
    /// The radio channel panel above the holder.
    pub channel: Rect,
    /// The bottom row (mode dropdown and input).
    pub bottom: Rect,
    /// The chat mode dropdown.
    pub mode: Rect,
    /// The input field.
    pub input: Rect,
    /// The send button inside the input.
    pub send: Rect,
    /// The "show new messages" button.
    pub new_messages: Rect,
    /// The chat toggle button.
    pub toggle: Rect,
    /// The report frame.
    pub reports: Rect,
    /// Report button side.
    pub report_side: i32,
    /// Spacing between report buttons.
    pub report_spacing: i32,
    /// Pop-up slide distance (report frame + frame width + 35 g).
    pub popup_offset: i32,
}

impl ChatLayout {
    /// The layout for `n` report buttons; `mode_min` = the dropdown's
    /// minimum width (widest option + paddings + icon).
    pub fn new(l: &HudLayout, reports: usize, mode_min: i32) -> Self {
        let g = l.g;
        let area = l.chat;
        let frame = Rect::new(area.x, area.y, area.w - int(30.0 * g), area.h);
        let holder = Rect::new(frame.x, frame.y, frame.w, int(0.875 * frame.h as f32));
        let lh = int(0.95 * holder.h as f32);
        let list = Rect::new(holder.x, holder.y + (holder.h - lh) / 2, holder.w, lh);
        let ch = int(0.2 * holder.h as f32).max(25);
        let channel = Rect::new(holder.x, holder.y - ch, holder.w, ch);
        let bh = int(0.125 * frame.h as f32);
        let bottom = Rect::new(frame.x, frame.bottom() - bh, frame.w, bh);
        // Minimum: the widest option with the paddings (`mode_min`) plus
        // the dropdown icon (0.6 × height) and its offset on both sides.
        let icon = int(0.6 * bottom.h as f32) + 2 * 5;
        let mode_w = int(0.1 * bottom.w as f32)
            .max(if mode_min > 0 { mode_min + icon } else { 0 })
            .min(int(0.45 * bottom.w as f32));
        let mode = Rect::new(bottom.x, bottom.y, mode_w, bottom.h);
        let input = Rect::new(mode.right(), bottom.y, bottom.w - mode_w, bottom.h);
        let sh = int(0.7 * input.h as f32);
        let send = Rect::new(
            input.right() - sh - int(0.15 * input.h as f32),
            input.y + (input.h - sh) / 2,
            sh,
            sh,
        );
        let nh = int(0.075 * frame.h as f32);
        let new_messages = Rect::new(
            frame.x,
            frame.bottom() - nh - int(0.125 * frame.h as f32),
            frame.w,
            nh,
        );
        let tw = int(182.0 * g * 0.4);
        let th = int(99.0 * g * 0.4);
        let toggle = Rect::new(frame.right(), frame.y + area.h - th, tw, th);
        let n = reports.max(1) as i32;
        let spacing = int(5.0 * g);
        let side = (area.h - th - int((n - 1) as f32 * 5.0 * g)) / n;
        let reports_rect = Rect::new(frame.right() + int(10.0 * g), frame.y, side, area.h - th);
        Self {
            frame,
            holder,
            list,
            channel,
            bottom,
            mode,
            input,
            send,
            new_messages,
            toggle,
            reports: reports_rect,
            report_side: side,
            report_spacing: spacing,
            popup_offset: side + frame.w + int(35.0 * g),
        }
    }

    /// Report button `i` (§8.2).
    pub fn report_button(&self, i: usize) -> Rect {
        Rect::new(
            self.reports.x,
            self.reports.y + i as i32 * (self.report_side + self.report_spacing),
            self.report_side,
            self.report_side,
        )
    }
}

/// Point `k` of `n` on a circle (`crew-and-orders.md` §7.3): angles in
/// screen space (y down), truncated toward zero.
pub fn circle_point(k: usize, n: usize, first_deg: f32, radius: f32) -> [i32; 2] {
    let a = first_deg.to_radians() + k as f32 * std::f32::consts::TAU / n.max(1) as f32;
    [(a.cos() * radius) as i32, (a.sin() * radius) as i32]
}

/// Bearing in degrees (screen space, 0…360) from `a` to `b`.
pub fn bearing(a: [i32; 2], b: [i32; 2]) -> f32 {
    let d = ((b[1] - a[1]) as f32)
        .atan2((b[0] - a[0]) as f32)
        .to_degrees();
    if d < 0.0 { d + 360.0 } else { d }
}

/// Offsets of `m` option nodes around the centre leaving the slot toward
/// the return node free (§7.5); `bearing` = degrees to the return node
/// (90 without one).
pub fn option_offsets(m: usize, bearing: f32, d: f32) -> Vec<[i32; 2]> {
    if m == 0 {
        return Vec::new();
    }
    let (slots, first) = if m % 2 == 1 {
        (m, bearing + 360.0 / m as f32 / 2.0)
    } else {
        (m + 1, bearing + 360.0 / (m + 1) as f32)
    };
    (0..m).map(|k| circle_point(k, slots, first, d)).collect()
}

/// Category node offsets (§7.4.1): radius D, first angle 225°.
pub fn category_offsets(n: usize, d: f32) -> Vec<[i32; 2]> {
    (0..n).map(|k| circle_point(k, n, 225.0, d)).collect()
}

/// Shortcut node offsets below the shortcut centre (§7.4.2).
pub fn shortcut_offsets(n: usize, d: i32) -> Vec<[i32; 2]> {
    let centre = [0, int(1.35 * d as f32)];
    (0..n)
        .map(|k| {
            let p = circle_point(n - k, 2 * n + 2, 0.0, 0.75 * d as f32);
            [centre[0] + p[0], centre[1] + p[1]]
        })
        .collect()
}

/// Assignment node offsets for `q` characters (§7.9 step 3; at most 10,
/// the rest go to the expand node).
pub fn assignment_offsets(q: usize, d: i32) -> Vec<[i32; 2]> {
    let r = 1.8 * d as f32;
    let ring = |count: usize, centre: [i32; 2]| -> Vec<[i32; 2]> {
        if count == 0 {
            return Vec::new();
        }
        let s = if count % 2 == 1 { 7 } else { 6 };
        let n = 2 * s + 2;
        let first = 180.0 + 360.0 / n as f32;
        let skip = (s - count.min(s)) / 2;
        (skip..skip + count.min(s))
            .map(|k| {
                let p = circle_point(k, n, first, r);
                [centre[0] + p[0], centre[1] + p[1]]
            })
            .collect()
    };
    let first_centre = [0, int(0.5 * r)];
    match q {
        0 => Vec::new(),
        1..=5 => ring(q, first_centre),
        6..=10 => {
            let a = q / 2;
            let mut v = ring(a, first_centre);
            v.extend(ring(q - a, [0, 0]));
            v
        }
        _ => {
            let mut v = ring(5, first_centre);
            v.extend(ring(4, [0, 0]));
            v
        }
    }
}

/// Command interface sizes (§7.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WheelSizes {
    /// Node side.
    pub node: i32,
    /// Return node side.
    pub ret: i32,
    /// Assignment node side.
    pub assignment: i32,
    /// Node distance D.
    pub distance: i32,
}

impl WheelSizes {
    /// The sizes at GUI scale `g`.
    pub fn new(g: f32) -> Self {
        Self {
            node: int(100.0 * g),
            ret: int(48.0 * g),
            assignment: int(64.0 * g),
            distance: int(150.0 * g),
        }
    }
}

/// The objective list's spacing `s` from the `Font` line height
/// (`objectives-hud.md` §3.1).
pub fn objective_spacing(font_line_height: f32) -> i32 {
    font_line_height.trunc() as i32
}

/// The radio channel panel's elements (`chat.md` §9): a horizontal group
/// 0.9 × 0.9 centred in the panel, relative spacing 0.01, stretched.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChannelLayout {
    /// Left arrow button.
    pub left: Rect,
    /// Channel field.
    pub field: Rect,
    /// Right arrow button.
    pub right: Rect,
    /// Preset strip.
    pub presets: Rect,
    /// Memory button.
    pub memory: Rect,
}

impl ChannelLayout {
    /// The elements inside the panel rectangle.
    pub fn new(panel: Rect) -> Self {
        let w = int(0.9 * panel.w as f32);
        let h = int(0.9 * panel.h as f32);
        let x0 = panel.x + (panel.w - w) / 2;
        let y0 = panel.y + (panel.h - h) / 2;
        let spacing = int(0.01 * w as f32);
        // Relative widths and heights: arrow, field, arrow, presets, memory.
        let rel = [(0.1, 0.8), (0.25, 0.8), (0.1, 0.8), (0.4, 0.6), (0.2, 0.9)];
        let sum: f32 = rel.iter().map(|r| r.0).sum();
        let avail = (w - 4 * spacing) as f32;
        let mut x = x0;
        let mut out = [Rect::default(); 5];
        for (k, (rw, rh)) in rel.iter().enumerate() {
            let cw = int(rw / sum * avail);
            let ch = int(rh * h as f32);
            out[k] = Rect::new(x, y0 + (h - ch) / 2, cw, ch);
            x += cw + spacing;
        }
        Self {
            left: out[0],
            field: out[1],
            right: out[2],
            presets: out[3],
            memory: out[4],
        }
    }

    /// Preset button `i` (0–9) inside the strip.
    pub fn preset(&self, i: usize) -> Rect {
        let p = self.presets;
        let x0 = p.x + (p.w as f32 * i as f32 / 10.0) as i32;
        let x1 = p.x + (p.w as f32 * (i + 1) as f32 / 10.0) as i32;
        Rect::new(x0, p.y, x1 - x0, p.h)
    }
}
