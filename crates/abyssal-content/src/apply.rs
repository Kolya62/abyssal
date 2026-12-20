// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Applying a mod list chosen in the mod menu: core fallback, automatic
//! ordering and refusing packages with fatal errors or missing
//! dependencies. Content (un)loading itself is not done here.
//! Rules: `docs/specs/workshop-menu.md` §7.2 step 5,
//! `docs/specs/content-packages.md` §1.4, §1.4.1, §6.2.

use std::path::Path;

use crate::path::satisfies;
use crate::{ContentPackage, Dependency, PackageOrigin, StoredList};

/// Base of the Workshop page URL used as a dependency's display name when it
/// only lists Workshop ids (`workshop-menu.md` §5.2).
const WORKSHOP_ITEM_URL: &str = "https://steamcommunity.com/sharedfiles/filedetails/?id=";

/// Display name of a dependency (`workshop-menu.md` §5.2): the first DLC app
/// id as text (Abyssal has no DLC catalogue), else the first of `names`,
/// else the Workshop page URL of the first id; empty if it lists nothing.
pub fn dependency_display_name(dependency: &Dependency) -> String {
    if let Some(app) = dependency.steam_app_ids.first() {
        return app.to_string();
    }
    if let Some(name) = dependency.names.first() {
        return name.clone();
    }
    dependency
        .workshop_ids
        .first()
        .map(|id| format!("{WORKSHOP_ITEM_URL}{id}"))
        .unwrap_or_default()
}

/// The state of a package as of its last enabling attempt: what the mod
/// menu markers (`workshop-menu.md` §5.2) are computed from. Callers keep the
/// latest one per package and set [`Self::load_failed`] when loading its
/// content fails (`content-packages.md` §6.3).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct EnablingAttempt {
    /// Indices into the package's `dependencies` of those that were found in
    /// the list it was checked against.
    pub present_dependencies: Vec<usize>,
    /// Display names of the non-optional dependencies that were missing
    /// ([`dependency_display_name`]), in declaration order.
    pub missing_dependencies: Vec<String>,
    /// Loading the package's content failed.
    pub load_failed: bool,
}

impl EnablingAttempt {
    /// Checks the dependencies of `packages[package]` against `list` (indices
    /// into `packages`, the regular packages being enabled). A dependency is
    /// present if any package of the list satisfies it (§1.4).
    pub fn check(package: usize, list: &[usize], packages: &[ContentPackage]) -> Self {
        let mut attempt = Self::default();
        let Some(pkg) = packages.get(package) else {
            return attempt;
        };
        for (i, dependency) in pkg.dependencies.iter().enumerate() {
            let found = list
                .iter()
                .filter_map(|&j| packages.get(j))
                .any(|candidate| satisfies(dependency, candidate));
            if found {
                attempt.present_dependencies.push(i);
            } else if !dependency.optional {
                attempt
                    .missing_dependencies
                    .push(dependency_display_name(dependency));
            }
        }
        attempt
    }
}

/// A package the apply step refused (`content-packages.md` §6.2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusedPackage {
    /// Index into the package list.
    pub package: usize,
    /// Its fatal load errors (empty if refused only for dependencies).
    pub fatal_errors: Vec<String>,
    /// Display names of missing non-optional dependencies.
    pub missing_dependencies: Vec<String>,
}

/// Result of [`apply_mod_list`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppliedList {
    /// The core package to enable.
    pub core: usize,
    /// True if the wanted core had fatal errors (or was not a core package)
    /// and Vanilla is used instead; the original saves its config then.
    pub core_fell_back: bool,
    /// Regular packages to enable, top of the mod list first (auto-ordered
    /// if requested), without the refused ones.
    pub regular: Vec<usize>,
    /// Refused packages in mod list order.
    pub refused: Vec<RefusedPackage>,
    /// Enabling attempt of every regular package that was checked (accepted
    /// and refused), in mod list order: store these for the markers.
    pub attempts: Vec<(usize, EnablingAttempt)>,
    /// Problems worth logging (an order cycle).
    pub notes: Vec<String>,
}

impl AppliedList {
    /// The list to store in the settings for this result.
    pub fn stored_list(
        &self,
        auto_order: bool,
        install_root: &Path,
        packages: &[ContentPackage],
    ) -> StoredList {
        StoredList::from_indices(self.core, &self.regular, auto_order, install_root, packages)
    }
}

/// Applies a mod list (`workshop-menu.md` §7.2 step 5 items 2–4):
///
/// 1. the core: `core`, unless it has fatal errors (or is not a core
///    package), then Vanilla;
/// 2. the regular list (`regular`, UI order, top first; repeated, unknown
///    and core entries are dropped) is auto-ordered if `auto_order` is on
///    (a cycle keeps the order and adds a note);
/// 3. each package with fatal errors or a missing non-optional dependency is
///    refused. Dependencies are checked against the whole ordered list
///    (refused packages included), as the original checks against the list
///    being enabled.
///
/// `fatal_errors(i)` gives the known fatal load errors of `packages[i]`
/// (e.g. [`crate::fatal_load_errors`]); not dependency problems.
pub fn apply_mod_list(
    core: usize,
    regular: &[usize],
    auto_order: bool,
    packages: &[ContentPackage],
    fatal_errors: impl Fn(usize) -> Vec<String>,
) -> AppliedList {
    let vanilla = packages
        .iter()
        .position(|p| p.origin == PackageOrigin::Vanilla);
    let wanted_ok = packages.get(core).is_some_and(|p| p.is_core) && fatal_errors(core).is_empty();
    let is_vanilla = vanilla == Some(core);
    let (core, core_fell_back) = match vanilla {
        Some(v) if !wanted_ok && !is_vanilla => (v, true),
        _ => (core, false),
    };

    let mut list: Vec<usize> = Vec::with_capacity(regular.len());
    for &i in regular {
        if packages.get(i).is_some_and(|p| !p.is_core) && !list.contains(&i) {
            list.push(i);
        }
    }
    let mut notes = Vec::new();
    if auto_order {
        match crate::auto_order(&list, packages) {
            Ok(sorted) => list = sorted,
            Err(cycle) => notes.push(cycle.to_string()),
        }
    }

    let mut accepted = Vec::with_capacity(list.len());
    let mut refused = Vec::new();
    let mut attempts = Vec::with_capacity(list.len());
    for &i in &list {
        let attempt = EnablingAttempt::check(i, &list, packages);
        let errors = fatal_errors(i);
        if errors.is_empty() && attempt.missing_dependencies.is_empty() {
            accepted.push(i);
        } else {
            refused.push(RefusedPackage {
                package: i,
                fatal_errors: errors,
                missing_dependencies: attempt.missing_dependencies.clone(),
            });
        }
        attempts.push((i, attempt));
    }
    AppliedList {
        core,
        core_fell_back,
        regular: accepted,
        refused,
        attempts,
        notes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EnabledSet;
    use abyssal_xml::Document;

    fn pkg(xml: &str, manifest: &str, origin: PackageOrigin) -> ContentPackage {
        let doc = Document::parse(xml).unwrap();
        ContentPackage::from_element(&doc.root, Path::new(manifest), origin)
    }

    /// 0 Vanilla, 1 custom core, 2 Lib, 3 Mod (needs Lib, above it),
    /// 4 Broken (fatal error), 5 NeedsMissing, 6 Optional (missing optional).
    fn packages() -> Vec<ContentPackage> {
        vec![
            pkg(
                r#"<contentpackage name="Vanilla" corepackage="true"/>"#,
                "/game/Content/ContentPackages/Vanilla.xml",
                PackageOrigin::Vanilla,
            ),
            pkg(
                r#"<contentpackage name="My Core" corepackage="true"/>"#,
                "/game/LocalMods/Core/filelist.xml",
                PackageOrigin::Local,
            ),
            pkg(
                r#"<contentpackage name="Lib"/>"#,
                "/game/LocalMods/Lib/filelist.xml",
                PackageOrigin::Local,
            ),
            pkg(
                r#"<contentpackage name="Mod"><Dependency names="Lib" order="Above"/></contentpackage>"#,
                "/game/LocalMods/Mod/filelist.xml",
                PackageOrigin::Local,
            ),
            pkg(
                r#"<contentpackage name="Broken"><Item/></contentpackage>"#,
                "/game/LocalMods/Broken/filelist.xml",
                PackageOrigin::Local,
            ),
            pkg(
                r#"<contentpackage name="NeedsMissing"><Dependency names="Gone, Other"/><Dependency ids="STEAM_WORKSHOP_42"/><Dependency steamappids="3714450" names="DLC"/><Dependency names="Absent" isoptional="true"/></contentpackage>"#,
                "/data/WorkshopMods/Installed/9/filelist.xml",
                PackageOrigin::Workshop,
            ),
            pkg(
                r#"<contentpackage name="Optional"><Dependency names="Absent" isoptional="true"/><Dependency names="Lib"/></contentpackage>"#,
                "/game/LocalMods/Optional/filelist.xml",
                PackageOrigin::Local,
            ),
        ]
    }

    fn manifest_errors(packages: &[ContentPackage]) -> impl Fn(usize) -> Vec<String> + '_ {
        move |i| packages[i].fatal_errors.clone()
    }

    #[test]
    fn auto_orders_and_refuses() {
        let p = packages();
        let applied = apply_mod_list(0, &[2, 3, 4, 5, 6], true, &p, manifest_errors(&p));
        assert_eq!(applied.core, 0);
        assert!(!applied.core_fell_back);
        // Mod goes above Lib; Broken and NeedsMissing are refused.
        assert_eq!(applied.regular, [3, 2, 6]);
        let refused: Vec<usize> = applied.refused.iter().map(|r| r.package).collect();
        assert_eq!(refused, [4, 5]);
        assert_eq!(applied.refused[0].fatal_errors.len(), 1);
        assert!(applied.refused[0].missing_dependencies.is_empty());
        assert_eq!(
            applied.refused[1].missing_dependencies,
            [
                "Gone".to_owned(),
                format!("{WORKSHOP_ITEM_URL}42"),
                "3714450".to_owned()
            ]
        );
        assert_eq!(applied.attempts.len(), 5);
        let optional = &applied.attempts.iter().find(|(i, _)| *i == 6).unwrap().1;
        assert_eq!(optional.present_dependencies, [1]);
        assert!(optional.missing_dependencies.is_empty());
    }

    #[test]
    fn without_auto_order_the_ui_order_is_kept() {
        let p = packages();
        let applied = apply_mod_list(0, &[2, 3, 2, 0, 99], false, &p, manifest_errors(&p));
        assert_eq!(
            applied.regular,
            [2, 3],
            "repeats, cores and unknown indices dropped"
        );
        assert!(applied.refused.is_empty());
    }

    #[test]
    fn dependencies_are_checked_against_the_new_list() {
        let p = packages();
        // Lib is not in the list: Mod and Optional are refused.
        let applied = apply_mod_list(0, &[3, 6], true, &p, manifest_errors(&p));
        assert!(applied.regular.is_empty());
        assert_eq!(applied.refused[0].missing_dependencies, ["Lib"]);
    }

    #[test]
    fn broken_core_falls_back_to_vanilla() {
        let p = packages();
        let errors = |i: usize| {
            if i == 1 {
                vec!["content failed".to_owned()]
            } else {
                Vec::new()
            }
        };
        let applied = apply_mod_list(1, &[], true, &p, errors);
        assert_eq!((applied.core, applied.core_fell_back), (0, true));
        let applied = apply_mod_list(1, &[], true, &p, |_| Vec::new());
        assert_eq!((applied.core, applied.core_fell_back), (1, false));
        let applied = apply_mod_list(2, &[], true, &p, |_| Vec::new());
        assert_eq!(
            (applied.core, applied.core_fell_back),
            (0, true),
            "a regular package is not a core"
        );
    }

    #[test]
    fn stored_result_resolves_to_the_same_list() {
        let p = packages();
        let root = Path::new("/game");
        let applied = apply_mod_list(1, &[2, 3], true, &p, |_| Vec::new());
        let stored = applied.stored_list(true, root, &p);
        assert_eq!(
            stored.core.path.as_deref(),
            Some("LocalMods/Core/filelist.xml")
        );
        let set = EnabledSet::resolve(Some(&stored), root, &p).unwrap();
        assert_eq!((set.core, set.regular), (1, vec![3, 2]));
    }

    #[test]
    fn display_names() {
        let p = packages();
        let names: Vec<String> = p[5]
            .dependencies
            .iter()
            .map(dependency_display_name)
            .collect();
        assert_eq!(
            names,
            [
                "Gone".to_owned(),
                format!("{WORKSHOP_ITEM_URL}42"),
                "3714450".to_owned(),
                "Absent".to_owned()
            ]
        );
        assert_eq!(dependency_display_name(&Dependency::default()), "");
    }
}
