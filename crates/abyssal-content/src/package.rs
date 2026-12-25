// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Content package manifests (`Vanilla.xml`, `filelist.xml`).
//! Rules: `docs/specs/content-packages.md` §1–2.

use std::path::{Path, PathBuf};

use abyssal_core::GameVersion;
use abyssal_xml::{Document, Element, values};

use crate::ContentPath;

/// Mod version used when `modversion` is missing or empty.
pub const DEFAULT_MOD_VERSION: &str = "1.0.0";

/// Where a package was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PackageOrigin {
    /// The core package shipped with the game.
    Vanilla,
    /// A DLC package inside the install.
    Dlc,
    /// A mod in the install's `LocalMods` folder.
    Local,
    /// A mod installed from the Steam Workshop.
    Workshop,
    /// A mod a server has sent for a session (`docs/specs/net-mods.md` §6): nobody chose it, so its
    /// code must never run and its paths may not lead outside.
    Downloaded,
}

/// One file entry of a package (`<Item file="…"/>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentFileEntry {
    /// Content type, i.e. the element name as written (`Item`, `Character`, …).
    pub kind: String,
    /// The `file` attribute.
    pub path: ContentPath,
    /// Index of the `FileGroup` the entry belongs to, or `None` for top-level entries.
    pub group: Option<usize>,
    /// Line of the entry in the manifest, for error messages.
    pub line: u32,
}

/// Load order constraint of a dependency (`order` attribute), describing
/// where the **declaring** package goes relative to the package its
/// dependency resolves to (`docs/specs/content-packages.md` §1.4.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DependencyOrder {
    /// No constraint.
    #[default]
    None,
    /// The declaring package goes below the dependency.
    Below,
    /// The declaring package goes above the dependency (it overrides it).
    Above,
}

/// A `<Dependency>` declaration.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Dependency {
    /// Local identifier (`identifier`), also usable as `%ModDir:<identifier>%`.
    pub identifier: String,
    /// Package names that satisfy it (`names`).
    pub names: Vec<String>,
    /// Workshop ids that satisfy it (`ids`).
    pub workshop_ids: Vec<u64>,
    /// DLC app ids that satisfy it (`steamappids`).
    pub steam_app_ids: Vec<u32>,
    /// Missing optional dependencies do not block enabling.
    pub optional: bool,
    /// Load order constraint.
    pub order: DependencyOrder,
}

/// A `<FileGroup>`'s conditions (`<Conditional>` children).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FileGroup {
    /// Raw `(dependencies, operator)` pairs of each `Conditional`.
    pub conditionals: Vec<(String, String)>,
}

/// A parsed package manifest.
#[derive(Debug, Clone, PartialEq)]
pub struct ContentPackage {
    /// Display name: trimmed `name`, or the first alt name if that is empty.
    pub name: String,
    /// The manifest file.
    pub manifest: PathBuf,
    /// The package folder (what `%ModDir%` expands to).
    pub dir: PathBuf,
    /// Where the package was found.
    pub origin: PackageOrigin,
    /// True for a core package (`corepackage="true"`).
    pub is_core: bool,
    /// Game version the package was made for (`None` = the running version).
    pub game_version: Option<GameVersion>,
    /// Mod version exactly as written, or [`DEFAULT_MOD_VERSION`].
    pub mod_version: String,
    /// Former names (`altnames`).
    pub alt_names: Vec<String>,
    /// Workshop item id (`steamworkshopid`), if non-zero.
    pub workshop_id: Option<u64>,
    /// DLC app id (`steamappid`), if non-zero.
    pub steam_app_id: Option<u32>,
    /// Whether DLC ownership must be checked (`checksteamappownership`).
    pub check_ownership: bool,
    /// Hash the package must have (`expectedhash`), if given.
    pub expected_hash: Option<String>,
    /// Dependencies in manifest order.
    pub dependencies: Vec<Dependency>,
    /// File groups in manifest order.
    pub file_groups: Vec<FileGroup>,
    /// File entries: top-level entries first, then each group's entries.
    /// This is the order the package hash uses.
    pub files: Vec<ContentFileEntry>,
    /// `requiresfreshsave`: must be enabled from the start of a campaign.
    pub requires_fresh_save: bool,
    /// `accentcolor` as written (shown only for Vanilla and DLC packages).
    pub accent_color: Option<String>,
    /// Errors that make the original refuse the package.
    pub fatal_errors: Vec<String>,
    /// Non-fatal problems.
    pub warnings: Vec<String>,
}

/// Content types that need not match between server and clients, as the
/// client sees them (`content-packages.md` §4, "not synced").
const NOT_SYNCED_TYPES: &[&str] = &[
    "BackgroundCreaturePrefabs",
    "ItemAssembly",
    "NPCConversations",
    "Other",
    "None",
    "Particles",
    "Submarine",
    "Text",
    "UIStyle",
];

/// Why a manifest could not be read at all (the package is not listed).
#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    /// The file could not be read.
    #[error("cannot read {path}: {source}")]
    Io {
        /// The manifest path.
        path: PathBuf,
        /// The underlying error.
        source: std::io::Error,
    },
    /// The file is not valid XML.
    #[error("invalid XML in {path}: {source}")]
    Xml {
        /// The manifest path.
        path: PathBuf,
        /// The parse error.
        source: abyssal_xml::XmlError,
    },
}

/// Content types a core package must contain among its top-level files.
/// Each inner slice lists names that satisfy one requirement.
const REQUIRED_CORE_TYPES: &[&[&str]] = &[
    &["Afflictions"],
    &["BallastFlora", "MapCreature"],
    &["BeaconStation"],
    &["CaveGenerationParameters"],
    &["Character"],
    &["Corpses"],
    &["Factions"],
    &["Item"],
    &["Jobs"],
    &["LevelObjectPrefabs"],
    &["LocationTypes"],
    &["Missions"],
    &["NonPlayerSubmarine", "EnemySubmarine"],
    &["NPCSets"],
    &["Orders"],
    &["OutpostConfig", "Outpost"],
    &["Particles"],
    &["RandomEvents"],
    &["RuinConfig"],
    &["Sounds"],
    &["Structure"],
    &["Talents"],
    &["TalentTrees"],
    &["Tutorials"],
    &["UpgradeModules"],
    &["WreckAIConfig"],
];

/// Retired content type that is skipped with a warning.
const RETIRED_TYPE: &str = "TraitorMissions";

impl ContentPackage {
    /// Reads and parses a manifest file.
    pub fn read(manifest: &Path, origin: PackageOrigin) -> Result<Self, ManifestError> {
        let bytes = std::fs::read(manifest).map_err(|source| ManifestError::Io {
            path: manifest.to_path_buf(),
            source,
        })?;
        let doc = Document::parse_bytes(&bytes).map_err(|source| ManifestError::Xml {
            path: manifest.to_path_buf(),
            source,
        })?;
        Ok(Self::from_element(&doc.root, manifest, origin))
    }

    /// Builds a package from a parsed manifest root. The root element name is
    /// not checked, like in the original.
    pub fn from_element(root: &Element, manifest: &Path, origin: PackageOrigin) -> Self {
        let dir = manifest.parent().map(Path::to_path_buf).unwrap_or_default();
        let mut fatal_errors = Vec::new();
        let mut warnings = Vec::new();

        let alt_names: Vec<String> = root
            .attr("altnames")
            .map(|v| values::identifier_list(v).map(str::to_owned).collect())
            .unwrap_or_default();
        let mut name = root.attr("name").unwrap_or("").trim().to_owned();
        if name.is_empty()
            && let Some(first) = alt_names.first()
        {
            name.clone_from(first);
        }
        if name.is_empty() {
            fatal_errors.push("Name is null or empty".to_owned());
        }

        let mut files = Vec::new();
        let mut grouped = Vec::new();
        let mut dependencies = Vec::new();
        let mut file_groups = Vec::new();
        for child in &root.children {
            // Exact, case-sensitive names, as in the original.
            match child.name.as_str() {
                "Dependency" => dependencies.push(parse_dependency(child, &mut fatal_errors)),
                "FileGroup" => {
                    let group = file_groups.len();
                    let mut conditionals = Vec::new();
                    for entry in &child.children {
                        if entry.name == "Conditional" {
                            conditionals.push((
                                entry.attr("dependencies").unwrap_or("").to_owned(),
                                entry.attr("operator").unwrap_or("Or").to_owned(),
                            ));
                        } else {
                            push_entry(
                                entry,
                                Some(group),
                                &mut grouped,
                                &mut fatal_errors,
                                &mut warnings,
                            );
                        }
                    }
                    file_groups.push(FileGroup { conditionals });
                }
                _ => push_entry(child, None, &mut files, &mut fatal_errors, &mut warnings),
            }
        }

        let is_core = bool_attr(root, "corepackage", false, &mut fatal_errors);
        if is_core {
            check_core(&files, &dependencies, &mut fatal_errors);
        }
        files.extend(grouped);

        let game_version = root.attr("gameversion").and_then(|v| {
            let parsed = v.parse().ok();
            if parsed.is_none() {
                fatal_errors.push(format!("invalid gameversion {v:?}"));
            }
            parsed
        });
        let steam_app_id = root
            .attr("steamappid")
            .and_then(|v| v.trim().parse().ok())
            .filter(|id| *id != 0);

        Self {
            name,
            manifest: manifest.to_path_buf(),
            dir,
            origin,
            is_core,
            game_version,
            mod_version: root
                .attr("modversion")
                .filter(|v| !v.is_empty())
                .unwrap_or(DEFAULT_MOD_VERSION)
                .to_owned(),
            alt_names,
            workshop_id: root
                .attr("steamworkshopid")
                .and_then(|v| v.trim().parse().ok())
                .filter(|id| *id != 0),
            steam_app_id,
            check_ownership: bool_attr(
                root,
                "checksteamappownership",
                steam_app_id.is_some(),
                &mut fatal_errors,
            ),
            expected_hash: root
                .attr("expectedhash")
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_owned),
            dependencies,
            file_groups,
            files,
            requires_fresh_save: bool_attr(root, "requiresfreshsave", false, &mut fatal_errors),
            accent_color: root.attr("accentcolor").map(str::to_owned),
            fatal_errors,
            warnings,
        }
    }

    /// True if any file (file groups included) is of a type that must match
    /// in multiplayer (`content-packages.md` §4).
    pub fn has_synced_content(&self) -> bool {
        self.files.iter().any(|f| {
            !NOT_SYNCED_TYPES
                .iter()
                .any(|t| t.eq_ignore_ascii_case(&f.kind))
        })
    }

    /// True if all its files are submarines.
    pub fn has_only_submarines(&self) -> bool {
        let sub = |f: &ContentFileEntry| f.kind.eq_ignore_ascii_case("Submarine");
        self.files.iter().all(sub)
    }

    /// True if it comes with a C# plugin of the game's own kind.
    pub fn has_plugin(&self) -> bool {
        let plugin = |f: &ContentFileEntry| f.kind.eq_ignore_ascii_case("PluginInfo");
        self.files.iter().any(plugin)
    }

    /// True if `key` is this package's name, an alt name or its Workshop id
    /// (ignoring case).
    pub fn answers_to(&self, key: &str) -> bool {
        let key = key.trim();
        self.name.eq_ignore_ascii_case(key)
            || self.alt_names.iter().any(|n| n.eq_ignore_ascii_case(key))
            || self
                .workshop_id
                .is_some_and(|id| parse_workshop_id(key) == Some(id))
    }
}

/// Parses a Workshop id, optionally written with a `STEAM_WORKSHOP_` prefix.
pub fn parse_workshop_id(text: &str) -> Option<u64> {
    let text = text.trim();
    let digits = text
        .get(..15)
        .filter(|p| p.eq_ignore_ascii_case("STEAM_WORKSHOP_"))
        .map_or(text, |_| &text[15..]);
    digits.parse().ok().filter(|id| *id != 0)
}

fn push_entry(
    element: &Element,
    group: Option<usize>,
    out: &mut Vec<ContentFileEntry>,
    fatal_errors: &mut Vec<String>,
    warnings: &mut Vec<String>,
) {
    if element.is(RETIRED_TYPE) {
        warnings.push(format!(
            "line {}: <{}> is no longer supported",
            element.line, element.name
        ));
        return;
    }
    match element.attr("file") {
        Some(file) if !file.trim().is_empty() => out.push(ContentFileEntry {
            kind: element.name.clone(),
            path: ContentPath::new(file),
            group,
            line: element.line,
        }),
        _ => fatal_errors.push(format!(
            "line {}: <{}> has no file attribute",
            element.line, element.name
        )),
    }
}

/// Reads a boolean attribute: missing → `default`; invalid → an error (which
/// makes the original refuse the package) and `false`.
fn bool_attr(element: &Element, name: &str, default: bool, errors: &mut Vec<String>) -> bool {
    match element.attr(name).map(values::parse_bool) {
        None => default,
        Some(Ok(value)) => value,
        Some(Err(e)) => {
            errors.push(format!("attribute {name}: {e}"));
            false
        }
    }
}

fn parse_dependency(element: &Element, errors: &mut Vec<String>) -> Dependency {
    let list = |name: &str| -> Vec<String> {
        element
            .attr(name)
            .map(|v| values::identifier_list(v).map(str::to_owned).collect())
            .unwrap_or_default()
    };
    // Enum name in any case, or 0/1/2; any other text is an error (fatal for
    // the package) and means no constraint.
    let order = match element.attr("order").map(str::trim) {
        None | Some("") => DependencyOrder::None,
        Some(o) if o.eq_ignore_ascii_case("none") => DependencyOrder::None,
        Some(o) if o.eq_ignore_ascii_case("below") => DependencyOrder::Below,
        Some(o) if o.eq_ignore_ascii_case("above") => DependencyOrder::Above,
        Some(o) => match o.parse::<i64>() {
            Ok(1) => DependencyOrder::Below,
            Ok(2) => DependencyOrder::Above,
            Ok(_) => DependencyOrder::None,
            Err(_) => {
                errors.push(format!(
                    "line {}: invalid dependency order {o:?}",
                    element.line
                ));
                DependencyOrder::None
            }
        },
    };
    Dependency {
        identifier: element.attr("identifier").unwrap_or("").trim().to_owned(),
        names: list("names"),
        workshop_ids: list("ids")
            .iter()
            .filter_map(|id| parse_workshop_id(id))
            .collect(),
        steam_app_ids: list("steamappids")
            .iter()
            .filter_map(|id| id.parse().ok())
            .collect(),
        // An invalid value is reported by the original and read as false.
        optional: element
            .attr("isoptional")
            .is_some_and(|v| values::parse_bool(v).unwrap_or(false)),
        order,
    }
}

fn check_core(
    files: &[ContentFileEntry],
    dependencies: &[Dependency],
    fatal_errors: &mut Vec<String>,
) {
    let missing: Vec<&str> = REQUIRED_CORE_TYPES
        .iter()
        .filter(|names| {
            !files
                .iter()
                .any(|f| names.iter().any(|n| f.kind.eq_ignore_ascii_case(n)))
        })
        .map(|names| names[0])
        .collect();
    if !missing.is_empty() {
        fatal_errors.push(format!(
            "core package is missing required content types: {}",
            missing.join(", ")
        ));
    }
    if !dependencies.is_empty() {
        fatal_errors.push("core packages cannot have dependencies".to_owned());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(xml: &str) -> ContentPackage {
        let doc = Document::parse(xml).unwrap();
        ContentPackage::from_element(
            &doc.root,
            Path::new("/mods/MyMod/filelist.xml"),
            PackageOrigin::Local,
        )
    }

    #[test]
    fn parses_a_manifest() {
        let pkg = parse(
            r#"<contentpackage name=" My Mod " corepackage="False" gameversion="1.15.40.0"
                 modversion="1.2" altnames="Old Name, Older Name" steamworkshopid="123">
              <Item file="%ModDir%/Items/items.xml"/>
              <Text/>
              <Submarine file="%ModDir%/Subs/Boat.sub"/>
              <TraitorMissions file="x.xml"/>
            </contentpackage>"#,
        );
        assert_eq!(pkg.name, "My Mod");
        assert!(!pkg.is_core);
        assert_eq!(pkg.game_version, Some(GameVersion::new(1, 15, 40, 0)));
        assert_eq!(pkg.mod_version, "1.2");
        assert_eq!(pkg.alt_names, ["Old Name", "Older Name"]);
        assert_eq!(pkg.workshop_id, Some(123));
        assert_eq!(pkg.dir, Path::new("/mods/MyMod"));
        assert_eq!(pkg.files.len(), 2);
        assert_eq!(pkg.fatal_errors.len(), 1, "missing file attribute is fatal");
        assert_eq!(pkg.warnings.len(), 1, "retired type is a warning");
        assert!(pkg.answers_to("older name") && pkg.answers_to("STEAM_WORKSHOP_123"));
    }

    #[test]
    fn group_entries_come_after_top_level_entries() {
        let pkg = parse(
            r#"<ContentPackage altnames="Fallback">
              <FileGroup>
                <Conditional dependencies="other" operator="And"/>
                <Item file="grouped.xml"/>
              </FileGroup>
              <Dependency identifier="other" names="Other Mod" ids="STEAM_WORKSHOP_5, 0" isoptional="true" order="Above"/>
              <dependency file="lowercase-is-a-file.xml"/>
              <Item file="top.xml"/>
            </ContentPackage>"#,
        );
        assert_eq!(pkg.name, "Fallback");
        assert_eq!(pkg.mod_version, DEFAULT_MOD_VERSION);
        let paths: Vec<_> = pkg.files.iter().map(|f| f.path.raw()).collect();
        assert_eq!(paths, ["lowercase-is-a-file.xml", "top.xml", "grouped.xml"]);
        assert_eq!(pkg.files[2].group, Some(0));
        assert_eq!(
            pkg.file_groups[0].conditionals,
            [("other".to_owned(), "And".to_owned())]
        );
        let dep = &pkg.dependencies[0];
        assert_eq!(dep.workshop_ids, [5]);
        assert!(dep.optional);
        assert_eq!(dep.order, DependencyOrder::Above);
    }

    #[test]
    fn empty_name_is_fatal_and_core_types_are_checked() {
        let pkg =
            parse(r#"<contentpackage corepackage="true"><Item file="a.xml"/></contentpackage>"#);
        assert_eq!(pkg.fatal_errors.len(), 2);
        assert!(pkg.fatal_errors[1].contains("Afflictions"));
    }
}
