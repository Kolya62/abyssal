// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The enabled package set and its order, from the original's
//! `config_player.xml`. Rules: `docs/specs/content-packages.md` §3.3.

use std::path::{Path, PathBuf};

use abyssal_xml::{Document, Element};

use crate::{ContentPackage, PackageOrigin};

/// File name of the original's player config, in the install root.
pub const PLAYER_CONFIG: &str = "config_player.xml";

/// The packages the user enabled in the original, as indices into the
/// discovered package list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnabledSet {
    /// The enabled core package.
    pub core: usize,
    /// Enabled regular packages; the first one is the top of the mod list
    /// (highest priority).
    pub regular: Vec<usize>,
    /// UI language from the config root (`language`), if set.
    pub language: Option<String>,
    /// `autoordermodlist` (default true): whether [`Self::regular`] was
    /// sorted by the packages' order constraints.
    pub auto_order: bool,
    /// Things the original reports while reading the list.
    pub notes: Vec<String>,
}

/// One `<corepackage>` or `<package>` reference.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PackageRef {
    path: Option<String>,
    name: Option<String>,
}

impl EnabledSet {
    /// Reads `config_player.xml` from the install root. Without a config (a
    /// fresh install) only Vanilla is enabled. Returns `None` if `packages`
    /// contains no Vanilla package.
    pub fn read(install_root: &Path, packages: &[ContentPackage]) -> Option<Self> {
        let path = install_root.join(PLAYER_CONFIG);
        let root = std::fs::read(&path)
            .ok()
            .and_then(|bytes| Document::parse_bytes(&bytes).ok())
            .map(|doc| doc.root);
        Self::from_config(root.as_ref(), install_root, packages)
    }

    /// Builds the set from the config root element (`None` = no config file).
    pub fn from_config(
        config: Option<&Element>,
        install_root: &Path,
        packages: &[ContentPackage],
    ) -> Option<Self> {
        let vanilla = packages
            .iter()
            .position(|p| p.origin == PackageOrigin::Vanilla)?;
        let mut set = Self {
            core: vanilla,
            regular: Vec::new(),
            language: config
                .and_then(|c| c.attr("language"))
                .filter(|l| !l.trim().is_empty())
                .map(str::to_owned),
            auto_order: config
                .and_then(|c| c.attr("autoordermodlist"))
                .and_then(|v| abyssal_xml::values::parse_bool(v).ok())
                .unwrap_or(true),
            notes: Vec::new(),
        };
        let Some(list) = config.and_then(|c| c.child("contentpackages")) else {
            return Some(set);
        };

        match list.child("corepackage").map(package_ref) {
            None => set
                .notes
                .push("no core package configured; using Vanilla".to_owned()),
            Some(core) => match find(&core, install_root, packages, true) {
                Some(index) => set.core = index,
                None => set.notes.push(format!(
                    "core package {} not found; using Vanilla",
                    describe(&core)
                )),
            },
        }

        if let Some(regular) = list.child("regularpackages") {
            for reference in regular.children_named("package").map(package_ref) {
                match find(&reference, install_root, packages, false) {
                    Some(index) if !set.regular.contains(&index) => set.regular.push(index),
                    Some(_) => {}
                    // The original drops missing entries silently; we keep a note.
                    None => set.notes.push(format!(
                        "enabled package {} not found",
                        describe(&reference)
                    )),
                }
            }
        }
        if set.auto_order {
            match crate::auto_order(&set.regular, packages) {
                Ok(sorted) => set.regular = sorted,
                Err(cycle) => set.notes.push(cycle.to_string()),
            }
        }
        Some(set)
    }

    /// Core first, then regular packages from the top of the list: the
    /// order used for priorities and the merged hash.
    pub fn in_priority_order(&self) -> impl Iterator<Item = usize> + '_ {
        std::iter::once(self.core).chain(self.regular.iter().copied())
    }
}

fn package_ref(element: &Element) -> PackageRef {
    let non_empty = |name: &str| {
        element
            .attr(name)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    };
    PackageRef {
        path: non_empty("path"),
        name: non_empty("name"),
    }
}

fn describe(reference: &PackageRef) -> String {
    reference
        .path
        .as_deref()
        .or(reference.name.as_deref())
        .map_or_else(|| "(empty)".to_owned(), |s| format!("{s:?}"))
}

/// Finds a package by path (case-insensitive, separators normalized; relative
/// paths are relative to the install root), else by name or alt name.
fn find(
    reference: &PackageRef,
    install_root: &Path,
    packages: &[ContentPackage],
    core: bool,
) -> Option<usize> {
    let candidates = || {
        packages
            .iter()
            .enumerate()
            .filter(move |(_, p)| p.is_core == core && !(core && p.origin == PackageOrigin::Dlc))
    };
    if let Some(path) = &reference.path {
        let wanted = normalize(&absolute(install_root, path));
        if let Some((index, _)) = candidates().find(|(_, p)| normalize(&p.manifest) == wanted) {
            return Some(index);
        }
    }
    let name = reference.name.as_deref()?;
    candidates()
        .find(|(_, p)| {
            p.name.eq_ignore_ascii_case(name.trim())
                || p.alt_names
                    .iter()
                    .any(|a| a.eq_ignore_ascii_case(name.trim()))
        })
        .map(|(index, _)| index)
}

fn absolute(install_root: &Path, path: &str) -> PathBuf {
    let path = PathBuf::from(path.replace('\\', "/"));
    if path.has_root() {
        path
    } else {
        install_root.join(path)
    }
}

fn normalize(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkg(xml: &str, manifest: &str, origin: PackageOrigin) -> ContentPackage {
        let doc = Document::parse(xml).unwrap();
        ContentPackage::from_element(&doc.root, Path::new(manifest), origin)
    }

    fn packages() -> Vec<ContentPackage> {
        vec![
            pkg(
                r#"<contentpackage name="Vanilla" corepackage="true"/>"#,
                "/game/Content/ContentPackages/Vanilla.xml",
                PackageOrigin::Vanilla,
            ),
            pkg(
                r#"<contentpackage name="Mod A"/>"#,
                "/game/LocalMods/A/filelist.xml",
                PackageOrigin::Local,
            ),
            pkg(
                r#"<contentpackage name="Mod B" altnames="Old B"/>"#,
                "/data/WorkshopMods/Installed/1/filelist.xml",
                PackageOrigin::Workshop,
            ),
        ]
    }

    #[test]
    fn reads_core_and_regular_in_order() {
        let config = Document::parse(
            r#"<config language="Russian"><ContentPackages>
                 <corepackage path="Content/ContentPackages/Vanilla.xml"/>
                 <regularpackages>
                   <package path="/data/WorkshopMods/Installed/1/FILELIST.xml"/>
                   <package name="mod a"/>
                   <package path="LocalMods/Missing/filelist.xml"/>
                 </regularpackages>
               </ContentPackages></config>"#,
        )
        .unwrap();
        let set =
            EnabledSet::from_config(Some(&config.root), Path::new("/game"), &packages()).unwrap();
        assert_eq!(set.core, 0);
        assert_eq!(set.regular, [2, 1]);
        assert_eq!(set.language.as_deref(), Some("Russian"));
        assert_eq!(set.notes.len(), 1);
        assert_eq!(set.in_priority_order().collect::<Vec<_>>(), [0, 2, 1]);
    }

    #[test]
    fn sorts_unless_disabled() {
        let mut pkgs = packages();
        // Mod A must go above Mod B.
        let doc = Document::parse(r#"<contentpackage name="Mod A"><Dependency names="Mod B" order="Above"/></contentpackage>"#).unwrap();
        pkgs[1] = ContentPackage::from_element(
            &doc.root,
            Path::new("/game/LocalMods/A/filelist.xml"),
            PackageOrigin::Local,
        );
        let xml = |auto: &str| {
            format!(
                r#"<config autoordermodlist="{auto}"><contentpackages><corepackage/><regularpackages><package name="Mod B"/><package name="Mod A"/></regularpackages></contentpackages></config>"#
            )
        };
        let on = Document::parse(&xml("True")).unwrap();
        let set = EnabledSet::from_config(Some(&on.root), Path::new("/game"), &pkgs).unwrap();
        assert_eq!(set.regular, [1, 2]);
        let off = Document::parse(&xml("false")).unwrap();
        let set = EnabledSet::from_config(Some(&off.root), Path::new("/game"), &pkgs).unwrap();
        assert_eq!(set.regular, [2, 1]);
    }

    #[test]
    fn missing_config_means_vanilla_only() {
        let set = EnabledSet::from_config(None, Path::new("/game"), &packages()).unwrap();
        assert_eq!((set.core, set.regular.len()), (0, 0));
        let by_alt = Document::parse(r#"<config><contentpackages><corepackage/><regularpackages><package name="Old B"/></regularpackages></contentpackages></config>"#).unwrap();
        let set =
            EnabledSet::from_config(Some(&by_alt.root), Path::new("/game"), &packages()).unwrap();
        assert_eq!(set.regular, [2]);
        assert_eq!(
            set.notes.len(),
            1,
            "core without path or name falls back to Vanilla"
        );
    }
}
