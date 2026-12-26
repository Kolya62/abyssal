// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Submarine files and the content packages they go into.
//! Rules: `docs/specs/sub-editor/06-saving.md` §2, §5.1, §7. What differs (decisions 1, 3 and 5 of the spec): packages lie
//! in Abyssal's own folder, a package file is changed and not written anew, and a new package takes no
//! folder that is there already.

use std::io::Write;
use std::path::{Path, PathBuf};

use abyssal_content::{ContentPackage, PackageOrigin};
use abyssal_formats::save::write::gzip;
use abyssal_formats::sub_info::SubType;
use abyssal_xml::lossless::{RawDocument, RawElement};

/// The manifest of a package.
const FILELIST: &str = "filelist.xml";
/// Stands for the package's folder in its manifest.
const MOD_DIR: &str = "%ModDir%";

/// Why a submarine is not saved.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    /// It has no name.
    #[error("the submarine has no name")]
    NoName,
    /// Its name has a character no file name may have.
    #[error("a file name cannot contain {0:?}")]
    BadName(char),
    /// There is a folder for a package of this name already.
    #[error("there is a package {0:?} already")]
    Exists(String),
    /// A file could not be read or written.
    #[error("{path}: {source}")]
    Io {
        /// Which one.
        path: PathBuf,
        /// What happened.
        source: std::io::Error,
    },
    /// The manifest is no XML.
    #[error("{path}: {source}")]
    Xml {
        /// Which one.
        path: PathBuf,
        /// What is wrong.
        source: abyssal_xml::XmlError,
    },
}

fn io(path: &Path) -> impl FnOnce(std::io::Error) -> SaveError + '_ {
    move |source| SaveError::Io {
        path: path.to_owned(),
        source,
    }
}

/// The name as it is used for the file; no file system refuses it (§2.2).
pub fn checked_name(name: &str) -> Result<String, SaveError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(SaveError::NoName);
    }
    let bad = |c: &char| "\"<>|:*?\\/".contains(*c) || (*c as u32) < 32;
    if let Some(c) = name.chars().find(bad) {
        return Err(SaveError::BadName(c));
    }
    // Folders of these names cannot be made into packages.
    if name.chars().all(|c| c == '.') {
        return Err(SaveError::BadName('.'));
    }
    Ok(name.to_owned())
}

/// The kind of file a submarine is in a manifest (§2.4).
#[must_use]
pub fn content_type(kind: SubType) -> &'static str {
    match kind {
        SubType::Player => "Submarine",
        SubType::Outpost => "Outpost",
        SubType::OutpostModule | SubType::Ruin => "OutpostModule",
        SubType::Wreck => "Wreck",
        SubType::BeaconStation => "BeaconStation",
        SubType::AiControlled => "NonPlayerSubmarine",
    }
}

/// The version after this one (§2.5.3): the last number is one larger; the first character never counts.
#[must_use]
pub fn next_version(version: &str) -> String {
    let start = version
        .char_indices()
        .nth(1)
        .map_or(version.len(), |(i, _)| i);
    let digits = version[start..]
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .count();
    let at = version.len() - digits;
    match version[at..].parse::<i32>() {
        Ok(number) => format!("{}{}", &version[..at], i64::from(number) + 1),
        Err(_) => version.to_owned(),
    }
}

/// Writes a file through another beside it, so that nobody ever finds half of it.
pub fn write_whole(path: &Path, bytes: &[u8]) -> Result<(), SaveError> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(io(folder))?;
    }
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".part");
    let part = path.with_file_name(name);
    let write = || {
        let mut file = std::fs::File::create(&part)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(&part, path)
    };
    write().map_err(|e| {
        let _ = std::fs::remove_file(&part);
        io(path)(e)
    })
}

/// Writes a submarine file.
pub fn write_submarine(path: &Path, root: RawElement) -> Result<(), SaveError> {
    let text = RawDocument::with_declaration(root).to_bytes();
    write_whole(path, &gzip(&text))
}

/// Makes a package with one submarine in it. Returns its manifest and the path the submarine gets.
pub fn new_package(
    folder: &Path,
    name: &str,
    kind: SubType,
) -> Result<(PathBuf, PathBuf), SaveError> {
    let name = checked_name(name)?;
    let folder = folder.join(&name);
    if folder.exists() {
        return Err(SaveError::Exists(name));
    }
    let mut root = RawElement::new("contentpackage");
    root.set_attr("name", name.clone());
    root.set_attr("modversion", "1.0.0");
    root.set_attr("corepackage", "False");
    root.set_attr("gameversion", crate::document::GAME_VERSION);
    let mut entry = RawElement::new(content_type(kind));
    entry.set_attr("file", format!("{MOD_DIR}/{name}.sub"));
    root.push(entry);
    let manifest = folder.join(FILELIST);
    write_whole(&manifest, &RawDocument::with_declaration(root).to_bytes())?;
    Ok((manifest, folder.join(format!("{name}.sub"))))
}

/// Writes an item assembly into a package of its own (`03-properties.md` §9.7). Returns the manifest. `over`: one of the same
/// name may be replaced.
pub fn write_assembly(
    folder: &Path,
    name: &str,
    root: RawElement,
    over: bool,
) -> Result<PathBuf, SaveError> {
    let name = checked_name(name)?;
    let folder = folder.join(&name);
    let (manifest, file) = (folder.join(FILELIST), folder.join(format!("{name}.xml")));
    if folder.exists() && !(over && file.is_file() && manifest.is_file()) {
        return Err(SaveError::Exists(name));
    }
    if !folder.exists() {
        let mut package = RawElement::new("contentpackage");
        package.set_attr("name", name.clone());
        package.set_attr("modversion", "1.0.0");
        package.set_attr("corepackage", "False");
        package.set_attr("gameversion", crate::document::GAME_VERSION);
        let mut entry = RawElement::new("ItemAssembly");
        entry.set_attr("file", format!("{MOD_DIR}/{name}.xml"));
        package.push(entry);
        write_whole(
            &manifest,
            &RawDocument::with_declaration(package).to_bytes(),
        )?;
    }
    write_whole(&file, &RawDocument::with_declaration(root).to_bytes())?;
    Ok(manifest)
}

/// The path of a file as a manifest in `folder` names it.
fn named(folder: &Path, path: &Path) -> String {
    let within = path.strip_prefix(folder).unwrap_or(path);
    let parts = within.components().map(|c| c.as_os_str().to_string_lossy());
    format!("{MOD_DIR}/{}", parts.collect::<Vec<_>>().join("/"))
}

/// Two names of a file in a manifest mean the same one.
fn same_file(a: &str, b: &str) -> bool {
    let clean = |s: &str| {
        let parts = s.split(['/', '\\']).filter(|p| !p.is_empty());
        parts.collect::<Vec<_>>().join("/").to_lowercase()
    };
    clean(a) == clean(b)
}

/// Notes a submarine in the manifest of a package that exists, and that the package has another version now (§2.5.1). Everything
/// else in the manifest stays as it was.
pub fn add_to_package(manifest: &Path, path: &Path, kind: SubType) -> Result<(), SaveError> {
    let bytes = std::fs::read(manifest).map_err(io(manifest))?;
    let mut document = RawDocument::parse_bytes(&bytes).map_err(|source| SaveError::Xml {
        path: manifest.to_owned(),
        source,
    })?;
    let root = &mut document.root;
    let folder = manifest.parent().unwrap_or(Path::new(""));
    let (file, element) = (named(folder, path), content_type(kind));
    let mut found = false;
    // It may stand in the package or in one of its groups; under another type it is another entry.
    for place in 0..root.children().len() {
        let Some(child) = element_mut(root, place) else {
            continue;
        };
        if child.is("FileGroup") {
            for inner in 0..child.children().len() {
                if let Some(entry) = element_mut(child, inner) {
                    found |= rename(entry, element, &file);
                }
            }
        } else {
            found |= rename(child, element, &file);
        }
    }
    if !found {
        let mut entry = RawElement::new(element);
        entry.set_attr("file", file);
        root.push(entry);
    }
    if let Some(version) = root.attr("modversion").map(next_version) {
        root.set_attr("modversion", version);
    }
    // What the package was no longer is.
    root.remove_attr("expectedhash");
    root.remove_attr("installtime");
    write_whole(manifest, &document.to_bytes())
}

fn element_mut(of: &mut RawElement, place: usize) -> Option<&mut RawElement> {
    match &mut of.children_mut().get_mut(place)?.node {
        abyssal_xml::lossless::RawNode::Element(e) => Some(e),
        _ => None,
    }
}

/// Deletes a submarine and its entry; a package that has no files left goes with it.
pub fn remove_from_package(manifest: &Path, path: &Path) -> Result<(), SaveError> {
    let bytes = std::fs::read(manifest).map_err(io(manifest))?;
    let mut document = RawDocument::parse_bytes(&bytes).map_err(|source| SaveError::Xml {
        path: manifest.to_owned(),
        source,
    })?;
    let folder = manifest.parent().unwrap_or(Path::new(""));
    let file = named(folder, path);
    let is = |e: &RawElement| e.attr("file").is_some_and(|f| same_file(f, &file));
    let places = |of: &RawElement| {
        let same = of.elements().filter(|(_, e)| is(e));
        same.map(|(i, _)| i).collect::<Vec<_>>()
    };
    let root = &mut document.root;
    for place in places(root) {
        root.take_element(place);
    }
    root.drop_holes();
    for place in 0..root.children().len() {
        if let Some(group) = element_mut(root, place).filter(|e| e.is("FileGroup")) {
            for inner in places(group) {
                group.take_element(inner);
            }
            group.drop_holes();
        }
    }
    let files = |of: &RawElement| {
        let all = of.elements().filter(|(_, e)| e.attr("file").is_some());
        all.count()
    };
    let left = files(root) + root.elements().map(|(_, e)| files(e)).sum::<usize>();
    if let Some(version) = root.attr("modversion").map(next_version) {
        root.set_attr("modversion", version);
    }
    std::fs::remove_file(path).map_err(io(path))?;
    if left == 0 {
        std::fs::remove_file(manifest).map_err(io(manifest))?;
        // Only an empty folder goes: what the player has put there stays.
        let _ = path.parent().map(std::fs::remove_dir);
        let _ = std::fs::remove_dir(folder);
        return Ok(());
    }
    write_whole(manifest, &document.to_bytes())
}

/// The packages in a folder of the player's own, each with its submarine files.
#[must_use]
pub fn own(folder: &Path) -> Vec<(ContentPackage, Vec<PathBuf>)> {
    let folders = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut folders: Vec<PathBuf> = folders.map(|e| e.path()).collect();
    folders.sort();
    let read = |folder: PathBuf| {
        let manifest = folder.join(FILELIST);
        let package = ContentPackage::read(&manifest, PackageOrigin::Local).ok()?;
        let root = RawDocument::parse_bytes(&std::fs::read(&manifest).ok()?)
            .ok()?
            .root;
        let groups = root.elements().filter(|(_, e)| e.is("FileGroup"));
        let entries = root
            .elements()
            .chain(groups.flat_map(|(_, g)| g.elements()));
        let subs = entries.filter(|(_, e)| SUBMARINES.iter().any(|k| e.is(k)));
        let subs = subs.filter_map(|(_, e)| {
            let file = e.attr("file")?.replace('\\', "/");
            let within = file.strip_prefix(MOD_DIR).unwrap_or(&file);
            Some(folder.join(within.trim_start_matches('/')))
        });
        Some((package, subs.filter(|p| p.is_file()).collect()))
    };
    folders.into_iter().filter_map(read).collect()
}

/// The kinds of files that are submarines.
const SUBMARINES: [&str; 7] = [
    "Submarine",
    "Outpost",
    "OutpostModule",
    "Wreck",
    "BeaconStation",
    "EnemySubmarine",
    "NonPlayerSubmarine",
];

/// Gives an entry of the same file its new spelling.
fn rename(entry: &mut RawElement, kind: &str, file: &str) -> bool {
    let same = entry.is(kind) && entry.attr("file").is_some_and(|f| same_file(f, file));
    if same {
        entry.set_attr("file", file);
    }
    same
}

/// An autosave as its index names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutoSave {
    /// The file.
    pub path: PathBuf,
    /// The submarine's name.
    pub name: String,
    /// When: seconds since the year 1.
    pub time: i64,
}

/// The name of the index of autosaves.
const INDEX: &str = "autosaves.xml";

fn index(folder: &Path) -> RawElement {
    let read = std::fs::read(folder.join(INDEX)).ok();
    let document = read.and_then(|b| RawDocument::parse_bytes(&b).ok());
    document.map_or_else(|| RawElement::new("AutoSaves"), |d| d.root)
}

/// The autosaves in a folder, the newest first.
#[must_use]
pub fn autosaves(folder: &Path) -> Vec<AutoSave> {
    let root = index(folder);
    let mut all: Vec<AutoSave> = { root.elements() }
        .filter_map(|(_, e)| {
            // Only the name counts: the folder may have moved.
            let file = e.attr("file")?.rsplit(['/', '\\']).next()?.to_owned();
            Some(AutoSave {
                path: folder.join(file),
                name: e.attr("name").unwrap_or_default().to_owned(),
                time: e
                    .attr("time")
                    .and_then(|t| t.trim().parse().ok())
                    .unwrap_or(0),
            })
        })
        .filter(|a| a.path.is_file())
        .collect();
    all.sort_by_key(|a| std::cmp::Reverse(a.time));
    all
}

/// Writes an autosave and forgets the oldest ones, so that no more than `most` stay. `milliseconds`: since the year 1.
pub fn autosave(
    folder: &Path,
    root: RawElement,
    name: &str,
    milliseconds: i64,
    most: usize,
) -> Result<(), SaveError> {
    let file = format!("AutoSave_{milliseconds}.sub");
    write_submarine(&folder.join(&file), root)?;
    let mut kept = autosaves(folder);
    for old in kept.split_off(kept.len().min(most.saturating_sub(1))) {
        if let Err(e) = std::fs::remove_file(&old.path) {
            tracing::warn!("{}: {e}", old.path.display());
        }
    }
    kept.reverse();
    kept.push(AutoSave {
        path: folder.join(&file),
        name: name.to_owned(),
        time: milliseconds / 1000,
    });
    let mut list = RawElement::new("AutoSaves");
    for save in kept {
        let mut entry = RawElement::new("AutoSave");
        let file = save.path.file_name().unwrap_or_default().to_string_lossy();
        entry.set_attr("file", file.into_owned());
        entry.set_attr("name", save.name);
        entry.set_attr("time", save.time.to_string());
        list.push(entry);
    }
    write_whole(
        &folder.join(INDEX),
        &RawDocument::with_declaration(list).to_bytes(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own for a test, gone afterwards.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("abyssal-editor-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn versions_and_names() {
        let next = ["1.0.0", "1.0.9", "v7", "19", "5", "beta", "1.0.007", ""].map(next_version);
        assert_eq!(
            next,
            ["1.0.1", "1.0.10", "v8", "110", "5", "beta", "1.0.8", ""]
        );
        assert_eq!(checked_name(" Tub ").unwrap(), "Tub");
        assert!(matches!(checked_name("  "), Err(SaveError::NoName)));
        for bad in ["a/b", "a\\b", "a:b", "..", "a\nb"] {
            assert!(
                matches!(checked_name(bad), Err(SaveError::BadName(_))),
                "{bad:?}"
            );
        }
    }

    #[test]
    fn a_new_package_and_a_second_submarine_in_it() {
        let folder = Folder::new("package");
        let (manifest, sub) = new_package(&folder.0, "Tub", SubType::Player).unwrap();
        write_submarine(&sub, RawElement::new("Submarine")).unwrap();
        assert_eq!(sub, folder.0.join("Tub/Tub.sub"));
        let read = abyssal_formats::sub_file::read_submarine_raw(&sub).unwrap();
        assert_eq!(read.root.name(), "Submarine");
        // Nobody's package is overwritten.
        let again = new_package(&folder.0, "Tub", SubType::Player);
        assert!(matches!(again, Err(SaveError::Exists(n)) if n == "Tub"));
        add_to_package(&manifest, &sub, SubType::Player).unwrap();
        add_to_package(
            &manifest,
            &folder.0.join("Tub/Wrecks/Old.sub"),
            SubType::Wreck,
        )
        .unwrap();
        let text = std::fs::read_to_string(&manifest).unwrap();
        assert!(text.contains(r#"modversion="1.0.2""#), "{text}");
        assert_eq!(text.matches("Tub.sub").count(), 1);
        assert!(
            text.contains(r#"<Wreck file="%ModDir%/Wrecks/Old.sub""#),
            "{text}"
        );
        let found = own(&folder.0);
        assert_eq!((found.len(), found[0].0.name.as_str()), (1, "Tub"));
        // The wreck is in the list, but there is no such file.
        assert_eq!(found[0].1, std::slice::from_ref(&sub));
        remove_from_package(&manifest, &sub).unwrap();
        assert!(!sub.exists() && manifest.exists());
        let wreck = folder.0.join("Tub/Wrecks/Old.sub");
        write_submarine(&wreck, RawElement::new("Submarine")).unwrap();
        remove_from_package(&manifest, &wreck).unwrap();
        assert!(!manifest.exists() && own(&folder.0).is_empty());
    }

    #[test]
    fn an_assembly_has_a_package_of_its_own() {
        let folder = Folder::new("assembly");
        let root = || RawElement::new("ItemAssembly");
        let manifest = write_assembly(&folder.0, "Lamps", root(), false).unwrap();
        assert!(folder.0.join("Lamps/Lamps.xml").is_file());
        assert!(
            std::fs::read_to_string(&manifest)
                .unwrap()
                .contains("ItemAssembly")
        );
        let again = |over| write_assembly(&folder.0, "Lamps", root(), over);
        assert!(matches!(again(false), Err(SaveError::Exists(_))) && again(true).is_ok());
        // A package of something else is not touched.
        new_package(&folder.0, "Tub", SubType::Player).unwrap();
        assert!(write_assembly(&folder.0, "Tub", root(), true).is_err());
    }

    #[test]
    fn a_manifest_keeps_what_it_has() {
        let folder = Folder::new("manifest");
        let manifest = folder.0.join(FILELIST);
        let before = r#"<contentpackage name="Mine" modversion="2.3" expectedhash="AB" odd="1">
  <!-- mine -->
  <FileGroup><Submarine file="%ModDir%\subs\tub.sub"/></FileGroup>
  <Item file="%ModDir%/items.xml"/>
</contentpackage>"#;
        std::fs::write(&manifest, before).unwrap();
        add_to_package(&manifest, &folder.0.join("Subs/Tub.sub"), SubType::Player).unwrap();
        let text = std::fs::read_to_string(&manifest).unwrap();
        for part in [
            "<!-- mine -->",
            r#"odd="1""#,
            r#"modversion="2.4""#,
            "%ModDir%/Subs/Tub.sub",
            "items.xml",
        ] {
            assert!(text.contains(part), "{part}: {text}");
        }
        assert!(!text.contains("expectedhash") && text.matches("<Submarine").count() == 1);
    }

    #[test]
    fn the_newest_autosaves_stay() {
        let folder = Folder::new("autosaves");
        for i in 1..=5 {
            autosave(&folder.0, RawElement::new("Submarine"), "Tub", i * 1000, 3).unwrap();
        }
        let left = autosaves(&folder.0);
        let times: Vec<i64> = left.iter().map(|a| a.time).collect();
        assert_eq!(times, [5, 4, 3]);
        let files = std::fs::read_dir(&folder.0).unwrap().count();
        assert_eq!(files, 4, "three submarines and the index");
    }
}
