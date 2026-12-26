// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Finding every content package available to the user.
//! Rules: `docs/specs/content-packages.md` §3.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use abyssal_platform::{GameInstall, OriginalUserData};
use rayon::prelude::*;

use crate::{ContentPackage, ManifestError, PackageOrigin};

/// File name of a mod or DLC manifest.
const FILELIST: &str = "filelist.xml";

/// The folder of the player's own packages.
pub const LOCAL_MODS: &str = "LocalMods";

/// Marker file of a Workshop item that is still being copied.
const COPYING_MARKER: &str = ".copying";

/// Every package found, in a stable order: vanilla, DLC, local mods,
/// Workshop mods; folders sorted by name within each group.
#[derive(Debug, Default)]
pub struct Discovery {
    /// Packages whose manifest could be read.
    pub packages: Vec<ContentPackage>,
    /// Folders that looked like packages but could not be read.
    pub problems: Vec<DiscoveryProblem>,
}

/// A package folder that could not be used.
#[derive(Debug)]
pub struct DiscoveryProblem {
    /// Which group it belonged to.
    pub origin: PackageOrigin,
    /// The manifest.
    pub path: PathBuf,
    /// What went wrong.
    pub error: ManifestError,
}

impl Discovery {
    /// The core packages found (vanilla plus any core mods).
    pub fn core_packages(&self) -> impl Iterator<Item = &ContentPackage> {
        self.packages.iter().filter(|p| p.is_core)
    }
}

/// Discovers vanilla, DLC, local and Workshop packages, plus packages in
/// the folder Steam downloads subscribed items to and in
/// `extra_mod_dirs` (folders laid out like the Workshop folder: one package
/// per subfolder, e.g. a steamcmd download; the packages of a folder named `LocalMods` are
/// the player's own). Manifests are parsed in parallel;
/// the result order does not depend on thread timing. Nothing is created or
/// deleted on disk (unlike the original).
pub fn discover(
    install: &GameInstall,
    user_data: Option<&OriginalUserData>,
    extra_mod_dirs: &[PathBuf],
) -> Discovery {
    let mut candidates = vec![(PackageOrigin::Vanilla, install.vanilla_package())];
    candidates.extend(manifests_in(&install.dlc_dir(), PackageOrigin::Dlc));
    candidates.extend(manifests_in(
        &install.local_mods_dir(),
        PackageOrigin::Local,
    ));
    if let Some(user) = user_data {
        candidates.extend(manifests_in(
            &user.workshop_mods_dir(),
            PackageOrigin::Workshop,
        ));
        // The original copies these into its own folder when it starts; what it
        // has copied already is not listed twice.
        let known: Vec<OsString> = { candidates.iter() }
            .filter(|(origin, _)| *origin == PackageOrigin::Workshop)
            .filter_map(|(_, manifest)| item_folder(manifest))
            .collect();
        let steam = { install.steam_workshop_dirs().into_iter() }
            .flat_map(|dir| manifests_in(&dir, PackageOrigin::Workshop));
        let new = |(_, manifest): &(PackageOrigin, PathBuf)| {
            item_folder(manifest).is_none_or(|item| !known.contains(&item))
        };
        candidates.extend(steam.filter(new));
    }
    for dir in extra_mod_dirs {
        let own = dir.file_name().is_some_and(|n| n == LOCAL_MODS);
        let origin = if own {
            PackageOrigin::Local
        } else {
            PackageOrigin::Workshop
        };
        candidates.extend(manifests_in(dir, origin));
    }

    let results: Vec<_> = candidates
        .into_par_iter()
        .map(|(origin, manifest)| (origin, ContentPackage::read(&manifest, origin), manifest))
        .collect();

    let mut discovery = Discovery::default();
    for (origin, result, manifest) in results {
        match result {
            // The original only offers regular packages from the DLC folder.
            Ok(pkg) if origin == PackageOrigin::Dlc && pkg.is_core => {}
            Ok(pkg) => discovery.packages.push(pkg),
            Err(error) => discovery.problems.push(DiscoveryProblem {
                origin,
                path: manifest,
                error,
            }),
        }
    }
    discovery
}

/// The name of the folder a manifest lies in: for Workshop items their number.
fn item_folder(manifest: &Path) -> Option<OsString> {
    Some(manifest.parent()?.file_name()?.to_owned())
}

/// Manifests of the package folders directly inside `dir`, sorted by folder
/// name. The manifest name is matched ignoring case (`FileList.xml` happens).
fn manifests_in(dir: &Path, origin: PackageOrigin) -> Vec<(PackageOrigin, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut folders: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    folders.sort();
    folders
        .into_iter()
        .filter_map(|folder| {
            let files: Vec<PathBuf> = std::fs::read_dir(&folder)
                .ok()?
                .filter_map(Result::ok)
                .map(|e| e.path())
                .collect();
            let named = |name: &str| {
                files.iter().find(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.eq_ignore_ascii_case(name))
                })
            };
            if origin == PackageOrigin::Workshop && named(COPYING_MARKER).is_some() {
                return None;
            }
            Some((origin, named(FILELIST)?.clone()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steams_downloads_are_found_once() {
        let base = std::env::temp_dir().join(format!("abyssal-steam-items-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let user = OriginalUserData {
            root: base.join("user"),
        };
        let install = GameInstall {
            root: base.join("steamapps/common/Barotrauma"),
            source: abyssal_platform::InstallSource::Explicit,
        };
        let steam = base.join("steamapps/workshop/content/602960");
        let item = |dir: &Path, id: &str, name: &str| {
            std::fs::create_dir_all(dir.join(id)).unwrap();
            let xml = format!(r#"<contentpackage name="{name}" steamworkshopid="{id}"/>"#);
            std::fs::write(dir.join(id).join("filelist.xml"), xml).unwrap();
        };
        item(&steam, "11", "Both, from Steam");
        item(&steam, "22", "Only from Steam");
        item(&user.workshop_mods_dir(), "11", "Both, copied");
        let names = |user: Option<&OriginalUserData>| -> Vec<String> {
            let found = discover(&install, user, &[]).packages;
            found.into_iter().map(|p| p.name).collect()
        };
        assert_eq!(names(Some(&user)), ["Both, copied", "Only from Steam"]);
        assert!(
            names(None).is_empty(),
            "without the player's folders only the install"
        );
        std::fs::remove_dir_all(&base).unwrap();
    }
}
