// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The mouse cursor: which state the GUI shows and drawing its sprite.
//! Rules: `docs/specs/gui-layout.md` §6 ("Cursor"), `docs/specs/ui-style.md`
//! §1.2.

use super::*;
use crate::style::CursorKind;

impl Ui {
    /// A component type's hover cursor (§6).
    fn hover_cursor(&self, id: NodeId) -> CursorKind {
        match self.node(id).map(|n| &n.kind) {
            Some(Kind::Button { .. } | Kind::TickBox { .. } | Kind::List(_) | Kind::Drop(_)) => {
                CursorKind::Hand
            }
            Some(Kind::TextBox(_) | Kind::Caret(_)) => CursorKind::IBeam,
            Some(Kind::Scroll(_)) => CursorKind::Hand,
            _ => CursorKind::Default,
        }
    }

    fn is_interaction_parent(&self, id: NodeId) -> bool {
        self.node(id).is_some_and(|n| {
            n.enabled
                && matches!(
                    n.kind,
                    Kind::Button { .. } | Kind::TextBox(_) | Kind::List(_) | Kind::Scroll(_)
                )
        })
    }

    /// The cursor state for the current mouse-on component (§6 steps 1–6).
    pub fn cursor_kind(&self) -> CursorKind {
        // A dragged scroll bar keeps its bar's hover cursor.
        let scroll_dragged = self.nodes.iter().flatten().any(|n| match &n.kind {
            Kind::Scroll(s) => s.dragging,
            _ => false,
        });
        if scroll_dragged {
            return CursorKind::Hand;
        }
        let Some(c) = self.mouse_on else {
            return CursorKind::Default;
        };
        let contains = |id: NodeId| {
            let r = self.hit_rect(id);
            let r = if r.w <= 0 || r.h <= 0 {
                self.rect(id)
            } else {
                r
            };
            r.contains(self.mouse.pos)
        };
        // Interaction parent: the first enabled button, text box, list box
        // or scroll bar among the ancestors that contain the mouse.
        let mut p = None;
        let mut cur = self.node_parent(c);
        while let Some(id) = cur {
            if !contains(id) {
                break;
            }
            if self.is_interaction_parent(id) {
                p = Some(id);
                break;
            }
            cur = self.node_parent(id);
        }
        let kind_of = |id: NodeId| self.node(id).map(|n| &n.kind);
        let is_list = |id: NodeId| matches!(kind_of(id), Some(Kind::List(_)));
        let is_button = |id: NodeId| matches!(kind_of(id), Some(Kind::Button { .. }));
        let c_enabled = self.node(c).is_some_and(|n| n.enabled);
        if c_enabled {
            if is_list(c) && p.is_none() {
                return CursorKind::Default;
            }
            let c_clickable =
                matches!(kind_of(c), Some(Kind::Button { .. } | Kind::TickBox { .. }));
            if p.is_none_or(|p| !is_button(p) && !is_list(p)) || c_clickable {
                let hovered = self
                    .node(c)
                    .is_some_and(|n| matches!(n.state, State::Hover | State::HoverSelected));
                let tick_box = matches!(kind_of(c), Some(Kind::TickBox { .. }));
                if !tick_box || hovered {
                    let cursor = self.hover_cursor(c);
                    if cursor != CursorKind::Default || p.is_none() {
                        return cursor;
                    }
                }
            }
        }
        if let Some(p) = p {
            if let Some(Kind::List(l)) = kind_of(p)
                && self.node_parent(c) == Some(l.content)
            {
                if l.drag.item.is_some() {
                    return CursorKind::Dragging;
                }
                if l.drag.mode != DragMode::NoDragging {
                    return CursorKind::Move;
                }
                let hovered = self
                    .node(c)
                    .is_some_and(|n| matches!(n.state, State::Hover | State::HoverSelected));
                return if hovered {
                    CursorKind::Hand
                } else {
                    CursorKind::Default
                };
            }
            if self.node(p).is_some_and(|n| n.focusable) {
                return self.hover_cursor(p);
            }
        }
        CursorKind::Default
    }

    /// Draws the cursor sprite at the mouse, scaled by GUI scale / 1.5
    /// around its origin (§6). Nothing while the mouse is outside the
    /// window.
    /// Draws the cursor sprite of `kind` (missing state → `Default`) at
    /// `pos`, at GUI scale / 1.5, for screens that choose the cursor
    /// themselves (the game HUD, `character-hud.md` §14).
    pub fn draw_cursor_at(&mut self, list: &mut UiDrawList, pos: [f32; 2], kind: CursorKind) {
        let styles = Arc::clone(&self.res.styles);
        let Some(cursor) = styles
            .cursor(kind)
            .or_else(|| styles.cursor(CursorKind::Default))
        else {
            return;
        };
        let language = self.res.language.clone();
        let Some(r) = paint::resolve(&cursor.sprite, &language, &mut self.textures) else {
            return;
        };
        let scale = self.scale.scale / 1.5;
        let w = r.source.w as f32 * r.size[0] * scale;
        let h = r.source.h as f32 * r.size[1] * scale;
        list.quad(
            crate::draw::TextureKey::File(Arc::clone(&r.texture)),
            [
                pos[0] - cursor.origin[0] * w,
                pos[1] - cursor.origin[1] * h,
                w,
                h,
            ],
            Some(r.source.to_f32()),
            Color::WHITE.to_f32(),
        );
    }

    pub(super) fn draw_cursor(&mut self, list: &mut UiDrawList) {
        if !self.mouse.inside {
            return;
        }
        let kind = self.cursor_kind();
        let styles = Arc::clone(&self.res.styles);
        let Some(cursor) = styles
            .cursor(kind)
            .or_else(|| styles.cursor(CursorKind::Default))
        else {
            return;
        };
        let language = self.res.language.clone();
        let Some(r) = paint::resolve(&cursor.sprite, &language, &mut self.textures) else {
            return;
        };
        let scale = self.scale.scale / 1.5;
        let w = r.source.w as f32 * r.size[0] * scale;
        let h = r.source.h as f32 * r.size[1] * scale;
        let [mx, my] = self.mouse.pos;
        let x = mx - cursor.origin[0] * w;
        let y = my - cursor.origin[1] * h;
        list.quad(
            crate::draw::TextureKey::File(Arc::clone(&r.texture)),
            [x, y, w, h],
            Some(r.source.to_f32()),
            Color::WHITE.to_f32(),
        );
    }
}
