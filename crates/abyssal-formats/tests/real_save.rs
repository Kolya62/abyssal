// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Reads the saves in a real save folder (read-only). Run with
//! `ABYSSAL_SAVE_DIR=<folder> cargo test -p abyssal-formats -- --ignored`.
//! Test plan: `docs/specs/save-list.md` §7, `docs/specs/save-format.md` §13 (U1).

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use abyssal_formats::save::archive::SaveArchive;
use abyssal_formats::save::{
    SESSION_ENTRY, SaveRecord, backup_files, find_backups, format_save_time, list_saves,
    read_entries,
};
use abyssal_xml::Document;
use abyssal_xml::Element;

#[test]
#[ignore = "needs ABYSSAL_SAVE_DIR"]
fn real_saves_have_headers() {
    let Some(dir) = std::env::var_os("ABYSSAL_SAVE_DIR") else {
        eprintln!("ABYSSAL_SAVE_DIR not set; skipped");
        return;
    };
    let saves = list_saves(&[dir.into()]);
    assert!(!saves.is_empty(), "no saves found");
    for path in saves {
        let record = SaveRecord::read(&path).expect("save has a session root");
        assert!(record.compatible, "{}: no version", record.name);
        assert!(record.time.is_some());
        assert!(!record.packages.is_empty());
        eprintln!(
            "{} | {} | {} | {:?} | backups {:?}",
            record.name,
            record.submarine,
            format_save_time(record.time.unwrap_or(0), 0),
            record.packages,
            find_backups(&path)
                .iter()
                .map(|b| b.index)
                .collect::<Vec<_>>()
        );
    }
}

/// Size and modification time of a file.
fn stamp(path: &Path) -> (u64, SystemTime) {
    let meta = std::fs::metadata(path).expect("source metadata");
    (meta.len(), meta.modified().expect("modification time"))
}

/// The legacy forms of `save-format.md` §9.3/§10 as the 1.15.40.0 writer
/// lays them out (§12.5), applied to a source document for comparison.
fn migrate_expected(root: &mut Element) {
    let Some(campaign) = root
        .children
        .iter_mut()
        .find(|c| c.is("SinglePlayerCampaign") || c.is("gamemode"))
    else {
        return;
    };
    campaign.name = "SinglePlayerCampaign".to_owned();
    for child in &mut campaign.children {
        if child.is("pets") {
            child.name = "creatures".to_owned();
        }
        if child.is("crew") {
            child.children.retain(|c| !c.is("activeorders"));
        }
    }
    if campaign.child("eventlog").is_none()
        && let Some(i) = campaign.children.iter().position(|c| c.is("eventmanager"))
    {
        campaign.children.insert(
            i + 1,
            Element {
                name: "eventlog".to_owned(),
                ..Element::default()
            },
        );
    }
    add_severed_joints(campaign);
}

fn add_severed_joints(el: &mut Element) {
    if el.is("health") && el.attr("severedjoints").is_none() {
        el.attributes
            .push(("severedjoints".to_owned(), String::new()));
    }
    for c in &mut el.children {
        add_severed_joints(c);
    }
}

/// Differences between two element trees (attribute order ignored, text
/// and line numbers ignored).
fn diff(a: &Element, b: &Element, path: &str, out: &mut Vec<String>) {
    let here = format!("{path}/{}", a.name);
    if a.name != b.name {
        out.push(format!("{here}: name {} vs {}", a.name, b.name));
        return;
    }
    let mut aa = a.attributes.clone();
    let mut ba = b.attributes.clone();
    aa.sort();
    ba.sort();
    if aa != ba {
        out.push(format!("{here}: attributes {aa:?} vs {ba:?}"));
    }
    if a.children.len() != b.children.len() {
        out.push(format!(
            "{here}: {} vs {} children",
            a.children.len(),
            b.children.len()
        ));
        return;
    }
    for (x, y) in a.children.iter().zip(&b.children) {
        diff(x, y, &here, out);
    }
}

fn session_root(bytes: &[u8]) -> Element {
    let entries = read_entries(bytes).expect("archive reads");
    let session = entries
        .iter()
        .rev()
        .find(|e| e.name == SESSION_ENTRY)
        .expect("session entry");
    Document::parse_bytes(&session.data)
        .expect("session parses")
        .root
}

/// U1 (`save-format.md` §13): every save and backup, copied into a scratch
/// folder, survives read → write → read. Sub entries stay byte-equal; the
/// session document equals the source after the documented legacy
/// migrations; a second pass is byte-identical; the sources are untouched.
#[test]
#[ignore = "needs ABYSSAL_SAVE_DIR"]
fn u1_real_saves_round_trip() {
    let Some(dir) = std::env::var_os("ABYSSAL_SAVE_DIR").map(PathBuf::from) else {
        eprintln!("ABYSSAL_SAVE_DIR not set; skipped");
        return;
    };
    let mut sources: Vec<PathBuf> = Vec::new();
    for save in list_saves(std::slice::from_ref(&dir)) {
        sources.extend(backup_files(&save).into_iter().map(|(p, _)| p));
        sources.push(save);
    }
    assert!(!sources.is_empty(), "no saves found");
    let before: Vec<_> = sources.iter().map(|p| stamp(p)).collect();
    let scratch = std::env::temp_dir().join(format!("abyssal-u1-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    std::fs::create_dir_all(&scratch).expect("scratch folder");

    for (n, source) in sources.iter().enumerate() {
        let copy = scratch.join(format!("copy{n}.save"));
        std::fs::copy(source, &copy).expect("copy");
        let original = std::fs::read(&copy).expect("read copy");
        let (archive, issues) = SaveArchive::read(&original).expect("save loads");
        for i in &issues {
            eprintln!("{}: {i}", source.display());
        }
        let out = scratch.join(format!("out{n}.save"));
        std::fs::write(&out, archive.to_bytes().expect("writes")).expect("write output");
        let written = std::fs::read(&out).expect("read output");
        let (again, _) = SaveArchive::read(&written).expect("written save loads");

        // Sub entries and other entries: byte-equal.
        let src_entries = read_entries(&original).expect("source entries");
        for e in read_entries(&written).expect("written entries") {
            if e.name == SESSION_ENTRY {
                continue;
            }
            let src = src_entries
                .iter()
                .rev()
                .find(|s| s.name == e.name)
                .expect("entry exists in the source");
            assert!(
                src.data == e.data,
                "{}: entry {} changed",
                source.display(),
                e.name
            );
        }

        // Session: equal to the source after the documented migrations.
        let mut expected = session_root(&original);
        migrate_expected(&mut expected);
        let actual = session_root(&written);
        let mut diffs = Vec::new();
        diff(&expected, &actual, "", &mut diffs);
        assert!(diffs.is_empty(), "{}: {diffs:#?}", source.display());

        // A second pass changes nothing.
        assert_eq!(
            again.to_bytes().expect("writes"),
            written,
            "{}: not idempotent",
            source.display()
        );
        eprintln!(
            "{}: ok ({} subs, {} other entries, {} issues)",
            source.display(),
            archive.subs.len(),
            archive.other.len(),
            issues.len()
        );
    }
    let _ = std::fs::remove_dir_all(&scratch);
    let after: Vec<_> = sources.iter().map(|p| stamp(p)).collect();
    assert_eq!(before, after, "source files changed");
}
