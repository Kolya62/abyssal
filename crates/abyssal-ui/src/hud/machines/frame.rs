// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The frame machinery every machine interface shares: the `<GuiFrame>`
//! element, the HUD properties of a component, the active-HUD layout with
//! overlap prevention, the close rule and the shared widget helpers.
//! Rules: `docs/specs/machine-interfaces.md` §1, §2.

use abyssal_xml::Element;
use abyssal_xml::values::{parse_bool, parse_vec2};

use crate::color::Color;
use crate::rect::{Anchor, Offsets, Rect, ScaleBasis, place, size_from_relative};
use crate::ui::{Layout, NodeId, Ui};

/// A component's `<GuiFrame>` (§2.1).
#[derive(Debug, Clone, PartialEq)]
pub struct GuiFrameDef {
    /// `relativesize` (used when non-zero).
    pub relative_size: [f32; 2],
    /// `absolutesize` (used when both are > 0 and no relative size).
    pub absolute_size: Option<[i32; 2]>,
    /// `minsize`.
    pub min_size: [i32; 2],
    /// `maxsize`.
    pub max_size: [i32; 2],
    /// `anchor` (default `Center`).
    pub anchor: Anchor,
    /// `pivot` (default = anchor).
    pub pivot: Anchor,
    /// `relativeoffset`.
    pub relative_offset: [f32; 2],
    /// `absoluteoffset`.
    pub absolute_offset: [i32; 2],
    /// `style`; `None` = no style (a transparent frame).
    pub style: Option<String>,
    /// `color` (overrides the style's colour).
    pub color: Option<Color>,
    /// `draggable` (default true).
    pub draggable: bool,
    /// `hidedragicons` (default false).
    pub hide_drag_icons: bool,
}

impl GuiFrameDef {
    /// Reads a `<GuiFrame>` element; a `rect` attribute is the old format
    /// and an error (no frame).
    pub fn parse(el: &Element) -> Result<Self, String> {
        if el.attr("rect").is_some() {
            return Err("GuiFrame: the \"rect\" attribute is not supported, use a rect transform (relativesize, anchor...)".to_owned());
        }
        let v2 = |n: &str| el.attr(n).and_then(|v| parse_vec2(v).ok());
        let point = |n: &str| v2(n).map(|v| [v[0] as i32, v[1] as i32]);
        let anchor = el
            .attr("anchor")
            .and_then(|a| Anchor::parse_exact(a.trim()))
            .unwrap_or(Anchor::Center);
        let pivot = el
            .attr("pivot")
            .and_then(|a| Anchor::parse_exact(a.trim()))
            .unwrap_or(anchor);
        let absolute_size = point("absolutesize").filter(|s| s[0] > 0 && s[1] > 0);
        Ok(Self {
            relative_size: v2("relativesize").unwrap_or([0.0; 2]),
            absolute_size,
            min_size: point("minsize").unwrap_or([0, 0]),
            max_size: point("maxsize").unwrap_or([i32::MAX, i32::MAX]),
            anchor,
            pivot,
            relative_offset: v2("relativeoffset").unwrap_or([0.0; 2]),
            absolute_offset: point("absoluteoffset")
                .filter(|o| o[0] > -1000 && o[1] > -1000)
                .unwrap_or([0, 0]),
            style: el
                .attr("style")
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
            color: el
                .attr("color")
                .and_then(|c| crate::color::parse_color(c, &|_| None).ok()),
            draggable: el
                .attr("draggable")
                .and_then(|v| parse_bool(v).ok())
                .unwrap_or(true),
            hide_drag_icons: el
                .attr("hidedragicons")
                .and_then(|v| parse_bool(v).ok())
                .unwrap_or(false),
        })
    }

    /// The layout of the frame as a child of the GUI canvas.
    pub fn layout(&self) -> Layout {
        let mut l = if self.relative_size != [0.0; 2] {
            Layout::rel(self.relative_size[0], self.relative_size[1])
        } else if let Some([w, h]) = self.absolute_size {
            Layout::abs(w, h)
        } else {
            Layout::rel(1.0, 1.0)
        };
        l = l
            .anchor(self.anchor)
            .pivot(self.pivot)
            .limits(self.min_size, self.max_size)
            .rel_offset(self.relative_offset[0], self.relative_offset[1])
            .offset(self.absolute_offset[0], self.absolute_offset[1]);
        l
    }

    /// The frame rectangle on a `w`×`h` screen (16:9 or narrower: the UI
    /// rectangle is the screen) with a screen-space offset.
    pub fn rect(&self, w: i32, h: i32, screen_offset: [i32; 2]) -> Rect {
        let parent = Rect::new(0, 0, w, h);
        let size = match (self.relative_size != [0.0; 2], self.absolute_size) {
            (true, _) | (false, None) => {
                let rel = if self.relative_size == [0.0; 2] {
                    [1.0, 1.0]
                } else {
                    self.relative_size
                };
                size_from_relative(
                    [w, h],
                    rel,
                    ScaleBasis::Normal,
                    self.min_size,
                    self.max_size,
                )
            }
            (false, Some(s)) => crate::rect::clamp_size(s, self.min_size, self.max_size),
        };
        place(
            parent,
            self.anchor,
            self.pivot,
            size,
            Offsets {
                absolute: self.absolute_offset,
                relative: self.relative_offset,
                screen: screen_offset,
            },
        )
    }
}

/// The HUD properties of a component (§2.3, `interaction.md` §14.2).
#[derive(Debug, Clone, PartialEq)]
pub struct HudProps {
    /// `AllowUIOverlap`.
    pub allow_ui_overlap: bool,
    /// `CloseByClickingOutsideGUIFrame`.
    pub close_by_clicking_outside: bool,
    /// `LinkUIToComponent` (component element name, case ignored).
    pub link_ui_to_component: Option<String>,
    /// `HudPriority`.
    pub hud_priority: i32,
    /// `HudLayer`.
    pub hud_layer: i32,
    /// `LockGuiFramePosition`.
    pub lock_position: bool,
    /// `GuiFrameOffset`.
    pub frame_offset: [i32; 2],
}

impl Default for HudProps {
    fn default() -> Self {
        Self {
            allow_ui_overlap: false,
            close_by_clicking_outside: true,
            link_ui_to_component: None,
            hud_priority: 0,
            hud_layer: 0,
            lock_position: false,
            frame_offset: [0, 0],
        }
    }
}

impl HudProps {
    /// Reads the properties from a component element (and the saved
    /// element's attributes after it, when given).
    pub fn parse(el: &Element, saved: Option<&Element>) -> Self {
        let mut p = Self::default();
        for e in std::iter::once(el).chain(saved) {
            for (name, value) in &e.attributes {
                let v = value.trim();
                let b = || parse_bool(v).ok();
                let i = || v.parse::<f32>().ok().map(|f| f as i32);
                match name.to_ascii_lowercase().as_str() {
                    "allowuioverlap" => p.allow_ui_overlap = b().unwrap_or(p.allow_ui_overlap),
                    "closebyclickingoutsideguiframe" => {
                        p.close_by_clicking_outside = b().unwrap_or(p.close_by_clicking_outside);
                    }
                    "linkuitocomponent" => {
                        p.link_ui_to_component = (!v.is_empty()).then(|| v.to_owned());
                    }
                    "hudpriority" => p.hud_priority = i().unwrap_or(p.hud_priority),
                    "hudlayer" => p.hud_layer = i().unwrap_or(p.hud_layer),
                    "lockguiframeposition" => p.lock_position = b().unwrap_or(p.lock_position),
                    "guiframeoffset" => {
                        if let Ok(o) = parse_vec2(v) {
                            p.frame_offset = [o[0] as i32, o[1] as i32];
                        }
                    }
                    _ => {}
                }
            }
        }
        p
    }
}

/// Item frame margin (§1): (int(50 s), int(56 s)) capped by the `ItemUI`
/// style sprite's border sums.
pub fn item_frame_margin(ui: &Ui) -> [i32; 2] {
    let s = ui.scale().slice_scale;
    let mut m = [(50.0 * s) as i32, (56.0 * s) as i32];
    if let Some(cap) = item_ui_borders(ui) {
        m[0] = m[0].min(cap[0]);
        m[1] = m[1].min(cap[1]);
    }
    m
}

/// Item frame offset (§1): (0, int(3 s)).
pub fn item_frame_offset(ui: &Ui) -> [i32; 2] {
    [0, (3.0 * ui.scale().slice_scale) as i32]
}

/// Left + right slice widths and top + bottom slice heights of the
/// `ItemUI` style's first sprite.
fn item_ui_borders(ui: &Ui) -> Option<[i32; 2]> {
    let style = ui.resources().styles.style("ItemUI")?;
    let sp = style.sprites_for(crate::style::State::None).next()?;
    let [x0, y0, x1, y1] = sp.slice?;
    let [sx, sy, sw, sh] = sp.sprite.source?;
    Some([(x0 - sx) + (sx + sw - x1), (y0 - sy) + (sy + sh - y1)])
}

/// The padded content area of a frame: frame size − item frame margin,
/// centred, offset by the item frame offset.
pub fn padded(ui: &Ui, frame_size_margin: [i32; 2]) -> Layout {
    let off = item_frame_offset(ui);
    Layout::abs(frame_size_margin[0], frame_size_margin[1])
        .anchor(Anchor::Center)
        .offset(off[0], off[1])
}

/// Moves a rectangle by the smallest amount that puts it inside `area`
/// (no resizing; the top-left wins when it does not fit).
pub fn clamp_into(r: Rect, area: Rect) -> Rect {
    let mut r = r;
    if r.right() > area.right() {
        r.x = area.right() - r.w;
    }
    if r.bottom() > area.bottom() {
        r.y = area.bottom() - r.h;
    }
    if r.x < area.x {
        r.x = area.x;
    }
    if r.y < area.y {
        r.y = area.y;
    }
    r
}

/// Strict rectangle intersection (touching edges do not count).
pub fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
}

fn centre(r: Rect) -> [f32; 2] {
    [r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0]
}

/// The move direction between two frames (§2.4 step 3): normalised centre
/// difference, axis-locked when one component is 8× the other.
fn push_dir(a: Rect, b: Rect, tie: &mut dyn FnMut() -> [f32; 2]) -> [f32; 2] {
    let (ca, cb) = (centre(a), centre(b));
    let d = [ca[0] - cb[0], ca[1] - cb[1]];
    let len = d[0].hypot(d[1]);
    let mut d = if len > 0.0 {
        [d[0] / len, d[1] / len]
    } else {
        // Matches original behaviour: an exact tie pushes along (1, 0) plus
        // a random vector of length 0.1.
        let r = tie();
        [1.0 + r[0] * 0.1, r[1] * 0.1]
    };
    if d[0].abs() > 8.0 * d[1].abs() {
        d[1] = 0.0;
    } else if d[1].abs() > 8.0 * d[0].abs() {
        d[0] = 0.0;
    }
    d
}

/// Moves `r` by `m` (truncated), never further out of `area` on a side it
/// is already outside of.
fn nudge(r: &mut Rect, m: [f32; 2], area: Rect) {
    let mut mx = m[0] as i32;
    let mut my = m[1] as i32;
    if r.x < area.x && mx < 0 {
        mx = 0;
    }
    if r.right() > area.right() && mx > 0 {
        mx = 0;
    }
    if r.y < area.y && my < 0 {
        my = 0;
    }
    if r.bottom() > area.bottom() && my > 0 {
        my = 0;
    }
    r.x += mx;
    r.y += my;
}

/// Overlap prevention (§2.4 step 3). `frames` are moved in place; their
/// processing order is width + height descending (stable). `tie` gives a
/// random unit vector (unsynced RNG).
pub fn prevent_overlap(
    frames: &mut [Rect],
    clamp: Rect,
    disallowed: &[Rect],
    tie: &mut dyn FnMut() -> [f32; 2],
) {
    let mut order: Vec<usize> = (0..frames.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(frames[i].w + frames[i].h));
    for &i in &order {
        frames[i] = clamp_into(frames[i], clamp);
    }
    for _ in 0..100 {
        let mut any = false;
        for a in 0..order.len() {
            for b in a + 1..order.len() {
                let (i, j) = (order[a], order[b]);
                if !overlaps(frames[i], frames[j]) {
                    continue;
                }
                any = true;
                let d = push_dir(frames[i], frames[j], tie);
                let mut fi = frames[i];
                let mut fj = frames[j];
                nudge(&mut fi, [d[0] * 10.0, d[1] * 10.0], clamp);
                nudge(&mut fj, [-d[0] * 10.0, -d[1] * 10.0], clamp);
                frames[i] = fi;
                frames[j] = fj;
            }
            let i = order[a];
            for &area in disallowed {
                if overlaps(frames[i], area) {
                    any = true;
                    let d = push_dir(frames[i], area, tie);
                    let mut f = frames[i];
                    nudge(&mut f, [d[0] * 10.0, d[1] * 10.0], clamp);
                    frames[i] = f;
                }
            }
        }
        if !any {
            break;
        }
    }
}

/// Input facts of the close rule (§2.6).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CloseInput {
    /// Escape hit this frame.
    pub escape: bool,
    /// The mouse is on a GUI component.
    pub mouse_on_ui: bool,
    /// The mouse is on an inventory.
    pub mouse_on_inventory: bool,
    /// Primary button pressed this frame.
    pub primary_down: bool,
    /// Secondary button clicked this frame.
    pub secondary_clicked: bool,
    /// Mouse position.
    pub mouse: [f32; 2],
}

/// Does a frame with `CloseByClickingOutsideGUIFrame` ask to close the
/// interface (§2.6)?
pub fn wants_close(frame: Rect, input: &CloseInput) -> bool {
    if input.escape {
        return true;
    }
    if input.mouse_on_ui || input.mouse_on_inventory {
        return false;
    }
    (input.primary_down || input.secondary_clicked) && !frame.contains(input.mouse)
}

/// Auto-scale and normalize (§2.8): every block is laid out with
/// horizontal auto-scaling (the default request; vertical stays as the
/// block asked), then every block gets the smallest scale of the group
/// (starting from max(first block's scale, 1)) and stops auto-scaling.
pub fn normalize(ui: &mut Ui, ids: &[NodeId]) {
    normalize_with(ui, ids, false);
}

/// [`normalize`] requesting vertical auto-scaling as well.
pub fn normalize_with(ui: &mut Ui, ids: &[NodeId], vertical: bool) {
    let Some(&first) = ids.first() else { return };
    for &id in ids {
        ui.set_auto_scale(id, true, vertical);
        ui.refresh_text(id);
    }
    let mut scale = ui.text_scale(first).max(1.0);
    for &id in ids {
        scale = scale.min(ui.text_scale(id));
    }
    for &id in ids {
        ui.freeze_text_scale(id, scale);
    }
}

/// Limit string (§2.8): cuts `text` with "..." to fit `width` pixels.
pub fn limit_string(text: &str, width: f32, measure: &mut dyn FnMut(&str) -> f32) -> String {
    if text.trim().is_empty() || width <= 0.0 {
        return String::new();
    }
    let mut total = measure("...");
    for (i, (byte, c)) in text.char_indices().enumerate() {
        total += measure(&c.to_string());
        if total > width {
            let keep = i.saturating_sub(2).max(1);
            let end = text.char_indices().nth(keep).map_or(text.len(), |(b, _)| b);
            let _ = byte;
            return format!("{}...", &text[..end]);
        }
    }
    text.to_owned()
}

/// "label: value" joined with the language punctuation rule (§1): French
/// puts a no-break space before the colon.
pub fn label_value(label: &str, value: &str, language: &str) -> String {
    if language.eq_ignore_ascii_case("French") {
        format!("{label}\u{a0}: {value}")
    } else {
        format!("{label}: {value}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(xml: &str) -> GuiFrameDef {
        let doc = abyssal_xml::Document::parse(xml).expect("xml");
        GuiFrameDef::parse(&doc.root).expect("frame")
    }

    #[test]
    fn frame_rect_of_the_pump_fixture() {
        let f = frame(
            r#"<GuiFrame relativesize="0.25,0.2" minsize="420,220" anchor="Center" style="ItemUI"/>"#,
        );
        assert_eq!(f.rect(1920, 1080, [0, 0]), Rect::new(720, 430, 480, 220));
        assert_eq!(f.style.as_deref(), Some("ItemUI"));
        assert!(f.draggable);
    }

    #[test]
    fn frame_errors_and_defaults() {
        let doc = abyssal_xml::Document::parse(r#"<GuiFrame rect="0,0,1,1"/>"#).expect("xml");
        assert!(GuiFrameDef::parse(&doc.root).is_err());
        let f = frame(r#"<GuiFrame relativesize="0.5,0.5" color="0,0,0,0.8" draggable="false"/>"#);
        assert_eq!(f.style, None);
        assert_eq!(f.anchor, Anchor::Center);
        assert_eq!(f.pivot, Anchor::Center);
        assert!(!f.draggable);
        assert!(f.color.is_some());
        // Sentinel offsets (≤ −1000) are ignored.
        let f = frame(r#"<GuiFrame absolutesize="100,50" absoluteoffset="-1000,-1000"/>"#);
        assert_eq!(f.absolute_offset, [0, 0]);
        assert_eq!(f.rect(1920, 1080, [0, 0]), Rect::new(910, 515, 100, 50));
    }

    #[test]
    fn reactor_frame_rect() {
        let f = frame(
            r#"<GuiFrame relativesize="0.5,0.45" minsize="700,350" maxsize="2688,1166" anchor="Center" relativeoffset="0.1,0" style="ItemUI" />"#,
        );
        assert_eq!(f.rect(1920, 1080, [0, 0]), Rect::new(672, 297, 960, 486));
    }

    #[test]
    fn float32_products() {
        // machine-interfaces.md §1: 400 × 0.58 = 232 in f32.
        assert_eq!(crate::rect::scale_i(400, 0.58), 232);
    }

    #[test]
    fn battery_and_its_container_window_separate_in_one_round() {
        let mut frames = [Rect::new(720, 416, 480, 248), Rect::new(768, 648, 384, 216)];
        let area = Rect::new(0, 61, 1920, 908);
        prevent_overlap(&mut frames, area, &[], &mut || [1.0, 0.0]);
        assert_eq!(frames[0], Rect::new(720, 406, 480, 248));
        assert_eq!(frames[1], Rect::new(768, 658, 384, 216));
    }

    #[test]
    fn screwdriver_on_the_nav_terminal_two_rounds() {
        let mut frames = [Rect::new(760, 741, 400, 180), Rect::new(720, 315, 480, 450)];
        let area = Rect::new(0, 61, 1920, 908);
        prevent_overlap(&mut frames, area, &[], &mut || [1.0, 0.0]);
        assert_eq!(frames[1], Rect::new(720, 295, 480, 450));
        assert_eq!(frames[0], Rect::new(760, 761, 400, 180));
    }

    #[test]
    fn clamping_only_into_the_area() {
        let area = Rect::new(0, 61, 1920, 908);
        assert_eq!(
            clamp_into(Rect::new(-20, 1000, 100, 100), area),
            Rect::new(0, 869, 100, 100)
        );
    }

    #[test]
    fn close_rule_conditions() {
        let frame = Rect::new(100, 100, 200, 200);
        let base = CloseInput {
            mouse: [50.0, 50.0],
            ..CloseInput::default()
        };
        assert!(!wants_close(frame, &base));
        assert!(wants_close(
            frame,
            &CloseInput {
                escape: true,
                mouse_on_ui: true,
                ..base
            }
        ));
        assert!(wants_close(
            frame,
            &CloseInput {
                primary_down: true,
                ..base
            }
        ));
        assert!(wants_close(
            frame,
            &CloseInput {
                secondary_clicked: true,
                ..base
            }
        ));
        assert!(!wants_close(
            frame,
            &CloseInput {
                primary_down: true,
                mouse_on_inventory: true,
                ..base
            }
        ));
        assert!(!wants_close(
            frame,
            &CloseInput {
                primary_down: true,
                mouse: [150.0, 150.0],
                ..base
            }
        ));
    }

    #[test]
    fn limit_string_cuts_with_dots() {
        let mut m = |s: &str| s.chars().count() as f32 * 10.0;
        assert_eq!(limit_string("abcdefghij", 200.0, &mut m), "abcdefghij");
        // "..." = 30; the 8th character (index 7) passes 100 → keep 5.
        assert_eq!(limit_string("abcdefghij", 100.0, &mut m), "abcde...");
        assert_eq!(limit_string("  ", 100.0, &mut m), "");
    }

    #[test]
    fn hud_props_parse() {
        let doc = abyssal_xml::Document::parse(
            r#"<Steering linkuitocomponent="Sonar" allowuioverlap="true" hudlayer="-1"/>"#,
        )
        .expect("xml");
        let p = HudProps::parse(&doc.root, None);
        assert!(p.allow_ui_overlap);
        assert_eq!(p.hud_layer, -1);
        assert_eq!(p.link_ui_to_component.as_deref(), Some("Sonar"));
        assert!(p.close_by_clicking_outside);
    }
}
