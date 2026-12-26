// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Whether the original would accept a package.
//! Rules: `docs/specs/content-packages.md` §2.1, §6.

use crate::{ContentPackage, PackageLoadReport, home_harbor, path::satisfies};

/// Content type names the original knows without plugins (§2.1).
pub const KNOWN_CONTENT_TYPES: &[&str] = &[
    "Afflictions",
    "BackgroundCreaturePrefabs",
    "BallastFlora",
    "MapCreature",
    "BeaconStation",
    "CaveGenerationParameters",
    "Character",
    "ContainerTag",
    "Corpses",
    "Decals",
    "DisembarkPerk",
    "EventManagerSettings",
    "Factions",
    "Item",
    "ItemAssembly",
    "ItemExtensions",
    "Jobs",
    "LevelGenerationParameters",
    "LevelObjectPrefabs",
    "LocationTypes",
    "MapGenerationParameters",
    "Missions",
    "NonPlayerSubmarine",
    "EnemySubmarine",
    "NPCConversations",
    "NPCPersonalityTraits",
    "NPCSets",
    "Orders",
    "Other",
    "None",
    "Outpost",
    "OutpostConfig",
    "OutpostModule",
    "Particles",
    "PluginInfo",
    "RandomEvents",
    "RuinConfig",
    "ServerExecutable",
    "SkillSettings",
    "Slideshows",
    "Sounds",
    "StartItems",
    "Structure",
    "Submarine",
    "Talents",
    "TalentTrees",
    "Text",
    "Tutorials",
    "UIStyle",
    "UpgradeModules",
    "WreckAIConfig",
    "Wreck",
];

/// Whether `kind` is a built-in content type.
pub fn is_known_type(kind: &str) -> bool {
    KNOWN_CONTENT_TYPES
        .iter()
        .any(|k| k.eq_ignore_ascii_case(kind))
}

/// The verdict for one package.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Assessment {
    /// Reasons the original would refuse to enable or load the package.
    /// Empty means it would be accepted.
    pub refused: Vec<String>,
    /// Things worth knowing that do not block the package.
    pub warnings: Vec<String>,
}

impl Assessment {
    /// True if the original would accept the package.
    pub fn accepted(&self) -> bool {
        self.refused.is_empty()
    }
}

/// The package's fatal load errors (`content-packages.md` §6.1, §6.3):
/// manifest errors, files that failed to load, broken XML, an expected-hash
/// mismatch. Dependency problems are not included; they depend on the list
/// being enabled.
pub fn fatal_load_errors(package: &ContentPackage, report: &PackageLoadReport) -> Vec<String> {
    let mut errors = package.fatal_errors.clone();
    for (entry, outcome) in &report.files {
        match outcome {
            Err(e) => errors.push(format!("<{}> {}: {e}", entry.kind, entry.path.raw())),
            Ok(file) => {
                if let Some(e) = &file.xml_error {
                    errors.push(format!(
                        "<{}> {}: couldn't load XML: {e}",
                        entry.kind,
                        entry.path.raw()
                    ));
                }
            }
        }
    }
    if report.expected_hash_ok(package) == Some(false) {
        errors.push(format!(
            "hash calculation returned {}, expected {}",
            report.hash,
            package.expected_hash.as_deref().unwrap_or("")
        ));
    }
    errors
}

/// Assesses a loaded package. Dependencies are checked against `available`
/// (the packages being enabled, or all installed ones for a general check).
pub fn assess(
    package: &ContentPackage,
    report: &PackageLoadReport,
    available: &[&ContentPackage],
) -> Assessment {
    let mut result = Assessment {
        refused: fatal_load_errors(package, report),
        warnings: package.warnings.clone(),
    };
    for dep in package.dependencies.iter().filter(|d| !d.optional) {
        let found = available
            .iter()
            .any(|p| !std::ptr::eq(*p, package) && satisfies(dep, p));
        if !found {
            result.refused.push(format!(
                "missing dependency {:?} (names {:?}, ids {:?})",
                dep.identifier, dep.names, dep.workshop_ids
            ));
        }
    }
    let harbor = available
        .iter()
        .copied()
        .chain([package])
        .any(home_harbor::is_package);
    let mut plugin_types: Vec<&str> = package
        .files
        .iter()
        .map(|f| f.kind.as_str())
        .filter(|k| !is_known_type(k) && !(harbor && home_harbor::knows_type(k)))
        .collect();
    plugin_types.sort_unstable();
    plugin_types.dedup();
    if !plugin_types.is_empty() {
        let own_plugin = package
            .files
            .iter()
            .any(|f| f.kind.eq_ignore_ascii_case("PluginInfo"));
        let source = if own_plugin {
            "this package's own C# plugin (Abyssal must provide it natively or through the mod layer)"
        } else {
            "a plugin of another package; loading fails if none provides them"
        };
        result.warnings.push(format!(
            "content types from {source}: {}",
            plugin_types.join(", ")
        ));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PackageOrigin, hash::Md5Hash};
    use abyssal_xml::Document;
    use std::path::Path;

    fn pkg(xml: &str) -> ContentPackage {
        let doc = Document::parse(xml).unwrap();
        ContentPackage::from_element(
            &doc.root,
            Path::new("/m/filelist.xml"),
            PackageOrigin::Local,
        )
    }

    fn report(pkg: &ContentPackage, failing: bool) -> PackageLoadReport {
        PackageLoadReport {
            package: 0,
            files: pkg
                .files
                .iter()
                .map(|e| {
                    (
                        e.clone(),
                        if failing {
                            Err("file not found".to_owned())
                        } else {
                            Err(String::new())
                        },
                    )
                })
                .filter(|_| failing)
                .collect(),
            hash: Md5Hash::BLANK,
        }
    }

    #[test]
    fn refuses_missing_dependencies_and_failed_files() {
        let lib = pkg(r#"<contentpackage name="Lib"/>"#);
        let needs = pkg(r#"<contentpackage name="Mod">
                 <Dependency identifier="lib" names="Lib"/>
                 <Dependency identifier="opt" names="Nope" isoptional="true"/>
                 <Item file="a.xml"/>
                 <Technology file="t.xml"/>
               </contentpackage>"#);
        let ok = assess(&needs, &report(&needs, false), &[&lib, &needs]);
        assert!(ok.accepted(), "{:?}", ok.refused);
        assert_eq!(ok.warnings.len(), 1, "plugin-provided type is a warning");

        let bad = assess(&needs, &report(&needs, true), &[&needs]);
        assert_eq!(bad.refused.len(), 3, "{:?}", bad.refused);
    }

    #[test]
    fn files_for_the_expansion_are_known_while_it_is_there() {
        let mut harbor = pkg(
            r#"<contentpackage name="Harbor"><PluginInfo file="p.xml"/><Technology file="t.xml"/></contentpackage>"#,
        );
        harbor.origin = PackageOrigin::Dlc;
        harbor.steam_app_id = Some(home_harbor::APP);
        let of_mod = pkg(
            r#"<contentpackage name="Mod"><OutpostResources file="r.xml"/><Unheard file="u.xml"/></contentpackage>"#,
        );
        let warnings = |p: &ContentPackage, all: &[&ContentPackage]| {
            assess(p, &report(p, false), all).warnings
        };
        assert!(warnings(&harbor, &[&harbor]).is_empty());
        let with = warnings(&of_mod, &[&harbor, &of_mod]);
        assert!(with[0].ends_with(": Unheard"), "{with:?}");
        let without = warnings(&of_mod, &[&of_mod]);
        assert!(
            without[0].ends_with(": OutpostResources, Unheard"),
            "{without:?}"
        );
    }

    #[test]
    fn expected_hash_mismatch_is_refused() {
        let p = pkg(
            r#"<contentpackage name="Mod" gameversion="1.15.0.0" expectedhash="0123456789ABCDEF0123456789ABCDEF"/>"#,
        );
        let verdict = assess(&p, &report(&p, false), &[&p]);
        assert!(verdict.refused[0].starts_with("hash calculation returned"));
        let old = pkg(
            r#"<contentpackage name="Mod" gameversion="1.0.0.0" expectedhash="0123456789ABCDEF0123456789ABCDEF"/>"#,
        );
        assert!(
            assess(&old, &report(&old, false), &[&old]).accepted(),
            "checked only from 1.1.0.0"
        );
    }
}
