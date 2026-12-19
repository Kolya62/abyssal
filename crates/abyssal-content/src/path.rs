// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Paths inside content packages (`%ModDir%/Items/items.xml`).
//! Rules: `docs/specs/content-packages.md` §4.

use std::path::{Path, PathBuf};

use crate::package::{ContentPackage, Dependency, parse_workshop_id};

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
        if !cleaned.to_ascii_lowercase().starts_with(MOD_DIR) {
            let path = PathBuf::from(&cleaned);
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
pub(crate) fn satisfies(dep: &Dependency, pkg: &ContentPackage) -> bool {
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
}
