// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Moved modules in the document of the player's outpost: their entities
//! are shifted, the hallways to them are left out and made anew when the
//! outpost is loaded.
//!
//! Rules: `docs/specs/home-harbor/05-building.md` §4.

use std::collections::BTreeMap;

use abyssal_core::collections::{HashMap, HashSet};
use abyssal_sim::outpost::GeneratedOutpost;
use abyssal_sim::{EntityId, EntityKind, Rect, Submarine};
use abyssal_xml::RawElement;
use abyssal_xml::format::float_s;
use abyssal_xml::lossless::RawNode;

/// How far the entities of an outpost go.
pub(super) struct Shifts {
    /// By module (position in the list).
    by: Vec<[f32; 2]>,
    /// The hallway to it is made anew.
    anew: Vec<bool>,
    /// Hallways that change: where they begin and end.
    ends: Vec<Option<[[f32; 2]; 2]>>,
    /// The module before.
    before: Vec<Option<usize>>,
    /// Every room, its module, and whether it is in the hallway to it.
    rooms: Vec<(Rect, usize, bool)>,
}

fn add(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] + b[0], a[1] + b[1]]
}

fn less(a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn dot(a: [f32; 2], b: [f32; 2]) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

impl Shifts {
    /// `None` when nothing moves. `own` and `hallway` are the entities of
    /// each module and of the hallway to it.
    pub(super) fn new(
        record: &Submarine,
        outpost: &GeneratedOutpost,
        moves: &BTreeMap<usize, [f32; 2]>,
        own: &[Vec<EntityId>],
        hallway: &[Vec<EntityId>],
    ) -> Option<Self> {
        let modules = &outpost.modules;
        let by: Vec<[f32; 2]> = { modules.iter() }
            .map(|m| moves.get(&m.index).copied().unwrap_or_default())
            .collect();
        if by.iter().all(|b| *b == [0.0; 2]) {
            return None;
        }
        let at = |index: usize| modules.iter().position(|m| m.index == index);
        let before: Vec<Option<usize>> = modules.iter().map(|m| at(m.previous?)).collect();
        let anew: Vec<bool> = { before.iter().zip(&by) }
            .map(|(p, b)| p.is_some_and(|p| *b != [0.0; 2] || by[p] != [0.0; 2]))
            .collect();
        let centre = |id: Option<EntityId>| Some(record.entity(id?)?.rect.center());
        let ends = modules
            .iter()
            .map(|m| Some([centre(m.previous_gap)?, centre(m.this_gap)?]))
            .collect();
        let mut of: HashMap<EntityId, (usize, bool)> = HashMap::default();
        for (all, passage) in [(own, false), (hallway, true)] {
            for (k, ids) in all.iter().enumerate() {
                of.extend(ids.iter().map(|i| (*i, (k, passage))));
            }
        }
        let rooms = record.entities.iter().filter_map(|e| {
            let (k, passage) = *of.get(&e.id)?;
            matches!(e.kind, EntityKind::Hull(_)).then_some((e.rect, k, passage))
        });
        Some(Self {
            rooms: rooms.collect(),
            by,
            anew,
            ends,
            before,
        })
    }

    /// The hallway to a module is made anew.
    pub(super) fn anew(&self, module: usize) -> bool {
        self.anew[module]
    }

    /// How far a module goes.
    pub(super) fn module(&self, module: usize) -> [f32; 2] {
        self.by[module]
    }

    fn room(&self, p: [f32; 2]) -> Option<(usize, bool)> {
        let found = self.rooms.iter().find(|(r, _, _)| r.contains(p));
        found.map(|(_, k, passage)| (*k, *passage))
    }

    /// How far a point in the hallway to a module goes: it stays at the same
    /// part of its length.
    fn in_hallway(&self, k: usize, p: [f32; 2]) -> Option<[f32; 2]> {
        let [start, end] = self.ends[k].filter(|_| self.anew[k])?;
        let way = less(end, start);
        let length = dot(way, way);
        if length < 1.0 {
            return None;
        }
        let part = dot(less(p, start), way) / length;
        let (a, b) = (self.by[self.before[k]?], self.by[k]);
        Some(add(a, [0, 1].map(|i| (b[i] - a[i]) * part)))
    }

    /// Where a thing goes that lies at `p` and belongs to a module.
    fn thing(&self, k: usize, p: [f32; 2]) -> [f32; 2] {
        match self.room(p) {
            Some((h, true)) if h == k => self.in_hallway(k, p),
            _ => None,
        }
        .unwrap_or(self.by[k])
    }

    /// Moves the nodes of a wire; `k`: the module it belongs to.
    fn wire(&self, k: Option<usize>, nodes: &mut [[f32; 2]]) {
        let mut last = None;
        for n in nodes {
            let room = self.room(*n);
            let module = room.map(|(k, _)| k).or(last).or(k);
            last = module;
            let Some(m) = module else { continue };
            let along = match room {
                Some((h, true)) => self.in_hallway(h, *n),
                _ => None,
            };
            *n = add(*n, along.unwrap_or(self.by[m]));
        }
    }

    /// Changes the document. `own` and `hallway` have the ids written there;
    /// `fixed` are things that never go along a hallway.
    pub(super) fn carry_out(
        &self,
        root: &mut RawElement,
        own: &[Vec<i64>],
        hallway: &[Vec<i64>],
        fixed: &dyn Fn(i64) -> bool,
    ) {
        let mut owner: HashMap<i64, usize> = HashMap::default();
        for (k, ids) in own.iter().enumerate() {
            owner.extend(ids.iter().map(|i| (*i, k)));
        }
        let gone: HashSet<i64> = { hallway.iter().enumerate() }
            .filter(|(k, _)| self.anew[*k])
            .flat_map(|(_, ids)| ids.iter().copied())
            .collect();
        let id_of = |el: &RawElement| el.attr("ID")?.trim().parse::<i64>().ok();
        let away: Vec<usize> = root
            .elements()
            .filter(|(_, e)| id_of(e).is_some_and(|i| gone.contains(&i)))
            .map(|(i, _)| i)
            .collect();
        for i in away.into_iter().rev() {
            root.take_element(i);
        }
        root.drop_holes();
        for child in root.children_mut() {
            let RawNode::Element(el) = &mut child.node else {
                continue;
            };
            let Some(id) = id_of(el) else { continue };
            forget(el, &gone);
            let k = owner.get(&id).copied();
            if let Some(k) = k {
                place(el, |p| {
                    if fixed(id) || !el_is_item(p.1) {
                        self.by[k]
                    } else {
                        self.thing(k, p.0)
                    }
                });
            }
            for c in el.children_mut() {
                let RawNode::Element(c) = &mut c.node else {
                    continue;
                };
                if !c.is("Wire") {
                    continue;
                }
                let text = c.attr("nodes").unwrap_or("");
                let numbers: Vec<f32> = { text.split(';') }
                    .filter_map(|v| v.trim().parse().ok())
                    .collect();
                let mut nodes: Vec<[f32; 2]> = numbers.as_chunks().0.to_vec();
                if nodes.is_empty() {
                    continue;
                }
                self.wire(k, &mut nodes);
                let new: Vec<String> = nodes.iter().flatten().map(|v| float_s(*v)).collect();
                c.set_attr("nodes", new.join(";"));
            }
        }
    }
}

fn el_is_item(name: &str) -> bool {
    name.eq_ignore_ascii_case("Item")
}

/// Shifts an element by what `by` says about its middle and its name.
fn place(el: &mut RawElement, by: impl Fn(([f32; 2], &str)) -> [f32; 2]) {
    if let Some(r) = el.attr("rect").and_then(Rect::parse) {
        let d = by((r.center(), el.name())).map(|v| v.round() as i32);
        if d != [0; 2] {
            let text = format!("{},{},{},{}", r.x + d[0], r.y + d[1], r.w, r.h);
            el.set_attr("rect", text);
        }
        return;
    }
    let number = |el: &RawElement, name: &str| el.attr(name)?.trim().parse::<f32>().ok();
    if let (Some(x), Some(y)) = (number(el, "x"), number(el, "y")) {
        let d = by(([x, y], el.name()));
        el.set_attr("x", float_s((x + d[0]).round()));
        el.set_attr("y", float_s((y + d[1]).round()));
    }
}

/// Removes what an element says about entities that are gone.
fn forget(el: &mut RawElement, gone: &HashSet<i64>) {
    let is_gone = |v: &str| v.trim().parse().is_ok_and(|i: i64| gone.contains(&i));
    if let Some(all) = el.attr("linked")
        && all.split(',').any(is_gone)
    {
        let left: Vec<&str> = all.split(',').filter(|v| !is_gone(v)).collect();
        let left = left.join(",");
        el.set_attr("linked", left);
    }
    if el.is("WayPoint") {
        // Links are numbered without a hole.
        let is_link = |n: &str| n.to_ascii_lowercase().starts_with("linkedto");
        let all: Vec<String> = { el.attrs().iter() }
            .filter(|a| is_link(&a.name))
            .map(|a| a.value().to_string())
            .collect();
        if all.iter().any(|v| is_gone(v)) {
            el.retain_attrs(|a| !is_link(&a.name));
            for (i, v) in all.iter().filter(|v| !is_gone(v)).enumerate() {
                el.set_attr(&format!("linkedto{i}"), v.clone());
            }
        }
        for name in ["gap", "ladders"] {
            if el.attr(name).is_some_and(is_gone) {
                el.remove_attr(name);
            }
        }
        return;
    }
    if !el.is("Item") {
        return;
    }
    for c in el.children_mut() {
        let RawNode::Element(panel) = &mut c.node else {
            continue;
        };
        if !panel.is("ConnectionPanel") {
            continue;
        }
        for c in panel.children_mut() {
            let RawNode::Element(connection) = &mut c.node else {
                continue;
            };
            let links: Vec<usize> = connection
                .elements()
                .filter(|(_, l)| l.is("link") && l.attr("w").is_some_and(is_gone))
                .map(|(i, _)| i)
                .collect();
            if links.is_empty() {
                continue;
            }
            for i in links.into_iter().rev() {
                connection.take_element(i);
            }
            connection.drop_holes();
        }
    }
}
