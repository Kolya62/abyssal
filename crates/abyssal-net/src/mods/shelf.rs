// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The mods this machine has got from servers.
//!
//! Rules: `docs/specs/net-mods.md` §6, §7.

use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use abyssal_content::{ContentPackage, Md5Hash, PackageOrigin, package_hash_of};
use abyssal_platform::CaseInsensitiveResolver;

use super::archive::{LIMITS, Unpacked, unpack};
use super::{ModError, told_hash};
use crate::structs::ServerContentPackage;

/// The file that marks a mod as not complete yet, or not looked at.
const MARKER: &str = ".copying";
/// The manifest.
const MANIFEST: &str = "filelist.xml";
/// The most bytes kept for later sessions.
const MOST: u64 = 4 * 1024 * 1024 * 1024;

/// The folder of downloaded mods.
#[derive(Debug, Clone)]
pub struct Shelf {
    folder: PathBuf,
}

impl Shelf {
    /// The downloads in `folder`, which need not exist.
    #[must_use]
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    /// Where files arrive.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Where a mod lies or will lie: readable, but nothing the server says means anything as a
    /// path, and different for every content.
    fn place(&self, mod_: &ServerContentPackage) -> Option<PathBuf> {
        let keep = |c: &char| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_');
        let name: String = mod_.name.chars().filter(keep).take(48).collect();
        let hash = told_hash(mod_)?.to_hex();
        Some(self.folder.join(format!("{} {hash}", name.trim()).trim()))
    }

    /// The mod from an earlier session, if it is still what the server means.
    #[must_use]
    pub fn find(
        &self,
        mod_: &ServerContentPackage,
        installed: &[ContentPackage],
        install_root: &Path,
    ) -> Option<ContentPackage> {
        let folder = self.place(mod_)?;
        if !folder.is_dir() {
            return None;
        }
        let good = if folder.join(MARKER).exists() {
            Err(ModError::Broken("it was not finished".to_owned()))
        } else {
            check(&folder, mod_, installed, install_root)
        };
        match good {
            Ok(package) => {
                // So that the ones nobody plays go first.
                let now = std::fs::FileTimes::new().set_modified(SystemTime::now());
                if let Ok(file) = std::fs::File::options()
                    .append(true)
                    .open(&package.manifest)
                {
                    let _ = file.set_times(now);
                }
                Some(package)
            }
            Err(e) => {
                tracing::warn!("the downloaded mod \"{}\" is of no use: {e}", mod_.name);
                remove(&folder);
                None
            }
        }
    }

    /// Unpacks what has come for a mod. It counts only after [`Self::confirm`].
    pub fn unpack(&self, mod_: &ServerContentPackage, packed: &Path) -> Result<Unpacked, ModError> {
        let folder = self.place(mod_).ok_or_else(|| ModError::WrongHash {
            found: String::new(),
            wanted: format!("{:02X?}", mod_.hash_bytes),
        })?;
        remove(&folder);
        std::fs::create_dir_all(&folder)
            .and_then(|()| std::fs::write(folder.join(MARKER), b""))
            .map_err(|e| ModError::Io(folder.clone(), e))?;
        // An archive that brings a marker of its own meets this one and is refused.
        unpack(packed, &folder, LIMITS).inspect_err(|_| remove(&folder))
    }

    /// Looks whether an unpacked mod is the server's. The others of the same server have to be
    /// unpacked by then: a mod may name files of another one.
    pub fn confirm(
        &self,
        mod_: &ServerContentPackage,
        installed: &[ContentPackage],
        install_root: &Path,
    ) -> Result<ContentPackage, ModError> {
        let folder = self
            .place(mod_)
            .ok_or_else(|| ModError::Manifest("no hash".to_owned()))?;
        let package =
            check(&folder, mod_, installed, install_root).inspect_err(|_| remove(&folder))?;
        std::fs::remove_file(folder.join(MARKER)).map_err(|e| ModError::Io(folder, e))?;
        Ok(package)
    }

    /// The package of an unpacked mod, confirmed or not.
    pub fn read(&self, mod_: &ServerContentPackage) -> Result<ContentPackage, ModError> {
        let folder = self
            .place(mod_)
            .ok_or_else(|| ModError::Manifest("no hash".to_owned()))?;
        manifest(&folder)
    }

    /// Removes what was never finished, and the mods not used for longest when there are too many.
    /// `keep` are in use.
    pub fn tidy(&self, keep: &[PathBuf]) {
        self.tidy_down_to(keep, MOST);
    }

    fn tidy_down_to(&self, keep: &[PathBuf], most: u64) {
        let Ok(entries) = std::fs::read_dir(&self.folder) else {
            return;
        };
        let mut mods = Vec::new();
        let age = |path: &Path| {
            let changed = std::fs::metadata(path).and_then(|m| m.modified()).ok()?;
            SystemTime::now().duration_since(changed).ok()
        };
        for path in entries.filter_map(|e| Some(e.ok()?.path())) {
            if !path.is_dir() {
                // A transfer that a crash has cut off.
                if path.extension().is_some_and(|e| e == "part")
                    && age(&path).is_some_and(|a| a.as_secs() > 24 * 60 * 60)
                {
                    let _ = std::fs::remove_file(&path);
                }
                continue;
            }
            if keep.contains(&path) {
                continue;
            }
            if path.join(MARKER).exists() {
                remove(&path);
                continue;
            }
            let used = std::fs::metadata(path.join(MANIFEST)).and_then(|m| m.modified());
            mods.push((used.unwrap_or(SystemTime::UNIX_EPOCH), size_of(&path), path));
        }
        mods.sort();
        let mut total: u64 = mods.iter().map(|m| m.1).sum();
        for (_, size, path) in mods {
            if total <= most {
                break;
            }
            tracing::info!("removing {}: not used for long", path.display());
            remove(&path);
            total -= size;
        }
    }
}

fn manifest(folder: &Path) -> Result<ContentPackage, ModError> {
    let manifest = CaseInsensitiveResolver::new()
        .resolve(&folder.join(MANIFEST))
        .ok_or_else(|| ModError::Manifest(format!("it has no {MANIFEST}")))?;
    let package = ContentPackage::read(&manifest.path, PackageOrigin::Downloaded)
        .map_err(|e| ModError::Manifest(e.to_string()))?;
    if let Some(e) = package.fatal_errors.first() {
        return Err(ModError::Manifest(e.clone()));
    }
    Ok(package)
}

/// The package in `folder`, if it is the one the server means and nothing in it is forbidden.
fn check(
    folder: &Path,
    mod_: &ServerContentPackage,
    installed: &[ContentPackage],
    install_root: &Path,
) -> Result<ContentPackage, ModError> {
    let package = manifest(folder)?;
    if package.has_plugin() {
        return Err(ModError::Plugin);
    }
    let resolver = CaseInsensitiveResolver::new();
    let hash = package_hash_of(&package, installed, install_root, &resolver);
    if told_hash(mod_) != Some(hash) {
        return Err(ModError::WrongHash {
            found: hash.to_hex(),
            wanted: told_hash(mod_)
                .as_ref()
                .map_or_else(String::new, Md5Hash::to_hex),
        });
    }
    Ok(package)
}

fn size_of(folder: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|e| match e.metadata() {
            Ok(m) if m.is_dir() => size_of(&e.path()),
            Ok(m) => m.len(),
            Err(_) => 0,
        })
        .sum()
}

fn remove(folder: &Path) {
    match std::fs::remove_dir_all(folder) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => tracing::warn!("{}: {e}", folder.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::super::archive::pack;
    use super::super::{describe, tests::package};
    use super::*;
    use std::sync::atomic::AtomicBool;

    /// Packs a hand-written mod and says what a server tells of it.
    fn packed_mod(
        root: &Path,
        name: &str,
        files: &[(&str, &str)],
    ) -> (PathBuf, ServerContentPackage) {
        let from = root.join(format!("from {name}"));
        std::fs::create_dir_all(&from).expect("a folder");
        let list: String = files
            .iter()
            .filter(|(f, _)| f.ends_with(".xml"))
            .map(|(f, _)| format!(r#"<Item file="%ModDir%/{f}"/>"#))
            .collect();
        let xml = format!(r#"<contentpackage name="{name}">{list}</contentpackage>"#);
        std::fs::write(from.join("filelist.xml"), &xml).expect("writes");
        for (file, text) in files {
            std::fs::write(from.join(file), text).expect("writes");
        }
        let package = package(&xml, &from, PackageOrigin::Local);
        let hash = package_hash_of(&package, &[], root, &CaseInsensitiveResolver::new());
        let out = root.join(format!("{name}.gz"));
        pack(&from, &out, LIMITS, &AtomicBool::new(false)).expect("packs");
        (out, describe(&[(&package, hash)]).remove(0))
    }

    #[test]
    fn a_mod_counts_once_it_is_the_right_one() {
        let root = std::env::temp_dir().join(format!("abyssal-mod-shelf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("a folder");
        let shelf = Shelf::new(root.join("mods"));
        let (packed, told) = packed_mod(&root, "Lamps", &[("a.xml", "<Items/>"), ("x.lua", "die")]);
        assert!(shelf.find(&told, &[], &root).is_none());
        let done = shelf.unpack(&told, &packed).expect("unpacks");
        assert_eq!(done.code, ["x.lua"]);
        assert!(shelf.read(&told).is_ok());
        let kept = shelf.confirm(&told, &[], &root).expect("the right one");
        assert_eq!(
            (kept.name.as_str(), kept.origin),
            ("Lamps", PackageOrigin::Downloaded)
        );
        assert_eq!(kept.dir.parent(), Some(shelf.folder()));
        assert!(shelf.find(&told, &[], &root).is_some());

        // Changed since: gone.
        std::fs::write(kept.dir.join("a.xml"), "<Items><Item/></Items>").expect("writes");
        assert!(shelf.find(&told, &[], &root).is_none());
        assert!(!kept.dir.exists());

        // The server sends something else than it has told, or something it must not.
        let (other, other_told) = packed_mod(&root, "Lamps 2", &[("a.xml", "<Other/>")]);
        shelf.unpack(&told, &other).expect("unpacks");
        let got = shelf.confirm(&told, &[], &root);
        assert!(matches!(got, Err(ModError::WrongHash { .. })), "{got:?}");
        assert!(!kept.dir.exists());
        shelf.unpack(&other_told, &other).expect("unpacks");
        let left = shelf.place(&other_told).expect("a place");
        std::fs::write(
            left.join("filelist.xml"),
            r#"<contentpackage name="P"><PluginInfo file="p.xml"/></contentpackage>"#,
        )
        .expect("writes");
        let got = shelf.confirm(&other_told, &[], &root);
        assert!(matches!(got, Err(ModError::Plugin)), "{got:?}");

        // A name is no path.
        let mut sly = told.clone();
        sly.name = "../../evil".to_owned();
        assert_eq!(
            shelf.place(&sly).expect("a place").parent(),
            Some(shelf.folder())
        );
        sly.hash_bytes = vec![1, 2, 3];
        assert!(shelf.place(&sly).is_none());
        std::fs::remove_dir_all(&root).expect("removes");
    }

    #[test]
    fn old_mods_go_first() {
        let root = std::env::temp_dir().join(format!("abyssal-mod-tidy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let shelf = Shelf::new(root.clone());
        let made = |name: &str, age: u64| {
            let folder = root.join(name);
            std::fs::create_dir_all(&folder).expect("a folder");
            std::fs::write(folder.join("big"), [0; 1000]).expect("writes");
            let file = std::fs::File::create(folder.join(MANIFEST)).expect("a file");
            let at = SystemTime::now() - std::time::Duration::from_secs(age);
            file.set_times(std::fs::FileTimes::new().set_modified(at))
                .expect("a time");
            folder
        };
        let (old, middle, new) = (made("old", 300), made("middle", 200), made("new", 100));
        let half = made("half", 0);
        std::fs::write(half.join(MARKER), b"").expect("writes");
        shelf.tidy_down_to(std::slice::from_ref(&old), 1500);
        assert!(old.exists() && !middle.exists() && new.exists() && !half.exists());
        std::fs::remove_dir_all(&root).expect("removes");
    }
}
