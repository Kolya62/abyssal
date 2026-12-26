// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The assemblies of a plugin of the game's own system.
//! Rules: `docs/specs/plugins.md` §1, §8.

use std::path::{Path, PathBuf};

use abyssal_platform::CaseInsensitiveResolver;
use abyssal_xml::{Document, Element};

use crate::{ContentPackage, ContentPath};

/// What is to be loaded of a package's plugin.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PluginFiles {
    /// The assembly with the plugin first, then those that come with it.
    pub assemblies: Vec<PathBuf>,
    /// There is none for this system: these were made for another one.
    pub of_another_system: bool,
}

/// What plugins call a system; `os` as in [`std::env::consts::OS`].
fn system(os: &str) -> &'static str {
    match os {
        "windows" => "Windows",
        "macos" => "Mac",
        _ => "Linux",
    }
}

/// Whether flags like `Client, Server` have one; nothing written means all.
fn has(flags: Option<&str>, wanted: &str) -> bool {
    let flags = flags.unwrap_or("Any");
    { flags.split([',', '|']).map(str::trim) }
        .any(|f| f.eq_ignore_ascii_case(wanted) || f.eq_ignore_ascii_case("Any"))
}

/// Whether the conditions of an assembly match. `there`: is a package of this name or number enabled?
fn matches(assembly: &Element, there: &dyn Fn(&str) -> bool) -> bool {
    assembly.children_named("Conditional").all(|c| {
        let names = c.attr("dependencies").unwrap_or_default();
        let mut each = { names.split(',').map(str::trim) }
            .filter(|n| !n.is_empty())
            .map(|n| match n.strip_prefix('!') {
                Some(not) => !there(not.trim_start_matches('=').trim()),
                None => there(n),
            });
        let all = { c.attr("operator") }.is_some_and(|o| o.trim().eq_ignore_ascii_case("And"));
        if all {
            each.all(|t| t)
        } else {
            each.any(|t| t)
        }
    })
}

/// The plugin of a package for this side and system. `None`: it has none that could run here.
#[must_use]
pub fn plugin_files(
    package: &ContentPackage,
    server: bool,
    os: &str,
    there: &dyn Fn(&str) -> bool,
) -> Option<PluginFiles> {
    // What that expansion's own code does, the engine does itself (docs/specs/home-harbor).
    if crate::home_harbor::is_package(package) {
        return None;
    }
    let side = if server { "Server" } else { "Client" };
    let resolver = CaseInsensitiveResolver::new();
    // Only what lies in the package itself.
    let find = |path: &ContentPath| {
        let path = path.resolve(package, Path::new(""), &[]).ok();
        let inside = path.filter(|p| p.starts_with(&package.dir))?;
        resolver.resolve(&inside).map(|r| r.path)
    };
    let info = { package.files.iter() }.find(|f| f.kind.eq_ignore_ascii_case("PluginInfo"))?;
    let doc = Document::parse_bytes(&std::fs::read(find(&info.path)?).ok()?).ok()?;
    let of = |kind: &str, system: Option<&str>| -> Vec<PathBuf> {
        { doc.root.children_named(kind) }
            .filter(|a| has(a.attr("Targets"), side) && matches(a, there))
            .filter(|a| system.is_none_or(|s| has(a.attr("Platforms"), s)))
            .filter_map(|a| find(&ContentPath::new(a.attr("AssemblyPath")?)))
            .collect()
    };
    let own = Some(system(os));
    let mut mains = of("MainAssemblyInfo", own);
    let of_another_system = mains.is_empty();
    let from = if of_another_system {
        // .NET code is the same everywhere (ADR 0040).
        mains = of("MainAssemblyInfo", None);
        None
    } else {
        own
    };
    // The game takes a package with several for broken; those for other systems do not count.
    let main = mains.into_iter().next()?;
    let mut assemblies = vec![main];
    for extra in of("ExtraAssemblyInfo", from) {
        if !assemblies.contains(&extra) {
            assemblies.push(extra);
        }
    }
    Some(PluginFiles {
        assemblies,
        of_another_system,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::PackageOrigin;

    #[test]
    fn assemblies_of_a_side_and_a_system() {
        let base = std::env::temp_dir().join(format!("abyssal-plugins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("bin")).unwrap();
        for file in ["c.dll", "s.dll", "linux.dll", "more.dll", "other.dll"] {
            std::fs::write(base.join("bin").join(file), "").unwrap();
        }
        let list =
            r#"<contentpackage name="A"><PluginInfo file="%ModDir%/p.xml"/></contentpackage>"#;
        let doc = Document::parse(list).unwrap();
        let package = ContentPackage::from_element(
            &doc.root,
            &base.join("filelist.xml"),
            PackageOrigin::Workshop,
        );
        let there = |name: &str| name.eq_ignore_ascii_case("friend");
        let ask = |xml: &str, server: bool, os: &str| {
            std::fs::write(base.join("p.xml"), xml).unwrap();
            plugin_files(&package, server, os, &there).map(|p| {
                let names = p.assemblies.iter().map(|a| a.file_name().unwrap());
                let names: Vec<_> = names.map(|n| n.to_string_lossy().into_owned()).collect();
                (names.join(" ").to_lowercase(), p.of_another_system)
            })
        };
        let some = |names: &str, other: bool| Some((names.to_owned(), other));
        // Built for Windows alone, as many are.
        let windows = r#"<PluginInfo>
            <MainAssemblyInfo AssemblyPath="%ModDir%/bin/c.dll" platforms="Windows" targets="Client"/>
            <MainAssemblyInfo AssemblyPath="%ModDir%/bin/s.dll" platforms="Windows" targets="Server"/>
        </PluginInfo>"#;
        assert_eq!(ask(windows, false, "windows"), some("c.dll", false));
        assert_eq!(ask(windows, false, "linux"), some("c.dll", true));
        assert_eq!(ask(windows, true, "freebsd"), some("s.dll", true));
        // One of its own is better; nothing written means everywhere; conditions count.
        let mixed = r#"<PluginInfo>
            <MainAssemblyInfo AssemblyPath="%ModDir%/bin/c.dll" platforms="Windows, Mac" targets="Client"/>
            <mainassemblyinfo assemblypath="%ModDir%/BIN/Linux.dll" platforms="Linux"/>
            <ExtraAssemblyInfo AssemblyPath="%ModDir%/bin/more.dll"><Conditional dependencies="friend"/></ExtraAssemblyInfo>
            <ExtraAssemblyInfo AssemblyPath="%ModDir%/bin/other.dll"><Conditional dependencies="friend,foe" operator="And"/></ExtraAssemblyInfo>
        </PluginInfo>"#;
        assert_eq!(
            ask(mixed, false, "linux"),
            some("linux.dll more.dll", false)
        );
        assert_eq!(ask(mixed, false, "macos"), some("c.dll more.dll", false));
        assert_eq!(
            ask(mixed, true, "windows"),
            some("linux.dll more.dll", true)
        );
        // Nothing outside of the package.
        let outside =
            r#"<PluginInfo><MainAssemblyInfo AssemblyPath="%ModDir%/../x.dll"/></PluginInfo>"#;
        assert_eq!(ask(outside, false, "linux"), None);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
