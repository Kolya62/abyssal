// Copyright (C) 2026 Nikolai and the abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Background scan of the install's content packages for the Mods tab.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

use abyssal_content::{ContentPackage, EnabledSet, PackageOrigin};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall, OriginalUserData};

/// One package row.
#[derive(Debug, Clone)]
pub struct PackageRow {
    /// Display name.
    pub name: String,
    /// Vanilla, DLC, local or Workshop.
    pub origin: PackageOrigin,
    /// Enabled in the original's config.
    pub enabled: bool,
    /// Position in the load order (0 = core, then the mod list from the top,
    /// after automatic ordering), if enabled.
    pub position: Option<usize>,
    /// Short hash.
    pub hash: String,
    /// Number of file entries.
    pub files: usize,
    /// Reasons the original would refuse it.
    pub refused: Vec<String>,
    /// Warnings.
    pub warnings: Vec<String>,
}

/// Result of a scan.
#[derive(Debug, Clone, Default)]
pub struct ScanResult {
    /// Game version from Vanilla.
    pub game_version: Option<abyssal_core::GameVersion>,
    /// All packages.
    pub packages: Vec<PackageRow>,
    /// Folders that could not be read.
    pub unreadable: Vec<String>,
    /// Total files.
    pub files: usize,
    /// Notes from reading the enabled list (missing packages, order cycles).
    pub notes: Vec<String>,
    /// Text files of the enabled packages (core first), for the game's own
    /// labels of its settings.
    pub texts: Vec<abyssal_l10n::TextFile>,
}

impl ScanResult {
    /// Names of DLC packages found.
    pub fn dlc_names(&self) -> Vec<&str> {
        self.packages
            .iter()
            .filter(|p| p.origin == PackageOrigin::Dlc)
            .map(|p| p.name.as_str())
            .collect()
    }

    /// Number of packages the original would refuse.
    pub fn refused(&self) -> usize {
        self.packages
            .iter()
            .filter(|p| !p.refused.is_empty())
            .count()
    }
}

/// Starts a scan on a background thread.
pub fn start(install: GameInstall, extra_dirs: Vec<PathBuf>) -> Receiver<ScanResult> {
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let _ = sender.send(scan(&install, &extra_dirs));
    });
    receiver
}

fn scan(install: &GameInstall, extra_dirs: &[PathBuf]) -> ScanResult {
    let user = OriginalUserData::locate().filter(OriginalUserData::exists);
    let discovery = abyssal_content::discover(install, user.as_ref(), extra_dirs);
    let packages = &discovery.packages;
    let loaded = abyssal_content::load_package_files(
        packages,
        packages,
        &install.root,
        &CaseInsensitiveResolver::new(),
    );
    let enabled_set = EnabledSet::read(&install.root, packages);
    let enabled: Vec<usize> = enabled_set
        .as_ref()
        .map(|e| e.in_priority_order().collect())
        .unwrap_or_default();
    let notes = enabled_set.map(|e| e.notes).unwrap_or_default();
    let all: Vec<&ContentPackage> = packages.iter().collect();
    let mut texts = Vec::new();
    for &index in &enabled {
        let Some(report) = loaded.iter().find(|r| r.package == index) else {
            continue;
        };
        for (entry, result) in &report.files {
            if entry.kind.eq_ignore_ascii_case("text")
                && let Ok(file) = result
                && let Some(doc) = &file.document
            {
                texts.push(abyssal_l10n::TextFile::from_element(&doc.root));
            }
        }
    }
    let rows = loaded
        .iter()
        .map(|report| {
            let pkg = &packages[report.package];
            let verdict = abyssal_content::assess(pkg, report, &all);
            PackageRow {
                name: pkg.name.clone(),
                origin: pkg.origin,
                enabled: enabled.contains(&report.package),
                position: enabled.iter().position(|&i| i == report.package),
                hash: report.hash.short(),
                files: report.files.len(),
                refused: verdict.refused,
                warnings: verdict.warnings,
            }
        })
        .collect::<Vec<_>>();
    // Enabled packages first, in load order; the rest in discovery order.
    let mut rows = rows;
    rows.sort_by_key(|r| r.position.unwrap_or(usize::MAX));
    ScanResult {
        game_version: packages
            .iter()
            .find(|p| p.origin == PackageOrigin::Vanilla)
            .and_then(|p| p.game_version),
        files: rows.iter().map(|r| r.files).sum(),
        texts,
        notes,
        packages: rows,
        unreadable: discovery
            .problems
            .iter()
            .map(|p| format!("{}: {}", p.path.display(), p.error))
            .collect(),
    }
}
