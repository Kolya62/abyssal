// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `abyssal check-install`: validates the install and every package, and
//! tells which packages the original would refuse.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

use abyssal_content::{
    ContentPackage, EnabledSet, LoadedFile, Md5Hash, PackageOrigin, StoredList, hash,
};
use abyssal_l10n::TextFile;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall, OriginalUserData};
use serde::Serialize;

#[derive(Debug, Serialize)]
struct Report {
    abyssal_version: &'static str,
    install: String,
    install_source: String,
    game_version: Option<String>,
    game_version_supported: bool,
    user_data: Option<String>,
    enabled: EnabledReport,
    packages: Vec<PackageReport>,
    unreadable_packages: Vec<Problem>,
    languages: BTreeMap<String, LanguageReport>,
    load_time_ms: u128,
    threads: usize,
    total_files: usize,
    refused_packages: usize,
}

#[derive(Debug, Serialize)]
struct EnabledReport {
    /// Names in priority order: core first, then the mod list from the top.
    packages: Vec<String>,
    /// MD5 over the enabled packages' hashes, in that order.
    merged_hash: String,
    language: Option<String>,
    notes: Vec<String>,
}

#[derive(Debug, Serialize)]
struct PackageReport {
    name: String,
    origin: String,
    core: bool,
    enabled: bool,
    game_version: Option<String>,
    mod_version: String,
    workshop_id: Option<u64>,
    /// Package hash (uppercase hex), as the original computes it.
    hash: String,
    /// `expectedhash` check: `None` if there is none or the original skips it.
    expected_hash_ok: Option<bool>,
    manifest: String,
    /// Content type → number of files and of entries (prefabs) in them.
    kinds: BTreeMap<String, KindReport>,
    case_mismatches: usize,
    /// Why the original would refuse the package (empty: accepted).
    refused: Vec<String>,
    warnings: Vec<String>,
}

#[derive(Debug, Default, Serialize)]
struct KindReport {
    files: usize,
    entries: usize,
}

#[derive(Debug, Serialize)]
struct Problem {
    path: String,
    message: String,
}

#[derive(Debug, Serialize)]
struct LanguageReport {
    translated_name: String,
    files: usize,
    keys: usize,
}

/// Runs the command. Exit code: 0 if every package would be accepted, 1 if
/// any would be refused or could not be read, 2 if no install was found.
/// The enabled set comes from the mod list stored in the settings at
/// `config`, or the original's `config_player.xml` while there is none.
pub fn run(config: &Path, game_dir: Option<&Path>, mods_dirs: &[PathBuf], json: bool) -> ExitCode {
    let install = match GameInstall::discover(game_dir) {
        Ok(install) => install,
        Err(e) => {
            tracing::error!("{e}");
            return ExitCode::from(2);
        }
    };
    let stored = abyssal_config::Settings::load(config)
        .settings
        .content_packages
        .as_ref()
        .map(abyssal_launcher::stored_list);
    let report = build_report(&install, mods_dirs, stored.as_ref());
    if json {
        match serde_json::to_string_pretty(&report) {
            Ok(text) => print_line(&text),
            Err(e) => tracing::error!("cannot serialize report: {e}"),
        }
    } else {
        print_report(&report);
    }
    if report.refused_packages == 0 && report.unreadable_packages.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn build_report(
    install: &GameInstall,
    mods_dirs: &[PathBuf],
    stored: Option<&StoredList>,
) -> Report {
    let user_data = OriginalUserData::locate().filter(OriginalUserData::exists);
    let started = Instant::now();
    let discovery = abyssal_content::discover(install, user_data.as_ref(), mods_dirs);
    let packages = &discovery.packages;
    let resolver = CaseInsensitiveResolver::new();
    let loaded = abyssal_content::load_package_files(packages, packages, &install.root, &resolver);
    let load_time_ms = started.elapsed().as_millis();

    let enabled = EnabledSet::resolve(stored, &install.root, packages);
    let enabled_indices: Vec<usize> = enabled
        .as_ref()
        .map(|e| e.in_priority_order().collect())
        .unwrap_or_default();
    let all: Vec<&ContentPackage> = packages.iter().collect();

    let mut text_files = Vec::new();
    let mut package_reports = Vec::new();
    let mut total_files = 0;
    for report in &loaded {
        let pkg = &packages[report.package];
        let verdict = abyssal_content::assess(pkg, report, &all);
        let mut kinds: BTreeMap<String, KindReport> = BTreeMap::new();
        let mut case_mismatches = 0;
        for (entry, result) in &report.files {
            total_files += 1;
            let kind = kinds.entry(entry.kind.clone()).or_default();
            kind.files += 1;
            if let Ok(file) = result {
                kind.entries += entry_count(&entry.kind, file);
                case_mismatches += usize::from(file.case_mismatch);
                if entry.kind.eq_ignore_ascii_case("text")
                    && let Some(doc) = &file.document
                {
                    text_files.push(TextFile::from_element(&doc.root));
                }
            }
        }
        package_reports.push(PackageReport {
            name: pkg.name.clone(),
            origin: format!("{:?}", pkg.origin),
            core: pkg.is_core,
            enabled: enabled_indices.contains(&report.package),
            game_version: pkg.game_version.map(|v| v.to_string()),
            mod_version: pkg.mod_version.clone(),
            workshop_id: pkg.workshop_id,
            hash: report.hash.to_hex(),
            expected_hash_ok: report.expected_hash_ok(pkg),
            manifest: pkg.manifest.display().to_string(),
            kinds,
            case_mismatches,
            refused: verdict.refused,
            warnings: verdict.warnings,
        });
    }

    let enabled_hashes: Vec<Md5Hash> = enabled_indices.iter().map(|&i| loaded[i].hash).collect();
    let enabled_report = EnabledReport {
        packages: enabled_indices
            .iter()
            .map(|&i| packages[i].name.clone())
            .collect(),
        merged_hash: hash::merged_hash(&enabled_hashes).to_hex(),
        // The original's language, also when Abyssal keeps its own list.
        language: EnabledSet::read(&install.root, packages).and_then(|e| e.language),
        notes: enabled.map(|e| e.notes).unwrap_or_default(),
    };

    let languages = abyssal_l10n::languages(&text_files)
        .into_iter()
        .map(|(lang, info)| {
            (
                lang,
                LanguageReport {
                    translated_name: info.translated_name,
                    files: info.files,
                    keys: info.keys,
                },
            )
        })
        .collect();

    let game_version = packages
        .iter()
        .find(|p| p.origin == PackageOrigin::Vanilla)
        .and_then(|p| p.game_version);

    Report {
        abyssal_version: abyssal_core::ENGINE_VERSION,
        install: install.root.display().to_string(),
        install_source: format!("{:?}", install.source),
        game_version: game_version.map(|v| v.to_string()),
        game_version_supported: game_version.is_some_and(|v| v.is_supported()),
        user_data: user_data.map(|u| u.root.display().to_string()),
        enabled: enabled_report,
        refused_packages: package_reports
            .iter()
            .filter(|p| !p.refused.is_empty())
            .count(),
        packages: package_reports,
        unreadable_packages: discovery
            .problems
            .iter()
            .map(|p| Problem {
                path: p.path.display().to_string(),
                message: p.error.to_string(),
            })
            .collect(),
        languages,
        load_time_ms,
        threads: rayon_threads(),
        total_files,
    }
}

/// Number of entries a file contributes. A submarine file (`.sub`, any kind:
/// `Submarine`, `OutpostModule`, `Wreck`, …) is one entry. A file whose root
/// element is the content type itself (`<Character>` for kind `Character`)
/// holds one entry; otherwise the root is a container (`<Items>`,
/// `<Override>`, …) and each child is an entry. Non-XML files count as one.
///
/// This is a phase-0 estimate; exact counts come with typed prefab loading.
fn entry_count(kind: &str, file: &LoadedFile) -> usize {
    let is_sub = file
        .path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("sub"));
    match &file.document {
        Some(doc) if !is_sub && !doc.root.is(kind) && !doc.root.children.is_empty() => {
            doc.root.children.len()
        }
        _ => 1,
    }
}

fn rayon_threads() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from)
}

#[allow(clippy::print_stdout)] // This command's output is its purpose.
fn print_line(text: &str) {
    println!("{text}");
}

fn print_report(r: &Report) {
    let version = r.game_version.as_deref().unwrap_or("unknown");
    let support = if r.game_version_supported {
        "supported"
    } else {
        "NOT the targeted version"
    };
    print_line(&format!("Abyssal {}", r.abyssal_version));
    print_line(&format!(
        "Install:   {} (found via {})",
        r.install, r.install_source
    ));
    print_line(&format!("Game:      {version} ({support})"));
    print_line(&format!(
        "User data: {}",
        r.user_data.as_deref().unwrap_or("not found")
    ));
    print_line(&format!(
        "Enabled:   {} (merged hash {})",
        r.enabled.packages.join(" > "),
        r.enabled.merged_hash
    ));
    if let Some(language) = &r.enabled.language {
        print_line(&format!("Language:  {language}"));
    }
    for note in &r.enabled.notes {
        print_line(&format!("  note: {note}"));
    }
    print_line("");
    for p in &r.packages {
        let mut tags = vec![p.origin.clone()];
        if p.core {
            tags.push("core".into());
        }
        if p.enabled {
            tags.push("enabled".into());
        }
        if let Some(id) = p.workshop_id {
            tags.push(format!("workshop {id}"));
        }
        print_line(&format!(
            "Package \"{}\" [{}] game {}",
            p.name,
            tags.join(", "),
            p.game_version.as_deref().unwrap_or("?")
        ));
        let files: usize = p.kinds.values().map(|k| k.files).sum();
        let expected = match p.expected_hash_ok {
            Some(true) => ", expectedhash OK",
            Some(false) => ", expectedhash MISMATCH",
            None => "",
        };
        print_line(&format!(
            "  hash {} (mod version {}{expected}), {} files in {} content types, {} case mismatches",
            p.hash,
            p.mod_version,
            files,
            p.kinds.len(),
            p.case_mismatches
        ));
        for (kind, k) in &p.kinds {
            print_line(&format!(
                "    {kind:<28} {:>4} files {:>6} entries",
                k.files, k.entries
            ));
        }
        for w in &p.warnings {
            print_line(&format!("  warning: {w}"));
        }
        if p.refused.is_empty() {
            print_line("  verdict: the original would accept this package");
        } else {
            print_line(&format!(
                "  verdict: the original would REFUSE this package ({} reasons)",
                p.refused.len()
            ));
            for reason in &p.refused {
                print_line(&format!("    - {reason}"));
            }
        }
    }
    for p in &r.unreadable_packages {
        print_line(&format!("Unreadable package {}: {}", p.path, p.message));
    }
    print_line("");
    print_line(&format!("Languages ({}):", r.languages.len()));
    for (lang, l) in &r.languages {
        print_line(&format!(
            "  {lang:<24} {:<14} {:>2} files {:>6} keys",
            l.translated_name, l.files, l.keys
        ));
    }
    print_line("");
    print_line(&format!(
        "{} packages, {} files loaded in {} ms on {} threads; {} packages would be refused",
        r.packages.len(),
        r.total_files,
        r.load_time_ms,
        r.threads,
        r.refused_packages
    ));
}
