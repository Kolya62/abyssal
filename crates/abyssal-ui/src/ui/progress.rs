// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Progress bars: a frame and a fill from the left over the padded inner
//! area. Rules: `docs/specs/gui-layout.md` §10.11 (horizontal bars; the fill
//! sprite's slice borders are not subtracted yet, vanilla's fill sprite has
//! none).

use super::*;

impl Ui {
    /// A horizontal progress bar (style default `GUIProgressBar`): the
    /// frame from the style's `GUIFrame` child, the fill from its `Slider`
    /// child. Returns the bar; set the value with [`Ui::set_progress`].
    pub fn progress_bar(
        &mut self,
        parent: Option<NodeId>,
        layout: Layout,
        style: StyleRef<'_>,
    ) -> NodeId {
        let style = self.style_for(style, "GUIProgressBar");
        let id = self.add(parent, layout, Kind::Frame);
        let frame_style = self.child_style(style.as_ref(), "GUIFrame");
        self.apply_style(id, frame_style);
        let fill = self.add(Some(id), Layout::abs(0, 0), Kind::Frame);
        let fill_style = self.child_style(style.as_ref(), "Slider");
        self.apply_style(fill, fill_style);
        let padding = style.as_ref().map_or([0.0; 4], |s| s.padding);
        if let Some(n) = self.node_mut(id) {
            n.focusable = false;
        }
        if let Some(n) = self.node_mut(fill) {
            n.focusable = false;
            n.t.anchor = Anchor::TopLeft;
            n.t.pivot = Anchor::TopLeft;
            n.t.offsets.absolute = [padding[0] as i32, padding[1] as i32];
        }
        self.set_progress(id, 0.0, None);
        id
    }

    /// Sets a progress bar's value (0–1) and, if given, its fill colour.
    pub fn set_progress(&mut self, id: NodeId, value: f32, color: Option<Color>) {
        let Some(fill) = self.children(id).first().copied() else {
            return;
        };
        let rect = self.rect(id);
        let padding = self.node(fill).map_or([0, 0], |n| n.t.offsets.absolute);
        let inner_w = (rect.w - 2 * padding[0]).max(0);
        let inner_h = (rect.h - 2 * padding[1]).max(0);
        // round(length × value), at least 1 px.
        let w = ((inner_w as f32 * value.clamp(0.0, 1.0)).round() as i32).max(1);
        self.set_abs_size(fill, [w.min(inner_w.max(1)), inner_h]);
        if let Some(c) = color {
            self.set_color(fill, c);
        }
    }

    /// The track frame of a scroll bar or slider.
    pub fn scroll_track(&self, id: NodeId) -> Option<NodeId> {
        match self.node(id).map(|n| &n.kind) {
            Some(Kind::Scroll(s)) => Some(s.track),
            _ => None,
        }
    }
}
