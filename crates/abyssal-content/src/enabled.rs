// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The enabled package set and its order, from Abyssal's stored list or the
//! original's `config_player.xml`.
//! Rules: `docs/specs/content-packages.md` §3.3, `docs/specs/workshop-menu.md`
//! §11, §12 (where the enabled list lives).

use std::path::{Path, PathBuf};

use abyssal_xml::{Document, Element};

use crate::{ContentPackage, PackageOrigin};

/// File name of the original's player config, in the install root.
pub const PLAYER_CONFIG: &str = "config_player.xml";

/// The enabled packages, as indices into the discovered package list.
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

/// One stored package reference: a `<corepackage>` / `<package>` element of
/// the original's config, or an entry of Abyssal's stored list.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PackageRef {
    /// Manifest path: relative to the install root, or absolute. Matched
    /// ignoring case, with `\` and `/` treated alike.
    pub path: Option<String>,
    /// Package name, matched against names and alt names when the path
    /// matches nothing.
    pub name: Option<String>,
}

impl PackageRef {
    /// The reference to store for `package`, written like the original:
    /// the manifest path relative to the install root for packages inside the
    /// install (Vanilla, local mods, DLC), absolute otherwise (Workshop),
    /// always with `/` separators; plus the package name.
    pub fn for_package(package: &ContentPackage, install_root: &Path) -> Self {
        let path = match package.manifest.strip_prefix(install_root) {
            Ok(relative) if !relative.as_os_str().is_empty() => relative,
            _ => package.manifest.as_path(),
        };
        Self {
            path: Some(path.to_string_lossy().replace('\\', "/")),
            name: Some(package.name.clone()).filter(|n| !n.is_empty()),
        }
    }
}

/// An enabled list as Abyssal stores it (the `[content_packages]` settings
/// section, converted by the caller): core, regular packages from the top of
/// the mod list, and the auto-order setting.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct StoredList {
    /// The core package.
    pub core: PackageRef,
    /// Regular packages, top of the mod list first.
    pub regular: Vec<PackageRef>,
    /// `autoordermodlist`.
    pub auto_order: bool,
}

impl StoredList {
    /// The list to store for `core` and `regular` (indices into `packages`,
    /// top of the mod list first). Invalid indices are skipped.
    pub fn from_indices(
        core: usize,
        regular: &[usize],
        auto_order: bool,
        install_root: &Path,
        packages: &[ContentPackage],
    ) -> Self {
        let reference = |i: usize| {
            packages
                .get(i)
                .map(|p| PackageRef::for_package(p, install_root))
        };
        Self {
            core: reference(core).unwrap_or_default(),
            regular: regular.iter().filter_map(|&i| reference(i)).collect(),
            auto_order,
        }
    }
}

impl EnabledSet {
    /// The enabled set the game should use: Abyssal's stored list when there
    /// is one, otherwise the original's `config_player.xml` in the install
    /// (read-only). Returns `None` if `packages` contains no Vanilla package.
    /// Rules: `docs/specs/workshop-menu.md` §12, `content-packages.md` §3.3.
    pub fn resolve(
        stored: Option<&StoredList>,
        install_root: &Path,
        packages: &[ContentPackage],
    ) -> Option<Self> {
        match stored {
            Some(list) => Self::from_refs(
                Some(&list.core),
                &list.regular,
                list.auto_order,
                install_root,
                packages,
            ),
            None => Self::read(install_root, packages),
        }
    }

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
        let auto_order = config
            .and_then(|c| c.attr("autoordermodlist"))
            .and_then(|v| abyssal_xml::values::parse_bool(v).ok())
            .unwrap_or(true);
        let language = config
            .and_then(|c| c.attr("language"))
            .filter(|l| !l.trim().is_empty())
            .map(str::to_owned);
        let list = config.and_then(|c| c.child("contentpackages"));
        let core = list.and_then(|l| l.child("corepackage")).map(package_ref);
        let regular: Vec<PackageRef> = list
            .and_then(|l| l.child("regularpackages"))
            .map(|r| r.children_named("package").map(package_ref).collect())
            .unwrap_or_default();
        let mut set = Self::build(core.as_ref(), &regular, auto_order, install_root, packages)?;
        set.language = language;
        // No `<contentpackages>` at all is a fresh install, not a problem.
        if list.is_none() {
            set.notes.clear();
        }
        Some(set)
    }

    /// Builds the set from stored references with the same lookup rules as
    /// the original's config (`content-packages.md` §3.3): path first, then
    /// name or alt name; a missing or unknown core falls back to Vanilla;
    /// unknown regular entries and repeated entries are dropped (with a
    /// note); the list is auto-ordered if `auto_order` is on. `language` is
    /// `None`. Returns `None` if `packages` contains no Vanilla package.
    pub fn from_refs(
        core: Option<&PackageRef>,
        regular: &[PackageRef],
        auto_order: bool,
        install_root: &Path,
        packages: &[ContentPackage],
    ) -> Option<Self> {
        Self::build(core, regular, auto_order, install_root, packages)
    }

    fn build(
        core: Option<&PackageRef>,
        regular: &[PackageRef],
        auto_order: bool,
        install_root: &Path,
        packages: &[ContentPackage],
    ) -> Option<Self> {
        let vanilla = packages
            .iter()
            .position(|p| p.origin == PackageOrigin::Vanilla)?;
        let mut set = Self {
            core: vanilla,
            regular: Vec::new(),
            language: None,
            auto_order,
            notes: Vec::new(),
        };
        match core {
            None => set
                .notes
                .push("no core package configured; using Vanilla".to_owned()),
            Some(core) => match find(core, install_root, packages, true) {
                Some(index) => set.core = index,
                None => set.notes.push(format!(
                    "core package {} not found; using Vanilla",
                    describe(core)
                )),
            },
        }
        for reference in regular {
            match find(reference, install_root, packages, false) {
                Some(index) if !set.regular.contains(&index) => set.regular.push(index),
                Some(_) => {}
                // The original drops missing entries silently; we keep a note.
                None => set
                    .notes
                    .push(format!("enabled package {} not found", describe(reference))),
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

    /// The list to store for this set (see [`StoredList::from_indices`]).
    pub fn stored_list(&self, install_root: &Path, packages: &[ContentPackage]) -> StoredList {
        StoredList::from_indices(
            self.core,
            &self.regular,
            self.auto_order,
            install_root,
            packages,
        )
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

    #[test]
    fn refs_are_written_like_the_original() {
        let pkgs = packages();
        let root = Path::new("/game");
        assert_eq!(
            PackageRef::for_package(&pkgs[0], root),
            PackageRef {
                path: Some("Content/ContentPackages/Vanilla.xml".into()),
                name: Some("Vanilla".into()),
            }
        );
        assert_eq!(
            PackageRef::for_package(&pkgs[1], root).path.as_deref(),
            Some("LocalMods/A/filelist.xml")
        );
        assert_eq!(
            PackageRef::for_package(&pkgs[2], root).path.as_deref(),
            Some("/data/WorkshopMods/Installed/1/filelist.xml"),
            "outside the install: absolute"
        );
    }

    #[test]
    fn stored_list_round_trips() {
        let pkgs = packages();
        let root = Path::new("/game");
        let stored = StoredList::from_indices(0, &[2, 1], false, root, &pkgs);
        assert_eq!(stored.regular.len(), 2);
        let set = EnabledSet::resolve(Some(&stored), root, &pkgs).unwrap();
        assert_eq!((set.core, set.regular.clone()), (0, vec![2, 1]));
        assert!(set.notes.is_empty(), "{:?}", set.notes);
        assert!(!set.auto_order);
        assert_eq!(set.language, None);
        assert_eq!(set.stored_list(root, &pkgs), stored);
    }

    #[test]
    fn stored_list_falls_back_to_names_and_notes_missing_packages() {
        let pkgs = packages();
        let root = Path::new("/elsewhere");
        let stored = StoredList {
            core: PackageRef {
                path: Some("Content/ContentPackages/Vanilla.xml".into()),
                name: Some("Vanilla".into()),
            },
            regular: vec![
                PackageRef {
                    path: Some("LocalMods/A/filelist.xml".into()),
                    name: Some("Mod A".into()),
                },
                PackageRef {
                    path: Some("LocalMods/Gone/filelist.xml".into()),
                    name: Some("Gone".into()),
                },
                PackageRef {
                    path: None,
                    name: Some("old b".into()),
                },
                PackageRef {
                    path: None,
                    name: Some("Mod A".into()),
                },
            ],
            auto_order: false,
        };
        // The install moved: paths no longer match, names still do.
        let set = EnabledSet::resolve(Some(&stored), root, &pkgs).unwrap();
        assert_eq!(set.core, 0);
        assert_eq!(set.regular, [1, 2], "repeated entries are dropped");
        assert_eq!(set.notes.len(), 1, "{:?}", set.notes);
        assert!(set.notes[0].contains("Gone"));

        let unknown_core = StoredList {
            core: PackageRef {
                path: None,
                name: Some("Mod A".into()),
            },
            ..StoredList::default()
        };
        let set = EnabledSet::resolve(Some(&unknown_core), root, &pkgs).unwrap();
        assert_eq!(set.core, 0, "a regular package is never the core");
        assert_eq!(set.notes.len(), 1);
    }

    #[test]
    fn stored_list_is_auto_ordered() {
        let mut pkgs = packages();
        let doc = Document::parse(r#"<contentpackage name="Mod A"><Dependency names="Mod B" order="Above"/></contentpackage>"#).unwrap();
        pkgs[1] = ContentPackage::from_element(
            &doc.root,
            Path::new("/game/LocalMods/A/filelist.xml"),
            PackageOrigin::Local,
        );
        let root = Path::new("/game");
        let mut stored = StoredList::from_indices(0, &[2, 1], true, root, &pkgs);
        assert_eq!(
            EnabledSet::resolve(Some(&stored), root, &pkgs)
                .unwrap()
                .regular,
            [1, 2]
        );
        stored.auto_order = false;
        assert_eq!(
            EnabledSet::resolve(Some(&stored), root, &pkgs)
                .unwrap()
                .regular,
            [2, 1]
        );
    }

    #[test]
    fn without_a_stored_list_the_original_config_is_read() {
        let dir = std::env::temp_dir().join(format!("abyssal-enabled-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join(PLAYER_CONFIG),
            r#"<config><contentpackages><corepackage/><regularpackages><package name="Mod B"/></regularpackages></contentpackages></config>"#,
        )
        .unwrap();
        let set = EnabledSet::resolve(None, &dir, &packages()).unwrap();
        assert_eq!(set.regular, [2]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
