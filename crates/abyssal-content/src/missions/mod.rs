// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Mission prefabs: `Missions` files with overrides and variants. Mission
//! instances and where they are offered belong to `abyssal-world`; playing
//! a mission is not implemented yet.
//!
//! Rules: `docs/specs/missions.md` §2; `docs/specs/content-packages.md`
//! §5.2 (overrides), §5.3 (variants).

pub mod prefab;
pub mod texts;

#[cfg(test)]
mod tests;

use abyssal_core::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use abyssal_xml::Element;
use abyssal_xml::variant::{merge_variant, parent_identifier};

pub use prefab::{
    AllowedConnection, CompletionCondition, MissionClass, MissionPackage, MissionPrefab,
    MissionSprite, ReputationReward, SpriteFiles,
};

use crate::events::Issues;

/// One `Missions` file of a package.
pub struct MissionSource<'a> {
    /// Root element.
    pub root: &'a Element,
    /// Load priority: the package's position in the load order (lower =
    /// higher priority).
    pub priority: usize,
    /// The package.
    pub package: MissionPackage,
    /// Folder of the file, as a content path.
    pub folder: String,
    /// Content path → existing file.
    pub resolve: &'a dyn Fn(&str) -> Option<PathBuf>,
}

/// Every active mission prefab.
#[derive(Debug, Default)]
pub struct MissionContent {
    /// Prefabs in load order.
    pub prefabs: Vec<Arc<MissionPrefab>>,
    /// Lower-case identifier → index.
    by_id: HashMap<String, usize>,
    /// Errors with the package priority they belong to.
    pub errors: Vec<(usize, String)>,
    /// Warnings.
    pub warnings: Vec<(usize, String)>,
}

/// A prefab element found in a file.
#[derive(Clone, Copy)]
struct Candidate<'a> {
    element: &'a Element,
    identifier: &'a str,
    is_override: bool,
    source: usize,
}

fn collect<'a>(
    el: &'a Element,
    source: usize,
    is_override: bool,
    root: bool,
    out: &mut Vec<Candidate<'a>>,
    clears: &mut bool,
    errors: &mut Vec<String>,
) {
    if el.is("override") || el.is("missions") {
        let ov = is_override || el.is("override");
        for c in &el.children {
            collect(c, source, ov, false, out, clears, errors);
        }
    } else if el.is("clear") {
        *clears = true;
    } else if root && el.attr("identifier").is_none() {
        errors.push(format!("invalid root element <{}>", el.name));
    } else {
        // Every other element is a mission, whatever its name (§2.1).
        let identifier = el.attr("identifier").unwrap_or("").trim();
        if identifier.is_empty() {
            errors.push(format!(
                "mission <{}> on line {} has no identifier",
                el.name, el.line
            ));
            return;
        }
        out.push(Candidate {
            element: el,
            identifier,
            is_override,
            source,
        });
    }
}

/// The prefab's merged element and the source whose folder its textures
/// are relative to (the parent's for a variant, §2.7).
fn merged(
    key: &str,
    active: &HashMap<String, Candidate<'_>>,
    files: &[MissionSource<'_>],
    depth: usize,
) -> Result<(Element, usize), String> {
    let c = active
        .get(key)
        .ok_or_else(|| format!("the parent mission \"{key}\" does not exist"))?;
    let Some(parent) = parent_identifier(c.element) else {
        return Ok((c.element.clone(), c.source));
    };
    let parent = parent.to_lowercase();
    // A chain longer than the number of prefabs is a cycle.
    if depth > active.len() {
        return Err(format!("variant cycle through \"{parent}\""));
    }
    let (base, _) = merged(&parent, active, files, depth + 1)?;
    let source = active.get(&parent).map_or(c.source, |p| p.source);
    let (own, from) = (&files[c.source].package, &files[source].package);
    let pin = (own.name != from.name).then_some(from.name.as_str());
    Ok((merge_variant(&base, c.element, pin), source))
}

impl MissionContent {
    /// Builds the prefabs from the files in load order.
    pub fn build(files: &[MissionSource<'_>]) -> Self {
        let mut out = Self::default();
        let mut candidates = Vec::new();
        let mut floor: Option<usize> = None;
        for (i, f) in files.iter().enumerate() {
            let (mut clears, mut errors) = (false, Vec::new());
            collect(
                f.root,
                i,
                false,
                true,
                &mut candidates,
                &mut clears,
                &mut errors,
            );
            out.errors
                .extend(errors.into_iter().map(|e| (f.priority, e)));
            if clears {
                floor = Some(floor.map_or(f.priority, |x| x.max(f.priority)));
            }
        }
        // The active prefab per identifier (`content-packages.md` §5.2): the
        // override of the lowest priority index, else the first base.
        let mut order: Vec<String> = Vec::new();
        let mut active: HashMap<String, Candidate<'_>> = HashMap::default();
        for c in candidates {
            let priority = files[c.source].priority;
            if floor.is_some_and(|f| priority < f) {
                continue;
            }
            let key = c.identifier.to_lowercase();
            match active.get(&key) {
                None => {
                    order.push(key.clone());
                    active.insert(key, c);
                }
                Some(old) if c.is_override => {
                    if !old.is_override || priority < files[old.source].priority {
                        active.insert(key, c);
                    }
                }
                Some(old) if !old.is_override => out.errors.push((
                    priority,
                    format!(
                        "a mission with the identifier \"{}\" already exists; try overriding",
                        c.identifier
                    ),
                )),
                Some(_) => {}
            }
        }
        let mut issues = Issues::default();
        for key in &order {
            let Some(c) = active.get(key) else { continue };
            issues.priority = files[c.source].priority;
            let (element, base) = match merged(key, &active, files, 0) {
                Ok(m) => m,
                Err(e) => {
                    issues.error(format!("mission \"{}\": {e}", c.identifier));
                    continue;
                }
            };
            let own = &files[c.source];
            let sprites = SpriteFiles {
                folder: &files[base].folder,
                resolve: own.resolve,
            };
            out.prefabs.push(Arc::new(MissionPrefab::parse(
                &element,
                c.identifier,
                own.package.clone(),
                &sprites,
                &mut issues,
            )));
        }
        out.errors.append(&mut issues.errors);
        out.warnings.append(&mut issues.warnings);
        let ids = crate::jobs::assign_numeric_ids(out.prefabs.iter().map(|p| &*p.identifier));
        for (i, (p, id)) in out.prefabs.iter_mut().zip(ids).enumerate() {
            if let Some(p) = Arc::get_mut(p) {
                p.numeric_id = id;
            }
            out.by_id.insert(p.identifier.to_lowercase(), i);
        }
        out
    }

    /// No mission content was loaded.
    pub fn is_empty(&self) -> bool {
        self.prefabs.is_empty()
    }

    /// A prefab by identifier.
    pub fn get(&self, identifier: &str) -> Option<&Arc<MissionPrefab>> {
        self.by_id
            .get(&identifier.trim().to_lowercase())
            .and_then(|i| self.prefabs.get(*i))
    }

    /// The prefabs with a tag, by numeric id (the order of every weighted
    /// pick, `random.md` §3.5).
    pub fn with_tag(&self, tag: &str) -> Vec<&Arc<MissionPrefab>> {
        let mut v: Vec<_> = self.prefabs.iter().filter(|p| p.has_tag(tag)).collect();
        v.sort_by_key(|p| p.numeric_id);
        v
    }
}

/// Builds the mission prefabs from the load reports of the enabled packages
/// (`selected[i]` is the package of the report with `package == i`).
pub fn build_from_reports(
    selected: &[crate::ContentPackage],
    reports: &[crate::PackageLoadReport],
    installed: &[crate::ContentPackage],
    install_root: &std::path::Path,
    resolver: &abyssal_platform::CaseInsensitiveResolver,
) -> MissionContent {
    type Resolver<'a> = Box<dyn Fn(&str) -> Option<PathBuf> + 'a>;
    let resolvers: Vec<Resolver<'_>> = selected
        .iter()
        .map(|owner| {
            let f: Resolver<'_> = Box::new(move |raw: &str| {
                let wanted = crate::ContentPath::new(raw)
                    .resolve(owner, install_root, installed)
                    .ok()?;
                resolver.resolve(&wanted).map(|r| r.path)
            });
            f
        })
        .collect();
    let mut files = Vec::new();
    for report in reports {
        let (Some(owner), Some(resolve)) =
            (selected.get(report.package), resolvers.get(report.package))
        else {
            continue;
        };
        for (entry, result) in &report.files {
            if !entry.kind.eq_ignore_ascii_case("missions") {
                continue;
            }
            let Ok(loaded) = result else { continue };
            let Some(doc) = &loaded.document else {
                continue;
            };
            let raw = entry.path.raw().replace('\\', "/");
            files.push(MissionSource {
                root: &doc.root,
                priority: report.package,
                package: MissionPackage::of(owner),
                folder: raw.rsplit_once('/').map_or("", |(d, _)| d).to_owned(),
                resolve: resolve.as_ref(),
            });
        }
    }
    MissionContent::build(&files)
}
