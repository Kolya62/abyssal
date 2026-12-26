// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `cargo xtask licences <file> [--target <triple>]`: writes the licences of
//! every crate that is in the program into one text, which goes with every
//! package (`docs/ARCHITECTURE.md` §17).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, ensure};
use serde::Deserialize;

/// How files with licences begin, in small letters.
const FILES: [&str; 6] = [
    "license",
    "licence",
    "copying",
    "notice",
    "copyright",
    "unlicense",
];

#[derive(Debug, Deserialize)]
struct Metadata {
    packages: Vec<Package>,
    resolve: Resolve,
}

#[derive(Debug, Deserialize)]
struct Package {
    id: String,
    name: String,
    version: String,
    license: Option<String>,
    license_file: Option<PathBuf>,
    repository: Option<String>,
    source: Option<String>,
    manifest_path: PathBuf,
}

#[derive(Debug, Deserialize)]
struct Resolve {
    nodes: Vec<Node>,
}

#[derive(Debug, Deserialize)]
struct Node {
    id: String,
    deps: Vec<Dep>,
}

#[derive(Debug, Deserialize)]
struct Dep {
    pkg: String,
    dep_kinds: Vec<Kind>,
}

#[derive(Debug, Deserialize)]
struct Kind {
    /// `None`: it is linked into the program; otherwise only for its build or its tests.
    kind: Option<String>,
}

/// The packages that are linked into the program, by name.
fn linked(data: &Metadata) -> Vec<&Package> {
    let nodes: HashMap<&str, &Node> = data
        .resolve
        .nodes
        .iter()
        .map(|n| (n.id.as_str(), n))
        .collect();
    let packages: HashMap<&str, &Package> =
        data.packages.iter().map(|p| (p.id.as_str(), p)).collect();
    let start = data
        .packages
        .iter()
        .find(|p| p.name == "abyssal" && p.source.is_none());
    let mut open: Vec<&str> = start.map(|p| p.id.as_str()).into_iter().collect();
    let mut seen: BTreeSet<&str> = open.iter().copied().collect();
    while let Some(id) = open.pop() {
        let Some(node) = nodes.get(id) else { continue };
        let normal = |d: &&Dep| d.dep_kinds.iter().any(|k| k.kind.is_none());
        for dep in node.deps.iter().filter(normal) {
            if seen.insert(&dep.pkg) {
                open.push(&dep.pkg);
            }
        }
    }
    // Our own crates are under the licence of the whole.
    let mut all: Vec<&Package> = { seen.iter() }
        .filter_map(|id| packages.get(id).copied())
        .filter(|p| p.source.is_some())
        .collect();
    all.sort_by(|a, b| (&a.name, &a.version).cmp(&(&b.name, &b.version)));
    all
}

/// The texts of the licences a package brings.
fn texts(package: &Package) -> Vec<String> {
    let Some(folder) = package.manifest_path.parent() else {
        return Vec::new();
    };
    let mut files: BTreeSet<PathBuf> = BTreeSet::new();
    files.extend(package.license_file.as_ref().map(|f| folder.join(f)));
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if FILES.iter().any(|f| name.starts_with(f)) && entry.path().is_file() {
            files.insert(entry.path());
        }
    }
    let read = |f: &PathBuf| std::fs::read(f).ok();
    let text = |b: Vec<u8>| {
        String::from_utf8_lossy(&b)
            .replace("\r\n", "\n")
            .trim()
            .to_owned()
    };
    files
        .iter()
        .filter_map(read)
        .map(text)
        .filter(|t| !t.is_empty())
        .collect()
}

/// Writes the file.
pub fn write(root: &Path, file: &Path, target: Option<&str>) -> Result<()> {
    let mut command = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()));
    command
        .current_dir(root)
        .args(["metadata", "--format-version", "1", "--locked"]);
    if let Some(target) = target {
        command.args(["--filter-platform", target]);
    }
    let out = command.output().context("cargo metadata")?;
    ensure!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let data: Metadata = serde_json::from_slice(&out.stdout).context("cargo metadata")?;
    let packages = linked(&data);
    ensure!(packages.len() > 50, "only {} crates found", packages.len());

    // The same text of many crates is written once.
    let mut by_text: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut page = String::from(
        "Abyssal contains these crates. Each is used under the licence named here; the texts follow below.\n\n",
    );
    for p in &packages {
        let name = format!("{} {}", p.name, p.version);
        let licence = p.license.as_deref().unwrap_or("see its text");
        let from = p.repository.as_deref().unwrap_or("https://crates.io");
        writeln!(page, "- {name}: {licence} ({from})")?;
        for text in texts(p) {
            by_text.entry(text).or_default().push(name.clone());
        }
    }
    let mut parts: Vec<(Vec<String>, String)> = by_text.into_iter().map(|(t, n)| (n, t)).collect();
    parts.sort();
    for (names, text) in parts {
        writeln!(page, "\n{}\n{}\n\n{text}", "=".repeat(80), names.join(", "))?;
    }
    std::fs::write(file, page).with_context(|| file.display().to_string())?;
    super::license::log(&format!(
        "licences of {} crates: {}",
        packages.len(),
        file.display()
    ));
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_linked_counts() {
        let package = |name: &str, own: bool| {
            let source = if own { "null" } else { "\"registry\"" };
            format!(
                r#"{{"id":"{name}","name":"{name}","version":"1.0.0","license":"MIT","license_file":null,
                "repository":null,"source":{source},"manifest_path":"/nowhere/Cargo.toml"}}"#
            )
        };
        let dep =
            |to: &str, kind: &str| format!(r#"{{"pkg":"{to}","dep_kinds":[{{"kind":{kind}}}]}}"#);
        let node =
            |id: &str, deps: &[String]| format!(r#"{{"id":"{id}","deps":[{}]}}"#, deps.join(","));
        let text = format!(
            r#"{{"packages":[{}],"resolve":{{"nodes":[{}]}}}}"#,
            [
                ("abyssal", true),
                ("b", false),
                ("c", false),
                ("test-only", false)
            ]
            .map(|(n, own)| package(n, own))
            .join(","),
            [
                node("abyssal", &[dep("b", "null"), dep("test-only", "\"dev\"")]),
                node("b", &[dep("c", "null")]),
                node("c", &[dep("b", "null")]),
                node("test-only", &[]),
            ]
            .join(",")
        );
        let data: Metadata = serde_json::from_str(&text).unwrap();
        let names: Vec<&str> = linked(&data).iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["b", "c"]);
        assert!(texts(&data.packages[1]).is_empty());
    }
}
