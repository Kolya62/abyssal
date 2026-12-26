// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Paths inside content packages (`%ModDir%/Items/items.xml`).
//! Rules: `docs/specs/content-packages.md` §4.

use std::path::{Path, PathBuf};

use abyssal_xml::Element;

use crate::package::{ContentPackage, Dependency, PackageOrigin, parse_workshop_id};

/// A path as written in a manifest or content file.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ContentPath {
    raw: String,
}

/// Why a content path could not be resolved.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PathError {
    /// `%ModDir:<x>%` names no installed package.
    #[error("missing content package {0:?}")]
    MissingPackage(String),
    /// `%ModDir…` without a closing `%`.
    #[error("malformed %ModDir% reference")]
    Malformed,
    /// A package a server has sent names a place outside the game and the mods
    /// (`docs/specs/net-mods.md` §6).
    #[error("a downloaded package may not lead there")]
    Outside,
}

const MOD_DIR: &str = "%moddir";

impl ContentPath {
    /// Wraps a raw path string.
    pub fn new(raw: &str) -> Self {
        Self {
            raw: raw.trim().to_owned(),
        }
    }

    /// The path as written.
    pub fn raw(&self) -> &str {
        &self.raw
    }

    /// Expands `%ModDir%` / `%ModDir:<x>%` and makes the path absolute.
    ///
    /// `owner` is the package the path belongs to; `installed` are all known
    /// packages (enabled or not). Paths without `%ModDir…%` are relative to the
    /// install root; rooted paths are kept as they are.
    pub fn resolve(
        &self,
        owner: &ContentPackage,
        install_root: &Path,
        installed: &[ContentPackage],
    ) -> Result<PathBuf, PathError> {
        let cleaned = clean(&self.raw);
        let trusted = owner.origin != PackageOrigin::Downloaded;
        if !cleaned.to_ascii_lowercase().starts_with(MOD_DIR) {
            let path = PathBuf::from(&cleaned);
            if !trusted && !stays_below(&cleaned) && !in_a_package(&path, owner, installed) {
                return Err(PathError::Outside);
            }
            return Ok(if path.has_root() {
                path
            } else {
                install_root.join(path)
            });
        }
        // Byte offsets are safe: the `%ModDir` prefix is ASCII.
        let rest = &cleaned[MOD_DIR.len()..];
        let close = rest.find('%').ok_or(PathError::Malformed)?;
        let token = &rest[..close];
        let tail = rest[close + 1..].trim_start_matches('/');
        if !trusted && !stays_below(tail) {
            return Err(PathError::Outside);
        }
        let base = match token.strip_prefix(':') {
            None if token.is_empty() => owner.dir.as_path(),
            None => return Err(PathError::Malformed),
            Some(key) => find_package_dir(key.trim(), owner, installed)
                .ok_or_else(|| PathError::MissingPackage(key.trim().to_owned()))?,
        };
        Ok(base.join(tail))
    }
}

/// Normalizes separators: `\` → `/`, a leading `file:` is removed and
/// repeated `/` are collapsed.
fn clean(raw: &str) -> String {
    let replaced = raw.replace('\\', "/");
    let stripped = replaced
        .get(..5)
        .filter(|p| p.eq_ignore_ascii_case("file:"))
        .map_or(replaced.as_str(), |_| &replaced[5..]);
    let mut out = String::with_capacity(stripped.len());
    for c in stripped.chars() {
        if !(c == '/' && out.ends_with('/')) {
            out.push(c);
        }
    }
    out
}

/// Resolves `%ModDir:<key>%`, trying in order: the owner itself (name or
/// Workshop id), a dependency of the owner with that identifier, a package
/// with that Workshop id, a package with that name, a package with that
/// name or alt name.
/// Whether a path stays below the folder it is joined to, on every system.
fn stays_below(path: &str) -> bool {
    let mut depth = 0i32;
    !path.starts_with('/')
        && !path.contains(':')
        && path.split('/').all(|part| {
            match part {
                "" | "." => {}
                ".." => depth -= 1,
                _ => depth += 1,
            }
            depth >= 0
        })
}

/// Whether a whole path leads into the folder of a package, as those do that
/// [`expand_folders`] has written.
fn in_a_package(path: &Path, owner: &ContentPackage, installed: &[ContentPackage]) -> bool {
    let straight = path
        .components()
        .all(|c| !matches!(c, std::path::Component::ParentDir));
    let inside = |p: &ContentPackage| p.dir.is_absolute() && path.starts_with(&p.dir);
    straight && std::iter::once(owner).chain(installed).any(inside)
}

/// Writes whole paths in place of those that begin with `%ModDir%` or
/// `%ModDir:<x>%`, in every attribute below `el`: later readers do not know any
/// more which package an element comes from. What cannot be resolved stays as it
/// is.
pub fn expand_folders(
    el: &mut Element,
    owner: &ContentPackage,
    install_root: &Path,
    installed: &[ContentPackage],
) {
    for (_, value) in &mut el.attributes {
        let start = value.trim_start().get(..MOD_DIR.len());
        if start.is_some_and(|s| s.eq_ignore_ascii_case(MOD_DIR))
            && let Ok(path) = ContentPath::new(value.trim()).resolve(owner, install_root, installed)
        {
            *value = path.to_string_lossy().into_owned();
        }
    }
    for child in &mut el.children {
        expand_folders(child, owner, install_root, installed);
    }
}

fn find_package_dir<'a>(
    key: &str,
    owner: &'a ContentPackage,
    installed: &'a [ContentPackage],
) -> Option<&'a Path> {
    let key_id = parse_workshop_id(key);
    if owner.name.eq_ignore_ascii_case(key) || (key_id.is_some() && owner.workshop_id == key_id) {
        return Some(&owner.dir);
    }
    if let Some(dep) = owner.dependencies.iter().find(|d| d.identifier == key)
        && let Some(pkg) = installed.iter().find(|p| satisfies(dep, p))
    {
        return Some(&pkg.dir);
    }
    let found = installed
        .iter()
        .find(|p| key_id.is_some() && p.workshop_id == key_id)
        .or_else(|| installed.iter().find(|p| p.name.eq_ignore_ascii_case(key)))
        .or_else(|| {
            installed
                .iter()
                .find(|p| p.alt_names.iter().any(|n| n.eq_ignore_ascii_case(key)))
        });
    found.map(|p| p.dir.as_path())
}

/// Whether `pkg` satisfies `dep`.
pub fn satisfies(dep: &Dependency, pkg: &ContentPackage) -> bool {
    pkg.steam_app_id
        .is_some_and(|id| dep.steam_app_ids.contains(&id))
        || pkg
            .workshop_id
            .is_some_and(|id| dep.workshop_ids.contains(&id))
        || dep.names.iter().any(|n| {
            pkg.name.eq_ignore_ascii_case(n)
                || pkg.alt_names.iter().any(|a| a.eq_ignore_ascii_case(n))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The beginning of a whole path.
    const ROOT: &str = if cfg!(windows) { "C:/" } else { "/" };

    #[test]
    fn folders_are_written_out() {
        let xml = r#"<contentpackage name="A" steamworkshopid="7"/>"#;
        let (mut own, other) = (
            pkg(xml, &format!("{ROOT}w/7")),
            pkg(r#"<contentpackage name="Lib"/>"#, &format!("{ROOT}w/9")),
        );
        let installed = [own.clone(), other];
        let text = r#"<X a="%ModDir%/Items/a.png" b="Content/b.png" c="see %ModDir%">
            <Y d=" %moddir:Lib%\d.png" e="%ModDir:Nobody%/e.png" f="%ModDir%/../f.png"/></X>"#;
        let expand = |own: &ContentPackage| {
            let mut root = Document::parse(text).unwrap().root;
            expand_folders(&mut root, own, Path::new("/game"), &installed);
            let inner = root.children[0].clone();
            // Windows writes the joints of folders its own way.
            let at = |e: &Element, name: &str| e.attr(name).unwrap().replace('\\', "/");
            (
                ["a", "b", "c"].map(|n| at(&root, n)),
                ["d", "e", "f"].map(|n| at(&inner, n)),
            )
        };
        let (outer, inner) = expand(&own);
        assert_eq!(
            outer,
            [
                format!("{ROOT}w/7/Items/a.png").as_str(),
                "Content/b.png",
                "see %ModDir%"
            ]
        );
        assert_eq!(
            inner[..2],
            [format!("{ROOT}w/9/d.png").as_str(), "%ModDir:Nobody%/e.png"]
        );
        // A downloaded package does not get out of its folder, and its whole paths
        // are still its own.
        own.origin = PackageOrigin::Downloaded;
        let (outer, inner) = expand(&own);
        assert_eq!(inner[2], "%ModDir%/../f.png");
        let again = |raw: &str| ContentPath::new(raw).resolve(&own, Path::new("/game"), &installed);
        assert_eq!(again(&outer[0]), Ok(PathBuf::from(&outer[0])));
        assert_eq!(
            again(&format!("{ROOT}w/7/../8/a.png")),
            Err(PathError::Outside)
        );
        assert_eq!(again("/etc/passwd"), Err(PathError::Outside));
    }
    use crate::PackageOrigin;
    use abyssal_xml::Document;

    fn pkg(xml: &str, dir: &str) -> ContentPackage {
        let doc = Document::parse(xml).unwrap();
        ContentPackage::from_element(
            &doc.root,
            &Path::new(dir).join("filelist.xml"),
            PackageOrigin::Workshop,
        )
    }

    #[test]
    fn expands_mod_dir_forms() {
        let owner = pkg(
            r#"<contentpackage name="Mine" steamworkshopid="7">
                 <Dependency identifier="lib" names="Library"/></contentpackage>"#,
            "/w/7",
        );
        let other = pkg(
            r#"<contentpackage name="Other Mod" steamworkshopid="42"/>"#,
            "/w/42",
        );
        let library = pkg(
            r#"<contentpackage name="Lib v2" altnames="Library"/>"#,
            "/w/9",
        );
        let all = [owner.clone(), other, library];
        let root = Path::new("/game");
        let r = |raw: &str| ContentPath::new(raw).resolve(&owner, root, &all);

        assert_eq!(
            r("%ModDir%/Items/a.xml"),
            Ok(PathBuf::from("/w/7/Items/a.xml"))
        );
        assert_eq!(
            r("%moddir%\\Items\\\\a.xml"),
            Ok(PathBuf::from("/w/7/Items/a.xml"))
        );
        assert_eq!(r("%ModDir:mine%/a.xml"), Ok(PathBuf::from("/w/7/a.xml")));
        assert_eq!(r("%ModDir:lib%/b.xml"), Ok(PathBuf::from("/w/9/b.xml")));
        assert_eq!(
            r("%ModDir:other mod%/b.xml"),
            Ok(PathBuf::from("/w/42/b.xml"))
        );
        assert_eq!(
            r("%ModDir:STEAM_WORKSHOP_42%/b.xml"),
            Ok(PathBuf::from("/w/42/b.xml"))
        );
        assert_eq!(r("%ModDir:Library%/c.xml"), Ok(PathBuf::from("/w/9/c.xml")));
        assert_eq!(
            r("%ModDir:missing%/b.xml"),
            Err(PathError::MissingPackage("missing".into()))
        );
        assert_eq!(
            r("Content/Items/c.xml"),
            Ok(PathBuf::from("/game/Content/Items/c.xml"))
        );
        assert_eq!(r("file:/abs/d.xml"), Ok(PathBuf::from("/abs/d.xml")));
    }

    /// What a server has sent stays in the mods' folders and the game's
    /// (`docs/specs/net-mods.md` §6); an installed mod may name any place.
    #[test]
    fn a_downloaded_package_does_not_lead_outside() {
        let mut owner = pkg(r#"<contentpackage name="Sent"/>"#, "/d/Sent 0A");
        let library = pkg(r#"<contentpackage name="Lib"/>"#, "/w/9");
        let all = [owner.clone(), library];
        let root = Path::new("/game");
        let bad = [
            "/dev/zero",
            "C:/Windows/win.ini",
            "../secret.xml",
            "Content/../../secret.xml",
            "%ModDir%/../other/a.xml",
            "%ModDir:Lib%/../../a.xml",
            "%ModDir%/C:/a.xml",
        ];
        for raw in bad {
            assert!(ContentPath::new(raw).resolve(&owner, root, &all).is_ok());
        }
        owner.origin = PackageOrigin::Downloaded;
        let r = |raw: &str| ContentPath::new(raw).resolve(&owner, root, &all);
        for raw in bad {
            assert_eq!(r(raw), Err(PathError::Outside), "{raw}");
        }
        assert_eq!(
            r("%ModDir%\\Items\\a.xml"),
            Ok(PathBuf::from("/d/Sent 0A/Items/a.xml"))
        );
        assert_eq!(
            r("Content/Items/a.xml"),
            Ok(PathBuf::from("/game/Content/Items/a.xml"))
        );
        assert_eq!(r("%ModDir:Lib%/b.xml"), Ok(PathBuf::from("/w/9/b.xml")));
    }
}
