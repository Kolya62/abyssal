// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The mode for wires: the list of wires at the left, laying one from pin
//! to pin, and moving the points it goes through.
//! Rules: `docs/specs/sub-editor/03-properties.md` §8, `docs/specs/wiring.md` §9.

use std::sync::Arc;

use abyssal_editor::document::{EntityType, Handle};
use abyssal_editor::session::Session;
use abyssal_editor::shapes::Sort;
use abyssal_editor::tool::Input;
use abyssal_editor::wiring::{On, node};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::{
    Alignment, Layout, MenuOption, NodeId, StyleRef, TextureKey, Ui, UiDrawList, UiEvent,
};

use super::Editor;
use super::overlay::Paint;

/// A wire on its way.
#[derive(Debug, Clone)]
struct Laying {
    /// The item and the pin it comes from.
    from: (Handle, usize),
    nodes: Vec<[f32; 2]>,
}

/// The state of the mode.
#[derive(Debug)]
pub struct Wiring {
    frame: NodeId,
    /// The entries of the list and the wires they stand for.
    entries: Vec<(NodeId, usize)>,
    /// The wire that is chosen.
    chosen: Option<usize>,
    laying: Option<Laying>,
    /// The pins of an item are offered in a menu: the menu and the item.
    pins: Option<(NodeId, Handle)>,
    /// The wire whose points can be moved.
    selected: Option<Handle>,
    /// The point that the mouse holds, and where all points of the wire are meanwhile.
    held: Option<(usize, Vec<[f32; 2]>)>,
    hovered: Option<On>,
}

impl Wiring {
    fn new(ui: &mut Ui, session: &Session, names: &dyn Fn(usize) -> String, top: i32) -> Self {
        let s = ui.scale().scale;
        let canvas = ui.canvas();
        let size = [
            ((ui.screen().0 as f32 * 0.05) as i32).max(120),
            ((ui.screen().1 as f32 * 0.35) as i32).max(300),
        ];
        let at = Layout::abs(size[0], size[1]).offset((10.0 * s) as i32, top);
        let frame = ui.frame(Some(canvas), at, StyleRef::Named("GUIFrame"));
        let at = Layout::rel(0.9, 0.93).anchor(abyssal_ui::Anchor::Center);
        let list = ui.list_box(Some(frame), at, StyleRef::Default);
        ui.recompute();
        let content = ui.list_content(list);
        let width = ui.rect(content).w;
        let entries = { session.wires().into_iter() }
            .map(|wire| {
                let at = Layout::abs(width, width / 2);
                let id = ui.button(
                    Some(content),
                    at,
                    "",
                    Alignment::CENTER,
                    StyleRef::Named("ListBoxElement"),
                );
                ui.set_tooltip(id, Some(names(wire)));
                let picture = ui.custom(
                    Some(id),
                    Layout::rel(0.9, 0.9).anchor(abyssal_ui::Anchor::Center),
                );
                (picture, wire)
            })
            .collect();
        Self {
            frame,
            entries,
            chosen: None,
            laying: None,
            pins: None,
            selected: None,
            held: None,
            hovered: None,
        }
    }

    /// Lets go of the wire that is being laid; whether there was one.
    pub fn drop_wire(&mut self) -> bool {
        self.laying.take().is_some() || self.chosen.take().is_some()
    }

    /// Draws the picture of a wire in the list.
    pub fn draw_part(
        &self,
        ui: &mut Ui,
        session: &Session,
        id: NodeId,
        list: &mut UiDrawList,
    ) -> bool {
        let Some((_, wire)) = self.entries.iter().find(|(n, _)| *n == id) else {
            return false;
        };
        let r = ui.rect(id).to_f32();
        if self.chosen == Some(*wire) {
            list.rect(r, [0.6, 0.8, 0.7, 0.35]);
        }
        let prefab = &session.prefabs().items[*wire];
        if let Some(sprite) = &prefab.sprite
            && let Some(texture) = &sprite.texture
            && sprite.source[2] > 0.0
            && sprite.source[3] > 0.0
        {
            let [_, _, w, h] = sprite.source;
            let scale = (r[2] / w).min(r[3] / h);
            let at = [
                r[0] + (r[2] - w * scale) / 2.0,
                r[1] + (r[3] - h * scale) / 2.0,
            ];
            let color = prefab.sprite_color.map(|c| f32::from(c) / 255.0);
            let texture = TextureKey::File(Arc::clone(texture));
            list.quad(
                texture,
                [at[0], at[1], w * scale, h * scale],
                Some(sprite.source),
                color,
            );
        }
        true
    }

    fn color(&self, session: &Session) -> [f32; 4] {
        let wire = self.chosen.and_then(|w| session.prefabs().items.get(w));
        wire.map_or([1.0; 4], |p| p.sprite_color.map(|c| f32::from(c) / 255.0))
    }

    /// The end of a wire that is being laid follows the mouse; Shift: straight up or across.
    fn next(from: [f32; 2], input: &Input) -> [f32; 2] {
        let to = node(input.at, false);
        if !input.shift {
            return to;
        }
        if (to[0] - from[0]).abs() > (to[1] - from[1]).abs() {
            [to[0], from[1]]
        } else {
            [from[0], to[1]]
        }
    }

    /// Draws the wire on its way, and the points of the selected one.
    pub fn draw(&self, paint: &mut Paint<'_>, session: &Session, input: &Input) {
        let light = [1.0, 0.9, 0.4, 1.0];
        if let Some(On::Node(wire, _) | On::Line(wire, _)) = self.hovered {
            for ends in session.wire_nodes(wire).windows(2) {
                paint.line(ends[0], ends[1], light, 2.0);
            }
        }
        if let Some(wire) = self.selected {
            let nodes = match &self.held {
                Some((_, nodes)) => nodes.clone(),
                None => session.wire_nodes(wire),
            };
            for ends in nodes.windows(2) {
                paint.line(ends[0], ends[1], [0.4, 1.0, 0.6, 1.0], 2.0);
            }
            for p in nodes {
                let [x, y] = paint.at(p);
                paint.list.rect([x - 4.0, y - 4.0, 8.0, 8.0], [1.0; 4]);
            }
        }
        if let Some(laying) = &self.laying {
            let color = self.color(session);
            for ends in laying.nodes.windows(2) {
                paint.line(ends[0], ends[1], color, 3.0);
            }
            if let Some(last) = laying.nodes.last() {
                paint.line(*last, Self::next(*last, input), color, 3.0);
            }
        }
    }
}

impl Editor {
    /// Begins or ends the mode (`01-screen.md` §9).
    pub(super) fn set_wiring(&mut self, on: bool) {
        self.tool.place(None);
        self.screen.menu.set_chosen(None);
        self.session.selection.clear();
        if let Some(old) = self.wiring.take() {
            self.ui.remove(old.frame);
        }
        if on {
            let prefabs = Arc::clone(self.session.prefabs());
            let texts = &self.texts;
            let names =
                |i: usize| super::entries::item_name(&prefabs.items[i], &|k| texts.game_opt(k));
            let top = self.screen.below_counts(&self.ui);
            self.wiring = Some(Wiring::new(&mut self.ui, &self.session, &names, top));
            self.session.shown.wires = true;
        }
    }

    /// The events of the list and of the menus with pins.
    pub(super) fn wiring_events(&mut self, events: &[UiEvent]) {
        let Some(wiring) = &mut self.wiring else {
            return;
        };
        let mut pin = None;
        for event in events {
            match event {
                UiEvent::Clicked(id) => {
                    let parent = |n: NodeId| self.ui.node_parent(n);
                    let chosen = wiring.entries.iter().find(|(n, _)| parent(*n) == Some(*id));
                    if let Some((_, wire)) = chosen {
                        // The one that is chosen already is put away.
                        wiring.chosen = Some(*wire).filter(|w| wiring.chosen != Some(*w));
                        wiring.laying = None;
                    }
                }
                UiEvent::MenuChosen(id, i) => {
                    if let Some((_, item)) = wiring.pins.filter(|(m, _)| m == id) {
                        pin = Some((item, *i));
                    }
                }
                _ => {}
            }
        }
        let Some((item, pin)) = pin else { return };
        wiring.pins = None;
        let Some(wire) = wiring.chosen else { return };
        let Some(at) = self
            .session
            .shapes()
            .get(item)
            .map(|s| node(s.position(), true))
        else {
            return;
        };
        match wiring.laying.take() {
            None => {
                wiring.laying = Some(Laying {
                    from: (item, pin),
                    nodes: vec![at],
                });
            }
            Some(mut laying) => {
                laying.nodes.push(at);
                let ends = [laying.from, (item, pin)];
                if self.session.connect(wire, ends, &laying.nodes).is_none() {
                    tracing::warn!("no more wires fit there");
                }
            }
        }
    }

    /// Offers the pins of an item that have room for a wire.
    fn offer_pins(&mut self, item: Handle) {
        let pins = self.session.pins(item);
        if pins.is_empty() {
            return;
        }
        let t = &self.texts;
        let options = { pins.iter() }
            .map(|p| {
                let label = p.label.as_ref().and_then(|l| t.game_opt(l));
                let label = label.or_else(|| t.game_opt(&format!("connection.{}", p.name)));
                let label = label.unwrap_or_else(|| p.name.replace('_', " "));
                let sign = if p.output { "→" } else { "←" };
                let mut option =
                    MenuOption::new(format!("{sign} {label}  {}/{}", p.wires[0], p.wires[1]));
                option.enabled = p.wires[0] < p.wires[1];
                option
            })
            .collect();
        let name = self.session.name(item);
        let menu = self.ui.open_context_menu(&name, options);
        if let Some(wiring) = &mut self.wiring {
            wiring.pins = Some((menu, item));
        }
    }

    /// One frame of the mouse in this mode.
    pub(super) fn lay_wires(&mut self, input: &Input) {
        let numbers = "1234567890";
        if !input.typing && !input.ctrl {
            let hit = numbers
                .chars()
                .position(|c| self.controls.letter(&c.to_string()));
            if let (Some(i), Some(wiring)) = (hit, &mut self.wiring) {
                wiring.chosen = wiring.entries.get(i).map(|(_, w)| *w);
                wiring.laying = None;
            }
        }
        let Some(wiring) = &mut self.wiring else {
            return;
        };
        wiring.hovered = None;
        if input.on_gui || self.ui.context_menu_open() {
            return;
        }
        if input.secondary && (wiring.laying.take().is_some() || wiring.chosen.take().is_some()) {
            return;
        }
        // A wire in the hand: items offer their pins, elsewhere it gets a point.
        if wiring.chosen.is_some() {
            if !input.clicked {
                return;
            }
            let under = self.session.under(input.at);
            let item = under.into_iter().find(|h| {
                let shape = self.session.shapes().get(*h);
                shape.is_some_and(|s| s.sort == Sort::Item) && !self.session.pins(*h).is_empty()
            });
            let begun = wiring.laying.as_ref().map(|l| l.from.0);
            if let Some(item) = item.filter(|i| begun != Some(*i)) {
                return self.offer_pins(item);
            }
            if let Some(laying) = &mut wiring.laying
                && let Some(last) = laying.nodes.last().copied()
            {
                laying.nodes.push(Wiring::next(last, input));
            }
            return;
        }
        // Nothing in the hand: points of wires are moved.
        if let (Some(wire), Some((i, mut nodes))) = (wiring.selected, wiring.held.take()) {
            if let Some(p) = nodes.get_mut(i) {
                *p = node(input.at, input.shift);
            }
            if input.held {
                wiring.held = Some((i, nodes));
            } else if nodes != self.session.wire_nodes(wire) {
                self.session.set_wire_nodes(wire, &nodes);
            }
            return;
        }
        let on = self.session.wire_at(input.at, input.unit);
        wiring.hovered = on;
        let of = |on: On| match on {
            On::Node(wire, _) | On::Line(wire, _) => wire,
        };
        if input.pressed {
            match on {
                Some(On::Node(wire, i)) if wiring.selected == Some(wire) => {
                    wiring.held = Some((i, self.session.wire_nodes(wire)));
                }
                Some(On::Line(wire, i)) if input.ctrl && wiring.selected == Some(wire) => {
                    let mut nodes = self.session.wire_nodes(wire);
                    nodes.insert(i + 1, node(input.at, false));
                    wiring.held = Some((i + 1, nodes));
                }
                _ => wiring.selected = on.map(of),
            }
        }
        if input.secondary
            && let Some(On::Node(wire, i)) = on
            && wiring.selected == Some(wire)
        {
            let mut nodes = self.session.wire_nodes(wire);
            // Its ends stay where they are.
            if i > 0 && i + 1 < nodes.len() {
                nodes.remove(i);
                self.session.set_wire_nodes(wire, &nodes);
            }
        }
        if input.delete
            && let Some(wire) = wiring.selected.take()
        {
            self.session.delete(&[wire]);
        }
        let there = |h: Handle| {
            self.session
                .document()
                .get(h)
                .is_some_and(|e| e.kind == EntityType::Item)
        };
        wiring.selected = wiring.selected.filter(|h| there(*h));
    }
}
