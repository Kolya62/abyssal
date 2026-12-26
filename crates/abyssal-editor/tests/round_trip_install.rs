// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Every submarine of the game goes through the editor's document and is the
//! same afterwards (`docs/specs/sub-editor/06-saving.md`, test 11).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use abyssal_content::PackageOrigin;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_editor::catalogue::{ITEM, Kind, STRUCTURE, component};
use abyssal_editor::document::{Document, GAME_VERSION};
use abyssal_editor::header::{self, Facts};
use abyssal_formats::sub_file::read_submarine_raw;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::submarine::parse_version;
use abyssal_sim::{MapEntity, Submarine, World};
use abyssal_xml::Element;
use abyssal_xml::lossless::RawDocument;

fn sub_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            sub_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "sub") {
            out.push(path);
        }
    }
}

fn prefabs(install: &GameInstall) -> MapPrefabs {
    let discovery = abyssal_content::discover(install, None, &[]);
    let ours = [PackageOrigin::Vanilla, PackageOrigin::Dlc];
    let shipped = discovery
        .packages
        .iter()
        .filter(|p| ours.contains(&p.origin));
    let mut shipped: Vec<_> = shipped.cloned().collect();
    shipped.sort_by_key(|p| !p.is_core);
    let resolver = CaseInsensitiveResolver::new();
    let all = &discovery.packages;
    let reports = abyssal_content::load_package_files(&shipped, all, &install.root, &resolver);
    abyssal_content::prefabs::build_from_reports(&shipped, &reports, all, &install.root, &resolver)
}

fn load(root: &Element, prefabs: &MapPrefabs) -> Vec<Submarine> {
    let mut world = World::new();
    world
        .load_submarine(root, prefabs, [0.0; 2])
        .expect("it loads");
    world.submarines
}

/// What is different of two submarines, in short.
fn compare(was: &Submarine, is: &Submarine, out: &mut BTreeMap<String, usize>) {
    let by_id = |s: &Submarine| -> BTreeMap<u16, MapEntity> {
        s.entities.iter().map(|e| (e.id.0, e.clone())).collect()
    };
    let (was, is) = (by_id(was), by_id(is));
    let mut say = |what: String| *out.entry(what).or_default() += 1;
    for (id, a) in &was {
        let Some(b) = is.get(id) else {
            say("an entity is gone".to_owned());
            continue;
        };
        if a != b {
            let (a, b) = (format!("{a:#?}"), format!("{b:#?}"));
            // The text of a wire's points moves with the rooms, which the loader does later.
            let mut points = false;
            for (a, b) in a.lines().zip(b.lines()) {
                if a != b && !points {
                    say(format!("{} instead of {}", b.trim(), a.trim()));
                    break;
                }
                points = a.contains("\"nodes\"");
            }
        }
    }
    if is.len() > was.len() {
        say("there are more entities".to_owned());
    }
}

/// Values the original makes anew for every save, or that this version writes in another way.
const NEW: &[&str] = &["checkval", "gameversion", "name", "description"];

fn compare_headers(was: &Element, is: &Element, out: &mut BTreeMap<String, usize>) {
    let mut say = |what: String| *out.entry(what).or_default() += 1;
    // Earlier builds stored the size with walls that have no body.
    let version = was.attr("gameversion").and_then(parse_version);
    let same_size = version >= Some([1, 15, 24, 0]);
    let names =
        |e: &Element| -> Vec<String> { e.attributes.iter().map(|(n, _)| n.clone()).collect() };
    let (a, mut b) = (names(was), names(is));
    // Files from an early build of the version do not have it.
    b.retain(|n| n != "Commonness" || a.contains(n));
    if a != b {
        let gone: Vec<_> = a.iter().filter(|n| !b.contains(n)).collect();
        let new: Vec<_> = b.iter().filter(|n| !a.contains(n)).collect();
        say(format!(
            "header: without {gone:?}, with {new:?}, or in another order"
        ));
    }
    for (name, value) in &was.attributes {
        let new = is.attr(name).unwrap_or_default();
        let skip = NEW.contains(&name.as_str()) || (name == "dimensions" && !same_size);
        if new != value && !skip {
            let short = |v: &str| v.chars().take(60).collect::<String>();
            say(format!(
                "header: {name} is {} instead of {}",
                short(new),
                short(value)
            ));
        }
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn every_submarine_stays_what_it_is() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let prefabs = prefabs(&install);
    let mut files = Vec::new();
    sub_files(&install.root, &mut files);
    files.sort();
    let (mut entities, mut headers) = (BTreeMap::new(), BTreeMap::new());
    let mut where_first: BTreeMap<String, String> = BTreeMap::new();
    let mut new_files = 0;
    for path in &files {
        let source = read_submarine_raw(path).expect("readable").root;
        let version = source.attr("gameversion").and_then(parse_version);
        let before = source.to_element();
        let document = Document::from_root(source, &prefabs).expect("it opens");
        let name = before.attr("name").unwrap_or_default().to_owned();
        let facts = Facts::of(&document, &prefabs, &name, 1);
        let root = document.root(header::write(document.header(), &facts));
        let bytes = RawDocument::bare(root).to_bytes();
        let after = RawDocument::parse_bytes(&bytes)
            .expect("XML")
            .root
            .to_element();
        assert_eq!(after.attr("gameversion"), Some(GAME_VERSION));
        let known = entities.len() + headers.len();
        let (was, is) = (load(&before, &prefabs), load(&after, &prefabs));
        assert_eq!(was.len(), is.len(), "{}", path.display());
        for (was, is) in was.iter().zip(&is) {
            compare(was, is, &mut entities);
        }
        if version.is_some_and(|v| v >= [1, 15, 0, 0]) {
            new_files += 1;
            compare_headers(&before, &after, &mut headers);
        }
        if entities.len() + headers.len() > known {
            for k in entities.keys().chain(headers.keys()) {
                let at = path.file_name().unwrap_or_default().to_string_lossy();
                where_first
                    .entry(k.clone())
                    .or_insert_with(|| at.into_owned());
            }
        }
    }
    let all: Vec<String> = { entities.iter().chain(&headers) }
        .map(|(what, count)| format!("{count} times {what} ({})", where_first[what]))
        .collect();
    eprintln!("{} files, {new_files} of this version", files.len());
    assert!(all.is_empty(), "{all:#?}");
}

/// Properties that are never in a file: only servers have the first, and the second stands in it as a percentage.
const NEVER: &[&str] = &["DescriptionTag", "Condition"];

/// Notes what is odd about the attributes of an element: those of the table must stand in its order, and none may be
/// missing everywhere (files from early builds of the version lack some).
fn survey(
    element: &Element,
    kind: &'static Kind,
    seen: &mut BTreeMap<String, bool>,
    out: &mut BTreeMap<String, usize>,
) {
    let mut say = |what: String| *out.entry(format!("{}: {what}", kind.name)).or_default() += 1;
    let table: Vec<_> = kind.properties().map(|(_, p)| p).collect();
    let mut last = 0;
    for (name, value) in &element.attributes {
        let Some(place) = table.iter().position(|p| p.name == name) else {
            continue;
        };
        if place < last {
            say(format!("{name} comes after {}", table[last].name));
        }
        last = place;
        let written = table[place].text(value);
        if written.as_ref() != Some(value) {
            say(format!("{name} {value:?} would be {written:?}"));
        }
    }
    for p in table.iter().filter(|p| !NEVER.contains(&p.name)) {
        let there = element.attr(p.name).is_some();
        *seen
            .entry(format!("{}: {}", kind.name, p.name))
            .or_default() |= there;
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_table_of_properties_is_that_of_the_original() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let mut files = Vec::new();
    sub_files(&install.root, &mut files);
    let (mut odd, mut seen) = (BTreeMap::new(), BTreeMap::new());
    let mut count = 0;
    for path in &files {
        let root = read_submarine_raw(path)
            .expect("readable")
            .root
            .to_element();
        let version = root.attr("gameversion").and_then(parse_version);
        if version < Some([1, 15, 0, 0]) {
            continue;
        }
        count += 1;
        for entity in &root.children {
            match entity.name.as_str() {
                "Structure" => survey(entity, &STRUCTURE, &mut seen, &mut odd),
                "Item" => {
                    survey(entity, &ITEM, &mut seen, &mut odd);
                    let other = ["Upgrade", "itemstats", "PreviousSwapState"];
                    let parts =
                        { entity.children.iter() }.filter(|c| !other.iter().any(|o| c.is(o)));
                    parts.for_each(|c| survey(c, component(&c.name), &mut seen, &mut odd));
                }
                _ => {}
            }
        }
    }
    eprintln!("{count} files of this version");
    assert!(count > 100, "{count}");
    assert!(odd.is_empty(), "{odd:#?}");
    let nowhere: Vec<_> = seen.iter().filter(|(_, there)| !**there).collect();
    assert!(nowhere.is_empty(), "{nowhere:#?}");
}
