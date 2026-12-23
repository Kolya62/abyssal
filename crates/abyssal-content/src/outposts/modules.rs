// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Outpost module data read from module `.sub` roots: flags, attach
//! rules, location-type rules and gap sides; and the file order.
//!
//! Rules: `docs/specs/outpost-generation.md` §2.2–§2.3.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use abyssal_xml::{Element, values};

use crate::LoadedFile;
use crate::prefabs::recipes::string_hash;

/// A set of module sides (§2.2): Right = 1, Left = 2, Top = 4, Bottom = 8.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Sides(pub u8);

impl Sides {
    /// No side.
    pub const NONE: Self = Self(0);
    /// Right.
    pub const RIGHT: Self = Self(1);
    /// Left.
    pub const LEFT: Self = Self(2);
    /// Top.
    pub const TOP: Self = Self(4);
    /// Bottom.
    pub const BOTTOM: Self = Self(8);
    /// Every side.
    pub const ALL: Self = Self(15);
    /// The side order constant: Right, Left, Top, Bottom (§8).
    pub const ORDER: [Self; 4] = [Self::RIGHT, Self::LEFT, Self::TOP, Self::BOTTOM];

    /// Flag test: `s` = None is always contained (a test with 0, §2.2).
    pub fn has(self, s: Self) -> bool {
        self.0 & s.0 == s.0
    }

    /// Union.
    pub fn with(self, s: Self) -> Self {
        Self(self.0 | s.0)
    }

    /// Without `s`.
    pub fn without(self, s: Self) -> Self {
        Self(self.0 & !s.0)
    }

    /// The opposite side of a single side (None stays None).
    pub fn opposite(self) -> Self {
        match self {
            Self::RIGHT => Self::LEFT,
            Self::LEFT => Self::RIGHT,
            Self::TOP => Self::BOTTOM,
            Self::BOTTOM => Self::TOP,
            other => other,
        }
    }

    /// The side's name.
    pub fn name(self) -> &'static str {
        match self {
            Self::RIGHT => "Right",
            Self::LEFT => "Left",
            Self::TOP => "Top",
            Self::BOTTOM => "Bottom",
            Self::NONE => "None",
            _ => "Several",
        }
    }

    /// Parses a .NET flags enum string ("Right, Left, Top" or a number);
    /// `None` if it does not parse (the caller keeps its default).
    pub fn parse(value: &str) -> Option<Self> {
        let v = value.trim();
        if let Ok(n) = v.parse::<i64>() {
            return u8::try_from(n).ok().map(|n| Self(n & 15));
        }
        let mut out = Self::NONE;
        for part in v.split(',') {
            // UNVERIFIED: letter case; the names are matched ignoring case.
            let s = match part.trim().to_ascii_lowercase().as_str() {
                "right" => Self::RIGHT,
                "left" => Self::LEFT,
                "top" => Self::TOP,
                "bottom" => Self::BOTTOM,
                "none" => Self::NONE,
                _ => return None,
            };
            out = out.with(s);
        }
        Some(out)
    }
}

/// True if two identifiers are equal (letter case ignored).
pub fn id_eq(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// The data of one outpost module (§2.2).
#[derive(Debug, Clone, PartialEq)]
pub struct OutpostModuleInfo {
    /// Normalised flags (never empty; `{none}` when unflagged).
    pub flags: Vec<String>,
    /// Normalised allow-attach-to list (`{any}` when empty).
    pub allow_attach_to: Vec<String>,
    /// `allowedlocationtypes`, as given.
    pub allowed_location_types: Vec<String>,
    /// `maxcount`.
    pub max_count: i32,
    /// `commonness`.
    pub commonness: f32,
    /// `gappositions`.
    pub gap_positions: Sides,
    /// `canattachtoprevious`.
    pub can_attach_to_previous: Sides,
}

fn list(el: &Element, name: &str) -> Vec<String> {
    el.attr(name)
        .map(|v| values::identifier_list(v).map(str::to_owned).collect())
        .unwrap_or_default()
}

fn push_unique(out: &mut Vec<String>, v: &str) {
    if !out.iter().any(|f| id_eq(f, v)) {
        out.push(v.to_owned());
    }
}

/// Flag normalisation (§2.2).
pub fn normalize_flags(listed: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let has = |n: &str| listed.iter().any(|f| id_eq(f, n));
    for hallway in ["hallwayhorizontal", "hallwayvertical"] {
        if has(hallway) {
            push_unique(&mut out, hallway);
            if has("ruin") {
                push_unique(&mut out, "ruin");
            }
        }
    }
    if listed.is_empty() {
        push_unique(&mut out, "none");
    }
    for f in listed {
        if listed.len() > 1 && id_eq(f, "none") {
            continue;
        }
        push_unique(&mut out, f);
    }
    out
}

/// Allow-attach-to normalisation (§2.2).
pub fn normalize_allow_attach(listed: &[String]) -> Vec<String> {
    if listed.is_empty() {
        return vec!["any".to_owned()];
    }
    let mut out = Vec::new();
    for f in listed {
        if listed.len() > 1 && id_eq(f, "any") {
            continue;
        }
        push_unique(&mut out, f);
    }
    out
}

impl OutpostModuleInfo {
    /// Reads the module data from a module file's root (§2.2).
    pub fn parse(root: &Element) -> Self {
        let flags = if root.attr("flags").is_some() {
            list(root, "flags")
        } else {
            list(root, "moduletypes")
        };
        let num = |name: &str, default: f32| {
            root.attr(name)
                .and_then(|v| values::parse_f32(v.trim()).ok())
                .unwrap_or(default)
        };
        let sides =
            |name: &str, default: Sides| root.attr(name).and_then(Sides::parse).unwrap_or(default);
        Self {
            flags: normalize_flags(&flags),
            allow_attach_to: normalize_allow_attach(&list(root, "allowattachto")),
            allowed_location_types: list(root, "allowedlocationtypes"),
            max_count: root
                .attr("maxcount")
                .and_then(|v| values::parse_i32(v).ok())
                .unwrap_or(100),
            commonness: num("commonness", 10.0),
            gap_positions: sides("gappositions", Sides::NONE),
            can_attach_to_previous: sides("canattachtoprevious", Sides::ALL),
        }
    }

    /// True if the flag set holds `flag`.
    pub fn has_flag(&self, flag: &str) -> bool {
        self.flags.iter().any(|f| id_eq(f, flag))
    }

    /// Generic: the allowed list is empty or contains `Any`.
    pub fn is_generic(&self) -> bool {
        self.allowed_location_types.is_empty()
            || self.allowed_location_types.iter().any(|t| id_eq(t, "any"))
    }

    fn lists(&self, t: &LocationTypeRef<'_>) -> bool {
        self.allowed_location_types
            .iter()
            .any(|a| id_eq(a, t.identifier) || t.module_alias.is_some_and(|m| id_eq(a, m)))
    }

    /// Allowed in `t` (lenient, §2.2).
    pub fn allowed_in(&self, t: Option<&LocationTypeRef<'_>>) -> bool {
        t.is_none_or(|t| self.is_generic() || self.lists(t))
    }

    /// Allowed specifically in `t` (strict, §2.2).
    pub fn allowed_specifically_in(&self, t: Option<&LocationTypeRef<'_>>) -> bool {
        t.is_none_or(|t| self.lists(t))
    }

    /// Can this module attach after `previous` (§2.2)? Only this module's
    /// allow list is checked.
    pub fn can_attach_to(&self, previous: &OutpostModuleInfo) -> bool {
        if self.allow_attach_to.is_empty()
            || (self.allow_attach_to.len() == 1 && id_eq(&self.allow_attach_to[0], "any"))
        {
            return true;
        }
        self.allow_attach_to.iter().any(|a| previous.has_flag(a))
    }
}

/// What module rules read of a location type.
#[derive(Debug, Clone, Copy)]
pub struct LocationTypeRef<'a> {
    /// The type's identifier.
    pub identifier: &'a str,
    /// `UseOutpostModulesOfLocationType`.
    pub module_alias: Option<&'a str>,
}

/// The contents of a submarine file: its element tree, or the file as it is
/// on the disk (compressed), or both.
#[derive(Debug, Default)]
struct Tree {
    /// Used while content is loaded and rounds are built, never in a frame.
    parsed: Mutex<Option<Arc<Element>>>,
    packed: Option<Arc<[u8]>>,
}

impl Tree {
    fn lock(&self) -> MutexGuard<'_, Option<Arc<Element>>> {
        self.parsed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn get(&self, name: &str) -> Arc<Element> {
        let mut parsed = self.lock();
        let read = || {
            let bytes = self.packed.as_deref().unwrap_or_default();
            match abyssal_formats::parse_sub(bytes) {
                Ok(doc) => Arc::new(doc.root),
                // It was readable when the content was loaded.
                Err(e) => {
                    tracing::error!("submarine file {name}: {e}");
                    Arc::default()
                }
            }
        };
        Arc::clone(parsed.get_or_insert_with(read))
    }
}

impl Clone for Tree {
    fn clone(&self) -> Self {
        Self {
            parsed: Mutex::new(self.lock().clone()),
            packed: self.packed.clone(),
        }
    }
}

/// A submarine file of an `OutpostModule` or `Outpost` content entry.
#[derive(Debug, Clone)]
pub struct SubFile {
    /// The file on disk.
    pub path: PathBuf,
    /// The file name without extension, case preserved.
    pub stem: String,
    /// `name` attribute, else the stem.
    pub name: String,
    /// Numeric id: the hash of the stem (§2.3).
    pub numeric_id: u32,
    /// Package priority (report index).
    pub package: usize,
    tree: Tree,
    /// Module data (for `Outpost` files only the tags matter).
    pub info: OutpostModuleInfo,
    /// `outposttags`.
    pub outpost_tags: Vec<String>,
}

impl SubFile {
    /// Reads the file data from its root.
    pub fn new(path: PathBuf, package: usize, root: Arc<Element>) -> Self {
        let mut file = Self::packed(path, package, &root, Arc::default());
        file.tree = Tree {
            parsed: Mutex::new(Some(root)),
            packed: None,
        };
        file
    }

    /// [`Self::new`] that keeps the bytes of the file instead of the tree.
    pub fn packed(path: PathBuf, package: usize, root: &Element, bytes: Arc<[u8]>) -> Self {
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let name = root
            .attr("name")
            .map(str::to_owned)
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| stem.clone());
        Self {
            numeric_id: string_hash(&stem),
            info: OutpostModuleInfo::parse(root),
            outpost_tags: list(root, "outposttags"),
            path,
            stem,
            name,
            package,
            tree: Tree {
                parsed: Mutex::default(),
                packed: Some(bytes),
            },
        }
    }

    /// A file of the load reports: packed when its bytes are there.
    pub(crate) fn of_report(loaded: &LoadedFile, package: usize, root: &Element) -> Self {
        let path = loaded.path.clone();
        match &loaded.packed {
            Some(bytes) => Self::packed(path, package, root, Arc::clone(bytes)),
            None => Self::new(path, package, Arc::new(root.clone())),
        }
    }

    /// The root element; read again from the packed file when it is not
    /// there.
    pub fn root(&self) -> Arc<Element> {
        self.tree.get(&self.name)
    }

    /// Lets go of the element tree when the file can give it back. There are
    /// some two hundred of these files, the trees of the outpost modules
    /// alone take 170 MiB, and a round needs a dozen; packed they are a few.
    pub fn pack(&self) {
        if self.tree.packed.is_some() {
            *self.tree.lock() = None;
        }
    }

    /// True if the file carries `tag` in `outposttags`.
    pub fn has_tag(&self, tag: &str) -> bool {
        self.outpost_tags.iter().any(|t| id_eq(t, tag))
    }
}

/// Sorts files ascending by numeric id, stable (§2.3). Returns the first
/// duplicate numeric id pair as an error message, if any.
pub fn sort_by_numeric_id(files: &mut [SubFile]) -> Option<String> {
    files.sort_by_key(|f| f.numeric_id);
    files
        .windows(2)
        .find(|w| w[0].numeric_id == w[1].numeric_id)
        .map(|w| {
            format!(
                "outpost files {} and {} have the same numeric id {}",
                w[0].stem, w[1].stem, w[0].numeric_id
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| (*x).to_owned()).collect()
    }

    #[test]
    fn a_packed_file_gives_its_tree_back() {
        let xml = r#"<Submarine name="A" flags="x"><Hull ID="1"/></Submarine>"#;
        let root = Arc::new(Document::parse(xml).unwrap().root);
        let file = SubFile::packed("a.sub".into(), 0, &root, xml.as_bytes().into());
        assert_eq!(file.root(), root);
        file.pack();
        assert!(file.tree.lock().is_none(), "the tree is gone");
        let again = file.root();
        assert_eq!(again, root);
        assert!(Arc::ptr_eq(&again, &file.root()), "read once");
        // Without its bytes a file keeps the tree.
        let only = SubFile::new("b.sub".into(), 0, root);
        only.pack();
        assert!(only.root().is("submarine"));
    }

    #[test]
    fn flag_normalisation() {
        assert_eq!(normalize_flags(&[]), s(&["none"]));
        assert_eq!(normalize_flags(&s(&["none", "a"])), s(&["a"]));
        assert_eq!(normalize_flags(&s(&["None"])), s(&["None"]));
        assert_eq!(
            normalize_flags(&s(&["ruin", "HallwayHorizontal", "x"])),
            s(&["hallwayhorizontal", "ruin", "x"])
        );
        assert_eq!(normalize_flags(&s(&["a", "A", "b"])), s(&["a", "b"]));
        assert_eq!(normalize_allow_attach(&[]), s(&["any"]));
        assert_eq!(normalize_allow_attach(&s(&["any", "x"])), s(&["x"]));
    }

    #[test]
    fn location_rules_and_attach() {
        let doc = Document::parse(
            r#"<Submarine flags="b" allowattachto="a" allowedlocationtypes="City" gappositions="Right, Left"/>"#,
        )
        .unwrap();
        let m = OutpostModuleInfo::parse(&doc.root);
        assert_eq!(m.gap_positions, Sides(3));
        assert_eq!(m.can_attach_to_previous, Sides::ALL);
        assert_eq!(m.max_count, 100);
        let city = LocationTypeRef {
            identifier: "city",
            module_alias: None,
        };
        let outpost = LocationTypeRef {
            identifier: "Outpost",
            module_alias: Some("City"),
        };
        let mine = LocationTypeRef {
            identifier: "Mine",
            module_alias: None,
        };
        assert!(m.allowed_specifically_in(Some(&city)));
        assert!(m.allowed_specifically_in(Some(&outpost)));
        assert!(!m.allowed_in(Some(&mine)));
        assert!(m.allowed_in(None));
        let generic =
            OutpostModuleInfo::parse(&Document::parse(r#"<Submarine flags="a"/>"#).unwrap().root);
        assert!(generic.allowed_in(Some(&mine)));
        assert!(!generic.allowed_specifically_in(Some(&mine)));
        assert!(m.can_attach_to(&generic));
        assert!(!generic.can_attach_to(&m) || generic.allow_attach_to == s(&["any"]));
        assert!(!m.can_attach_to(&m));
        assert!(Sides::NONE.has(Sides::NONE) && Sides(3).has(Sides::NONE));
        assert_eq!(Sides::parse("Top, Bottom"), Some(Sides(12)));
        assert_eq!(Sides::parse("Sideways"), None);
    }
}
