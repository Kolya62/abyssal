// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Mod list entry markers (name colour and tooltip lines) as data, and the
//! "package has code" check.
//! Rules: `docs/specs/workshop-menu.md` §5.2, §12 (code mods).

use crate::PackageOrigin;
use crate::path::satisfies;
use crate::{ContentPackage, DependencyOrder, EnablingAttempt};

/// How many fatal error messages the tooltip lists before truncating.
const MAX_LISTED_ERRORS: usize = 5;

/// Name colour override of an entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum MarkerColor {
    /// The package's normal accent colour.
    #[default]
    None,
    /// `Yellow`: an order warning (or Abyssal's code-mod line).
    Yellow,
    /// `Red`: fatal errors, a failed enabling or missing dependencies.
    Red,
}

/// One tooltip line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkerLine {
    /// A game text: `key` with `[placeholder]` → value replacements
    /// (placeholders include the brackets, e.g. `"[packagename]"`).
    Text {
        /// Game text key.
        key: &'static str,
        /// Placeholder replacements, in no particular order.
        args: Vec<(&'static str, String)>,
    },
    /// A line shown as is (a fatal error message).
    Literal(String),
    /// Abyssal's own line about the code in the package (an Abyssal Fluent
    /// string, not a game text).
    Code(CodeNote),
}

/// What happens to the code in a package (`docs/ARCHITECTURE.md` §7.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodeNote {
    /// It could run, but the player has not switched it on.
    Off,
    /// The player has switched it on.
    On,
    /// Abyssal cannot run it.
    NotSupported,
}

/// An entry's markers: colour and tooltip lines (joined with newlines).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Marker {
    /// Colour override.
    pub color: MarkerColor,
    /// Tooltip lines in order; empty = no marker tooltip.
    pub lines: Vec<MarkerLine>,
}

impl Marker {
    fn raise(&mut self, color: MarkerColor) {
        // In the original the last applicable colour wins, which is the same
        // as the strongest (yellow lines come before red ones). Abyssal's
        // yellow code line comes last and must not lower red.
        self.color = self.color.max(color);
    }
}

/// Computes the markers of `packages[package]` (§5.2):
///
/// - `applied_regular`: the applied enabled regular list (top first), not
///   the pending UI arrangement;
/// - `fatal_errors`: the package's fatal load error messages;
/// - `attempt`: its last enabling attempt, if it was ever enabled or
///   checked;
/// - `code`: what happens to its code, if it has any (Abyssal's extra line).
pub fn markers(
    package: usize,
    packages: &[ContentPackage],
    applied_regular: &[usize],
    fatal_errors: &[String],
    attempt: Option<&EnablingAttempt>,
    code: Option<CodeNote>,
) -> Marker {
    let mut marker = Marker::default();
    let Some(pkg) = packages.get(package) else {
        return marker;
    };
    // Positions: 1 + index in the applied list; not enabled = 0, i.e. above
    // everything.
    let position = |index: usize| {
        applied_regular
            .iter()
            .position(|&i| i == index)
            .map_or(0, |p| p + 1)
    };
    let own = position(package);

    if let Some(attempt) = attempt {
        for &d in &attempt.present_dependencies {
            let Some(dependency) = pkg.dependencies.get(d) else {
                continue;
            };
            let Some(other) = applied_regular.iter().copied().find(|&i| {
                packages
                    .get(i)
                    .is_some_and(|candidate| satisfies(dependency, candidate))
            }) else {
                continue;
            };
            let key = match dependency.order {
                DependencyOrder::Above if position(other) < own => "workshop.orderabove.tip",
                DependencyOrder::Below if position(other) > own => "workshop.orderbelow.tip",
                _ => continue,
            };
            marker.raise(MarkerColor::Yellow);
            marker.lines.push(MarkerLine::Text {
                key,
                args: vec![("[PackageName]", packages[other].name.clone())],
            });
        }
    }

    if !fatal_errors.is_empty() {
        marker.lines.clear();
        marker.lines.push(MarkerLine::Text {
            key: "ContentPackageHasFatalErrors",
            args: vec![("[packagename]", pkg.name.clone())],
        });
        marker.lines.extend(
            fatal_errors
                .iter()
                .take(MAX_LISTED_ERRORS)
                .cloned()
                .map(MarkerLine::Literal),
        );
        if fatal_errors.len() > MAX_LISTED_ERRORS {
            marker.lines.push(MarkerLine::Text {
                key: "workshopitemdownloadprompttruncated",
                args: vec![(
                    "[number]",
                    (fatal_errors.len() - MAX_LISTED_ERRORS).to_string(),
                )],
            });
        }
        marker.raise(MarkerColor::Red);
    }

    if let Some(attempt) = attempt {
        if attempt.load_failed {
            marker.lines.push(MarkerLine::Text {
                key: "ContentPackageEnableError",
                args: vec![("[packagename]", pkg.name.clone())],
            });
            marker.raise(MarkerColor::Red);
        }
        if !attempt.missing_dependencies.is_empty() {
            marker.lines.push(MarkerLine::Text {
                key: "workshop.dependencynotfound",
                args: vec![
                    ("[name]", pkg.name.clone()),
                    ("[required]", attempt.missing_dependencies.join(", ")),
                ],
            });
            marker.lines.push(MarkerLine::Text {
                key: "workshop.dependencyinfo.moreinfo",
                args: Vec::new(),
            });
            marker.raise(MarkerColor::Red);
        }
    }

    if let Some(note) = code {
        marker.lines.push(MarkerLine::Code(note));
        if note != CodeNote::On {
            marker.raise(MarkerColor::Yellow);
        }
    }
    marker
}

/// The file that tells of a Rust mod in a package, beside its `filelist.xml` (ADR 0036).
pub const RUST_MANIFEST: &str = "abyssal-mod.toml";

/// The languages of the code in a package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ModCode {
    /// Lua scripts: a folder `Lua`.
    pub lua: bool,
    /// C# that Abyssal does not run: only sources in a folder `CSharp`.
    pub csharp: bool,
    /// Built C# libraries: for LuaCs (ADR 0037) or a plugin of the game's own system (ADR 0040).
    pub libraries: bool,
    /// Rust: a file [`RUST_MANIFEST`]. Only Abyssal runs it.
    pub rust: bool,
}

impl ModCode {
    /// The code of a package. Names are compared ignoring case; a folder that
    /// cannot be read has none.
    pub fn of(package: &ContentPackage) -> Self {
        let mut code = Self {
            lua: false,
            csharp: false,
            rust: package.dir.join(RUST_MANIFEST).is_file(),
            // What the DLC's plugin does is part of Abyssal.
            libraries: crate::libraries::has_libraries(package)
                || (package.has_plugin() && !crate::home_harbor::is_package(package)),
        };
        let entries = std::fs::read_dir(&package.dir);
        for entry in entries.into_iter().flatten().flatten() {
            if entry.file_type().is_ok_and(|t| t.is_dir())
                && let Some(name) = entry.file_name().to_str()
            {
                code.lua |= name.eq_ignore_ascii_case("Lua");
                code.csharp |= name.eq_ignore_ascii_case("CSharp");
            }
        }
        // The sources of the libraries are often there too.
        code.csharp &= !code.libraries;
        code
    }

    /// Whether there is any.
    pub fn any(self) -> bool {
        self.runs() || self.csharp
    }

    /// Whether there is some that Abyssal can run.
    pub fn runs(self) -> bool {
        self.lua || self.rust || self.libraries
    }

    /// What happens to it, if there is any; `allowed`: the player has switched
    /// it on.
    pub fn note(self, allowed: bool) -> Option<CodeNote> {
        self.any().then_some(match (self.runs(), allowed) {
            (false, _) => CodeNote::NotSupported,
            (true, true) => CodeNote::On,
            (true, false) => CodeNote::Off,
        })
    }
}

/// Whether a package contains code (§12 decision).
pub fn has_code(package: &ContentPackage) -> bool {
    ModCode::of(package).any()
}

/// What the player's settings call a package whose code may run: its number in
/// the Workshop, else its name.
pub fn code_key(package: &ContentPackage) -> String {
    match package.workshop_id {
        Some(id) => id.to_string(),
        None => package.name.clone(),
    }
}

/// Whether the code of a package may run: the player has switched it on, and
/// it did not come from a server.
pub fn code_allowed(package: &ContentPackage, allowed: &[String]) -> bool {
    package.origin != PackageOrigin::Downloaded && allowed.contains(&code_key(package))
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;
    use std::path::Path;

    fn pkg(xml: &str, dir: &str) -> ContentPackage {
        let doc = Document::parse(xml).unwrap();
        ContentPackage::from_element(
            &doc.root,
            &Path::new(dir).join("filelist.xml"),
            PackageOrigin::Local,
        )
    }

    /// 0 Above (above B), 1 Below (below A), 2 Plain.
    fn packages() -> Vec<ContentPackage> {
        vec![
            pkg(
                r#"<contentpackage name="A"><Dependency names="B" order="Above"/></contentpackage>"#,
                "/m/a",
            ),
            pkg(
                r#"<contentpackage name="B"><Dependency names="A" order="Below"/></contentpackage>"#,
                "/m/b",
            ),
            pkg(r#"<contentpackage name="Plain"/>"#, "/m/p"),
        ]
    }

    fn present_all(p: &ContentPackage) -> EnablingAttempt {
        EnablingAttempt {
            present_dependencies: (0..p.dependencies.len()).collect(),
            ..EnablingAttempt::default()
        }
    }

    fn text(key: &'static str, args: &[(&'static str, &str)]) -> MarkerLine {
        MarkerLine::Text {
            key,
            args: args.iter().map(|(k, v)| (*k, (*v).to_owned())).collect(),
        }
    }

    #[test]
    fn order_warnings_follow_the_applied_list() {
        let p = packages();
        let (a, b) = (present_all(&p[0]), present_all(&p[1]));
        // B above A: both constraints are broken.
        let m = markers(0, &p, &[1, 0], &[], Some(&a), None);
        assert_eq!(m.color, MarkerColor::Yellow);
        assert_eq!(
            m.lines,
            [text("workshop.orderabove.tip", &[("[PackageName]", "B")])]
        );
        let m = markers(1, &p, &[1, 0], &[], Some(&b), None);
        assert_eq!(
            m.lines,
            [text("workshop.orderbelow.tip", &[("[PackageName]", "A")])]
        );
        // Satisfied order: nothing.
        assert_eq!(
            markers(0, &p, &[0, 1], &[], Some(&a), None),
            Marker::default()
        );
        // Never enabled: no attempt, no order lines.
        assert_eq!(markers(0, &p, &[1, 0], &[], None, None), Marker::default());
        // A dependency that was not present at the last attempt is ignored.
        let none_present = EnablingAttempt::default();
        assert_eq!(
            markers(0, &p, &[1, 0], &[], Some(&none_present), None),
            Marker::default()
        );
    }

    #[test]
    fn disabled_package_has_position_zero() {
        let p = packages();
        let b = present_all(&p[1]);
        // B is disabled (position 0, above everything) and wants to be below A.
        let m = markers(1, &p, &[2, 0], &[], Some(&b), None);
        assert_eq!(
            m.lines,
            [text("workshop.orderbelow.tip", &[("[PackageName]", "A")])]
        );
    }

    #[test]
    fn fatal_errors_replace_order_lines_and_truncate() {
        let p = packages();
        let a = present_all(&p[0]);
        let errors: Vec<String> = (1..=7).map(|i| format!("error {i}")).collect();
        let m = markers(0, &p, &[1, 0], &errors, Some(&a), None);
        assert_eq!(m.color, MarkerColor::Red);
        let mut expected = vec![text(
            "ContentPackageHasFatalErrors",
            &[("[packagename]", "A")],
        )];
        expected.extend((1..=5).map(|i| MarkerLine::Literal(format!("error {i}"))));
        expected.push(text(
            "workshopitemdownloadprompttruncated",
            &[("[number]", "2")],
        ));
        assert_eq!(m.lines, expected);

        let five: Vec<String> = (1..=5).map(|i| format!("e{i}")).collect();
        let m = markers(2, &p, &[], &five, None, None);
        assert_eq!(m.lines.len(), 6, "exactly five: no truncation line");
    }

    #[test]
    fn enable_error_missing_dependencies_and_code_line() {
        let p = packages();
        let attempt = EnablingAttempt {
            present_dependencies: Vec::new(),
            missing_dependencies: vec!["Lib".into(), "3714450".into()],
            load_failed: true,
        };
        let m = markers(
            2,
            &p,
            &[],
            &["broken".to_owned()],
            Some(&attempt),
            Some(CodeNote::NotSupported),
        );
        assert_eq!(
            m.color,
            MarkerColor::Red,
            "the code line does not lower red"
        );
        assert_eq!(
            m.lines,
            [
                text(
                    "ContentPackageHasFatalErrors",
                    &[("[packagename]", "Plain")]
                ),
                MarkerLine::Literal("broken".into()),
                text("ContentPackageEnableError", &[("[packagename]", "Plain")]),
                text(
                    "workshop.dependencynotfound",
                    &[("[name]", "Plain"), ("[required]", "Lib, 3714450")]
                ),
                text("workshop.dependencyinfo.moreinfo", &[]),
                MarkerLine::Code(CodeNote::NotSupported),
            ]
        );
        let m = markers(2, &p, &[], &[], None, Some(CodeNote::Off));
        assert_eq!(m.color, MarkerColor::Yellow);
        assert_eq!(m.lines, [MarkerLine::Code(CodeNote::Off)]);
        let m = markers(2, &p, &[], &[], None, Some(CodeNote::On));
        assert_eq!(m.color, MarkerColor::None);
    }

    #[test]
    fn code_detection() {
        let dir = std::env::temp_dir().join(format!("abyssal-hascode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for sub in ["plain/Content", "lua/lua", "cs/CSHARP", "file/x"] {
            std::fs::create_dir_all(dir.join(sub)).unwrap();
        }
        std::fs::write(dir.join("file/csharp"), "not a folder").unwrap();
        let at = |name: &str, body: &str| {
            pkg(
                &format!(r#"<contentpackage name="X">{body}</contentpackage>"#),
                dir.join(name).to_str().unwrap(),
            )
        };
        assert!(!has_code(&at("plain", "")));
        assert!(has_code(&at("lua", "")));
        assert!(has_code(&at("cs", "")));
        assert!(!has_code(&at("file", "")), "a file named like the folder");
        assert!(has_code(&at("plain", r#"<pluginInfo file="p.xml"/>"#)));
        assert!(!has_code(&at("missing", "")));
        let lua = ModCode::of(&at("lua", ""));
        assert_eq!(
            (lua.note(false), lua.note(true)),
            (Some(CodeNote::Off), Some(CodeNote::On))
        );
        let cs = ModCode::of(&at("cs", ""));
        assert_eq!(cs.note(true), Some(CodeNote::NotSupported));
        std::fs::write(dir.join("plain").join(RUST_MANIFEST), "").unwrap();
        let rust = ModCode::of(&at("plain", ""));
        assert!(rust.rust && !rust.lua);
        assert_eq!(rust.note(true), Some(CodeNote::On));
        assert_eq!(ModCode::default().note(true), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
