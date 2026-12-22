// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Every vanilla ragdoll's limb looks (`docs/specs/character-rendering.md`
//! §18 parity list): deformation counts by type, the unknown `bezier`
//! types reported, depths clamped. Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-content -- --ignored`.

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};

use abyssal_content::characters::RagdollParams;
use abyssal_content::characters::appearance::{DeformKind, RagdollAppearance};
use abyssal_platform::GameInstall;

fn ragdoll_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            ragdoll_files(&p, out);
        } else if p
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|n| n.eq_ignore_ascii_case("ragdolls"))
            && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("xml"))
        {
            out.push(p);
        }
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_ragdoll_looks() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR to a game install");
    let mut files = Vec::new();
    ragdoll_files(&install.root.join("Content/Characters"), &mut files);
    assert!(!files.is_empty());
    let character = abyssal_xml::Document::parse("<Character/>").unwrap().root;
    let mut counts: HashMap<&'static str, usize> = HashMap::default();
    let mut bezier = 0;
    for path in &files {
        let doc = match abyssal_xml::Document::parse_bytes(&std::fs::read(path).unwrap()) {
            Ok(doc) => doc,
            Err(e) => panic!("{}: {e}", path.display()),
        };
        let mut root = &doc.root;
        if root.is("override") {
            let Some(c) = root.children.first() else {
                continue;
            };
            root = c;
        }
        let mut errors = Vec::new();
        let ragdoll = RagdollParams::read(root, &mut errors);
        let looks = RagdollAppearance::read(&character, &ragdoll, None);
        bezier += looks
            .errors
            .iter()
            .filter(|e| e.contains("\"bezier\""))
            .count();
        for limb in &looks.limbs {
            if let Some(s) = limb.default_sprite() {
                assert!((0.001..=0.999).contains(&s.depth), "{}", path.display());
            }
            let deformables = limb.deformable.iter().chain(
                limb.conditionals
                    .iter()
                    .filter_map(|c| c.deformable.as_ref()),
            );
            for d in deformables {
                for def in &d.deformations {
                    let kind = match def.kind {
                        DeformKind::Inflate { .. } => "inflate",
                        DeformKind::Custom { .. } => "custom",
                        DeformKind::Noise { .. } => "noise",
                        DeformKind::JointBend => "bendjoint",
                        DeformKind::Positional { .. } => "reacttotriggerers",
                    };
                    *counts.entry(kind).or_default() += 1;
                }
            }
        }
    }
    println!("{} ragdoll files: {counts:?}, bezier {bezier}", files.len());
    // Elements that load (outside XML comments). The §6.3 counts (254, 173,
    // 199, 55 and 11 `bezier`) include commented-out elements; the
    // `bezier` ones of Legacymantis are all inside comments.
    assert_eq!(counts.get("bendjoint"), Some(&253));
    assert_eq!(counts.get("custom"), Some(&172));
    assert_eq!(counts.get("noise"), Some(&187));
    assert_eq!(counts.get("inflate"), Some(&51));
    assert_eq!(bezier, 0);
}
