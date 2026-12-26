// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Loading the files a package lists, in parallel, and hashing them.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_platform::CaseInsensitiveResolver;
use abyssal_xml::Document;
use rayon::prelude::*;

use crate::hash::{self, FileHashRule, Md5Hash};
use crate::path::expand_folders;
use crate::{ContentFileEntry, ContentPackage};

/// A successfully loaded content file.
#[derive(Debug)]
pub struct LoadedFile {
    /// Real path on disk.
    pub path: PathBuf,
    /// True if the manifest used different letter case than the file on disk.
    pub case_mismatch: bool,
    /// Parsed document, for XML-based files (`.xml`, `.sub`); `None` for
    /// other files.
    pub document: Option<Document>,
    /// XML parse error: the file exists and hashes, but its XML is broken.
    /// The original then fails the package when it loads the content.
    pub xml_error: Option<String>,
    /// The bytes of a `.sub` file, compressed as they are on the disk.
    pub packed: Option<Arc<[u8]>>,
    /// The file's contribution to the package hash.
    pub digest: Md5Hash,
}

/// Outcome for one manifest entry. An `Err` entry is dropped from the
/// package and from its hash, as in the original.
pub type FileLoadResult = Result<LoadedFile, String>;

/// Per-package result of [`load_package_files`].
#[derive(Debug)]
pub struct PackageLoadReport {
    /// Index of the package in the slice that was loaded.
    pub package: usize,
    /// One result per file entry, in manifest order.
    pub files: Vec<(ContentFileEntry, FileLoadResult)>,
    /// The package hash computed from the files that loaded.
    pub hash: Md5Hash,
}

impl PackageLoadReport {
    /// Whether the computed hash matches `expectedhash`: `None` if the
    /// original would not check it.
    pub fn expected_hash_ok(&self, package: &ContentPackage) -> Option<bool> {
        let expected = package.expected_hash.as_deref()?;
        hash::expected_hash_applies(package).then(|| self.hash.matches_str(expected))
    }
}

/// Loads and hashes every file of `packages` on the rayon pool.
///
/// `installed` is every known package (for `%ModDir:<package>%`). Results
/// come back in package order and manifest order regardless of which thread
/// finished first, so everything built from them is deterministic.
pub fn load_package_files(
    packages: &[ContentPackage],
    installed: &[ContentPackage],
    install_root: &Path,
    resolver: &CaseInsensitiveResolver,
) -> Vec<PackageLoadReport> {
    load_package_files_with_progress(packages, installed, install_root, resolver, &|_| {})
}

/// [`load_package_files`], calling `file_loaded(package index)` after each
/// file (from worker threads; the loading screen's percentage,
/// `loading-screen.md` §3.1).
pub fn load_package_files_with_progress(
    packages: &[ContentPackage],
    installed: &[ContentPackage],
    install_root: &Path,
    resolver: &CaseInsensitiveResolver,
    file_loaded: &(dyn Fn(usize) + Sync),
) -> Vec<PackageLoadReport> {
    packages
        .par_iter()
        .enumerate()
        .map(|(index, pkg)| {
            let files: Vec<(ContentFileEntry, FileLoadResult)> = pkg
                .files
                .par_iter()
                .map(|entry| {
                    let loaded = load_entry(pkg, entry, installed, install_root, resolver);
                    file_loaded(index);
                    (entry.clone(), loaded)
                })
                .collect();
            let hash = hash::package_hash(
                pkg,
                files
                    .iter()
                    .filter_map(|(entry, result)| result.as_ref().ok().map(|f| (entry, f.digest))),
            );
            PackageLoadReport {
                package: index,
                files,
                hash,
            }
        })
        .collect()
}

/// The hash of a package without parsing its files. A file that cannot be found does not count,
/// like everywhere (`docs/specs/content-hash.md` §3).
pub fn package_hash_of(
    pkg: &ContentPackage,
    installed: &[ContentPackage],
    install_root: &Path,
    resolver: &CaseInsensitiveResolver,
) -> Md5Hash {
    let digests: Vec<Option<Md5Hash>> = pkg
        .files
        .par_iter()
        .map(|entry| {
            let wanted = entry.path.resolve(pkg, install_root, installed).ok()?;
            let found = resolver.resolve(&wanted)?;
            let rule = hash::rule_for(&entry.kind);
            if rule == FileHashRule::Blank {
                return Some(Md5Hash::BLANK);
            }
            let bytes = std::fs::read(&found.path).ok()?;
            Some(hash::file_digest(rule, &bytes))
        })
        .collect();
    let known = pkg.files.iter().zip(digests);
    hash::package_hash(pkg, known.filter_map(|(entry, d)| Some((entry, d?))))
}

fn load_entry(
    pkg: &ContentPackage,
    entry: &ContentFileEntry,
    installed: &[ContentPackage],
    install_root: &Path,
    resolver: &CaseInsensitiveResolver,
) -> FileLoadResult {
    let wanted = entry
        .path
        .resolve(pkg, install_root, installed)
        .map_err(|e| format!("{}: {e}", entry.path.raw()))?;
    let found = resolver
        .resolve(&wanted)
        .ok_or_else(|| format!("file not found: {}", wanted.display()))?;
    let rule = hash::rule_for(&entry.kind);
    let extension = found
        .path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    let is_xml = matches!(extension.as_deref(), Some("xml" | "sub"));
    if rule == FileHashRule::Blank && !is_xml {
        return Ok(LoadedFile {
            path: found.path,
            case_mismatch: found.case_mismatch,
            document: None,
            xml_error: None,
            packed: None,
            digest: Md5Hash::BLANK,
        });
    }
    let bytes = std::fs::read(&found.path)
        .map_err(|e| format!("cannot read {}: {e}", found.path.display()))?;
    let digest = hash::file_digest(rule, &bytes);
    let parsed = match extension.as_deref() {
        Some("xml") => Some(
            Document::parse_bytes(&bytes)
                .map(|mut doc| {
                    // Texts name no files.
                    if !entry.kind.eq_ignore_ascii_case("text") {
                        expand_folders(&mut doc.root, pkg, install_root, installed);
                    }
                    doc
                })
                .map_err(|e| e.to_string()),
        ),
        Some("sub") => Some(abyssal_formats::parse_sub(&bytes).map_err(|e| e.to_string())),
        _ => None,
    };
    let (document, xml_error) = match parsed {
        Some(Ok(doc)) => (Some(doc), None),
        Some(Err(e)) => (None, Some(e)),
        None => (None, None),
    };
    let packed = (extension.as_deref() == Some("sub")).then(|| Arc::from(bytes));
    Ok(LoadedFile {
        path: found.path,
        case_mismatch: found.case_mismatch,
        document,
        xml_error,
        packed,
        digest,
    })
}
