// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Event content: `RandomEvents` files (standalone event prefabs, event
//! sets with their inline prefabs, event sprites) and
//! `EventManagerSettings` files, with the scripted events' action trees
//! parsed into [`actions::ActionDef`]s. Running events is the
//! simulation's (`abyssal-sim::sim::events`).
//!
//! Rules: `docs/specs/events.md` §2 (content, registries, collection
//! order), §9.2 (scripted event structure), §10.1/§10.9/§10.10 (monster,
//! artifact, malfunction attributes); `docs/specs/event-actions.md` §1
//! (building actions).

pub mod actions;
pub mod prefab;
pub mod set;
pub mod traitor;

#[cfg(test)]
mod tests;

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_xml::Element;

pub use actions::{ActionDef, ActionKind, ActionSupport};
pub use prefab::{EventKind, EventPrefab, MonsterDef, ScriptedDef};
pub use set::{EventSet, SetEntry};
pub use traitor::TraitorDef;

use crate::prefabs::attrs::f32_or;

/// One `RandomEvents` (or `EventManagerSettings`) file of a package.
#[derive(Debug, Clone, Copy)]
pub struct EventSource<'a> {
    /// Root element.
    pub root: &'a Element,
    /// Load priority: the package's position in the load order (lower =
    /// higher priority), as in [`crate::prefab_files::PrefabSource`].
    pub priority: usize,
    /// Package name (identifiers of unnamed root sets, §2.4).
    pub package: &'a str,
    /// File path as written in the manifest (same use).
    pub path: &'a str,
    /// The package is a core package (an unnamed root set is fatal there).
    pub core: bool,
}

/// One event manager settings prefab (§2.7).
#[derive(Debug, Clone, PartialEq)]
pub struct EventManagerSettings {
    /// The element name.
    pub identifier: String,
    /// `EventThresholdIncrease` (per second).
    pub threshold_increase: f32,
    /// `DefaultEventThreshold`.
    pub default_threshold: f32,
    /// `EventCooldown` (s).
    pub cooldown: f32,
    /// `MinLevelDifficulty`.
    pub min_difficulty: f32,
    /// `MaxLevelDifficulty`.
    pub max_difficulty: f32,
    /// `FreezeDurationWhenCrewAway` (s).
    pub freeze_when_crew_away: f32,
}

impl EventManagerSettings {
    fn parse(el: &Element) -> Self {
        Self {
            identifier: el.name.clone(),
            threshold_increase: f32_or(el, "eventthresholdincrease", 0.0005),
            default_threshold: f32_or(el, "defaulteventthreshold", 0.2),
            cooldown: f32_or(el, "eventcooldown", 360.0),
            min_difficulty: f32_or(el, "minleveldifficulty", 0.0),
            max_difficulty: f32_or(el, "maxleveldifficulty", 100.0),
            freeze_when_crew_away: f32_or(el, "freezedurationwhencrewaway", 600.0),
        }
    }
}

/// Every loaded event prefab, set, sprite and settings prefab.
#[derive(Debug, Default)]
pub struct EventContent {
    /// Standalone event prefabs (overrides applied), collection order.
    pub prefabs: Vec<Arc<EventPrefab>>,
    /// Root event sets (overrides applied), collection order.
    pub sets: Vec<Arc<EventSet>>,
    /// Event sprite identifiers (`EventSprites` children), load order.
    pub sprites: Vec<String>,
    /// The same sprites' drawing data, in the same order.
    pub sprite_defs: Vec<EventSpriteDef>,
    /// Settings prefabs ordered "by difficulty" (§2.7).
    pub settings: Vec<EventManagerSettings>,
    /// The all-event-prefab registry (§2.5): lower-cased identifier → prefab
    /// (standalone first, then inline prefabs of the sets).
    all: HashMap<String, Arc<EventPrefab>>,
    /// The same prefabs in registry order (tag lookups walk it).
    all_order: Vec<Arc<EventPrefab>>,
    /// Errors with the package priority they belong to.
    pub errors: Vec<(usize, String)>,
    /// Warnings (never change behaviour).
    pub warnings: Vec<(usize, String)>,
}

/// An event sprite's drawing data (`events.md` §2.6), for the dialog's
/// background icon (`event-actions.md` §5.6).
#[derive(Debug, Clone, PartialEq)]
pub struct EventSpriteDef {
    /// `identifier`.
    pub identifier: String,
    /// `texture` as written (a content path).
    pub texture: String,
    /// `sourcerect` (x, y, width, height); `None` = the whole texture.
    pub source: Option<[f32; 4]>,
    /// `origin` (relative, default centre).
    pub origin: [f32; 2],
}

impl EventSpriteDef {
    fn parse(el: &Element, identifier: &str) -> Self {
        let source = el.attr("sourcerect").and_then(|v| {
            let n: Vec<f32> = v
                .split(',')
                .filter_map(|x| x.trim().parse::<f32>().ok())
                .collect();
            (n.len() == 4).then(|| [n[0], n[1], n[2], n[3]])
        });
        let origin = el
            .attr("origin")
            .and_then(|v| abyssal_xml::values::parse_vec2(v).ok())
            .unwrap_or([0.5, 0.5]);
        Self {
            identifier: identifier.to_owned(),
            texture: el.attr("texture").unwrap_or("").trim().to_owned(),
            source,
            origin,
        }
    }
}

/// A candidate found in a file, before override resolution.
struct Candidate<'a> {
    element: &'a Element,
    priority: usize,
    is_override: bool,
    identifier: String,
    source: EventSource<'a>,
    /// Indices of the set element and its ancestors below the root,
    /// outermost first (generated identifiers of unnamed root sets).
    path: Vec<usize>,
}

#[derive(Default)]
struct Found<'a> {
    prefabs: Vec<Candidate<'a>>,
    sets: Vec<Candidate<'a>>,
    sprites: Vec<(usize, EventSpriteDef)>,
    clears: Vec<usize>,
}

fn collect<'a>(
    el: &'a Element,
    source: EventSource<'a>,
    is_override: bool,
    path: &mut Vec<usize>,
    found: &mut Found<'a>,
    errors: &mut Vec<(usize, String)>,
) {
    let p = source.priority;
    if el.is("randomevents") || el.is("override") {
        let ov = is_override || el.is("override");
        for (i, child) in el.children.iter().enumerate() {
            path.push(i);
            collect(child, source, ov, path, found, errors);
            path.pop();
        }
    } else if el.is("eventprefabs") {
        for child in &el.children {
            let id = child.attr("identifier").unwrap_or("").trim().to_owned();
            if id.is_empty() {
                errors.push((
                    p,
                    format!(
                        "event prefab <{}> on line {} has no identifier",
                        child.name, child.line
                    ),
                ));
                continue;
            }
            found.prefabs.push(Candidate {
                element: child,
                priority: p,
                is_override,
                identifier: id,
                source,
                path: Vec::new(),
            });
        }
    } else if el.is("eventsprites") {
        for child in &el.children {
            let id = child.attr("identifier").unwrap_or("").trim();
            if !id.is_empty() {
                found.sprites.push((p, EventSpriteDef::parse(child, id)));
            }
        }
    } else if el.is("eventset") {
        let id = el.attr("identifier").unwrap_or("").trim().to_owned();
        found.sets.push(Candidate {
            element: el,
            priority: p,
            is_override,
            identifier: id,
            source,
            path: path.clone(),
        });
    } else if el.is("clear") {
        found.clears.push(p);
    } else {
        errors.push((
            p,
            format!(
                "invalid RandomEventsFile element <{}> on line {}",
                el.name, el.line
            ),
        ));
    }
}

/// Override resolution of a prefab collection (`content-packages.md`
/// §5.2): per identifier the override of the lowest priority index, else
/// the first base; a second base is an error.
fn resolve<'a>(
    candidates: Vec<Candidate<'a>>,
    floor: Option<usize>,
    what: &str,
    errors: &mut Vec<(usize, String)>,
) -> Vec<Candidate<'a>> {
    let mut order: Vec<String> = Vec::new();
    let mut chosen: HashMap<String, Candidate<'a>> = HashMap::default();
    for c in candidates {
        if floor.is_some_and(|f| c.priority < f) {
            continue;
        }
        let key = c.identifier.to_lowercase();
        match chosen.get(&key) {
            None => {
                order.push(key.clone());
                chosen.insert(key, c);
            }
            Some(existing) => {
                if c.is_override {
                    if !existing.is_override || c.priority < existing.priority {
                        chosen.insert(key, c);
                    }
                } else if !existing.is_override {
                    errors.push((
                        c.priority,
                        format!(
                            "an {what} with the identifier \"{}\" already exists; try overriding",
                            c.identifier
                        ),
                    ));
                }
            }
        }
    }
    order
        .into_iter()
        .filter_map(|k| chosen.remove(&k))
        .collect()
}

impl EventContent {
    /// Builds the content from `RandomEvents` and `EventManagerSettings`
    /// files (each list in load order).
    pub fn build(random_events: &[EventSource<'_>], settings: &[EventSource<'_>]) -> Self {
        let mut out = Self::default();
        let mut found = Found::default();
        for s in random_events {
            let mut path = Vec::new();
            collect(s.root, *s, false, &mut path, &mut found, &mut out.errors);
        }
        let floor = found.clears.iter().copied().max();
        let Found {
            prefabs,
            sets,
            sprites,
            ..
        } = found;
        let mut issues = Issues::default();
        for c in resolve(prefabs, floor, "event prefab", &mut out.errors) {
            issues.priority = c.priority;
            let prefab = EventPrefab::parse(c.element, &c.identifier, true, &mut issues);
            out.prefabs.push(Arc::new(prefab));
        }
        // Root sets: unnamed ones get generated identifiers first (§2.4).
        let mut named = Vec::new();
        for mut c in sets {
            if c.identifier.is_empty() {
                if c.source.core {
                    out.errors.push((
                        c.priority,
                        format!(
                            "{}: an event set on line {} has no identifier (fatal in a core package)",
                            c.source.path, c.element.line
                        ),
                    ));
                    continue;
                }
                out.warnings.push((
                    c.priority,
                    format!(
                        "{}: an event set on line {} has no identifier",
                        c.source.path, c.element.line
                    ),
                ));
                let mut id = format!("{}-{}", c.source.package, c.source.path);
                for i in &c.path {
                    id.push_str(&format!("-{i}"));
                }
                c.identifier = id;
            }
            named.push(c);
        }
        for c in resolve(named, floor, "event set", &mut out.errors) {
            issues.priority = c.priority;
            let set = EventSet::parse(c.element, None, &c.identifier, &out.prefabs, &mut issues);
            out.sets.push(Arc::new(set));
        }
        out.errors.append(&mut issues.errors);
        out.warnings.append(&mut issues.warnings);
        out.sprite_defs = sprites
            .into_iter()
            .filter(|(p, _)| floor.is_none_or(|f| *p >= f))
            .map(|(_, d)| d)
            .collect();
        out.sprites = out
            .sprite_defs
            .iter()
            .map(|d| d.identifier.clone())
            .collect();
        // Settings (§2.7).
        for s in settings {
            let children: Vec<&Element> = if s.root.is("eventmanagersettings") {
                s.root.children.iter().collect()
            } else {
                vec![s.root]
            };
            for el in children {
                out.settings.push(EventManagerSettings::parse(el));
            }
        }
        // Ordered by (min + max) / 2; ties keep load order (the numeric
        // prefab id follows load order).
        out.settings.sort_by(|a, b| {
            let ka = (a.min_difficulty + a.max_difficulty) / 2.0;
            let kb = (b.min_difficulty + b.max_difficulty) / 2.0;
            ka.total_cmp(&kb)
        });
        out.rebuild_registry();
        out
    }

    /// The all-event-prefab registry (§2.5): standalone prefabs first, then
    /// inline prefabs of every root set depth-first; the first prefab with
    /// an identifier wins.
    fn rebuild_registry(&mut self) {
        let mut all: HashMap<String, Arc<EventPrefab>> = HashMap::default();
        let mut order = Vec::new();
        let mut add = |p: &Arc<EventPrefab>| {
            let key = p.identifier.to_lowercase();
            if let std::collections::hash_map::Entry::Vacant(v) = all.entry(key) {
                v.insert(Arc::clone(p));
                order.push(Arc::clone(p));
            }
        };
        for p in &self.prefabs {
            add(p);
        }
        fn walk(set: &EventSet, add: &mut dyn FnMut(&Arc<EventPrefab>)) {
            for e in &set.entries {
                for p in &e.prefabs {
                    add(p);
                }
            }
            for c in &set.children {
                walk(c, add);
            }
        }
        for s in &self.sets {
            walk(s, &mut add);
        }
        self.all = all;
        self.all_order = order;
    }

    /// An event prefab by identifier (the all-prefab registry, §2.5).
    pub fn prefab(&self, identifier: &str) -> Option<&Arc<EventPrefab>> {
        self.all.get(&identifier.to_lowercase())
    }

    /// Every registered prefab whose tags contain `tag`, in registry order.
    pub fn prefabs_with_tag(&self, tag: &str) -> Vec<&Arc<EventPrefab>> {
        self.all_order
            .iter()
            .filter(|p| p.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)))
            .collect()
    }

    /// Every registered prefab in registry order.
    pub fn all_prefabs(&self) -> &[Arc<EventPrefab>] {
        &self.all_order
    }

    /// The first event sprite with this identifier in load order (vanilla
    /// identifiers are unique; `events.md` §2.6 names no override rule).
    pub fn sprite(&self, identifier: &str) -> Option<&EventSpriteDef> {
        self.sprite_defs
            .iter()
            .find(|s| s.identifier.eq_ignore_ascii_case(identifier))
    }

    /// Whether an event sprite with this identifier exists.
    pub fn has_sprite(&self, identifier: &str) -> bool {
        self.sprites
            .iter()
            .any(|s| s.eq_ignore_ascii_case(identifier))
    }
}

/// Collected load issues.
#[derive(Debug, Default)]
pub struct Issues {
    /// Package priority of what is being parsed.
    pub priority: usize,
    /// Errors.
    pub errors: Vec<(usize, String)>,
    /// Warnings.
    pub warnings: Vec<(usize, String)>,
}

impl Issues {
    /// Records an error.
    pub fn error(&mut self, message: String) {
        self.errors.push((self.priority, message));
    }

    /// Records a warning.
    pub fn warn(&mut self, message: String) {
        self.warnings.push((self.priority, message));
    }
}

/// Builds the event content from the load reports of the enabled packages
/// (`selected[i]` is the package of the report with `package == i`).
pub fn build_from_reports(
    selected: &[crate::ContentPackage],
    reports: &[crate::PackageLoadReport],
) -> EventContent {
    let mut random = Vec::new();
    let mut settings = Vec::new();
    for report in reports {
        let Some(owner) = selected.get(report.package) else {
            continue;
        };
        for (entry, result) in &report.files {
            let list = if entry.kind.eq_ignore_ascii_case("randomevents") {
                &mut random
            } else if entry.kind.eq_ignore_ascii_case("eventmanagersettings") {
                &mut settings
            } else {
                continue;
            };
            let Ok(loaded) = result else { continue };
            let Some(doc) = &loaded.document else {
                continue;
            };
            list.push(EventSource {
                root: &doc.root,
                priority: report.package,
                package: &owner.name,
                path: entry.path.raw(),
                core: owner.is_core,
            });
        }
    }
    EventContent::build(&random, &settings)
}
