// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The objective list in the top-right corner.
//! Rules: docs/specs/objectives-hud.md §1–§5.
//!
//! The list is filled only through [`ObjectiveList`]'s operations (event
//! actions later; tests and debug tools now). `play --sub` adds nothing, so
//! the corner stays empty (§8).

use crate::color::Color;
use crate::draw::UiDrawList;
use crate::hud::character::paint;
use crate::hud::inventory::layout::smooth_step;
use crate::rect::Rect;
use crate::style::State;
use crate::ui::Ui;

use super::{Tip, draw_style};

/// Slide-in and fade-out time (s).
pub const SLIDE_TIME: f32 = 1.5;
/// Completion and failure flash (s).
pub const FLASH_TIME: f32 = 0.35;

/// The state icon of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// `ObjectiveIndicatorIncomplete`.
    Incomplete,
    /// `ObjectiveIndicatorCompleted`.
    Completed,
    /// `MissionFailedIcon`.
    Failed,
}

impl Mark {
    fn style(self) -> &'static str {
        match self {
            Self::Incomplete => "ObjectiveIndicatorIncomplete",
            Self::Completed => "ObjectiveIndicatorCompleted",
            Self::Failed => "MissionFailedIcon",
        }
    }
}

/// One objective ("segment", §1).
#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    /// Identifier.
    pub id: String,
    /// Text shown.
    pub text: String,
    /// Can be completed.
    pub can_complete: bool,
    /// Completed.
    pub completed: bool,
    /// Parent identifier (sub-objective).
    pub parent: Option<String>,
    /// State icon.
    pub mark: Mark,
    /// Seconds since added (slide-in).
    pub age: f32,
    /// Seconds since removal started (fade-out), if removing.
    pub removing: Option<f32>,
    /// Flash colour and time left.
    pub flash: Option<f32>,
    /// A message-box segment: its row reopens the box when clicked
    /// (§2.2, `MessageBoxAction` with `objectivetag`).
    pub message_box: bool,
}

/// One row of the event engine's objective list for [`ObjectiveList::sync`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SyncRow<'a> {
    /// Identifier.
    pub id: &'a str,
    /// Display text.
    pub text: &'a str,
    /// Parent identifier (empty: top level).
    pub parent: &'a str,
    /// Can be completed; nothing waits for one that cannot.
    pub can_complete: bool,
    /// Completed.
    pub completed: bool,
    /// Failed.
    pub failed: bool,
    /// Being removed.
    pub removing: bool,
}

/// The objective list (§1 manager state).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ObjectiveList {
    /// Active segments in list order.
    pub segments: Vec<Segment>,
    /// The text rects of the rows drawn last, by segment index.
    drawn: Vec<(usize, Rect)>,
}

impl ObjectiveList {
    /// Clears the list (round start, §2.3).
    pub fn reset(&mut self) {
        self.segments.clear();
    }

    /// Nothing is left to do: every objective is completed or cannot be.
    pub fn all_done(&self) -> bool {
        self.segments
            .iter()
            .all(|s| s.completed || !s.can_complete || s.removing.is_some())
    }

    /// `Add` (§2.1): a sub-objective goes after its parent and the
    /// parent's existing children; an unknown parent → top level at the
    /// end.
    pub fn add(&mut self, id: &str, text: &str, parent: Option<&str>, can_complete: bool) {
        let seg = Segment {
            id: id.to_owned(),
            text: text.to_owned(),
            can_complete,
            completed: false,
            parent: None,
            mark: Mark::Incomplete,
            age: 0.0,
            removing: None,
            flash: None,
            message_box: false,
        };
        let parent_at = parent.and_then(|p| self.segments.iter().position(|s| s.id == p));
        match parent_at {
            Some(i) => {
                let mut at = i + 1;
                while at < self.segments.len() && self.segments[at].parent.as_deref() == parent {
                    at += 1;
                }
                self.segments.insert(
                    at,
                    Segment {
                        parent: parent.map(str::to_owned),
                        ..seg
                    },
                );
            }
            None => self.segments.push(seg),
        }
    }

    /// `AddIfNotFound`.
    pub fn add_if_not_found(
        &mut self,
        id: &str,
        text: &str,
        parent: Option<&str>,
        can_complete: bool,
    ) {
        if !self.is_active(id) {
            self.add(id, text, parent, can_complete);
        }
    }

    /// Is a segment active (also while fading out)?
    pub fn is_active(&self, id: &str) -> bool {
        self.segments.iter().any(|s| s.id == id)
    }

    /// Complete (§4.1); false when refused.
    pub fn complete(&mut self, id: &str) -> bool {
        let Some(s) = self.segments.iter_mut().find(|s| s.id == id) else {
            return false;
        };
        if !s.can_complete || s.completed {
            return false;
        }
        s.completed = true;
        if s.mark != Mark::Completed {
            s.mark = Mark::Completed;
            s.flash = Some(FLASH_TIME);
        }
        true
    }

    /// Fail (§4.2): any active segment.
    pub fn fail(&mut self, id: &str) -> bool {
        let Some(s) = self.segments.iter_mut().find(|s| s.id == id) else {
            return false;
        };
        s.completed = true;
        if s.mark != Mark::Failed {
            s.mark = Mark::Failed;
            s.flash = Some(FLASH_TIME);
        }
        true
    }

    /// Remove (§4.3): fades out over 1.5 s, then leaves the list.
    pub fn remove(&mut self, id: &str) -> bool {
        match self
            .segments
            .iter_mut()
            .find(|s| s.id == id && s.removing.is_none())
        {
            Some(s) => {
                s.removing = Some(0.0);
                true
            }
            None => false,
        }
    }

    /// Marks the first active segment with `id` as a message-box segment
    /// (§2.2): its row becomes clickable.
    pub fn connect_message_box(&mut self, id: &str) {
        if let Some(s) = self
            .segments
            .iter_mut()
            .find(|s| s.id == id && s.removing.is_none())
        {
            s.message_box = true;
        }
    }

    /// The clickable row under `p` (§3.1: message-box segments whose
    /// button still works — not completed, failed or being removed): its
    /// identifier.
    pub fn clickable_at(&self, p: [f32; 2]) -> Option<&str> {
        self.drawn.iter().find_map(|&(i, r)| {
            let s = self.segments.get(i)?;
            (s.message_box && !s.completed && s.removing.is_none() && r.contains(p))
                .then_some(s.id.as_str())
        })
    }

    /// Follows the event engine's objective list (`event-actions.md`
    /// §11.2): rows it has that the list lacks are added (in its order, as
    /// sub-objectives where a parent is given), completed and failed states
    /// are marked (with their flash), rows it is fading out or no longer has
    /// are removed. Duplicate identifiers pair up in order.
    pub fn sync(&mut self, rows: &[SyncRow<'_>]) {
        let live = |s: &Segment| s.removing.is_none();
        for (k, r) in rows.iter().enumerate() {
            let nth = rows[..k].iter().filter(|x| x.id == r.id).count();
            let at = self
                .segments
                .iter()
                .enumerate()
                .filter(|(_, s)| s.id == r.id && live(s))
                .map(|(i, _)| i)
                .nth(nth);
            let i = match at {
                Some(i) => i,
                None if r.removing => continue,
                None => {
                    let parent = (!r.parent.is_empty()).then_some(r.parent);
                    self.add(r.id, r.text, parent, r.can_complete);
                    let Some(i) = self
                        .segments
                        .iter()
                        .enumerate()
                        .filter(|(_, s)| s.id == r.id && live(s))
                        .map(|(i, _)| i)
                        .nth(nth)
                    else {
                        continue;
                    };
                    i
                }
            };
            let s = &mut self.segments[i];
            if r.failed && s.mark != Mark::Failed {
                s.completed = true;
                s.mark = Mark::Failed;
                s.flash = Some(FLASH_TIME);
            } else if r.completed && !r.failed && s.mark == Mark::Incomplete {
                s.completed = true;
                s.mark = Mark::Completed;
                s.flash = Some(FLASH_TIME);
            }
            if r.removing {
                s.removing = Some(0.0);
            }
        }
        // Rows the engine no longer lists fade out.
        let mut seen: Vec<(&str, usize)> = Vec::new();
        for s in &mut self.segments {
            if !live(s) {
                continue;
            }
            let n = seen.iter().filter(|(id, _)| *id == s.id).count();
            let listed = rows.iter().filter(|r| r.id == s.id && !r.removing).count();
            if n >= listed {
                s.removing = Some(0.0);
            }
            seen.push((s.id.as_str(), 0));
        }
    }

    /// All segments completed (none, or each cannot be completed or is
    /// completed; §4.4).
    pub fn all_completed(&self) -> bool {
        self.segments.iter().all(|s| !s.can_complete || s.completed)
    }

    /// Advances the animations.
    pub fn update(&mut self, dt: f32) {
        for s in &mut self.segments {
            s.age += dt;
            if let Some(t) = &mut s.removing {
                *t += dt;
            }
            if let Some(t) = &mut s.flash {
                *t -= dt;
            }
            if s.flash.is_some_and(|t| t <= 0.0) {
                s.flash = None;
            }
        }
        self.segments
            .retain(|s| s.removing.is_none_or(|t| t < SLIDE_TIME));
    }

    /// Row rectangles (text, icon) at list x/y with spacing `s`; `heights`
    /// gives each segment's wrapped text height.
    pub fn rows(&self, area: Rect, s: i32, heights: &[i32]) -> Vec<(Rect, Rect)> {
        let mut y = area.y;
        let mut out = Vec::new();
        for (seg, &h) in self.segments.iter().zip(heights) {
            let indent = if seg.parent.is_some() { s } else { 0 };
            let h = h.max(s);
            let text = Rect::new(area.x + s + indent, y, area.w - s - indent, h);
            let icon = Rect::new(area.x + indent, y, s, s);
            out.push((text, icon));
            y += h + s;
        }
        out
    }

    /// Draws the list (§3).
    pub fn draw(
        &mut self,
        ui: &mut Ui,
        list: &mut UiDrawList,
        area: Rect,
        tip: &mut Option<Tip>,
        mouse: [f32; 2],
        tooltip: &str,
    ) {
        self.drawn.clear();
        if self.segments.is_empty() {
            return;
        }
        let line = paint::measure(ui, "Font", "T")[1];
        let s = super::layout::objective_spacing(line);
        let off_x = ui.screen().0 as i32 - area.x;
        let mut wrapped = Vec::new();
        let mut heights = Vec::new();
        for seg in &self.segments {
            let indent = if seg.parent.is_some() { 2 * s } else { s };
            let w = (area.w - indent) as f32;
            let t = paint::font(ui, "Font")
                .and_then(|f| ui.text_renderer().wrap(&f, &seg.text, w).ok())
                .unwrap_or_else(|| seg.text.clone());
            heights.push(paint::measure(ui, "Font", &t)[1] as i32);
            wrapped.push(t);
        }
        let text_color = ui
            .resources()
            .styles
            .style("GUITextBlock")
            .map_or(Color::WHITE, |st| st.text_color);
        let rows = self.rows(area, s, &heights);
        let mut drawn = Vec::new();
        for (index, ((seg, (text, icon)), t)) in
            self.segments.iter().zip(rows).zip(&wrapped).enumerate()
        {
            let slide = if let Some(r) = seg.removing {
                (off_x as f32 * smooth_step(r / SLIDE_TIME)) as i32
            } else {
                (off_x as f32 * (1.0 - smooth_step(seg.age / SLIDE_TIME))) as i32
            };
            let alpha = seg
                .removing
                .map_or(1.0, |r| 1.0 - (r / SLIDE_TIME).clamp(0.0, 1.0));
            let text = Rect::new(text.x + slide, text.y, text.w, text.h);
            let icon = Rect::new(icon.x + slide, icon.y, icon.w, icon.h);
            if let Some(left) = seg.flash {
                let slot = if seg.mark == Mark::Failed {
                    "Red"
                } else {
                    "Green"
                };
                let mut f = ui.resources().styles.color(slot).unwrap_or(Color::WHITE);
                f.a = (255.0 * (left / FLASH_TIME).clamp(0.0, 1.0) * 0.5) as u8;
                list.rect(
                    Rect::new(icon.x, text.y, text.right() - icon.x, text.h).to_f32(),
                    f.to_f32(),
                );
            }
            let mark_color = ui
                .resources()
                .styles
                .style(seg.mark.style())
                .map_or(Color::WHITE, |st| st.color);
            draw_style(
                ui,
                list,
                seg.mark.style(),
                State::None,
                icon,
                Some(mark_color.mul_alpha(alpha)),
            );
            paint::text(
                ui,
                list,
                "Font",
                t,
                [text.x as f32, text.y as f32],
                text_color.mul_alpha(alpha),
                1.0,
            );
            if text.contains(mouse) {
                *tip = Some(Tip(text, tooltip.to_owned()));
            }
            drawn.push((index, text));
        }
        self.drawn = drawn;
    }
}
