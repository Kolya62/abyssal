// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Affliction prefabs: the `Afflictions` content files with their
//! overrides, CPR settings, network identifiers and treatment
//! suitabilities.
//!
//! Rules: `docs/specs/afflictions.md` §1 (files, classes, duplicates,
//! overrides, network identifier), §2 (attributes), §3–§4 (effects), §8
//! (treatments), §9 (CPR settings). What an affliction does to a character
//! is the simulation's (`abyssal-sim`, `character-health.md`).
//!
//! Status effects inside effects and periodic effects are kept as raw
//! elements; they are hooks until the status-effect spec is implemented.

mod attrs;
pub mod effect;
pub mod prefab;

use abyssal_core::collections::HashMap;

use abyssal_xml::Element;
use md5::{Digest, Md5};

pub use effect::{
    AfflictionDescription, AfflictionEffect, DescriptionTarget, PeriodicEffect, ScreenEffects,
    StatValue, inverse_lerp, lerp, nearly_equal, select_effect,
};
pub use prefab::{AfflictionClass, AfflictionPrefab, AttachLimb, HuskParams};

use attrs::Attrs;

/// Identifiers the engine looks up directly (§2.6).
pub const REQUIRED_IDENTIFIERS: [&str; 14] = [
    "internaldamage",
    "bitewounds",
    "blunttrauma",
    "bleeding",
    "burn",
    "oxygenlow",
    "bloodloss",
    "pressure",
    "organdamage",
    "stun",
    "radiationsickness",
    "huskinfection",
    "jovianradiation",
    "invertcontrols",
];

/// CPR settings (§9).
#[derive(Debug, Clone, PartialEq)]
pub struct CprSettings {
    /// `revivechanceperskill`.
    pub revive_chance_per_skill: f32,
    /// `revivechanceexponent`.
    pub revive_chance_exponent: f32,
    /// `revivechancemin`.
    pub revive_chance_min: f32,
    /// `revivechancemax`.
    pub revive_chance_max: f32,
    /// `stabilizationperskill`.
    pub stabilization_per_skill: f32,
    /// `stabilizationmin`.
    pub stabilization_min: f32,
    /// `stabilizationmax`.
    pub stabilization_max: f32,
    /// `damageskillthreshold`.
    pub damage_skill_threshold: f32,
    /// `damageskillmultiplier`.
    pub damage_skill_multiplier: f32,
    /// `insufficientskillaffliction` (`internaldamage` when empty).
    pub insufficient_skill_affliction: String,
}

impl Default for CprSettings {
    fn default() -> Self {
        Self {
            revive_chance_per_skill: 0.01,
            revive_chance_exponent: 2.0,
            revive_chance_min: 0.05,
            revive_chance_max: 0.9,
            stabilization_per_skill: 0.01,
            stabilization_min: 0.05,
            stabilization_max: 2.0,
            damage_skill_threshold: 40.0,
            damage_skill_multiplier: 0.1,
            insufficient_skill_affliction: "internaldamage".to_owned(),
        }
    }
}

impl CprSettings {
    /// Reads `<CPRSettings>` with the clamps of §9.
    pub fn read(el: &Element) -> Self {
        let a = Attrs(el);
        let d = Self::default();
        let revive_chance_min = a
            .f32("revivechancemin", d.revive_chance_min)
            .clamp(0.0, 1.0);
        let stabilization_min = a.f32("stabilizationmin", d.stabilization_min).max(0.0);
        let affliction = a.string("insufficientskillaffliction").trim();
        Self {
            revive_chance_per_skill: a
                .f32("revivechanceperskill", d.revive_chance_per_skill)
                .max(0.0),
            revive_chance_exponent: a
                .f32("revivechanceexponent", d.revive_chance_exponent)
                .max(0.0),
            revive_chance_min,
            revive_chance_max: a
                .f32("revivechancemax", d.revive_chance_max)
                .min(1.0)
                .max(revive_chance_min),
            stabilization_per_skill: a
                .f32("stabilizationperskill", d.stabilization_per_skill)
                .max(0.0),
            stabilization_min,
            stabilization_max: a
                .f32("stabilizationmax", d.stabilization_max)
                .max(stabilization_min),
            damage_skill_threshold: a
                .f32("damageskillthreshold", d.damage_skill_threshold)
                .clamp(0.0, 100.0),
            damage_skill_multiplier: a
                .f32("damageskillmultiplier", d.damage_skill_multiplier)
                .clamp(0.0, 100.0),
            insufficient_skill_affliction: if affliction.is_empty() {
                d.insufficient_skill_affliction
            } else {
                affliction.to_owned()
            },
        }
    }
}

/// One `Afflictions` content file of an enabled package.
pub struct AfflictionFile<'a> {
    /// Root element.
    pub root: &'a Element,
    /// Package index (core 0).
    pub priority: usize,
    /// Content path, for messages.
    pub file: String,
}

/// The network identifier of an affliction identifier before collision
/// handling (§1.3): MD5 of the invariant lower-cased UTF-8 identifier,
/// folded byte by byte into 32 bits (rotate left 5, XOR).
pub fn uint_identifier(identifier: &str) -> u32 {
    let digest = Md5::digest(identifier.to_lowercase().as_bytes());
    digest
        .iter()
        .fold(0u32, |key, &b| key.rotate_left(5) ^ u32::from(b))
}

/// The active affliction prefabs.
#[derive(Debug, Clone, Default)]
pub struct AfflictionPrefabs {
    /// Prefabs in registry order (first definition fixes the position).
    pub prefabs: Vec<AfflictionPrefab>,
    ids: HashMap<String, usize>,
    by_uint: HashMap<u32, usize>,
    /// CPR settings (the last `<CPRSettings>` in load order; defaults
    /// without one).
    pub cpr: CprSettings,
    /// `<DamageOverlay texture>` (client UI).
    pub damage_overlay: Option<String>,
    /// Errors that refuse the package, with the package index.
    pub errors: Vec<(usize, String)>,
    /// Warnings.
    pub warnings: Vec<(usize, String)>,
}

impl AfflictionPrefabs {
    /// Builds the registry from the affliction files of the enabled
    /// packages, in load order.
    pub fn build(files: &[AfflictionFile<'_>]) -> Self {
        let mut out = Self::default();
        for f in files {
            out.visit(f.root, f.priority, false);
        }
        tracing::debug!(
            prefabs = out.prefabs.len(),
            errors = out.errors.len(),
            "affliction prefabs built"
        );
        out
    }

    fn visit(&mut self, el: &Element, priority: usize, overriding: bool) {
        if el.is("afflictions") {
            for child in &el.children {
                self.visit(child, priority, overriding);
            }
            return;
        }
        if el.is("override") {
            for child in &el.children {
                self.visit(child, priority, true);
            }
            return;
        }
        if el.is("cprsettings") {
            self.cpr = CprSettings::read(el);
            return;
        }
        if el.is("damageoverlay") {
            self.damage_overlay = el.attr("texture").map(str::to_owned);
            return;
        }
        let Some(identifier) = el
            .attr("identifier")
            .map(str::trim)
            .filter(|i| !i.is_empty())
        else {
            self.errors.push((
                priority,
                format!(
                    "affliction <{}> (line {}) has no identifier",
                    el.name, el.line
                ),
            ));
            return;
        };
        let key = identifier.to_lowercase();
        let existing = self.ids.get(&key).copied();
        if existing.is_some() && !overriding {
            self.errors.push((
                priority,
                format!("duplicate affliction \"{identifier}\"; try overriding"),
            ));
            return;
        }
        let mut errors = Vec::new();
        let mut warnings = Vec::new();
        let mut prefab =
            AfflictionPrefab::read(el, identifier, priority, &mut errors, &mut warnings);
        self.errors.extend(
            errors
                .into_iter()
                .map(|e| (priority, format!("{identifier}: {e}"))),
        );
        self.warnings.extend(
            warnings
                .into_iter()
                .map(|w| (priority, format!("{identifier}: {w}"))),
        );
        match existing {
            Some(i) => {
                tracing::debug!("affliction \"{identifier}\" overridden");
                prefab.uint_id = self.prefabs[i].uint_id;
                self.prefabs[i] = prefab;
            }
            None => {
                let mut uint = uint_identifier(identifier);
                while let Some(&other) = self.by_uint.get(&uint) {
                    self.warnings.push((
                        priority,
                        format!(
                            "network identifier of \"{identifier}\" collides with \"{}\"",
                            self.prefabs[other].identifier
                        ),
                    ));
                    uint = uint.wrapping_add(1);
                }
                prefab.uint_id = uint;
                let index = self.prefabs.len();
                self.by_uint.insert(uint, index);
                self.ids.insert(key, index);
                self.prefabs.push(prefab);
            }
        }
    }

    /// Index of a prefab by identifier (ignoring case).
    pub fn index(&self, identifier: &str) -> Option<usize> {
        self.ids.get(&identifier.to_lowercase()).copied()
    }

    /// A prefab by identifier (ignoring case).
    pub fn get(&self, identifier: &str) -> Option<&AfflictionPrefab> {
        self.index(identifier).map(|i| &self.prefabs[i])
    }

    /// Index of a prefab by network identifier.
    pub fn index_by_uint(&self, uint: u32) -> Option<usize> {
        self.by_uint.get(&uint).copied()
    }

    /// The identifiers of §2.6 that no prefab defines.
    pub fn missing_required(&self) -> Vec<&'static str> {
        REQUIRED_IDENTIFIERS
            .iter()
            .copied()
            .filter(|id| self.index(id).is_none())
            .collect()
    }

    /// Fills every prefab's treatment map from the items' suitable
    /// treatments (§8): suitability for the identifier plus suitability for
    /// the type, non-zero entries kept, items in the given order.
    pub fn set_treatments(&mut self, items: &[ItemTreatments]) {
        for p in &mut self.prefabs {
            p.treatments.clear();
            for item in items {
                let value = |id: &str| -> f32 {
                    item.treatments
                        .iter()
                        .rev()
                        .find(|(t, _)| !id.is_empty() && t.eq_ignore_ascii_case(id))
                        .map(|(_, v)| *v)
                        .unwrap_or(0.0)
                };
                let v = value(&p.identifier) + value(&p.affliction_type);
                if v != 0.0 {
                    p.treatments.push((item.item.clone(), v));
                }
            }
        }
    }
}

/// The `<SuitableTreatment>` entries of one item (§8).
#[derive(Debug, Clone, PartialEq)]
pub struct ItemTreatments {
    /// Item identifier.
    pub item: String,
    /// (affliction identifier or type, suitability) in document order.
    pub treatments: Vec<(String, f32)>,
}

impl ItemTreatments {
    /// Reads the `<SuitableTreatment>` children of an item element; legacy
    /// `name` attributes are errors.
    pub fn read(item: &str, el: &Element, errors: &mut Vec<String>) -> Self {
        let mut treatments = Vec::new();
        for c in el.children_named("suitabletreatment") {
            let a = Attrs(c);
            if a.has("name") {
                errors.push(format!(
                    "item \"{item}\": <SuitableTreatment name> is not supported; use identifier or type"
                ));
                continue;
            }
            let id = a
                .raw("identifier")
                .or_else(|| a.raw("type"))
                .unwrap_or("")
                .trim();
            if id.is_empty() {
                continue;
            }
            treatments.push((id.to_ascii_lowercase(), a.f32("suitability", 0.0)));
        }
        Self {
            item: item.to_owned(),
            treatments,
        }
    }

    /// The treatment suitability of this item for a prefab: the maximum of
    /// its values for the identifier and for the type (§8, item use).
    pub fn suitability(&self, prefab: &AfflictionPrefab) -> f32 {
        let value = |id: &str| {
            self.treatments
                .iter()
                .rev()
                .find(|(t, _)| !id.is_empty() && t.eq_ignore_ascii_case(id))
                .map(|(_, v)| *v)
                .unwrap_or(0.0)
        };
        value(&prefab.identifier).max(value(&prefab.affliction_type))
    }
}

/// Collects item elements (with their identifier) from an item file root.
fn collect_items<'a>(el: &'a Element, out: &mut Vec<(&'a str, &'a Element)>) {
    if el.is("items") || el.is("override") {
        for c in &el.children {
            collect_items(c, out);
        }
        return;
    }
    if let Some(id) = el
        .attr("identifier")
        .map(str::trim)
        .filter(|i| !i.is_empty())
    {
        out.push((id, el));
    }
}

/// Builds the affliction registry from loaded package files: every
/// `Afflictions` file in load order, the §2.6 identifiers checked (a
/// missing one is a content error of the core package), and the treatment
/// maps filled from the `Item` files' `<SuitableTreatment>` elements (a
/// later definition of an item replaces an earlier one; variants do not
/// inherit treatments yet).
pub fn build_from_reports(reports: &[crate::PackageLoadReport]) -> AfflictionPrefabs {
    let mut files = Vec::new();
    let mut items: Vec<ItemTreatments> = Vec::new();
    let mut item_index: HashMap<String, usize> = HashMap::default();
    let mut item_errors = Vec::new();
    for report in reports {
        for (entry, result) in &report.files {
            let Ok(loaded) = result else { continue };
            let Some(doc) = &loaded.document else {
                continue;
            };
            if entry.kind.eq_ignore_ascii_case("afflictions") {
                files.push(AfflictionFile {
                    root: &doc.root,
                    priority: report.package,
                    file: entry.path.raw().to_owned(),
                });
            } else if entry.kind.eq_ignore_ascii_case("item") {
                let mut list = Vec::new();
                collect_items(&doc.root, &mut list);
                for (id, el) in list {
                    let mut errors = Vec::new();
                    let t = ItemTreatments::read(id, el, &mut errors);
                    item_errors.extend(errors.into_iter().map(|e| (report.package, e)));
                    match item_index.get(&id.to_lowercase()) {
                        Some(&i) => items[i] = t,
                        None => {
                            item_index.insert(id.to_lowercase(), items.len());
                            items.push(t);
                        }
                    }
                }
            }
        }
    }
    let mut out = AfflictionPrefabs::build(&files);
    out.errors.extend(item_errors);
    if !files.is_empty() {
        for id in out.missing_required() {
            out.errors.push((
                0,
                format!("the required affliction \"{id}\" is not defined"),
            ));
        }
    }
    out.set_treatments(&items);
    out
}

#[cfg(test)]
mod tests;
