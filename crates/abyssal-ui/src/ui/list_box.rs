// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! List box selection modes, item dragging and moving a drag to another
//! list, plus double clicks.
//! Rules: `docs/specs/gui-layout.md` §6 (double click), §10.7, §10.7.1,
//! §10.7.2, §10.7.3.

use super::*;

/// How clicks select list items (`gui-layout.md` §10.7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SelectMode {
    /// A click replaces the selection.
    #[default]
    Single,
    /// Every click toggles the clicked item.
    Multiple,
    /// Plain click replaces, Ctrl+click toggles, Shift+click selects a range.
    RequireShift,
    /// Nothing can be selected.
    None,
}

/// How list items can be dragged (`gui-layout.md` §10.7.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DragMode {
    /// No dragging.
    #[default]
    NoDragging,
    /// Along the list axis, clipped to the list.
    WithinBox,
    /// Freely; reorders while dragging.
    OutsideBox,
    /// Freely; does not reorder.
    OutsideBoxWithoutRepositioning,
}

/// A list's drag settings and state.
#[derive(Debug, Clone, Default)]
pub(super) struct ListDrag {
    pub(super) mode: DragMode,
    pub(super) select_mode: SelectMode,
    /// The dragged item.
    pub(super) item: Option<NodeId>,
    /// Mouse position minus the item's top-left at the start.
    pub(super) grab: [i32; 2],
    /// The item's cross-axis offset before the drag.
    pub(super) home_x: i32,
    /// Draw only an outline at the slot; the item is drawn on top of
    /// everything ("hide dragged element").
    pub(super) hide: bool,
    /// Sound when a drag starts.
    pub(super) start_sound: Option<UiSound>,
    /// Sound when a drag ends (played only if set).
    pub(super) stop_sound: Option<UiSound>,
    /// GUI time the start sound last played.
    pub(super) last_start_sound: f64,
    /// `Select` on click selection ("play sound on select").
    pub(super) select_sound: bool,
    /// The dragged item's slot, from the last layout.
    pub(super) slot: Option<Rect>,
}

impl ListDrag {
    /// The dragged item if it is drawn outside the item loop.
    pub(super) fn floating(&self) -> Option<NodeId> {
        match self.mode {
            DragMode::OutsideBox | DragMode::OutsideBoxWithoutRepositioning => self.item,
            _ => None,
        }
    }
}

/// Seconds within which a second click is a double click.
const DOUBLE_CLICK_TIME: f64 = 0.4;

impl Ui {
    /// Decides whether this update's primary release is a double click
    /// (`gui-layout.md` §6).
    pub(super) fn double_click(&mut self) -> bool {
        let [px, py] = self.mouse.press_pos;
        let [mx, my] = self.mouse.pos;
        let d = ((px - mx).powi(2) + (py - my).powi(2)).sqrt();
        let limit = (15.0 * self.screen.1 as f32 / 1080.0).max(10.0);
        let within = self
            .mouse
            .last_click
            .is_some_and(|t| self.time - t < DOUBLE_CLICK_TIME);
        if within && d < limit {
            // A third click does not count again.
            self.mouse.last_click = None;
            return true;
        }
        if d < limit {
            self.mouse.last_click = Some(self.time);
        }
        false
    }

    fn list(&self, id: NodeId) -> Option<&ListBox> {
        match self.node(id).map(|n| &n.kind) {
            Some(Kind::List(l)) => Some(l),
            _ => None,
        }
    }

    fn list_mut(&mut self, id: NodeId) -> Option<&mut ListBox> {
        match self.node_mut(id).map(|n| &mut n.kind) {
            Some(Kind::List(l)) => Some(l),
            _ => None,
        }
    }

    /// Sets how clicks select items.
    pub fn set_list_select_mode(&mut self, id: NodeId, mode: SelectMode) {
        if let Some(l) = self.list_mut(id) {
            l.drag.select_mode = mode;
        }
    }

    /// Sets the drag mode, the hide flag and the drag sounds.
    pub fn set_list_drag(
        &mut self,
        id: NodeId,
        mode: DragMode,
        hide_dragged: bool,
        start_sound: Option<UiSound>,
        stop_sound: Option<UiSound>,
    ) {
        if let Some(l) = self.list_mut(id) {
            l.drag.mode = mode;
            l.drag.hide = hide_dragged;
            l.drag.start_sound = start_sound;
            l.drag.stop_sound = stop_sound;
            if mode == DragMode::NoDragging {
                l.drag.item = None;
            }
        }
    }

    /// Plays `Select` when an item is selected by a click.
    pub fn set_list_select_sound(&mut self, id: NodeId, on: bool) {
        if let Some(l) = self.list_mut(id) {
            l.drag.select_sound = on;
        }
    }

    /// The list's items (children of its content), in order.
    pub fn list_items(&self, id: NodeId) -> Vec<NodeId> {
        self.children(self.list_content(id))
    }

    /// Selected items in selection order.
    pub fn list_selection(&self, id: NodeId) -> Vec<NodeId> {
        self.list(id)
            .map(|l| l.selection.clone())
            .unwrap_or_default()
    }

    /// Replaces the selection with the given items of this list (bulk
    /// selection, `gui-layout.md` §10.7.1): no sound, no event.
    pub fn set_list_selection(&mut self, id: NodeId, items: &[NodeId]) {
        let own = self.list_items(id);
        if let Some(l) = self.list_mut(id) {
            if l.drag.select_mode == SelectMode::None {
                return;
            }
            l.selection = items.iter().copied().filter(|i| own.contains(i)).collect();
        }
    }

    /// The dragged item, if a drag is in progress.
    pub fn list_dragged(&self, id: NodeId) -> Option<NodeId> {
        self.list(id).and_then(|l| l.drag.item)
    }

    /// Moves an item to the end of another list's content (detaching it
    /// from its list, `gui-layout.md` §10.7.3).
    pub fn move_list_item(&mut self, item: NodeId, to: NodeId) {
        let target = self.list_content(to);
        let Some(old) = self.node(item).and_then(|n| n.t.parent) else {
            return;
        };
        if let Some(p) = self.node_mut(old) {
            p.t.children.retain(|c| *c != item);
        }
        let from = self.node(old).and_then(|n| n.t.parent);
        if let Some(from) = from
            && let Some(l) = self.list_mut(from)
        {
            l.selection.retain(|s| *s != item);
            if l.drag.item == Some(item) {
                l.drag.item = None;
            }
        }
        if let Some(p) = self.node_mut(target) {
            p.t.children.push(item);
        }
        if let Some(n) = self.node_mut(item) {
            n.t.parent = Some(target);
            n.t.offsets.absolute[0] = 0;
        }
        self.recompute();
    }

    /// Moves list `from`'s drag (with its whole selection, in child order)
    /// to the end of list `to`, which continues the drag
    /// (`gui-layout.md` §10.7.2, "Moving a drag to another list").
    pub fn hand_over_list_drag(&mut self, from: NodeId, to: NodeId) {
        let Some(dragged) = self.list_dragged(from) else {
            return;
        };
        let order = self.list_items(from);
        let mut moved = self.list_selection(from);
        if !moved.contains(&dragged) {
            moved.push(dragged);
        }
        moved.sort_by_key(|i| order.iter().position(|o| o == i));
        let screen = self.rect(dragged);
        let old_count = self.list_items(to).len();
        let (grab, mode_from) = self.list(from).map_or(([0, 0], DragMode::NoDragging), |l| {
            (l.drag.grab, l.drag.mode)
        });
        if let Some(l) = self.list_mut(from) {
            l.drag.item = None;
            l.selection.clear();
        }
        for item in &moved {
            self.move_list_item(*item, to);
        }
        let new_count = self.list_items(to).len();
        if let Some(l) = self.list_mut(to) {
            l.selection = moved.clone();
            l.drag.item = Some(dragged);
            l.drag.grab = grab;
            l.drag.home_x = 0;
            if l.drag.mode == DragMode::NoDragging {
                l.drag.mode = mode_from;
            }
        }
        // Keep the dragged item where it is on screen.
        let content = self.rect(self.list_content(to));
        if let Some(n) = self.node_mut(dragged) {
            n.t.offsets.absolute = [screen.x - content.x, screen.y - content.y];
        }
        // Keep the view steady.
        if new_count > 0 {
            let bar = self.list(to).map(|l| l.scrollbar);
            if let Some(bar) = bar {
                let v = self.scroll_value(bar) * old_count as f32 / new_count as f32;
                self.set_scroll_value(bar, v);
            }
        }
        self.recompute();
    }

    /// Draws the outline at a hidden dragged item's slot.
    pub(super) fn draw_drag_slot(&self, owner: NodeId, list: &mut UiDrawList) {
        if let Some(rect) = self.list(owner).and_then(|l| l.drag.slot) {
            paint::outline(list, rect, Color::WHITE.mul_alpha(0.5), 2);
        }
    }

    pub(super) fn update_list_box(&mut self, id: NodeId) {
        let Some(l) = self.list(id) else { return };
        let (content, scrollbar, selectable, unclamped) =
            (l.content, l.scrollbar, l.selectable, l.unclamped);
        let drag = l.drag.clone();
        let list_enabled = self.node(id).is_some_and(|n| n.enabled && n.focusable);
        // Mouse wheel: 120 per notch, scaled by the visible fraction.
        if self.mouse.wheel != 0.0 && self.mouse_is_on(id) && unclamped < 1.0 {
            let value = self.scroll_value(scrollbar) - self.mouse.wheel * 120.0 / 500.0 * unclamped;
            self.set_scroll_value(scrollbar, value);
            self.layout_list(id);
        }
        let items = self.children(content);

        if let Some(dragged) = drag.item {
            if self.mouse.held {
                if matches!(drag.mode, DragMode::WithinBox | DragMode::OutsideBox) {
                    self.drag_reorder(id, dragged, &items);
                }
                self.layout_list(id);
                return;
            }
            // Released (wherever the mouse is).
            if let Some(l) = self.list_mut(id) {
                l.drag.item = None;
            }
            if drag.mode == DragMode::OutsideBoxWithoutRepositioning {
                self.layout_list(id);
                return;
            }
            self.events.push(UiEvent::Reordered(id));
            if let Some(sound) = drag.stop_sound {
                self.sounds.push(sound);
            }
            if let Some(n) = self.node_mut(dragged) {
                n.t.offsets.absolute[0] = drag.home_x;
            }
            self.layout_list(id);
            if self.list_selection(id).contains(&dragged) {
                // Not a click (§10.7.2 "Release").
                return;
            }
        }

        let mut selection = self.list_selection(id);
        let mut changed = false;
        let mods = self.mods;
        for (index, item) in items.iter().copied().enumerate() {
            let Some(n) = self.node(item) else { continue };
            let hovered = list_enabled && n.focusable && n.visible && self.mouse_is_on(item);
            let item_enabled = n.enabled;
            if hovered
                && drag.mode != DragMode::NoDragging
                && !(drag.select_mode == SelectMode::RequireShift && (mods.ctrl || mods.shift))
                && self.mouse.down
                && self.mouse_on == Some(item)
            {
                // Drag start: no threshold (§10.7.2 "Start").
                let r = self.rect(item);
                let multi = drag.select_mode != SelectMode::Single;
                if multi && !selection.contains(&item) {
                    selection = vec![item];
                    changed = true;
                }
                let content_x = self.rect(content).x;
                let grab = [
                    self.mouse.pos[0] as i32 - r.x,
                    self.mouse.pos[1] as i32 - r.y,
                ];
                if let Some(l) = self.list_mut(id) {
                    l.drag.item = Some(item);
                    l.drag.grab = grab;
                    l.drag.home_x = r.x - content_x;
                }
                let now = self.time;
                if let Some(sound) = drag.start_sound
                    && now - drag.last_start_sound > 0.2
                {
                    self.sounds.push(sound);
                    if let Some(l) = self.list_mut(id) {
                        l.drag.last_start_sound = now;
                    }
                }
            }
            if hovered && self.mouse.clicked && selectable && item_enabled {
                changed |= self.click_select(id, &items, item, &mut selection);
                self.events.push(UiEvent::Chosen(id, index));
                if drag.select_sound {
                    self.sounds.push(UiSound::Select);
                }
            }
            let state = if hovered {
                if self.mouse.held {
                    State::Pressed
                } else {
                    State::Hover
                }
            } else if selection.contains(&item) {
                State::Selected
            } else {
                State::None
            };
            self.set_state(item, state);
        }
        if let Some(l) = self.list_mut(id) {
            l.selection = selection;
        }
        if changed {
            self.events.push(UiEvent::SelectionChanged(id));
        }
    }

    /// Applies a click on `item` to the selection by mode; true if changed.
    fn click_select(
        &self,
        id: NodeId,
        items: &[NodeId],
        item: NodeId,
        selection: &mut Vec<NodeId>,
    ) -> bool {
        let mode = self
            .list(id)
            .map_or(SelectMode::Single, |l| l.drag.select_mode);
        let before = selection.clone();
        match mode {
            SelectMode::None => {}
            SelectMode::Single => *selection = vec![item],
            SelectMode::Multiple => toggle(selection, item),
            SelectMode::RequireShift if self.mods.ctrl => toggle(selection, item),
            SelectMode::RequireShift if self.mods.shift => {
                let anchor = selection.first().copied().unwrap_or(item);
                let a = items.iter().position(|i| *i == anchor);
                let b = items.iter().position(|i| *i == item);
                let mut range = vec![anchor];
                if let (Some(a), Some(b)) = (a, b) {
                    let between: Vec<NodeId> = if a < b {
                        items[a + 1..b].to_vec()
                    } else {
                        items[b + 1..a].iter().rev().copied().collect()
                    };
                    range.extend(between.into_iter().filter(|i| self.is_visible(*i)));
                }
                if item != anchor {
                    range.push(item);
                }
                *selection = range;
            }
            SelectMode::RequireShift => *selection = vec![item],
        }
        *selection != before
    }

    /// The insertion-index walk and the move of the dragged item or group
    /// (`gui-layout.md` §10.7.2 steps 3–5).
    fn drag_reorder(&mut self, id: NodeId, dragged: NodeId, items: &[NodeId]) {
        let Some(slot) = self.list(id).and_then(|l| l.drag.slot) else {
            return;
        };
        let Some(i) = items.iter().position(|x| *x == dragged) else {
            return;
        };
        let len = slot.h.max(1);
        let m = self.mouse.pos[1] as i32;
        let count = items.len();
        let (mut n, mut p) = (i, slot.y);
        while m > p + len && n + 1 < count {
            n += 1;
            p += len;
        }
        while m < p && n > 0 {
            n -= 1;
            p -= len;
        }
        let mut selection = self.list_selection(id);
        if selection.len() > 1 && n != i {
            selection.sort_by_key(|s| items.iter().position(|x| x == s));
            if let Some(l) = self.list_mut(id) {
                l.selection = selection.clone();
            }
            let d = selection.iter().position(|s| *s == dragged).unwrap_or(0);
            let k = selection.len();
            n = n.max(d).min((count + d).saturating_sub(k));
        }
        if n == i {
            return;
        }
        let mut order: Vec<NodeId> = items.to_vec();
        if selection.len() > 1 && selection.contains(&dragged) {
            let d = selection.iter().position(|s| *s == dragged).unwrap_or(0);
            order.retain(|x| !selection.contains(x));
            let start = (n - d).min(order.len());
            for (j, e) in selection.iter().enumerate() {
                order.insert(start + j, *e);
            }
        } else {
            order.remove(i);
            order.insert(n.min(order.len()), dragged);
        }
        let content = self.list_content(id);
        self.set_children_order(content, order);
    }
}

fn toggle(selection: &mut Vec<NodeId>, item: NodeId) {
    if let Some(pos) = selection.iter().position(|s| *s == item) {
        selection.remove(pos);
    } else {
        selection.push(item);
    }
}
