// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Item assemblies: groups of things that are placed together.
//! Rules: `docs/specs/sub-editor/03-properties.md` §9.

use std::collections::HashSet;
use std::path::PathBuf;

use abyssal_xml::lossless::RawElement;

use crate::document::EntityType;
use crate::grid::GRID;
use crate::references::contents;
use crate::session::Session;

/// A thing in the picture of an assembly.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    /// Its prefab, or the name of its element.
    pub identifier: String,
    /// What it is.
    pub kind: EntityType,
    /// Left, top, width and height, from the assembly's origin.
    pub rect: [f32; 4],
}

/// An assembly.
#[derive(Debug, Clone, PartialEq)]
pub struct Assembly {
    /// Its identifier.
    pub identifier: String,
    /// Its own name, if no text has one.
    pub name: String,
    /// Its own description.
    pub description: String,
    /// It is in no menu.
    pub hidden: bool,
    /// The package it is from.
    pub package: String,
    /// The file it is from.
    pub path: PathBuf,
    /// The entities as in a submarine file.
    pub entities: Vec<(EntityType, RawElement)>,
    /// What can be seen of it.
    pub parts: Vec<Part>,
    /// Left, top, right and bottom of all of it.
    pub bounds: [f32; 4],
}

impl Assembly {
    /// Reads all assemblies of a file.
    #[must_use]
    pub fn read(root: &RawElement, package: &str, path: PathBuf) -> Vec<Self> {
        if root.is("ItemAssembly") {
            return vec![Self::of(root, package, path)];
        }
        let mut all = Vec::new();
        for (_, child) in root.elements() {
            all.extend(Self::read(child, package, path.clone()));
        }
        all
    }

    fn of(root: &RawElement, package: &str, path: PathBuf) -> Self {
        let text = |name: &str| root.attr(name).unwrap_or_default().to_owned();
        let yes = |e: &RawElement, name: &str| {
            e.attr(name)
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))
        };
        let entities: Vec<(EntityType, RawElement)> = { root.elements() }
            .filter_map(|(_, e)| Some((EntityType::of(e)?, e.clone())))
            .collect();
        let within: HashSet<u16> = entities.iter().flat_map(|(_, e)| contents(e)).collect();
        let mut parts = Vec::new();
        let mut bounds: Option<[f32; 4]> = None;
        for (kind, e) in &entities {
            let id = e
                .attr("ID")
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(0);
            if within.contains(&id) || e.child("Wire").is_some() {
                continue;
            }
            let numbers: Vec<f32> = { e.attr("rect").unwrap_or_default().split(',') }
                .filter_map(|v| v.trim().parse().ok())
                .collect();
            let &[x, y, w, h] = numbers.as_slice() else {
                continue;
            };
            let own = [x, y, x + w, y - h];
            bounds = Some(bounds.map_or(own, |b| {
                [
                    b[0].min(own[0]),
                    b[1].max(own[1]),
                    b[2].max(own[2]),
                    b[3].min(own[3]),
                ]
            }));
            if !yes(e, "hideinassemblypreview") {
                parts.push(Part {
                    identifier: e
                        .attr("identifier")
                        .map_or_else(|| e.name().to_lowercase(), str::to_owned),
                    kind: *kind,
                    rect: [x, y, w, h],
                });
            }
        }
        let name = text("name");
        let identifier = root.attr("identifier").filter(|i| !i.trim().is_empty());
        Self {
            identifier: identifier.map_or_else(|| name.clone(), str::to_owned),
            name,
            description: text("description"),
            hidden: yes(root, "hideinmenus") || yes(root, "hideineditors"),
            package: package.to_owned(),
            path,
            entities,
            parts,
            bounds: bounds.unwrap_or([0.0, 0.0, 1.0, 1.0]),
        }
    }
}

impl Session {
    /// Puts an assembly with its origin at a point (§9.4).
    pub fn place_assembly(&mut self, assembly: &Assembly, at: [i32; 2]) {
        self.put_all(&assembly.entities, at);
    }

    /// The selection as an assembly file (§9.7); its origin is its middle.
    #[must_use]
    pub fn as_assembly(&self, name: &str, description: &str) -> Option<RawElement> {
        let some: Vec<_> = self.selection.iter().collect();
        let taken = self.copies(&some);
        if taken.is_empty() {
            return None;
        }
        let mut root = RawElement::new("ItemAssembly");
        root.set_attr("name", name);
        root.set_attr("description", description);
        root.set_attr("hideinmenus", "false");
        for (_, element) in &taken {
            root.push(element.clone());
        }
        let [left, top, right, bottom] = Assembly::of(&root, "", PathBuf::new()).bounds;
        let near = |v: f32| (v / GRID).round_ties_even() * GRID;
        let by = [
            -near((left + right) / 2.0),
            8.0 - near((top + bottom) / 2.0),
        ]
        .map(|v| v as i32);
        let within: HashSet<u16> = taken.iter().flat_map(|(_, e)| contents(e)).collect();
        let mut moved = RawElement::new("ItemAssembly");
        for a in root.attrs() {
            moved.set_attr(&a.name, a.value().to_owned());
        }
        for (kind, mut element) in taken {
            crate::document::shift(&mut element, kind, by);
            let id = element
                .attr("ID")
                .and_then(|v| v.trim().parse().ok())
                .unwrap_or(0);
            if within.contains(&id) || element.child("Wire").is_some() {
                element.set_attr("hideinassemblypreview", "true");
            }
            moved.push(element);
        }
        Some(moved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::{handle, ids, session};

    #[test]
    fn a_selection_becomes_an_assembly_and_is_placed_elsewhere() {
        let mut s = session();
        let all = [3, 4, 6].map(|id| handle(&s, id));
        s.choose(&all, false);
        let file = s.as_assembly("Lamps", "Two lamps").unwrap();
        let read = Assembly::read(&file, "Mine", PathBuf::new()).remove(0);
        // Two lamps, the cable between them, a cabinet and the lamp in it; the picture has no cables and contents.
        assert_eq!((read.entities.len(), read.parts.len()), (5, 3));
        assert_eq!((read.identifier.as_str(), read.hidden), ("Lamps", false));
        let [left, top, right, bottom] = read.bounds;
        assert!(
            (left + right).abs() <= 16.0 && (top + bottom).abs() <= 32.0,
            "{:?}",
            read.bounds
        );
        s.place_assembly(&read, [1600, 320]);
        assert_eq!(s.document().entities().len(), 14);
        // Two lamps, the cable and the cabinet.
        assert_eq!(s.selection.len(), 4);
        let wire = s
            .selection
            .iter()
            .find(|h| !s.wire_nodes(*h).is_empty())
            .unwrap();
        assert!(s.shapes().get(wire).unwrap().connected);
        assert!(s.wire_nodes(wire).iter().all(|p| p[0] > 1400.0));
        assert!(s.undo());
        assert_eq!(ids(&s, s.selection.iter()).len(), 0);
        assert_eq!(s.document().entities().len(), 9);
    }

    #[test]
    fn files_with_several_assemblies() {
        let xml = r#"<ItemAssemblies><ItemAssembly name="A" identifier="a" hideinmenus="true"/><Override>
            <ItemAssembly name="B"><Hull ID="1" rect="0,16,32,32"/></ItemAssembly></Override></ItemAssemblies>"#;
        let root = abyssal_xml::lossless::RawDocument::parse(xml).unwrap().root;
        let all = Assembly::read(&root, "Mine", PathBuf::new());
        let names: Vec<_> = all
            .iter()
            .map(|a| (a.identifier.as_str(), a.hidden, a.parts.len()))
            .collect();
        assert_eq!(names, [("a", true, 0), ("B", false, 1)]);
        assert_eq!(all[1].parts[0].identifier, "hull");
    }
}
