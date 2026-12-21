// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! U2 of `docs/specs/save-format.md` §13: the user's saves (copies, read
//! only) against the install's vanilla content. Every record of the session
//! model and every entity of the embedded submarines must resolve. Ignored
//! by default; run with
//! `ABYSSAL_GAME_DIR=<install> ABYSSAL_SAVE_DIR=<save folder> cargo test -p abyssal-content --test save_install -- --ignored`.

use std::path::PathBuf;

use abyssal_content::afflictions::AfflictionPrefabs;
use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::jobs::CrewContent;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::talents::TalentContent;
use abyssal_formats::save::archive::SaveArchive;
use abyssal_formats::save::session::{ContentIndex, Level};
use abyssal_formats::save::{backup_files, list_saves};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};

struct Content {
    prefabs: MapPrefabs,
    characters: CharacterPrefabs,
    crew: CrewContent,
    afflictions: AfflictionPrefabs,
    talents: TalentContent,
}

impl ContentIndex for Content {
    fn has_item(&self, identifier: &str) -> bool {
        self.prefabs.item(identifier).is_some()
    }
    fn has_affliction(&self, identifier: &str) -> bool {
        self.afflictions.get(identifier).is_some()
    }
    fn has_talent(&self, identifier: &str) -> bool {
        self.talents
            .talents
            .iter()
            .any(|t| t.identifier.eq_ignore_ascii_case(identifier))
    }
    fn has_job(&self, identifier: &str) -> bool {
        self.crew.jobs.get(identifier).is_some()
    }
    fn has_upgrade(&self, category: &str, prefab: &str) -> bool {
        let u = &self.prefabs.upgrades;
        u.categories
            .iter()
            .any(|c| c.identifier.eq_ignore_ascii_case(category))
            && u.modules
                .iter()
                .any(|m| m.identifier.eq_ignore_ascii_case(prefab))
    }
    fn has_personality(&self, identifier: &str) -> bool {
        self.crew
            .traits
            .traits
            .iter()
            .any(|t| t.identifier.eq_ignore_ascii_case(identifier))
    }
    fn has_species(&self, identifier: &str) -> bool {
        self.characters.get(identifier).is_some()
    }
}

fn content(install: &GameInstall) -> Content {
    let discovery = abyssal_content::discover(install, None, &[]);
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
    let prefabs = abyssal_content::prefabs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let characters = abyssal_content::characters::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let crew = abyssal_content::jobs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
        &characters,
    );
    Content {
        afflictions: abyssal_content::afflictions::build_from_reports(&reports),
        talents: abyssal_content::talents::build_from_reports(&reports),
        prefabs,
        characters,
        crew,
    }
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR and ABYSSAL_SAVE_DIR"]
fn u2_user_saves_resolve_against_the_install() {
    let Some(dir) = std::env::var_os("ABYSSAL_SAVE_DIR").map(PathBuf::from) else {
        eprintln!("ABYSSAL_SAVE_DIR not set; skipped");
        return;
    };
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = content(&install);
    let mut sources = Vec::new();
    for save in list_saves(std::slice::from_ref(&dir)) {
        sources.extend(backup_files(&save).into_iter().map(|(p, _)| p));
        sources.push(save);
    }
    assert!(!sources.is_empty(), "no saves found");
    for source in &sources {
        // Read into memory only; the source is never opened for writing.
        let bytes = std::fs::read(source).expect("read save");
        let (mut archive, issues) = SaveArchive::read(&bytes).expect("save loads");
        let malformed: Vec<_> = issues.iter().filter(|i| i.level == Level::Error).collect();
        let unresolved = archive.session.resolve(&content);
        for i in issues.iter().chain(&unresolved) {
            eprintln!("{}: {i}", source.display());
        }
        assert!(
            malformed.is_empty(),
            "{}: malformed records",
            source.display()
        );
        assert!(
            unresolved.is_empty(),
            "{}: unresolved records",
            source.display()
        );

        // Embedded submarines: every item and structure prefab exists.
        for sub in &archive.subs {
            let doc = abyssal_formats::parse_sub(&sub.data).expect("submarine parses");
            let mut missing = Vec::new();
            for el in &doc.root.children {
                let id = el.attr("identifier").unwrap_or_default();
                let known = if el.is("Item") {
                    content.prefabs.item(id).is_some()
                } else if el.is("Structure") {
                    content.prefabs.structure(id).is_some()
                } else {
                    true
                };
                if !known {
                    missing.push(format!("{} {id}", el.name));
                }
            }
            assert!(
                missing.is_empty(),
                "{}: {}: {missing:?}",
                source.display(),
                sub.name
            );
            eprintln!(
                "{}: {} ok ({} entities)",
                source.display(),
                sub.name,
                doc.root.children.len()
            );
        }
    }
}
