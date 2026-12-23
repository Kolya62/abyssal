// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Everything outpost and ruin generation reads from content: parameter
//! sets, module files in their numeric-id order, pre-built outpost files,
//! NPC sets and location types.
//!
//! Rules: `docs/specs/outpost-generation.md` §2.

pub mod modules;
pub mod npcs;
pub mod params;

use abyssal_core::collections::HashSet;
use std::sync::Arc;

use modules::SubFile;
use npcs::NpcSets;
use params::{LocationType, OutpostGenerationParams};

use crate::prefab_files::{PrefabSource, Shape, active, sources};
use crate::prefabs::recipes::identifier_hash;

/// The outpost content of the enabled packages.
#[derive(Debug, Clone, Default)]
pub struct OutpostContent {
    /// Outpost parameter sets in prefab order.
    pub params: Vec<Arc<OutpostGenerationParams>>,
    /// Ruin parameter sets in prefab order.
    pub ruin_params: Vec<Arc<OutpostGenerationParams>>,
    /// `OutpostModule` files whose root type is `OutpostModule`, sorted
    /// by numeric id (§2.3).
    pub modules: Vec<SubFile>,
    /// `Outpost` files sorted by numeric id, tutorial outposts excluded
    /// (§3.1 step 2).
    pub outposts: Vec<SubFile>,
    /// NPC sets.
    pub npc_sets: NpcSets,
    /// Location types in prefab order.
    pub location_types: Vec<Arc<LocationType>>,
    /// Wrecks, beacon stations and their inhabitants.
    pub level_subs: crate::level_subs::LevelSubs,
    /// Content errors, with the package priority.
    pub errors: Vec<(usize, String)>,
    /// Duplicate module numeric ids: generation throws (§2.3).
    pub duplicate_module_id: Option<String>,
    /// Every faction identifier (faction layers, §14 step 6).
    pub factions: Vec<String>,
}

/// Numeric ids in prefab order with the collision bump (`xml-reading.md`
/// §4.8).
fn assign_ids(ids: impl Iterator<Item = String>) -> Vec<u32> {
    let mut used = HashSet::default();
    ids.map(|id| {
        let mut n = identifier_hash(&id);
        while !used.insert(n) {
            n = n.wrapping_add(1);
        }
        n
    })
    .collect()
}

fn param_sets(
    files: &[PrefabSource<'_>],
    shape: Shape,
    ruin: bool,
    errors: &mut Vec<(usize, String)>,
) -> Vec<Arc<OutpostGenerationParams>> {
    let mut out: Vec<OutpostGenerationParams> = active(files, shape, errors)
        .into_iter()
        .map(|c| {
            let mut e = Vec::new();
            let p = OutpostGenerationParams::parse(c.element, ruin, &mut e);
            errors.extend(e.into_iter().map(|m| (c.priority, m)));
            p
        })
        .collect();
    let ids = assign_ids(out.iter().map(|p| p.identifier.clone()));
    for (p, id) in out.iter_mut().zip(ids) {
        p.numeric_id = id;
    }
    out.into_iter().map(Arc::new).collect()
}

fn location_types(files: &[PrefabSource<'_>]) -> Vec<Arc<LocationType>> {
    let mut out: Vec<LocationType> = Vec::new();
    for f in files {
        let mut add = |el: &abyssal_xml::Element, is_override: bool| {
            let t = LocationType::parse(el);
            if t.identifier.is_empty() {
                return;
            }
            match out
                .iter_mut()
                .find(|o| o.identifier.eq_ignore_ascii_case(&t.identifier))
            {
                Some(existing) if is_override => *existing = t,
                Some(_) => {}
                None => out.push(t),
            }
        };
        for child in &f.root.children {
            if child.is("override") {
                for c in &child.children {
                    add(c, true);
                }
            } else {
                add(child, false);
            }
        }
    }
    let ids = assign_ids(out.iter().map(|t| t.identifier.clone()));
    for (t, id) in out.iter_mut().zip(ids) {
        t.numeric_id = id;
    }
    out.into_iter().map(Arc::new).collect()
}

fn normalize_path(p: &str) -> String {
    p.replace('\\', "/").trim().to_lowercase()
}

/// Builds the outpost content from the load reports.
pub fn build_from_reports(reports: &[crate::PackageLoadReport]) -> OutpostContent {
    let mut out = OutpostContent::default();
    out.params = param_sets(
        &sources(reports, "outpostconfig"),
        Shape {
            plural: &["outpostgenerationparameters"],
            prefab: "outpostconfig",
            id_attr: "identifier",
        },
        false,
        &mut out.errors,
    );
    out.ruin_params = param_sets(
        &sources(reports, "ruinconfig"),
        Shape {
            plural: &["ruingenerationparameters"],
            prefab: "ruinconfig",
            id_attr: "identifier",
        },
        true,
        &mut out.errors,
    );
    out.location_types = location_types(&sources(reports, "locationtypes"));
    out.factions = crate::factions::build_from_reports(reports)
        .factions
        .iter()
        .map(|f| f.identifier.clone())
        .collect();
    for s in sources(reports, "npcsets") {
        out.npc_sets.add_file(s.root);
    }
    out.level_subs = crate::level_subs::build_from_reports(reports);
    out.errors.append(&mut out.level_subs.errors);
    // Tutorial outposts (any `outpostpath` in a tutorials file).
    let mut tutorial_paths = HashSet::default();
    for s in sources(reports, "tutorials") {
        let mut stack = vec![s.root];
        while let Some(el) = stack.pop() {
            if let Some(p) = el.attr("outpostpath") {
                tutorial_paths.insert(normalize_path(p));
            }
            stack.extend(el.children.iter());
        }
    }
    for report in reports {
        for (entry, result) in &report.files {
            let module = entry.kind.eq_ignore_ascii_case("outpostmodule");
            let outpost = entry.kind.eq_ignore_ascii_case("outpost");
            if !module && !outpost {
                continue;
            }
            let Ok(loaded) = result else { continue };
            let Some(doc) = &loaded.document else {
                continue;
            };
            let file = SubFile::of_report(loaded, report.package, &doc.root);
            if module {
                // Matches original behaviour: other root types are not
                // modules (§2.2).
                if doc.root.attr("type").map(str::trim) == Some("OutpostModule") {
                    out.modules.push(file);
                }
            } else if !tutorial_paths.contains(&normalize_path(entry.path.raw())) {
                out.outposts.push(file);
            }
        }
    }
    out.duplicate_module_id = modules::sort_by_numeric_id(&mut out.modules);
    if let Some(e) = modules::sort_by_numeric_id(&mut out.outposts) {
        out.errors.push((0, e));
    }
    out
}

impl OutpostContent {
    /// Packs the files of modules and level submarines again after a round
    /// was built from some of them ([`SubFile::pack`]).
    pub fn pack(&self) {
        let subs = &self.level_subs;
        let level = subs.wrecks.iter().chain(&subs.beacons).map(|s| &s.file);
        let enemies = subs.enemies.iter().map(|s| &s.file);
        let modules = self.modules.iter().chain(&self.outposts);
        modules.chain(level).chain(enemies).for_each(SubFile::pack);
    }

    /// A location type by identifier.
    pub fn location_type(&self, identifier: &str) -> Option<&Arc<LocationType>> {
        self.location_types
            .iter()
            .find(|t| t.identifier.eq_ignore_ascii_case(identifier))
    }

    /// An outpost parameter set by identifier.
    pub fn params_by_id(&self, identifier: &str) -> Option<&Arc<OutpostGenerationParams>> {
        self.params
            .iter()
            .find(|p| p.identifier.eq_ignore_ascii_case(identifier))
    }
}
