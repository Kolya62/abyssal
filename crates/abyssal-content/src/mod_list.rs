// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Helpers for the mod list UI: stable ordering inside each package source,
//! the order of the core dropdown and the disabled list, search and the
//! file-type filters.
//! Rules: `docs/specs/workshop-menu.md` §5.1, §5.6, §12.5.

use std::cmp::Ordering;

use crate::{ContentPackage, PackageOrigin};

/// Content types counted as submarine files by the `ShowOnlySubs` filter
/// (`content-packages.md` §2.1).
pub const SUBMARINE_FILE_TYPES: &[&str] = &[
    "Submarine",
    "Outpost",
    "OutpostModule",
    "Wreck",
    "BeaconStation",
    "NonPlayerSubmarine",
    "EnemySubmarine",
];

/// Content type accepted by the `ShowOnlyItemAssemblies` filter.
pub const ITEM_ASSEMBLY_TYPE: &str = "ItemAssembly";

/// Folds one character for case-insensitive comparison the way .NET's
/// ordinal-ignore-case comparison does: the simple (one-to-one) uppercase
/// mapping, no culture rules. Characters whose uppercase form is more than
/// one character (e.g. `ß`) stay as they are.
fn fold_char(c: char) -> char {
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(u), None) => u,
        _ => c,
    }
}

/// `text` with every character folded by [`fold_char`]. Folding is one
/// character to one character, so substring tests on folded text match
/// substring tests on the original text.
pub(crate) fn fold(text: &str) -> String {
    text.chars().map(fold_char).collect()
}

/// Ordinal, case-insensitive equality (see [`fold_char`]).
pub(crate) fn eq_ignore_case(a: &str, b: &str) -> bool {
    a.chars().count() == b.chars().count()
        && a.chars()
            .zip(b.chars())
            .all(|(x, y)| fold_char(x) == fold_char(y))
}

/// Search match of §5.6: the package's primary name (not its alt names)
/// contains `search`, compared ordinal case-insensitively (simple uppercase
/// mapping per character, like .NET's `OrdinalIgnoreCase`; no trimming).
/// Empty search text matches everything.
pub fn name_matches(name: &str, search: &str) -> bool {
    search.is_empty() || fold(name).contains(&fold(search))
}

/// Abyssal's stable order inside one package source (§12.5; the original
/// uses hash-set order): name case-insensitively, then name ordinally, then
/// manifest path.
pub fn compare_in_source(a: &ContentPackage, b: &ContentPackage) -> Ordering {
    fold(&a.name)
        .cmp(&fold(&b.name))
        .then_with(|| a.name.cmp(&b.name))
        .then_with(|| a.manifest.cmp(&b.manifest))
}

/// Indices of `packages` from `origins` (in that source order), filtered by
/// `keep`, each source in the stable order of [`compare_in_source`].
fn by_source(
    packages: &[ContentPackage],
    origins: &[PackageOrigin],
    keep: impl Fn(usize, &ContentPackage) -> bool,
) -> Vec<usize> {
    let mut out = Vec::new();
    for &origin in origins {
        let start = out.len();
        out.extend(
            packages
                .iter()
                .enumerate()
                .filter(|&(i, p)| p.origin == origin && keep(i, p))
                .map(|(i, _)| i),
        );
        out[start..].sort_by(|&a, &b| compare_in_source(&packages[a], &packages[b]));
    }
    out
}

/// Core dropdown entries (§5.1 step 3): core packages in the order Vanilla,
/// local, Workshop (DLC core packages are never offered).
pub fn core_order(packages: &[ContentPackage]) -> Vec<usize> {
    by_source(
        packages,
        &[
            PackageOrigin::Vanilla,
            PackageOrigin::Local,
            PackageOrigin::Workshop,
        ],
        |_, p| p.is_core,
    )
}

/// Disabled-list entries (§5.1 step 5): every regular package not in
/// `enabled`, in the order local, Workshop, DLC.
pub fn disabled_order(packages: &[ContentPackage], enabled: &[usize]) -> Vec<usize> {
    by_source(
        packages,
        &[
            PackageOrigin::Local,
            PackageOrigin::Workshop,
            PackageOrigin::Dlc,
        ],
        |i, p| !p.is_core && !enabled.contains(&i),
    )
}

/// The file-type filters of the filter popup (§5.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FileTypeFilter {
    /// `ShowOnlySubs` ticked.
    pub only_subs: bool,
    /// `ShowOnlyItemAssemblies` ticked.
    pub only_item_assemblies: bool,
}

impl FileTypeFilter {
    /// Whether `package` stays visible. Every file counts, file groups
    /// included; a package with no files always passes. Both ticked: every
    /// file must be a submarine file or an item assembly.
    pub fn passes(self, package: &ContentPackage) -> bool {
        let is_sub = |kind: &str| {
            SUBMARINE_FILE_TYPES
                .iter()
                .any(|t| t.eq_ignore_ascii_case(kind))
        };
        let is_assembly = |kind: &str| kind.eq_ignore_ascii_case(ITEM_ASSEMBLY_TYPE);
        let all = |accept: &dyn Fn(&str) -> bool| package.files.iter().all(|f| accept(&f.kind));
        match (self.only_subs, self.only_item_assemblies) {
            (false, false) => true,
            (true, false) => all(&is_sub),
            (false, true) => all(&is_assembly),
            (true, true) => all(&|k| is_sub(k) || is_assembly(k)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;
    use std::path::Path;

    fn pkg(name: &str, core: bool, origin: PackageOrigin, manifest: &str) -> ContentPackage {
        pkg_with(name, core, origin, manifest, "")
    }

    fn pkg_with(
        name: &str,
        core: bool,
        origin: PackageOrigin,
        manifest: &str,
        body: &str,
    ) -> ContentPackage {
        let xml = format!(
            r#"<contentpackage name="{name}" corepackage="{core}">{body}</contentpackage>"#
        );
        let doc = Document::parse(&xml).unwrap();
        ContentPackage::from_element(&doc.root, Path::new(manifest), origin)
    }

    fn names(packages: &[ContentPackage], indices: &[usize]) -> Vec<String> {
        indices.iter().map(|&i| packages[i].name.clone()).collect()
    }

    #[test]
    fn core_order_is_vanilla_local_workshop() {
        let p = vec![
            pkg("W Core", true, PackageOrigin::Workshop, "/w/1/filelist.xml"),
            pkg("b core", true, PackageOrigin::Local, "/l/b/filelist.xml"),
            pkg("Regular", false, PackageOrigin::Local, "/l/r/filelist.xml"),
            pkg("A Core", true, PackageOrigin::Local, "/l/a/filelist.xml"),
            pkg("Vanilla", true, PackageOrigin::Vanilla, "/v.xml"),
        ];
        assert_eq!(
            names(&p, &core_order(&p)),
            ["Vanilla", "A Core", "b core", "W Core"]
        );
    }

    #[test]
    fn disabled_order_is_local_workshop_dlc_with_stable_sort() {
        let p = vec![
            pkg("Vanilla", true, PackageOrigin::Vanilla, "/v.xml"),
            pkg("DLC", false, PackageOrigin::Dlc, "/d/filelist.xml"),
            pkg("zeta", false, PackageOrigin::Workshop, "/w/2/filelist.xml"),
            pkg("Alpha", false, PackageOrigin::Workshop, "/w/1/filelist.xml"),
            pkg("mod", false, PackageOrigin::Local, "/l/b/filelist.xml"),
            pkg("Mod", false, PackageOrigin::Local, "/l/c/filelist.xml"),
            pkg("Mod", false, PackageOrigin::Local, "/l/a/filelist.xml"),
            pkg("Enabled", false, PackageOrigin::Local, "/l/e/filelist.xml"),
        ];
        let order = disabled_order(&p, &[7]);
        // Same folded name: ordinal ("Mod" < "mod"), then path.
        assert_eq!(order, [6, 5, 4, 3, 2, 1]);
        assert_eq!(
            names(&p, &order),
            ["Mod", "Mod", "mod", "Alpha", "zeta", "DLC"]
        );
    }

    #[test]
    fn search_matches_primary_name_ignoring_case() {
        assert!(name_matches("Anything", ""));
        assert!(name_matches("Dynamic Europa", "europa"));
        assert!(name_matches("Dynamic Europa", "C EU"));
        assert!(!name_matches("Dynamic Europa", " europa "), "no trimming");
        assert!(name_matches("Подлодки", "ПОД"), "non-ASCII letters fold");
        assert!(
            !name_matches("Straße", "STRASSE"),
            "no multi-character folding"
        );
        assert!(name_matches("Straße", "ße"));
        let p = pkg_with("Main", false, PackageOrigin::Local, "/l/m/filelist.xml", "");
        // Alt names never take part; the caller passes the primary name.
        assert!(!name_matches(&p.name, "old"));
    }

    #[test]
    fn file_type_filters() {
        let subs = pkg_with(
            "Subs",
            false,
            PackageOrigin::Local,
            "/l/s/filelist.xml",
            r#"<Submarine file="a.sub"/><FileGroup><wreck file="b.sub"/></FileGroup>"#,
        );
        let mixed = pkg_with(
            "Mixed",
            false,
            PackageOrigin::Local,
            "/l/m/filelist.xml",
            r#"<Submarine file="a.sub"/><ItemAssembly file="b.xml"/>"#,
        );
        let grouped_item = pkg_with(
            "Grouped",
            false,
            PackageOrigin::Local,
            "/l/g/filelist.xml",
            r#"<Outpost file="a.sub"/><FileGroup><Item file="i.xml"/></FileGroup>"#,
        );
        let assemblies = pkg_with(
            "Assemblies",
            false,
            PackageOrigin::Local,
            "/l/a/filelist.xml",
            r#"<ItemAssembly file="b.xml"/>"#,
        );
        let empty = pkg("Empty", false, PackageOrigin::Local, "/l/e/filelist.xml");
        let none = FileTypeFilter::default();
        let only_subs = FileTypeFilter {
            only_subs: true,
            only_item_assemblies: false,
        };
        let only_assemblies = FileTypeFilter {
            only_subs: false,
            only_item_assemblies: true,
        };
        let both = FileTypeFilter {
            only_subs: true,
            only_item_assemblies: true,
        };
        let check = |f: FileTypeFilter| {
            [&subs, &mixed, &grouped_item, &assemblies, &empty].map(|p| f.passes(p))
        };
        assert_eq!(check(none), [true; 5]);
        assert_eq!(check(only_subs), [true, false, false, false, true]);
        assert_eq!(check(only_assemblies), [false, false, false, true, true]);
        assert_eq!(check(both), [true, true, false, true, true]);
    }

    #[test]
    fn folding_equality() {
        assert!(eq_ignore_case("Mod Ä", "mod ä"));
        assert!(!eq_ignore_case("Mod", "Mods"));
    }
}
