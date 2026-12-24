// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Writes the running round's state into the regenerated submarine
//! document: component states, wiring, circuit boxes, wall damage, water,
//! oxygen, decals and ballast flora. A value is touched only when loading
//! the element would give something else than the simulation has, so an
//! untouched submarine keeps its text.
//!
//! Rules: `docs/specs/submarine-format.md` §4.9 steps 3b and 3c.

use abyssal_core::collections::{HashMap, HashSet};
use std::collections::VecDeque;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_sim::sim::live_save::{LiveComponent, LiveHull};
use abyssal_sim::sim::wiring::save::{PanelSave, WireSave};
use abyssal_sim::{EntityId, Simulation};
use abyssal_xml::format::{bool_s, float_s, parse_float_any};
use abyssal_xml::lossless::RawNode;
use abyssal_xml::{Element, RawElement};

use super::capture::{Doc, IdMap};

/// Everything the writer reads.
pub struct Live<'a> {
    sim: &'a Simulation,
    prefabs: &'a MapPrefabs,
    panels: HashMap<EntityId, PanelSave>,
    wires: HashMap<EntityId, WireSave>,
}

/// Where an element is written: the ids there and its coordinates.
#[derive(Clone, Copy)]
struct At<'a> {
    ids: &'a IdMap,
    /// File coordinates − sub-local coordinates.
    offset: [i32; 2],
}

impl At<'_> {
    /// The written id of an item that is in the document.
    fn written(&self, id: EntityId) -> Option<i64> {
        self.ids.0.get(&id).copied()
    }
}

/// Two attribute texts that load to the same value.
fn same(a: &str, b: &str) -> bool {
    if a == b || a.trim().eq_ignore_ascii_case(b.trim()) {
        return true;
    }
    match (parse_float_any(a), parse_float_any(b)) {
        (Some(x), Some(y)) => (x - y).abs() <= 1e-4 * x.abs().max(1.0),
        _ => false,
    }
}

fn numbers(text: &str, separator: char) -> Vec<f32> {
    text.split(separator)
        .map(|v| parse_float_any(v).unwrap_or(0.0))
        .collect()
}

fn raw(el: &Element) -> RawElement {
    let mut out = RawElement::new(&el.name);
    for (k, v) in &el.attributes {
        out.set_attr(k, v.clone());
    }
    for c in &el.children {
        out.push(raw(c));
    }
    out
}

/// The same element, but for layout and the case of names.
fn alike(a: &Element, b: &Element) -> bool {
    let attrs = |x: &Element, y: &Element| {
        x.attributes
            .iter()
            .all(|(k, v)| y.attr(k).is_some_and(|w| same(v, w)))
    };
    a.name.eq_ignore_ascii_case(&b.name)
        && a.attributes.len() == b.attributes.len()
        && attrs(a, b)
        && a.children.len() == b.children.len()
        && a.children.iter().zip(&b.children).all(|(x, y)| alike(x, y))
}

/// Replaces the children named in `kinds` by `new`, unless they are alike.
fn replace_children(el: &mut RawElement, kinds: &[&str], new: &[Element]) {
    let of_kind = |e: &RawElement| kinds.iter().any(|k| e.is(k));
    let old: Vec<(usize, Element)> = el
        .elements()
        .filter(|(_, c)| of_kind(c))
        .map(|(i, c)| (i, c.to_element()))
        .collect();
    if old.len() == new.len() && old.iter().zip(new).all(|((_, a), b)| alike(a, b)) {
        return;
    }
    for (i, _) in old.into_iter().rev() {
        el.take_element(i);
    }
    el.drop_holes();
    for c in new {
        el.push(raw(c));
    }
}

impl<'a> Live<'a> {
    /// Reads the wiring of the simulation once.
    pub fn new(sim: &'a Simulation, prefabs: &'a MapPrefabs) -> Self {
        let (panels, wires) = sim.wiring_save();
        Self {
            sim,
            prefabs,
            panels: panels.into_iter().map(|p| (p.item, p)).collect(),
            wires: wires.into_iter().map(|w| (w.item, w)).collect(),
        }
    }

    /// The first item each wire is connected to.
    pub fn wire_owners(&self) -> HashMap<EntityId, EntityId> {
        let mut out: HashMap<EntityId, (u8, EntityId)> = HashMap::default();
        for (item, p) in &self.panels {
            for (wire, end) in p.connections.iter().flat_map(|c| &c.links) {
                let first = out.entry(*wire).or_insert((*end, *item));
                if (*end, item.0) < (first.0, first.1.0) {
                    *first = (*end, *item);
                }
            }
        }
        out.into_iter().map(|(w, (_, i))| (w, i)).collect()
    }

    /// The item's prefab comes from an `<Override>`.
    pub fn is_override(&self, identifier: &str) -> bool {
        let prefab = self.prefabs.item(identifier);
        let prefab = prefab.and_then(|i| self.prefabs.items.get(i));
        prefab.is_some_and(|p| p.from_override)
    }

    /// The tags of an item prefab.
    pub fn prefab_tags(&self, identifier: &str) -> Vec<String> {
        let prefab = self.prefabs.item(identifier);
        let prefab = prefab.and_then(|i| self.prefabs.items.get(i));
        prefab.map_or_else(Vec::new, |p| p.tags.clone())
    }

    /// Updates the element of an item that is written on its own, in an
    /// inventory (`save-format.md` §5.9.4): no wire leads out of there.
    pub fn item(&self, el: &mut RawElement, id: EntityId) {
        let ids = IdMap::default();
        let at = At {
            ids: &ids,
            offset: [0, 0],
        };
        self.write_item(el, id, at);
    }

    /// Updates every entity of a document.
    pub fn write(&self, doc: &mut Doc<'_>) {
        let at = At {
            ids: doc.ids,
            offset: doc.offset,
        };
        let root = &mut *doc.root;
        let runtime: HashMap<i64, EntityId> = at.ids.0.iter().map(|(r, w)| (*w, *r)).collect();
        for child in root.children_mut().iter_mut() {
            let RawNode::Element(el) = &mut child.node else {
                continue;
            };
            let Some(id) = el
                .attr("ID")
                .and_then(|v| v.trim().parse::<i64>().ok())
                .and_then(|f| runtime.get(&f).copied())
            else {
                continue;
            };
            if el.is("Item") {
                self.write_item(el, id, at);
            } else if el.is("Hull") {
                if let Some(h) = self.sim.live_hull(id) {
                    self.hull(el, &h, at);
                }
            } else if el.is("Structure")
                && let Some(sections) = self.sim.live_wall(id)
            {
                wall(el, &sections);
            }
        }
    }

    fn write_item(&self, el: &mut RawElement, id: EntityId, at: At<'_>) {
        for a in self.sim.live_item(id) {
            if !same(el.attr(&a.name).unwrap_or(a.default), &a.value) {
                el.set_attr(&a.name, a.value);
            }
        }
        for (name, nth, values) in self.sim.live_makers(id) {
            put_maker(el, &name, nth, values);
        }
        if let Some((links, together)) = self.sim.changed_links(id) {
            put_linked(el, &links, together, at);
        }
        let components = self.sim.live_components(id);
        let prefab = el
            .attr("identifier")
            .and_then(|i| self.prefabs.item(i))
            .and_then(|i| self.prefabs.items.get(i));
        // Elements belong to the first free component of exactly their name
        // (§3.3.2).
        let mut free: HashMap<&str, VecDeque<&LiveComponent>> = HashMap::default();
        for c in &components {
            free.entry(&c.name).or_default().push_back(c);
        }
        let from_prefab = |c: &LiveComponent, name: &str| -> Option<String> {
            let element = &prefab?.components.get(c.component)?.element;
            element.attr(name).map(str::to_owned)
        };
        for child in el.children_mut().iter_mut() {
            let RawNode::Element(e) = &mut child.node else {
                continue;
            };
            if e.is_hole() {
                continue;
            }
            let name = e.to_element().name;
            let Some(c) = free.get_mut(name.as_str()).and_then(VecDeque::pop_front) else {
                continue;
            };
            for gone in &c.cleared {
                let live = c
                    .attributes
                    .iter()
                    .any(|a| a.name.eq_ignore_ascii_case(gone));
                if !live {
                    e.remove_attr(gone);
                }
            }
            for a in &c.attributes {
                if a.companion && e.attr(&a.name).is_none() {
                    continue;
                }
                let loaded = e
                    .attr(&a.name)
                    .map(str::to_owned)
                    .or_else(|| from_prefab(c, &a.name))
                    .unwrap_or_else(|| a.default.to_owned());
                if !same(&loaded, &a.value) {
                    e.set_attr(&a.name, a.value.clone());
                }
            }
            if let Some(new) = &c.children {
                replace_children(e, new.replaces, &new.elements);
            }
            self.wiring(e, id, at);
        }
        // Components the document has no element for: only what loading the
        // prefab alone would get wrong.
        for c in &components {
            let Some(queue) = free.get_mut(c.name.as_str()) else {
                continue;
            };
            if !queue.front().is_some_and(|f| f.component == c.component) {
                continue;
            }
            queue.pop_front();
            let mut e = RawElement::new(&c.name);
            for a in c.attributes.iter().filter(|a| !a.companion) {
                let loaded = from_prefab(c, &a.name).unwrap_or_else(|| a.default.to_owned());
                if !same(&loaded, &a.value) {
                    e.set_attr(&a.name, a.value.clone());
                }
            }
            if let Some(new) = &c.children {
                replace_children(&mut e, new.replaces, &new.elements);
            }
            self.wiring(&mut e, id, at);
            if !e.attrs().is_empty() || e.elements().next().is_some() {
                el.push(e);
            }
        }
    }

    fn wiring(&self, e: &mut RawElement, id: EntityId, at: At<'_>) {
        if e.is("ConnectionPanel") {
            if let Some(p) = self.panels.get(&id) {
                panel(e, p, at);
            }
        } else if e.is("Wire") {
            if let Some(w) = self.wires.get(&id) {
                wire(e, w, at);
            }
        } else if e.is("CircuitBox")
            && let Some(live) = self.sim.live_circuit_box(id)
        {
            const KINDS: [&str; 5] = ["InputNode", "OutputNode", "Component", "Wire", "Label"];
            if let Some(locked) = live.attr("Locked")
                && !same(e.attr("Locked").unwrap_or("False"), locked)
            {
                e.set_attr("Locked", locked);
            }
            replace_children(e, &KINDS, &live.children);
        }
    }

    fn hull(&self, el: &mut RawElement, h: &LiveHull, at: At<'_>) {
        let full = el
            .attr("rect")
            .map(|r| numbers(r, ','))
            .filter(|r| r.len() == 4)
            .map_or(0.0, |r| r[2] * r[3]);
        for (name, live, missing) in [("water", h.water, 0.0), ("Oxygen", h.oxygen, full)] {
            let old = el.attr(name).and_then(parse_float_any).unwrap_or(missing);
            // Loading clamps to the hull; amounts of less than a unit are
            // rounding.
            if (old.max(0.0) - live).abs() > 1.0 {
                el.set_attr(name, float_s(live));
            }
        }
        if el.attr("backgroundsections").unwrap_or_default() != h.paint {
            el.set_attr("backgroundsections", h.paint.clone());
        }
        replace_children(el, &["decal"], &h.decals);
        let flora: Vec<Element> = h.flora.iter().map(|f| flora(f, at)).collect();
        replace_children(el, &["BallastFloraBehavior"], &flora);
    }
}

fn panel(e: &mut RawElement, p: &PanelSave, at: At<'_>) {
    if !same(e.attr("Locked").unwrap_or("False"), bool_s(p.locked)) {
        e.set_attr("Locked", bool_s(p.locked));
    }
    let connections: Vec<usize> = e
        .elements()
        .filter(|(_, c)| c.is("input") || c.is("output"))
        .map(|(i, _)| i)
        .collect();
    for (k, c) in p.connections.iter().enumerate() {
        let live: Vec<(i64, u8)> = c
            .links
            .iter()
            .filter_map(|(w, end)| Some((at.written(*w)?, *end)))
            .collect();
        let Some(&child) = connections.get(k) else {
            if live.is_empty() {
                continue;
            }
            let mut n = RawElement::new(if c.output { "output" } else { "input" });
            n.set_attr("name", c.name.clone());
            put_links(&mut n, &live);
            e.push(n);
            continue;
        };
        if let Some(RawNode::Element(n)) = e.children_mut().get_mut(child).map(|c| &mut c.node) {
            put_links(n, &live);
        }
    }
    let live: Vec<i64> = p
        .disconnected
        .iter()
        .filter_map(|w| at.written(*w))
        .collect();
    let old: HashSet<i64> = e
        .attr("disconnectedwires")
        .unwrap_or("")
        .split(',')
        .filter_map(|v| v.trim().parse().ok())
        .collect();
    if old != live.iter().copied().collect() {
        if live.is_empty() {
            e.remove_attr("disconnectedwires");
        } else {
            let text: Vec<String> = live.iter().map(i64::to_string).collect();
            e.set_attr("disconnectedwires", text.join(","));
        }
    }
}

fn wire(e: &mut RawElement, w: &WireSave, at: At<'_>) {
    let mut moved = w.clone();
    for n in &mut moved.nodes {
        n[0] += at.offset[0] as f32;
        n[1] += at.offset[1] as f32;
    }
    let old = e.attr("nodes").map_or_else(Vec::new, |t| numbers(t, ';'));
    let new: Vec<f32> = moved.nodes.iter().flatten().copied().collect();
    // An odd last number is ignored by the loader.
    let old = &old[..old.len() / 2 * 2];
    let unchanged =
        old.len() == new.len() && old.iter().zip(&new).all(|(a, b)| (a - b).abs() < 0.01);
    if unchanged {
        return;
    }
    match moved.nodes_attr() {
        Some(text) => e.set_attr("nodes", text),
        None => {
            e.remove_attr("nodes");
        }
    }
}

/// The flora with written item ids; claims of items that are not in the
/// document are dropped.
fn flora(f: &Element, at: At<'_>) -> Element {
    let map = |v: &str| {
        let id = v.trim().parse::<u16>().ok()?;
        at.written(EntityId(id)).map(|w| w.to_string())
    };
    let mut out = f.clone();
    out.children.retain_mut(|c| {
        let claimed = c.is("ClaimedTarget");
        let key = if claimed { "id" } else { "claimed" };
        let mut keep = true;
        c.attributes.retain_mut(|(k, v)| {
            if !k.eq_ignore_ascii_case(key) {
                return true;
            }
            match map(v) {
                Some(w) => {
                    *v = w;
                    true
                }
                None => {
                    keep = !claimed;
                    false
                }
            }
        });
        keep
    });
    out
}

/// Writes what an item's part that makes resources keeps (Home & Harbor).
/// An empty value is none.
fn put_maker(el: &mut RawElement, name: &str, nth: usize, values: Vec<(&'static str, String)>) {
    let of_name = |el: &RawElement| {
        let all = el.elements().filter(|(_, c)| c.is(name));
        all.map(|(i, _)| i).collect::<Vec<_>>()
    };
    let mut there = of_name(el);
    while there.len() <= nth {
        el.push(RawElement::new(name));
        there = of_name(el);
    }
    let Some(RawNode::Element(c)) = el.children_mut().get_mut(there[nth]).map(|c| &mut c.node)
    else {
        return;
    };
    for (name, value) in values {
        if value.is_empty() {
            c.remove_attr(name);
        } else if c.attr(name) != Some(value.as_str()) {
            c.set_attr(name, value);
        }
    }
}

/// What the link tool changed (`home-harbor/08-devices.md` §9).
fn put_linked(el: &mut RawElement, links: &[EntityId], together: bool, at: At<'_>) {
    let mut ids: Vec<i64> = links.iter().filter_map(|l| at.written(*l)).collect();
    ids.sort_unstable();
    if ids.is_empty() {
        el.remove_attr("linked");
    } else {
        let text: Vec<String> = ids.iter().map(i64::to_string).collect();
        el.set_attr("linked", text.join(","));
    }
    if together {
        el.set_attr("DisplaySideBySideWhenLinked", "True");
    }
}

/// Sets the wires of a connection, unless they are the same.
fn put_links(n: &mut RawElement, live: &[(i64, u8)]) {
    let old: Vec<Option<(i64, u8)>> = n
        .elements()
        .filter(|(_, l)| l.is("link"))
        .map(|(_, l)| {
            Some((
                l.attr("w")?.trim().parse().ok()?,
                l.attr("i")?.trim().parse().ok()?,
            ))
        })
        .collect();
    let set: HashSet<Option<(i64, u8)>> = live.iter().map(|l| Some(*l)).collect();
    if old.len() == live.len() && old.iter().copied().collect::<HashSet<_>>() == set {
        return;
    }
    let at: Vec<usize> = n
        .elements()
        .filter(|(_, l)| l.is("link"))
        .map(|(i, _)| i)
        .collect();
    for i in at.into_iter().rev() {
        n.take_element(i);
    }
    n.drop_holes();
    for (w, end) in live {
        let mut l = RawElement::new("link");
        l.set_attr("w", w.to_string());
        l.set_attr("i", end.to_string());
        n.push(l);
    }
}

/// The damaged sections of a wall.
fn wall(el: &mut RawElement, sections: &[(usize, f32, bool)]) {
    let new: Vec<Element> = sections
        .iter()
        .map(|&(i, damage, ignored)| {
            let mut attributes = vec![
                ("i".to_owned(), i.to_string()),
                ("damage".to_owned(), float_s(damage)),
            ];
            if ignored {
                attributes.push(("OrderedToBeIgnored".to_owned(), "true".to_owned()));
            }
            Element {
                name: "section".to_owned(),
                attributes,
                ..Element::default()
            }
        })
        .collect();
    replace_children(el, &["section"], &new);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_links_are_written_with_the_ids_of_the_file() {
        let ids = IdMap([(EntityId(7), 70), (EntityId(8), 5)].into_iter().collect());
        let at = At {
            ids: &ids,
            offset: [0, 0],
        };
        let mut el = RawElement::new("Item");
        el.set_attr("linked", "9");
        // One that is not in the file stays out of it.
        let links = [EntityId(7), EntityId(8), EntityId(9)];
        put_linked(&mut el, &links, true, at);
        assert_eq!(el.attr("linked"), Some("5,70"));
        assert_eq!(el.attr("DisplaySideBySideWhenLinked"), Some("True"));
        put_linked(&mut el, &[], true, at);
        assert_eq!(el.attr("linked"), None);
    }
}
