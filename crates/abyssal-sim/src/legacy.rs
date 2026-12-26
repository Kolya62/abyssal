// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Saved values that a newer game version overrules: `<Upgrade
//! gameversion>` children of prefabs. The loader applies them to the element
//! before it reads it, and the save writer to the document it writes, whose
//! version it raises.
//!
//! A value the element does not have needs no change: it loads from the
//! prefab, which is up to date.
//!
//! Rules: `docs/specs/submarine-format.md` §8.3 item 1.

use abyssal_content::prefabs::{ItemPrefab, MapPrefabs, StructurePrefab};
use abyssal_xml::Element;
use abyssal_xml::format::float_s;
use abyssal_xml::lossless::{RawElement, RawNode};
use abyssal_xml::values::parse_f32;

use crate::Rect;
use crate::submarine::{Version, instance_values, parse_version};

/// A new value for an attribute of a saved entity.
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// Index of the child element that has the attribute; `None`: the
    /// entity's own.
    pub child: Option<usize>,
    /// The attribute.
    pub name: String,
    /// Its new value.
    pub value: String,
}

/// How old what is loaded is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Age {
    /// The version of the document with the entity.
    pub document: Version,
    /// The version that saved the campaign last (`campaignsaveonly`);
    /// `None`: no campaign, or a new one.
    pub save: Option<Version>,
}

impl From<Version> for Age {
    /// A document outside a campaign.
    fn from(document: Version) -> Self {
        Self {
            document,
            save: None,
        }
    }
}

impl Age {
    /// A part of the campaign's save itself.
    pub fn saved(version: Version) -> Self {
        Self {
            document: version,
            save: Some(version),
        }
    }

    /// Is an upgrade to `version` still to be carried out?
    pub fn is_before(self, version: &str, campaign_only: bool) -> bool {
        let mine = if campaign_only {
            self.save
        } else {
            Some(self.document)
        };
        parse_version(version).is_some_and(|v| mine.is_some_and(|m| m < v))
    }
}

/// The upgrades something of this age has not seen.
fn newer(list: &[Element], age: Age) -> impl Iterator<Item = &Element> {
    list.iter().filter(move |u| {
        let campaign_only = u
            .attr("campaignsaveonly")
            .is_some_and(abyssal_xml::values::parse_serialized_bool);
        u.is("upgrade")
            && u.attr("gameversion")
                .is_some_and(|v| age.is_before(v, campaign_only))
    })
}

/// The recipes the crew knows because its save has these items and is older
/// than the rule that recipes are learned (`unlockrecipes`, `unlockrecipe`).
pub fn unlocked_recipes(world: &crate::World, prefabs: &MapPrefabs) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for sub in &world.submarines {
        let age = Age {
            document: sub.game_version,
            save: world.save_version,
        };
        for e in &sub.entities {
            let crate::EntityKind::Item(item) = &e.kind else {
                continue;
            };
            let Some(prefab) = prefabs.items.get(item.prefab) else {
                continue;
            };
            let of_parts = prefab.components.iter().map(|c| &c.element.children);
            let lists = of_parts.chain([&prefab.upgrades]);
            for up in lists.flat_map(|l| newer(l, age)) {
                let recipes = up.attr("unlockrecipes").or_else(|| up.attr("unlockrecipe"));
                for r in recipes
                    .into_iter()
                    .flat_map(abyssal_xml::values::identifier_list)
                {
                    if !out.iter().any(|o| o.eq_ignore_ascii_case(r)) {
                        out.push(r.to_owned());
                    }
                }
            }
        }
    }
    out
}

/// A value after an upgrade: `*` multiplies and `+` adds, also each part of
/// a vector.
fn upgraded(old: &str, by: &str) -> String {
    let by = by.trim();
    let apply = |f: &dyn Fn(f32, f32) -> f32, by: &str| {
        let k: Vec<f32> = by.split(',').filter_map(|v| parse_f32(v).ok()).collect();
        let parts: Vec<String> = old
            .split(',')
            .enumerate()
            .map(|(i, v)| match (parse_f32(v), k.get(i).or(k.first())) {
                (Ok(v), Some(k)) => float_s(f(v, *k)),
                _ => v.to_owned(),
            })
            .collect();
        parts.join(",")
    };
    if let Some(m) = by.strip_prefix('*') {
        apply(&|v, k| v * k, m)
    } else if let Some(a) = by.strip_prefix('+') {
        apply(&|v, k| v + k, a)
    } else {
        by.to_owned()
    }
}

struct Changes<'a> {
    el: &'a Element,
    out: Vec<Change>,
}

impl Changes<'_> {
    /// The current value of an attribute, earlier changes included.
    fn value(&self, child: Option<usize>, name: &str) -> Option<String> {
        let changed = self
            .out
            .iter()
            .rev()
            .find(|c| c.child == child && c.name.eq_ignore_ascii_case(name));
        if let Some(c) = changed {
            return Some(c.value.clone());
        }
        let el = match child {
            None => self.el,
            Some(i) => self.el.children.get(i)?,
        };
        el.attr(name).map(str::to_owned)
    }

    fn apply(&mut self, child: Option<usize>, name: &str, by: &str) -> bool {
        let Some(old) = self.value(child, name) else {
            return false;
        };
        let value = upgraded(&old, by);
        if value != old {
            self.out.push(Change {
                child,
                name: name.to_owned(),
                value,
            });
        }
        true
    }

    /// `refreshrect`: the prefab's size where the entity cannot be resized.
    fn refresh_rect(&mut self, size: [f32; 2], resize: [bool; 2]) {
        let rect = self.value(None, "rect");
        let Some(mut r) = rect.as_deref().and_then(Rect::parse) else {
            return;
        };
        if !resize[0] {
            r.w = size[0] as i32;
        }
        if !resize[1] {
            r.h = size[1] as i32;
        }
        let text = format!("{},{},{},{}", r.x, r.y, r.w, r.h);
        self.apply(None, "rect", &text);
    }
}

fn special(name: &str) -> bool {
    [
        "gameversion",
        "campaignsaveonly",
        "refreshrect",
        "unlockrecipe",
        "unlockrecipes",
    ]
    .iter()
    .any(|s| name.eq_ignore_ascii_case(s))
}

fn refreshes(up: &Element) -> bool {
    up.attr("refreshrect").is_some()
}

/// What changes in a saved item of this age.
pub fn item_changes(el: &Element, prefab: &ItemPrefab, age: impl Into<Age>) -> Vec<Change> {
    let age = age.into();
    let mut c = Changes {
        el,
        out: Vec::new(),
    };
    for up in newer(&prefab.upgrades, age) {
        if refreshes(up) {
            let size = prefab.size.map(|s| s * prefab.scale);
            c.refresh_rect(size, prefab.resize);
        }
        for (name, by) in up.attributes.iter().filter(|(n, _)| !special(n)) {
            if !c.apply(None, name, by) {
                for i in 0..el.children.len() {
                    c.apply(Some(i), name, by);
                }
            }
        }
    }
    // Upgrades of single components (matched as in §3.3.2).
    let mut taken = vec![false; prefab.components.len()];
    for (i, child) in el.children.iter().enumerate() {
        let found = prefab
            .components
            .iter()
            .enumerate()
            .find(|(k, p)| !taken[*k] && p.name == child.name);
        let Some((k, def)) = found else {
            continue;
        };
        taken[k] = true;
        for up in newer(&def.element.children, age) {
            for (name, by) in up.attributes.iter().filter(|(n, _)| !special(n)) {
                c.apply(Some(i), name, by);
            }
        }
    }
    c.out
}

/// What changes in a saved structure of this age.
pub fn structure_changes(
    el: &Element,
    prefab: &StructurePrefab,
    age: impl Into<Age>,
) -> Vec<Change> {
    let age = age.into();
    let mut c = Changes {
        el,
        out: Vec::new(),
    };
    for up in newer(&prefab.upgrades, age) {
        if refreshes(up) {
            let size = prefab.size.map(|s| s * prefab.scale);
            c.refresh_rect(size, prefab.resize);
        }
        for (name, by) in up.attributes.iter().filter(|(n, _)| !special(n)) {
            c.apply(None, name, by);
        }
    }
    c.out
}

/// The element with its changes; `None` without any.
pub(crate) fn changed(el: &Element, changes: Vec<Change>) -> Option<Element> {
    if changes.is_empty() {
        return None;
    }
    let mut out = el.clone();
    for c in changes {
        let target = match c.child {
            None => Some(&mut out),
            Some(i) => out.children.get_mut(i),
        };
        let attr = target.and_then(|t| {
            t.attributes
                .iter_mut()
                .find(|(n, _)| n.eq_ignore_ascii_case(&c.name))
        });
        if let Some((_, v)) = attr {
            *v = c.value;
        }
    }
    Some(out)
}

/// The same for one item or structure of a document of that version.
pub fn update_old(el: &mut RawElement, prefabs: &MapPrefabs, version: Version) {
    if el.is("Item") {
        update_old_item(el, prefabs, version);
    } else if el.is("Structure") {
        let prefab = prefabs.structure(el.attr("identifier").unwrap_or("").trim());
        let Some(p) = prefab.and_then(|i| prefabs.structures.get(i)) else {
            return;
        };
        let read = el.to_element();
        for c in structure_changes(&read, p, version) {
            put_change(el, c);
        }
        if let Some([x, y]) = crate::submarine::old_texture_offset(&read, p, version) {
            el.set_attr("TextureOffset", format!("{},{}", float_s(x), float_s(y)));
        }
    }
}

/// Values of a saved item that a later game version than that of its
/// document overrules.
pub fn update_old_item(el: &mut RawElement, prefabs: &MapPrefabs, age: impl Into<Age>) {
    let prefab = prefabs.item(el.attr("identifier").unwrap_or("").trim());
    let Some(p) = prefab.and_then(|i| prefabs.items.get(i)) else {
        return;
    };
    for c in item_changes(&el.to_element(), p, age) {
        put_change(el, c);
    }
    adopt(el, p.from_override);
}

/// Whether the prefab of an item comes from an `<Override>` decides whether
/// the values saved with it count (`submarine-format.md` §3.3 step 9). The
/// round went by those of the prefab when that has changed: the others go.
fn adopt(el: &mut RawElement, is_override: bool) {
    let was = el.attr("isoverride");
    let was = was.is_some_and(|v| v.trim().eq_ignore_ascii_case("true"));
    if was == is_override {
        return;
    }
    if is_override {
        el.set_attr("isoverride", "true");
    } else {
        el.remove_attr("isoverride");
    }
    el.remove_attr("scale");
    for child in el.children_mut() {
        let RawNode::Element(c) = &mut child.node else {
            continue;
        };
        let other = ["upgrade", "itemstats", "previousswapstate", "inventory"];
        if c.is_hole() || other.iter().any(|n| c.is(n)) {
            continue;
        }
        let keep = instance_values(c.name());
        c.retain_attrs(|a| keep.iter().any(|k| a.name.eq_ignore_ascii_case(k)));
    }
}

fn put_change(el: &mut RawElement, change: Change) {
    let at = match change.child {
        None => {
            el.set_attr(&change.name, change.value);
            return;
        }
        Some(k) => el.elements().nth(k).map(|(i, _)| i),
    };
    let child = at.and_then(|i| el.children_mut().get_mut(i));
    if let Some(RawNode::Element(e)) = child.map(|c| &mut c.node) {
        e.set_attr(&change.name, change.value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_content::prefabs::{PrefabFile, PrefabKind};
    use abyssal_xml::Document;

    #[test]
    fn old_values_are_brought_up_to_date() {
        let doc = Document::parse(
            r#"<Items><Item identifier="lamp" scale="0.5" width="40" height="20">
              <Sprite texture="l.png" sourcerect="0,0,40,20"/>
              <LightComponent range="200">
                <Upgrade gameversion="1.5.0.0" range="*2"/>
              </LightComponent>
              <Pump maxflow="10"/>
              <Upgrade gameversion="1.2.0.0" tags="old"/>
              <Upgrade gameversion="1.4.0.0" vulnerabletoemp="false" tags="new" refreshrect="true"/>
              <Upgrade gameversion="1.4.0.0" campaignsaveonly="true" maxflow="99"/>
            </Item></Items>"#,
        )
        .unwrap();
        let none = |_: &str| -> Option<std::path::PathBuf> { None };
        let prefabs = MapPrefabs::build(&[PrefabFile {
            root: &doc.root,
            priority: 0,
            package: "Vanilla",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Item,
        }]);
        let saved = Document::parse(
            r#"<Item identifier="lamp" tags="mine" rect="5,6,40,20">
              <LightComponent range="100" vulnerabletoemp="true"/>
              <Pump maxflow="7"/>
            </Item>"#,
        )
        .unwrap();
        let at = |v| {
            let changes = item_changes(&saved.root, &prefabs.items[0], v);
            changed(&saved.root, changes)
        };
        let new = at([1, 3, 0, 0]).expect("changes");
        assert_eq!(new.attr("tags"), Some("new"));
        assert_eq!(new.attr("rect"), Some("5,6,20,10"));
        assert_eq!(new.children[0].attr("range"), Some("200"));
        assert_eq!(new.children[0].attr("vulnerabletoemp"), Some("false"));
        // The pump does not have it saved: it loads from the prefab.
        assert_eq!(new.children[1].attr("vulnerabletoemp"), None);
        assert_eq!(new.children[1].attr("maxflow"), Some("7"));
        assert_eq!(at([1, 5, 0, 0]), None);
        // What goes by the save: a new submarine in an old campaign.
        let age = Age {
            document: [1, 5, 0, 0],
            save: Some([1, 3, 0, 0]),
        };
        let changes = item_changes(&saved.root, &prefabs.items[0], age);
        let new = changed(&saved.root, changes).expect("changes");
        assert_eq!(new.children[1].attr("maxflow"), Some("99"));
        assert_eq!(new.attr("tags"), Some("mine"));
    }
}
