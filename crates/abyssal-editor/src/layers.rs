// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Layers: names that entities have, and whether those are shown and
//! selected together.
//! Rules: `docs/specs/sub-editor/01-screen.md` §7.

use crate::document::Document;

/// The attribute with an entity's layer.
pub const LAYER: &str = "Layer";

/// A layer and its two marks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layer {
    /// Its name.
    pub name: String,
    /// Its entities are drawn and can be selected.
    pub visible: bool,
    /// Its entities are selected all together.
    pub grouped: bool,
}

/// All layers, in the order in which they became known.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Layers(Vec<Layer>);

impl Layers {
    /// All of them.
    #[must_use]
    pub fn all(&self) -> &[Layer] {
        &self.0
    }

    /// One by its name.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Layer> {
        self.0.iter().find(|l| l.name == name)
    }

    /// One by its name, to be changed.
    pub fn get_mut(&mut self, name: &str) -> Option<&mut Layer> {
        self.0.iter_mut().find(|l| l.name == name)
    }

    /// Whether entities of a layer are shown; those of none always are.
    #[must_use]
    pub fn shows(&self, name: &str) -> bool {
        self.get(name).is_none_or(|l| l.visible)
    }

    /// Whether entities of a layer are selected together.
    #[must_use]
    pub fn groups(&self, name: &str) -> bool {
        self.get(name).is_some_and(|l| l.grouped)
    }

    /// Adds a layer; one that is there already stays as it is.
    pub fn add(&mut self, name: &str, visible: bool, grouped: bool) {
        if !name.trim().is_empty() && self.get(name).is_none() {
            self.0.push(Layer {
                name: name.to_owned(),
                visible,
                grouped,
            });
        }
    }

    /// Takes a layer out of the table.
    pub fn remove(&mut self, name: &str) -> Option<Layer> {
        let place = self.0.iter().position(|l| l.name == name)?;
        Some(self.0.remove(place))
    }

    /// `base`, or with the first free number behind it.
    #[must_use]
    pub fn free_name(&self, base: &str) -> String {
        let mut name = base.to_owned();
        let mut number = 0;
        while self.get(&name).is_some() {
            number += 1;
            name = format!("{base} ({number})");
        }
        name
    }

    /// Another name for a layer: it goes to the end with its marks. If there is one of the new name, its marks stay;
    /// an empty name takes the layer away.
    pub fn rename(&mut self, old: &str, new: &str) {
        if let Some(layer) = self.remove(old) {
            self.add(new, layer.visible, layer.grouped);
        }
    }

    /// Makes the table anew from the entities; layers that were known keep their marks. A new one is shown unless its
    /// first entity is switched off.
    pub fn rebuild(&mut self, document: &Document) {
        let old = std::mem::take(self);
        for entity in document.entities() {
            let Some(name) = entity.element.attr(LAYER) else {
                continue;
            };
            let off = { entity.element.attr("IsDisabled") }
                .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"));
            let marks = old.get(name).map(|l| (l.visible, l.grouped));
            let (visible, grouped) = marks.unwrap_or((!off, false));
            self.add(name, visible, grouped);
        }
    }
}

#[cfg(test)]
mod tests {
    use abyssal_content::prefabs::MapPrefabs;

    use super::*;

    #[test]
    fn layers_are_named_renamed_and_found_again() {
        let mut layers = Layers::default();
        assert_eq!(layers.free_name("New layer"), "New layer");
        layers.add("New layer", true, false);
        layers.add("New layer", false, true);
        layers.add("  ", true, false);
        assert_eq!(layers.all().len(), 1);
        assert_eq!(layers.free_name("New layer"), "New layer (1)");
        layers.add("A", false, true);
        layers.rename("New layer", "B");
        let names: Vec<&str> = layers.all().iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["A", "B"]);
        // Into one that is there: its marks stay.
        layers.rename("B", "A");
        assert_eq!(layers.all().len(), 1);
        assert!(!layers.shows("A") && layers.groups("A") && layers.shows("") && layers.shows("Z"));
        layers.rename("A", " ");
        assert!(layers.all().is_empty());
    }

    #[test]
    fn a_new_table_keeps_what_was_known() {
        let sub = r#"<Submarine gameversion="1.15.41.0">
          <Gap ID="1" rect="0,0,16,16" Layer="Old"/><Gap ID="2" rect="0,0,16,16" Layer="Off" IsDisabled="true"/>
          <Gap ID="3" rect="0,0,16,16" Layer=""/></Submarine>"#;
        let document = Document::open(sub.as_bytes(), &MapPrefabs::default()).unwrap();
        let mut layers = Layers::default();
        layers.add("Old", false, true);
        layers.add("Gone", true, true);
        layers.rebuild(&document);
        let all: Vec<_> = { layers.all().iter() }
            .map(|l| (l.name.as_str(), l.visible, l.grouped))
            .collect();
        assert_eq!(all, [("Old", false, true), ("Off", false, false)]);
    }
}
