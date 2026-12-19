//! `abyssal check-install`: validates the install and every package.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use abyssal_content::{ContentPackage, LoadedFile, PackageOrigin};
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
    packages: Vec<PackageReport>,
    unreadable_packages: Vec<Problem>,
    languages: BTreeMap<String, LanguageReport>,
    load_time_ms: u128,
    threads: usize,
    total_files: usize,
    total_errors: usize,
}

#[derive(Debug, Serialize)]
struct PackageReport {
    name: String,
    origin: String,
    core: bool,
    game_version: Option<String>,
    mod_version: String,
    /// Package hash (uppercase hex), as the original computes it.
    hash: String,
    /// `expectedhash` check: `None` if the package has none (or the original
    /// would skip the check).
    expected_hash_ok: Option<bool>,
    manifest: String,
    /// Content type → number of files and of entries (prefabs) in them.
    kinds: BTreeMap<String, KindReport>,
    case_mismatches: usize,
    warnings: Vec<String>,
    errors: Vec<Problem>,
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

/// Runs the command and returns the process exit code: 0 if everything
/// loaded, 1 if any file failed, 2 if no install was found.
pub fn run(game_dir: Option<&Path>, json: bool) -> ExitCode {
    let install = match GameInstall::discover(game_dir) {
        Ok(install) => install,
        Err(e) => {
            tracing::error!("{e}");
            return ExitCode::from(2);
        }
    };
    let report = build_report(&install);
    if json {
        match serde_json::to_string_pretty(&report) {
            Ok(text) => print_line(&text),
            Err(e) => tracing::error!("cannot serialize report: {e}"),
        }
    } else {
        print_report(&report);
    }
    if report.total_errors == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn build_report(install: &GameInstall) -> Report {
    let user_data = OriginalUserData::locate().filter(OriginalUserData::exists);
    let started = Instant::now();
    let discovery = abyssal_content::discover(install, user_data.as_ref());
    let resolver = CaseInsensitiveResolver::new();
    let loaded = abyssal_content::load_package_files(
        &discovery.packages,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let load_time_ms = started.elapsed().as_millis();

    let mut text_files = Vec::new();
    let mut packages = Vec::new();
    let mut total_files = 0;
    let mut total_errors = 0;
    for report in &loaded {
        let pkg = &discovery.packages[report.package];
        let mut pkg_report = package_header(pkg);
        pkg_report.hash = report.hash.to_hex();
        pkg_report.expected_hash_ok = report.expected_hash_ok(pkg);
        for message in &pkg.fatal_errors {
            total_errors += 1;
            pkg_report.errors.push(Problem {
                path: pkg.manifest.display().to_string(),
                message: message.clone(),
            });
        }
        if pkg_report.expected_hash_ok == Some(false) {
            total_errors += 1;
            pkg_report.errors.push(Problem {
                path: pkg.manifest.display().to_string(),
                message: format!(
                    "hash calculation returned {}, expected {}",
                    report.hash,
                    pkg.expected_hash.as_deref().unwrap_or("")
                ),
            });
        }
        for (entry, result) in &report.files {
            total_files += 1;
            let kind = pkg_report.kinds.entry(entry.kind.clone()).or_default();
            kind.files += 1;
            match result {
                Ok(file) => {
                    if let Some(message) = &file.xml_error {
                        total_errors += 1;
                        pkg_report.errors.push(Problem {
                            path: entry.path.raw().to_owned(),
                            message: message.clone(),
                        });
                    }
                    kind.entries += entry_count(&entry.kind, file);
                    pkg_report.case_mismatches += usize::from(file.case_mismatch);
                    if entry.kind.eq_ignore_ascii_case("text")
                        && let Some(doc) = &file.document
                    {
                        text_files.push(TextFile::from_element(&doc.root));
                    }
                }
                Err(message) => {
                    total_errors += 1;
                    pkg_report.errors.push(Problem {
                        path: entry.path.raw().to_owned(),
                        message: message.clone(),
                    });
                }
            }
        }
        packages.push(pkg_report);
    }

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

    let game_version = discovery
        .packages
        .iter()
        .find(|p| p.origin == PackageOrigin::Vanilla)
        .and_then(|p| p.game_version);
    total_errors += discovery.problems.len();

    Report {
        abyssal_version: abyssal_core::ENGINE_VERSION,
        install: install.root.display().to_string(),
        install_source: format!("{:?}", install.source),
        game_version: game_version.map(|v| v.to_string()),
        game_version_supported: game_version.is_some_and(|v| v.is_supported()),
        user_data: user_data.map(|u| u.root.display().to_string()),
        packages,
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
        total_errors,
    }
}

fn package_header(pkg: &ContentPackage) -> PackageReport {
    PackageReport {
        name: pkg.name.clone(),
        origin: format!("{:?}", pkg.origin),
        core: pkg.is_core,
        game_version: pkg.game_version.map(|v| v.to_string()),
        mod_version: pkg.mod_version.clone(),
        hash: String::new(),
        expected_hash_ok: None,
        manifest: pkg.manifest.display().to_string(),
        kinds: BTreeMap::new(),
        case_mismatches: 0,
        warnings: pkg.warnings.clone(),
        errors: Vec::new(),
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
    print_line(&format!("abyssal {}", r.abyssal_version));
    print_line(&format!(
        "Install:   {} (found via {})",
        r.install, r.install_source
    ));
    print_line(&format!("Game:      {version} ({support})"));
    print_line(&format!(
        "User data: {}",
        r.user_data.as_deref().unwrap_or("not found")
    ));
    print_line("");
    for p in &r.packages {
        let core = if p.core { ", core" } else { "" };
        print_line(&format!(
            "Package \"{}\" [{}{core}] game {}",
            p.name,
            p.origin,
            p.game_version.as_deref().unwrap_or("?")
        ));
        let files: usize = p.kinds.values().map(|k| k.files).sum();
        print_line(&format!(
            "  hash {} (mod version {}{}), {} files in {} content types, {} errors, {} case mismatches",
            p.hash,
            p.mod_version,
            match p.expected_hash_ok {
                Some(true) => ", expectedhash OK",
                Some(false) => ", expectedhash MISMATCH",
                None => "",
            },
            files,
            p.kinds.len(),
            p.errors.len(),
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
        for e in &p.errors {
            print_line(&format!("  ERROR {}: {}", e.path, e.message));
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
        "{} files loaded in {} ms on {} threads, {} errors",
        r.total_files, r.load_time_ms, r.threads, r.total_errors
    ));
}
