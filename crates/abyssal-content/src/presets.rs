// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Mod list presets: the original's `ModLists/*.xml` format, Abyssal's own
//! presets folder and the original's read-only one.
//! Rules: `docs/specs/workshop-menu.md` §8.1, §12 (presets decision).

use std::fmt::Write as _;
use std::path::{Component, Path, PathBuf};

use abyssal_platform::CaseInsensitiveResolver;
use abyssal_xml::{Document, Element};

use crate::mod_list::{compare_in_source, eq_ignore_case};
use crate::{ContentPackage, PackageOrigin};

/// Name of the presets folder (Abyssal's data folder and the install).
pub const PRESETS_FOLDER: &str = "ModLists";

/// Characters removed from a preset name to make its file name, besides NUL
/// and the control characters 1–31.
const REMOVED_FILE_NAME_CHARS: &[char] = &['"', '<', '>', '|', ':', '*', '?', '\\', '/', ';'];

/// One child of a preset's root element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PresetEntry {
    /// `<Vanilla/>`: the Vanilla core.
    Vanilla,
    /// `<Workshop name="…" id="…"/>`: matched by Workshop id only.
    Workshop {
        /// Package name as written (ignored when loading).
        name: String,
        /// Steam Workshop id (never 0).
        id: u64,
    },
    /// `<Local name="…"/>` (also any unknown element name): matched by name
    /// or alt name among local, then DLC packages.
    Local {
        /// Package name (never empty).
        name: String,
    },
}

/// A parsed or built preset.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Preset {
    /// Displayed name (root `name`, default empty).
    pub name: String,
    /// Entries in file order; duplicates are kept.
    pub entries: Vec<PresetEntry>,
    /// Problems found while reading (entries that were skipped with an
    /// error; the original logs them to the console).
    pub problems: Vec<String>,
}

/// A preset matched against the installed packages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPreset {
    /// The core package (Vanilla unless a core entry matched; last wins).
    pub core: usize,
    /// Regular packages in preset order (duplicates kept).
    pub regular: Vec<usize>,
}

/// A preset file found in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetFile {
    /// The file.
    pub path: PathBuf,
    /// Its content.
    pub preset: Preset,
}

/// Errors of preset file operations.
#[derive(Debug, thiserror::Error)]
pub enum PresetError {
    /// Reading or writing failed.
    #[error("cannot access {path}: {source}")]
    Io {
        /// The file or folder.
        path: PathBuf,
        /// The underlying error.
        source: std::io::Error,
    },
    /// The file is not well-formed XML (or has no root).
    #[error("invalid preset {path}: {source}")]
    Xml {
        /// The file.
        path: PathBuf,
        /// The parse error.
        source: abyssal_xml::XmlError,
    },
    /// The target is inside the game install, which Abyssal never writes.
    #[error("refusing to modify {0}: it is inside the game install")]
    InsideInstall(PathBuf),
}

impl Preset {
    /// Reads a preset from XML text. The root element name is not checked;
    /// children are classified by name ignoring case as `Vanilla`,
    /// `Workshop` or `Local`, any other name counting as `Local`.
    pub fn parse(text: &str) -> Result<Self, abyssal_xml::XmlError> {
        Ok(Self::from_element(&Document::parse(text)?.root))
    }

    /// Reads a preset from raw file bytes (a UTF-8 BOM is skipped).
    pub fn parse_bytes(bytes: &[u8]) -> Result<Self, abyssal_xml::XmlError> {
        Ok(Self::from_element(&Document::parse_bytes(bytes)?.root))
    }

    fn from_element(root: &Element) -> Self {
        let mut preset = Self {
            name: root.attr("name").unwrap_or("").to_owned(),
            ..Self::default()
        };
        for child in &root.children {
            if child.name.eq_ignore_ascii_case("Vanilla") {
                preset.entries.push(PresetEntry::Vanilla);
            } else if child.name.eq_ignore_ascii_case("Workshop") {
                let raw = child.attr("id").unwrap_or("").trim();
                match raw.parse::<u64>() {
                    Ok(0) => {}
                    Ok(id) => preset.entries.push(PresetEntry::Workshop {
                        name: child.attr("name").unwrap_or("").to_owned(),
                        id,
                    }),
                    // A missing id is skipped silently, a bad one with an error.
                    Err(_) if raw.is_empty() => {}
                    Err(_) => {
                        let message = format!("line {}: invalid Workshop id {raw:?}", child.line);
                        tracing::error!("mod list preset {:?}: {message}", preset.name);
                        preset.problems.push(message);
                    }
                }
            } else {
                let name = child.attr("name").unwrap_or("");
                if !name.is_empty() {
                    preset.entries.push(PresetEntry::Local {
                        name: name.to_owned(),
                    });
                }
            }
        }
        preset
    }

    /// Builds a preset from a core and regular packages (indices into
    /// `packages`, top of the mod list first): Vanilla → `Vanilla`, a
    /// Workshop package with an id → `Workshop`, anything else → `Local`.
    /// Invalid indices are skipped.
    pub fn from_packages(
        name: &str,
        core: usize,
        regular: &[usize],
        packages: &[ContentPackage],
    ) -> Self {
        let entry = |p: &ContentPackage| match (p.origin, p.workshop_id) {
            (PackageOrigin::Vanilla, _) => PresetEntry::Vanilla,
            (PackageOrigin::Workshop, Some(id)) => PresetEntry::Workshop {
                name: p.name.clone(),
                id,
            },
            // A Workshop-folder package without an id (e.g. from an extra
            // mod folder) can only be found again by name.
            _ => PresetEntry::Local {
                name: p.name.clone(),
            },
        };
        Self {
            name: name.to_owned(),
            entries: std::iter::once(core)
                .chain(regular.iter().copied())
                .filter_map(|i| packages.get(i))
                .map(entry)
                .collect(),
            problems: Vec::new(),
        }
    }

    /// Matches the entries against the installed packages: `Vanilla` → the
    /// Vanilla core; `Workshop` → a Workshop package with that id; `Local` →
    /// a local, then DLC package with that name or alt name (ignoring case);
    /// first match in Abyssal's stable order. A matched core package becomes
    /// the core (the last one wins), a regular one is appended. Entries that
    /// match nothing are ignored. Returns `None` if there is no Vanilla
    /// package.
    pub fn resolve(&self, packages: &[ContentPackage]) -> Option<ResolvedPreset> {
        let vanilla = packages
            .iter()
            .position(|p| p.origin == PackageOrigin::Vanilla)?;
        let mut sorted: Vec<usize> = (0..packages.len()).collect();
        sorted.sort_by(|&a, &b| compare_in_source(&packages[a], &packages[b]));
        let find_in = |origin: PackageOrigin, test: &dyn Fn(&ContentPackage) -> bool| {
            sorted
                .iter()
                .copied()
                .find(|&i| packages[i].origin == origin && test(&packages[i]))
        };
        let mut resolved = ResolvedPreset {
            core: vanilla,
            regular: Vec::new(),
        };
        for entry in &self.entries {
            let found = match entry {
                PresetEntry::Vanilla => Some(vanilla),
                PresetEntry::Workshop { id, .. } => {
                    find_in(PackageOrigin::Workshop, &|p| p.workshop_id == Some(*id))
                }
                PresetEntry::Local { name } => {
                    let matches = |p: &ContentPackage| {
                        eq_ignore_case(&p.name, name)
                            || p.alt_names.iter().any(|a| eq_ignore_case(a, name))
                    };
                    find_in(PackageOrigin::Local, &matches)
                        .or_else(|| find_in(PackageOrigin::Dlc, &matches))
                }
            };
            match found {
                Some(i) if packages[i].is_core => resolved.core = i,
                Some(i) => resolved.regular.push(i),
                None => {}
            }
        }
        Some(resolved)
    }

    /// The preset as XML: declaration, root `mods` with `name`, one child
    /// per entry, two-space indentation, UTF-8 with a byte order mark (like
    /// the original's generic XML save; indentation and BOM UNVERIFIED,
    /// `workshop-menu.md` §8.1).
    pub fn to_xml(&self) -> String {
        let mut out = String::from("\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
        let _ = write!(out, "<mods name=\"{}\"", escape_attr(&self.name));
        if self.entries.is_empty() {
            out.push_str(" />\n");
            return out;
        }
        out.push_str(">\n");
        for entry in &self.entries {
            match entry {
                PresetEntry::Vanilla => out.push_str("  <Vanilla />\n"),
                PresetEntry::Workshop { name, id } => {
                    let _ = writeln!(
                        out,
                        "  <Workshop name=\"{}\" id=\"{id}\" />",
                        escape_attr(name)
                    );
                }
                PresetEntry::Local { name } => {
                    let _ = writeln!(out, "  <Local name=\"{}\" />", escape_attr(name));
                }
            }
        }
        out.push_str("</mods>\n");
        out
    }
}

/// Escapes an attribute value (markup characters and the whitespace that
/// attribute normalisation would otherwise turn into spaces).
fn escape_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\t' => out.push_str("&#x9;"),
            '\n' => out.push_str("&#xA;"),
            '\r' => out.push_str("&#xD;"),
            c => out.push(c),
        }
    }
    out
}

/// The file name of a preset: name + `.xml`, then every `" < > | : * ? \ /`,
/// `;`, NUL and control character 1–31 removed (from the whole string). No
/// trimming or case change; a name of only removed characters gives `.xml`.
pub fn preset_file_name(name: &str) -> String {
    format!("{name}.xml")
        .chars()
        .filter(|&c| !(c <= '\u{1f}' || REMOVED_FILE_NAME_CHARS.contains(&c)))
        .collect()
}

/// Abyssal's own presets folder: `<local data folder>/abyssal/ModLists`
/// (`~/.local/share/abyssal/ModLists` on Linux). `None` if the OS has no
/// data folder.
pub fn abyssal_presets_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("abyssal").join(PRESETS_FOLDER))
}

/// The original's presets folder in the install (read-only for Abyssal),
/// found ignoring case; `None` if it does not exist.
pub fn original_presets_dir(install_root: &Path) -> Option<PathBuf> {
    CaseInsensitiveResolver::new()
        .resolve(&install_root.join(PRESETS_FOLDER))
        .map(|r| r.path)
        .filter(|p| p.is_dir())
}

/// Reads every preset file directly in `dir` (any extension). Files that
/// cannot be read or are not XML are skipped with a log message. Sorted by
/// file name (the original uses file-system order). A missing folder gives
/// an empty list.
pub fn list_presets(dir: &Path) -> Vec<PresetFile> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.path())
        .collect();
    paths.sort_by(|a, b| a.file_name().cmp(&b.file_name()));
    paths
        .into_iter()
        .filter_map(|path| match read_preset(&path) {
            Ok(preset) => Some(PresetFile { path, preset }),
            Err(e) => {
                tracing::error!("skipping mod list preset: {e}");
                None
            }
        })
        .collect()
}

/// Reads one preset file.
pub fn read_preset(path: &Path) -> Result<Preset, PresetError> {
    let bytes = std::fs::read(path).map_err(|source| PresetError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    Preset::parse_bytes(&bytes).map_err(|source| PresetError::Xml {
        path: path.to_path_buf(),
        source,
    })
}

/// Writes `preset` to `dir` as [`preset_file_name`] of its name, creating
/// the folder and silently overwriting a file with the same name. Refuses
/// any target inside `install_root` (Abyssal never writes into the install).
pub fn save_preset(
    dir: &Path,
    preset: &Preset,
    install_root: Option<&Path>,
) -> Result<PathBuf, PresetError> {
    let path = dir.join(preset_file_name(&preset.name));
    guard_outside_install(&path, install_root)?;
    let io = |source| PresetError::Io {
        path: path.clone(),
        source,
    };
    std::fs::create_dir_all(dir).map_err(io)?;
    std::fs::write(&path, preset.to_xml()).map_err(io)?;
    Ok(path)
}

/// Deletes a preset file (no confirmation, like the original). Refuses files
/// inside `install_root`: the original's presets are read-only for Abyssal.
pub fn delete_preset(path: &Path, install_root: Option<&Path>) -> Result<(), PresetError> {
    guard_outside_install(path, install_root)?;
    std::fs::remove_file(path).map_err(|source| PresetError::Io {
        path: path.to_path_buf(),
        source,
    })
}

fn guard_outside_install(path: &Path, install_root: Option<&Path>) -> Result<(), PresetError> {
    match install_root {
        Some(root) if is_inside(path, root) => Err(PresetError::InsideInstall(path.to_path_buf())),
        _ => Ok(()),
    }
}

/// Whether `path` is `root` or inside it, after resolving symlinks and `..`
/// as far as the path exists.
fn is_inside(path: &Path, root: &Path) -> bool {
    let root = real_path(root);
    let path = real_path(path);
    path.starts_with(&root)
}

/// `path` made absolute, `.` and `..` removed lexically, then the longest
/// existing prefix canonicalized (symlinks resolved) and the rest appended.
fn real_path(path: &Path) -> PathBuf {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut lexical = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::ParentDir => {
                lexical.pop();
            }
            Component::CurDir => {}
            other => lexical.push(other),
        }
    }
    let mut existing = lexical.as_path();
    let mut rest = Vec::new();
    loop {
        if let Ok(mut canonical) = existing.canonicalize() {
            canonical.extend(rest.iter().rev());
            return canonical;
        }
        match (existing.file_name(), existing.parent()) {
            (Some(name), Some(parent)) => {
                rest.push(name);
                existing = parent;
            }
            _ => return lexical.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pkg(xml: &str, manifest: &str, origin: PackageOrigin) -> ContentPackage {
        let doc = Document::parse(xml).unwrap();
        ContentPackage::from_element(&doc.root, Path::new(manifest), origin)
    }

    /// 0 Vanilla, 1 local core, 2 local "Mod A" (alt "Old A"), 3 Workshop 42,
    /// 4 DLC, 5 local "DLC Name Twin" named like the DLC's alt name.
    fn packages() -> Vec<ContentPackage> {
        vec![
            pkg(
                r#"<contentpackage name="Vanilla" corepackage="true"/>"#,
                "/game/Content/ContentPackages/Vanilla.xml",
                PackageOrigin::Vanilla,
            ),
            pkg(
                r#"<contentpackage name="My Core" corepackage="true"/>"#,
                "/game/LocalMods/Core/filelist.xml",
                PackageOrigin::Local,
            ),
            pkg(
                r#"<contentpackage name="Mod A" altnames="Old A"/>"#,
                "/game/LocalMods/A/filelist.xml",
                PackageOrigin::Local,
            ),
            pkg(
                r#"<contentpackage name="Workshop Mod" steamworkshopid="42"/>"#,
                "/data/WorkshopMods/Installed/42/filelist.xml",
                PackageOrigin::Workshop,
            ),
            pkg(
                r#"<contentpackage name="Home and Harbor" altnames="Twin" steamappid="3714450"/>"#,
                "/game/DLC/HH/filelist.xml",
                PackageOrigin::Dlc,
            ),
            pkg(
                r#"<contentpackage name="Twin"/>"#,
                "/game/LocalMods/Twin/filelist.xml",
                PackageOrigin::Local,
            ),
        ]
    }

    #[test]
    fn parses_and_classifies_entries() {
        let preset = Preset::parse(
            r#"<mods name="My List">
                 <vanilla/>
                 <WORKSHOP name="ignored" id="42"/>
                 <Workshop name="no id"/>
                 <Workshop id="0"/>
                 <Workshop id="abc"/>
                 <Local name="Mod A"/>
                 <Local name=""/>
                 <Something name="Old A"/>
                 <Local name="Mod A"/>
               </mods>"#,
        )
        .unwrap();
        assert_eq!(preset.name, "My List");
        assert_eq!(
            preset.entries,
            [
                PresetEntry::Vanilla,
                PresetEntry::Workshop {
                    name: "ignored".into(),
                    id: 42
                },
                PresetEntry::Local {
                    name: "Mod A".into()
                },
                PresetEntry::Local {
                    name: "Old A".into()
                },
                PresetEntry::Local {
                    name: "Mod A".into()
                },
            ]
        );
        assert_eq!(
            preset.problems.len(),
            1,
            "only the unparsable id is an error"
        );
        assert_eq!(Preset::parse("<mods/>").unwrap().name, "");
        assert!(Preset::parse("not xml").is_err());
    }

    #[test]
    fn resolves_against_installed_packages() {
        let p = packages();
        let preset = Preset::parse(
            r#"<mods name="x">
                 <Local name="my core"/>
                 <Workshop id="42"/>
                 <Workshop id="7"/>
                 <Local name="old a"/>
                 <Local name="Missing"/>
                 <Local name="Twin"/>
                 <Local name="HOME AND HARBOR"/>
                 <Local name="Mod A"/>
               </mods>"#,
        )
        .unwrap();
        let r = preset.resolve(&p).unwrap();
        assert_eq!(r.core, 1);
        // Local packages are searched before DLC ones; duplicates are kept.
        assert_eq!(r.regular, [3, 2, 5, 4, 2]);

        let last_core_wins = Preset::parse(r#"<mods><Local name="My Core"/><Vanilla/></mods>"#)
            .unwrap()
            .resolve(&p)
            .unwrap();
        assert_eq!(last_core_wins.core, 0);
        let default_core = Preset::parse(r#"<mods><Local name="Mod A"/></mods>"#)
            .unwrap()
            .resolve(&p)
            .unwrap();
        assert_eq!((default_core.core, default_core.regular), (0, vec![2]));
    }

    #[test]
    fn builds_and_round_trips() {
        let p = packages();
        let preset = Preset::from_packages("A & \"B\" <c>", 1, &[3, 2, 4], &p);
        assert_eq!(
            preset.entries,
            [
                PresetEntry::Local {
                    name: "My Core".into()
                },
                PresetEntry::Workshop {
                    name: "Workshop Mod".into(),
                    id: 42
                },
                PresetEntry::Local {
                    name: "Mod A".into()
                },
                PresetEntry::Local {
                    name: "Home and Harbor".into()
                },
            ]
        );
        let xml = preset.to_xml();
        assert!(xml.starts_with("\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<mods name=\"A &amp; &quot;B&quot; &lt;c&gt;\">\n"));
        assert!(xml.contains("  <Workshop name=\"Workshop Mod\" id=\"42\" />\n"));
        assert_eq!(Preset::parse(&xml).unwrap(), preset);
        let r = Preset::parse(&xml).unwrap().resolve(&p).unwrap();
        assert_eq!((r.core, r.regular), (1, vec![3, 2, 4]));

        let vanilla = Preset::from_packages("v", 0, &[], &p);
        assert_eq!(vanilla.entries, [PresetEntry::Vanilla]);
        assert!(
            vanilla
                .to_xml()
                .contains("<mods name=\"v\">\n  <Vanilla />\n</mods>\n")
        );
    }

    #[test]
    fn file_names_are_sanitised() {
        assert_eq!(preset_file_name("My List"), "My List.xml");
        assert_eq!(
            preset_file_name(" a<b>c:d\"e/f\\g|h?i*j;k\u{1}\u{1f}\0 "),
            " abcdefghijk .xml"
        );
        assert_eq!(preset_file_name("???"), ".xml");
        assert_eq!(
            preset_file_name("   "),
            "   .xml",
            "whitespace names are kept"
        );
        assert_eq!(preset_file_name("Ünïcode"), "Ünïcode.xml");
    }

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("abyssal-presets-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn save_list_overwrite_and_delete() {
        let base = temp("io");
        let dir = base.join("data").join(PRESETS_FOLDER);
        let p = packages();
        let first = Preset::from_packages("b list", 0, &[2], &p);
        let path = save_preset(&dir, &first, Some(&base.join("game"))).unwrap();
        assert_eq!(path, dir.join("b list.xml"));
        // Overwrite silently.
        let second = Preset::from_packages("b list", 0, &[3], &p);
        save_preset(&dir, &second, None).unwrap();
        save_preset(&dir, &Preset::from_packages("a list", 1, &[], &p), None).unwrap();
        std::fs::write(dir.join("broken.txt"), "<mods").unwrap();
        std::fs::write(dir.join("other.preset"), "<mods name=\"other\"/>").unwrap();
        std::fs::create_dir(dir.join("folder.xml")).unwrap();

        let listed = list_presets(&dir);
        let names: Vec<&str> = listed.iter().map(|f| f.preset.name.as_str()).collect();
        assert_eq!(
            names,
            ["a list", "b list", "other"],
            "sorted by file name, any extension"
        );
        assert_eq!(listed[1].preset, second);

        delete_preset(&listed[0].path, Some(&base.join("game"))).unwrap();
        assert_eq!(list_presets(&dir).len(), 2);
        assert!(list_presets(&base.join("missing")).is_empty());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn never_writes_into_the_install() {
        let base = temp("guard");
        let install = base.join("game");
        std::fs::create_dir_all(install.join("ModLists")).unwrap();
        std::fs::write(install.join("ModLists/keep.xml"), "<mods name=\"keep\"/>").unwrap();
        let preset = Preset::from_packages("x", 0, &[], &packages());
        for dir in [
            install.join("ModLists"),
            install.clone(),
            install.join("New/Deeper"),
            base.join("elsewhere/../game/ModLists"),
        ] {
            assert!(
                matches!(
                    save_preset(&dir, &preset, Some(&install)),
                    Err(PresetError::InsideInstall(_))
                ),
                "{}",
                dir.display()
            );
        }
        assert!(!install.join("New").exists(), "nothing created");
        assert!(matches!(
            delete_preset(&install.join("ModLists/keep.xml"), Some(&install)),
            Err(PresetError::InsideInstall(_))
        ));
        assert!(install.join("ModLists/keep.xml").exists());
        assert_eq!(
            original_presets_dir(&install),
            Some(install.join("ModLists"))
        );
        assert_eq!(list_presets(&install.join("ModLists")).len(), 1);
        assert_eq!(original_presets_dir(&base.join("nothing")), None);
        std::fs::remove_dir_all(&base).unwrap();
    }
}
