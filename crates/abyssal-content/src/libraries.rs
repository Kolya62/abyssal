// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The built C# libraries of a mod for LuaCs (ADR 0037): those `ModConfig.xml` names, else those in
//! `bin/<side>/<system>`.

use std::path::{Path, PathBuf};

use abyssal_platform::CaseInsensitiveResolver;
use abyssal_xml::Document;

use crate::{ContentPackage, ContentPath};

/// The file in which a mod says what LuaCs is to load.
const CONFIG: &str = "ModConfig.xml";

/// What mods call a system; `os` as in [`std::env::consts::OS`]. The BSDs take what is built for Linux: .NET code
/// is the same there.
fn system(os: &str) -> &'static str {
    match os {
        "windows" => "Windows",
        "macos" => "OSX",
        _ => "Linux",
    }
}

/// Whether a list like "Client, Server" has a name; nothing written means all.
fn names(list: Option<&str>, wanted: &str) -> bool {
    let list = list.unwrap_or_default().trim();
    list.is_empty() || { list.split([',', '|']) }.any(|n| n.trim().eq_ignore_ascii_case(wanted))
}

fn read_config(package: &ContentPackage) -> Option<Document> {
    let path = CaseInsensitiveResolver::new()
        .resolve(&package.dir.join(CONFIG))?
        .path;
    Document::parse_bytes(&std::fs::read(path).ok()?).ok()
}

/// Whether a package has built libraries for LuaCs, for any side or system.
#[must_use]
pub fn has_libraries(package: &ContentPackage) -> bool {
    let named = |doc: Document| doc.root.children_named("assembly").next().is_some();
    read_config(package).is_some_and(named)
        || ["Client", "Server"]
            .iter()
            .any(|side| folder(package, side, "Windows").is_some())
}

fn folder(package: &ContentPackage, side: &str, system: &str) -> Option<PathBuf> {
    let wanted = package.dir.join("bin").join(side).join(system);
    { CaseInsensitiveResolver::new().resolve(&wanted) }
        .map(|r| r.path)
        .filter(|p| p.is_dir())
}

/// The libraries of a package for this side and system, in the order they are named.
#[must_use]
pub fn libraries(package: &ContentPackage, server: bool, os: &str) -> Vec<PathBuf> {
    let side = if server { "Server" } else { "Client" };
    let system = system(os);
    let resolver = CaseInsensitiveResolver::new();
    if let Some(doc) = read_config(package) {
        let mut found = Vec::new();
        for assembly in doc.root.children_named("assembly") {
            if !names(assembly.attr("target"), side) || !names(assembly.attr("platform"), system) {
                continue;
            }
            for file in assembly.attr("file").unwrap_or_default().split(',') {
                let path = ContentPath::new(file.trim()).resolve(package, Path::new(""), &[]);
                // Only what lies in the package itself.
                let inside = path.ok().filter(|p| p.starts_with(&package.dir));
                found.extend(inside.and_then(|p| resolver.resolve(&p)).map(|r| r.path));
            }
        }
        return found;
    }
    let Some(entries) = folder(package, side, system).and_then(|f| std::fs::read_dir(f).ok())
    else {
        return Vec::new();
    };
    let library = |p: &PathBuf| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll"));
    let mut found: Vec<_> = entries
        .flatten()
        .map(|e| e.path())
        .filter(library)
        .collect();
    found.sort();
    found
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::PackageOrigin;

    fn package(dir: &Path) -> ContentPackage {
        let doc = Document::parse(r#"<contentpackage name="A"/>"#).unwrap();
        ContentPackage::from_element(
            &doc.root,
            &dir.join("filelist.xml"),
            PackageOrigin::Workshop,
        )
    }

    #[test]
    fn libraries_of_a_side_and_a_system() {
        let base = std::env::temp_dir().join(format!("abyssal-libraries-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        for place in ["Client/Linux", "Client/Windows", "Server/Linux"] {
            let dir = base.join("bin").join(place);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("A.dll"), "").unwrap();
            std::fs::write(dir.join("A.pdb"), "").unwrap();
        }
        let package = package(&base);
        // On Windows a file is found as it is asked for, whatever its letters and the joints of its folders.
        let seen = |p: &Path| {
            let p = p.to_string_lossy();
            if cfg!(windows) {
                p.replace('\\', "/").to_lowercase()
            } else {
                p.into_owned()
            }
        };
        let at = |place: &str| vec![seen(&base.join("bin").join(place).join("A.dll"))];
        let libraries = |package: &ContentPackage, server: bool, system: &str| {
            let all = libraries(package, server, system);
            all.iter().map(|p| seen(p)).collect::<Vec<_>>()
        };
        assert!(has_libraries(&package));
        assert_eq!(libraries(&package, false, "linux"), at("Client/Linux"));
        assert_eq!(libraries(&package, true, "freebsd"), at("Server/Linux"));
        assert_eq!(libraries(&package, false, "windows"), at("Client/Windows"));
        assert!(libraries(&package, false, "macos").is_empty());
        // What the mod says itself counts more; it cannot name files elsewhere.
        let config = r#"<ModConfig>
            <Assembly File="%ModDir%/BIN/client/linux/a.dll" Platform="Linux"/>
            <Assembly File="%ModDir%/bin/Client/Windows/A.dll" Target="Client" Platform="Windows"/>
            <Assembly File="%ModDir%/../other.dll,/etc/passwd"/>
        </ModConfig>"#;
        std::fs::write(base.join("modconfig.xml"), config).unwrap();
        assert_eq!(libraries(&package, true, "linux"), at("Client/Linux"));
        assert_eq!(libraries(&package, false, "windows"), at("Client/Windows"));
        std::fs::remove_dir_all(&base).unwrap();
        assert!(!has_libraries(&package));
    }
}
