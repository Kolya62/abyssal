// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Loads every `<StatusEffect>` and every conditional element of the
//! install (`status-effects.md` §18 test 17, `conditionals.md` §12 test 13).
//! Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-content --test status_effects_install -- --ignored`.

use std::path::Path;

use abyssal_content::afflictions::AfflictionPrefabs;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::status_effects::{
    EffectIssues, EffectLoadContext, compile_item_effects, find_conditionals, find_status_effects,
    parse_conditional, parse_status_effect,
};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};

struct Registries<'a> {
    afflictions: &'a AfflictionPrefabs,
    items: &'a MapPrefabs,
}

impl EffectLoadContext for Registries<'_> {
    fn affliction(&self, identifier: &str) -> Option<String> {
        self.afflictions
            .get(identifier)
            .map(|p| p.identifier.to_lowercase())
    }
    fn affliction_by_name(&self, name: &str) -> Option<String> {
        self.afflictions
            .prefabs
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .map(|p| p.identifier.to_lowercase())
    }
    fn affliction_key_known(&self, key: &str) -> bool {
        self.afflictions.prefabs.iter().any(|p| {
            p.identifier.eq_ignore_ascii_case(key) || p.affliction_type.eq_ignore_ascii_case(key)
        })
    }
    fn item_prefab(&self, identifier: &str) -> bool {
        self.items.item(identifier).is_some()
    }
    fn item_by_name_or_tag(&self, name: &str) -> Option<String> {
        self.items
            .items
            .iter()
            .find(|p| {
                p.name.eq_ignore_ascii_case(name)
                    || p.tags.iter().any(|t| t.eq_ignore_ascii_case(name))
            })
            .map(|p| p.identifier.to_lowercase())
    }
}

/// Every XML file below `dir`, sorted (file enumeration only; contents are
/// parsed with the project's XML reader).
fn xml_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = entries.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            xml_files(&p, out);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml")) {
            out.push(p);
        }
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn every_status_effect_and_conditional_loads_without_errors() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR to a game install");
    let discovery = abyssal_content::discover(&install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| {
            matches!(
                p.origin,
                abyssal_content::PackageOrigin::Vanilla | abyssal_content::PackageOrigin::Dlc
            )
        })
        .cloned()
        .collect();
    shipped.sort_by_key(|p| !p.is_core);
    let resolver = CaseInsensitiveResolver::new();
    let reports = abyssal_content::load_package_files(
        &shipped,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let afflictions = abyssal_content::afflictions::build_from_reports(&reports);
    let items = abyssal_content::prefabs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let ctx = Registries {
        afflictions: &afflictions,
        items: &items,
    };

    // Every element in every XML file of Content/ (and the DLC folder).
    let mut files = Vec::new();
    for dir in ["Content", "DLC"] {
        if let Some(r) = resolver.resolve(&install.root.join(dir)) {
            xml_files(&r.path, &mut files);
        }
    }
    let mut issues = EffectIssues::default();
    let mut effects = 0usize;
    let mut content_effects = 0usize;
    let mut conditionals = 0usize;
    let mut cond_errors = Vec::new();
    for file in &files {
        let Ok(bytes) = std::fs::read(file) else {
            continue;
        };
        let Ok(doc) = abyssal_xml::Document::parse_bytes(&bytes) else {
            continue;
        };
        let rel = file.strip_prefix(&install.root).unwrap_or(file).display();
        let mut found = Vec::new();
        find_status_effects(&doc.root, &mut found);
        for (el, is_override) in found {
            effects += 1;
            if rel.to_string().starts_with("Content") {
                content_effects += 1;
            }
            let (_, i) = parse_status_effect(el, &ctx, is_override);
            for e in i.errors {
                issues.errors.push(format!("{rel}: {e}"));
            }
            for e in i.safe_errors {
                issues.safe_errors.push(format!("{rel}: {e}"));
            }
            for e in i.warnings {
                issues.warnings.push(format!("{rel}: {e}"));
            }
        }
        let mut conds = Vec::new();
        find_conditionals(&doc.root, &mut conds);
        for el in conds {
            conditionals += 1;
            let mut errors = Vec::new();
            parse_conditional(el, &mut errors);
            cond_errors.extend(errors.into_iter().map(|e| format!("{rel}: {e}")));
        }
    }
    for w in &issues.warnings {
        eprintln!("warning: {w}");
    }
    for w in &issues.safe_errors {
        eprintln!("safe error: {w}");
    }
    eprintln!(
        "{effects} status effects ({content_effects} in Content), {conditionals} conditional elements in {} files",
        files.len()
    );
    // The one error the original reports too (`status-effects.md` §4.10:
    // a required item without a type always passes).
    assert_eq!(
        issues.errors,
        [
            "Content/Items/Weapons/coilgun.xml: a required item (line 587) has no type; it always passes"
        ],
    );
    assert!(cond_errors.is_empty(), "{cond_errors:#?}");
    // Survey figure (`status-effects.md` §1 install data, §15.1).
    assert_eq!(content_effects, 2_908);
    // §15.1: 11 effects without targets in Content/ (the DLC adds 7).
    let content_safe = issues
        .safe_errors
        .iter()
        .filter(|e| e.starts_with("Content"))
        .count();
    assert_eq!(content_safe, 11, "effects without targets");

    // Item prefabs compile with the registries.
    let mut item_errors = Vec::new();
    let mut compiled = 0usize;
    for p in &items.items {
        let (fx, i) = compile_item_effects(p, &ctx);
        compiled += fx.effects.len();
        item_errors.extend(
            i.errors
                .into_iter()
                .map(|e| format!("{}: {e}", p.identifier)),
        );
    }
    eprintln!("{compiled} item component and connection effects");
    item_errors.retain(|e| !e.contains("has no type; it always passes"));
    assert!(item_errors.is_empty(), "{item_errors:#?}");
}
