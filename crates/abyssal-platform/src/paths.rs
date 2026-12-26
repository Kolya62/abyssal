// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Case-insensitive file lookup.
//!
//! Content and mods were written on Windows, where file names ignore case, so
//! references like `Content/items/Tools/tools.xml` must also find
//! `Content/Items/Tools/tools.xml` on Linux.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, RwLock};

/// Result of a successful lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    /// The real path on disk.
    pub path: PathBuf,
    /// True if the case of at least one component differed from the request.
    pub case_mismatch: bool,
}

/// Resolves paths ignoring case, caching directory listings.
///
/// Thread-safe: content files are resolved from many loader threads at once.
/// The lock only guards the listing cache during loading (not a per-frame hot
/// path), and listings are read far more often than written, hence `RwLock`.
#[derive(Debug, Default)]
pub struct CaseInsensitiveResolver {
    listings: RwLock<HashMap<PathBuf, Arc<Vec<OsString>>>>,
}

impl CaseInsensitiveResolver {
    /// Creates a resolver with an empty cache.
    pub fn new() -> Self {
        Self::default()
    }

    /// Finds `path` on disk. An exact match is returned as is; otherwise each
    /// missing component is matched against its directory ignoring case.
    /// Returns `None` if no matching file or folder exists.
    pub fn resolve(&self, path: &Path) -> Option<Resolved> {
        if path.symlink_metadata().is_ok() {
            return Some(Resolved {
                path: path.to_path_buf(),
                case_mismatch: false,
            });
        }
        let mut current = PathBuf::new();
        let mut case_mismatch = false;
        for component in path.components() {
            let Component::Normal(name) = component else {
                current.push(component);
                continue;
            };
            let exact = current.join(name);
            if exact.symlink_metadata().is_ok() {
                current = exact;
                continue;
            }
            let parent = if current.as_os_str().is_empty() {
                Path::new(".")
            } else {
                current.as_path()
            };
            let found = self.find_in_dir(parent, name)?;
            case_mismatch = true;
            current.push(found);
        }
        Some(Resolved {
            path: current,
            case_mismatch,
        })
    }

    /// Forgets cached listings (call after files were added or removed).
    pub fn clear(&self) {
        if let Ok(mut listings) = self.listings.write() {
            listings.clear();
        }
    }

    fn find_in_dir(&self, dir: &Path, name: &OsStr) -> Option<OsString> {
        let wanted = name.to_str().map(str::to_lowercase);
        let listing = self.listing(dir)?;
        listing
            .iter()
            .find(|entry| match (&wanted, entry.to_str()) {
                (Some(wanted), Some(entry)) => entry.to_lowercase() == *wanted,
                // Names that are not valid Unicode can only match exactly.
                _ => entry.as_os_str() == name,
            })
            .cloned()
    }

    fn listing(&self, dir: &Path) -> Option<Arc<Vec<OsString>>> {
        if let Ok(listings) = self.listings.read()
            && let Some(listing) = listings.get(dir)
        {
            return Some(Arc::clone(listing));
        }
        let entries: Vec<OsString> = std::fs::read_dir(dir)
            .ok()?
            .filter_map(|entry| entry.ok().map(|e| e.file_name()))
            .collect();
        let listing = Arc::new(entries);
        if let Ok(mut listings) = self.listings.write() {
            listings.insert(dir.to_path_buf(), Arc::clone(&listing));
        }
        Some(listing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_files_with_wrong_case() {
        let tmp = std::env::temp_dir().join(format!("abyssal-paths-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("Content/Items")).unwrap();
        std::fs::write(tmp.join("Content/Items/Tools.xml"), "").unwrap();

        let resolver = CaseInsensitiveResolver::new();
        let exact = resolver
            .resolve(&tmp.join("Content/Items/Tools.xml"))
            .unwrap();
        assert!(!exact.case_mismatch);

        let fuzzy = resolver
            .resolve(&tmp.join("content/ITEMS/tools.XML"))
            .unwrap();
        // Where the system itself does not tell large letters from small ones the file is found as it is asked for.
        if fuzzy.case_mismatch {
            assert_eq!(fuzzy.path, tmp.join("Content/Items/Tools.xml"));
        } else {
            assert!(cfg!(any(windows, target_os = "macos")) && fuzzy.path.is_file());
        }

        assert!(resolver.resolve(&tmp.join("Content/Missing.xml")).is_none());
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
