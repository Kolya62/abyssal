// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Map entity prefabs: structures and items, with overrides, `<Clear>`,
//! item variants and the lookups `.sub` files use.
//!
//! Rules: `docs/specs/map-entity-prefabs.md` §1, `content-packages.md` §5.

pub mod ai_target;
pub(crate) mod attrs;
pub mod ballast_flora;
pub mod decals;
pub mod decorative;
pub mod editable;
pub mod editing;
pub mod extensions;
pub mod gardening;
pub mod genetics;
pub mod interaction;
pub mod inventory;
pub mod inventory_ui;
pub mod item;
pub mod level_resource;
pub mod particles;
pub mod preferred;
pub mod price;
pub mod recipes;
pub mod repair_tool;
pub mod repairable;
pub mod sprite;
pub mod structure;
pub mod swap;
pub mod upgrades;
pub mod weapons;
pub mod wearable;

use std::sync::Arc;

use abyssal_core::collections::HashMap;

use abyssal_xml::Element;
use abyssal_xml::variant::{merge_variant, parent_identifier};

pub use decorative::{AnimKind, Condition, DecorativeSprite, candidates};
pub use item::{
    BodyDef, BrokenSprite, ChargeMotion, ComponentDef, Containable, ContainedSprite, ContainerDef,
    DoorDef, ItemBodyType, ItemPrefab, LightDef, StaticBodyDef, TurretDef, WireDef,
};
pub use sprite::{Resolve, SpriteDef, TextureContext, is_bare};
pub use structure::{StairDirection, StructurePrefab};

/// Which prefab type a file holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrefabKind {
    /// `<Item file=…>`.
    Item,
    /// `<Structure file=…>`.
    Structure,
}

/// One prefab file of an enabled package.
pub struct PrefabFile<'a> {
    /// Root element.
    pub root: &'a Element,
    /// Package index: core 0, then regular packages from the top (lower
    /// wins for overrides).
    pub priority: usize,
    /// Package name (for `%ModDir%` pinning of cross-package variants).
    pub package: &'a str,
    /// Folder of the file as a content path (for bare texture names).
    pub folder: String,
    /// Resolver of the owning package.
    pub resolve: &'a Resolve<'a>,
    /// Item or structure file.
    pub kind: PrefabKind,
}

struct Candidate<'a> {
    element: &'a Element,
    file: usize,
    is_override: bool,
    identifier: String,
}

/// The active structure and item prefabs.
#[derive(Debug, Default, Clone)]
pub struct MapPrefabs {
    /// In which file each item is, by the order of the files.
    item_files: Vec<usize>,
    /// Structure prefabs in load order.
    pub structures: Vec<StructurePrefab>,
    /// Item prefabs in load order. Shared: rounds and views keep the ones
    /// they need without a copy.
    pub items: Vec<Arc<ItemPrefab>>,
    structure_ids: HashMap<String, usize>,
    item_ids: HashMap<String, usize>,
    /// Errors, with the package index they belong to.
    pub errors: Vec<(usize, String)>,
    /// Hull decal prefabs and grime sprites (`decals.md` §3), filled by
    /// [`build_from_reports`].
    pub decals: decals::DecalPrefabs,
    /// Upgrade categories and modules (`upgrades.md` §2–§4), filled by
    /// [`build_from_reports`].
    pub upgrades: upgrades::UpgradePrefabs,
    /// Ballast flora prefabs (`ballast-flora.md` §1), filled by
    /// [`build_from_reports`].
    pub ballast_flora: ballast_flora::BallastFloraPrefabs,
}

fn plural(kind: PrefabKind, name: &str) -> bool {
    match kind {
        PrefabKind::Item => name.eq_ignore_ascii_case("items"),
        PrefabKind::Structure => {
            name.eq_ignore_ascii_case("prefabs") || name.eq_ignore_ascii_case("structures")
        }
    }
}

/// Identifier of a prefab element, with the legacy rule (§1.3).
fn identifier_of(el: &Element, kind: PrefabKind) -> Option<String> {
    // Matches original behaviour: spaces are part of an identifier.
    let id = el.attr("identifier").unwrap_or("");
    if !id.is_empty() {
        return Some(id.to_owned());
    }
    let name = el.attr("name").unwrap_or("");
    let legacy = el.attr("category").is_some_and(|c| {
        c.split(',')
            .any(|p| p.trim().eq_ignore_ascii_case("legacy"))
    });
    if legacy && !name.is_empty() {
        let compact: String = name.chars().filter(|c| *c != ' ').collect();
        return Some(match kind {
            PrefabKind::Item => format!("legacyitem_{compact}"),
            PrefabKind::Structure => format!("legacystructure_{compact}"),
        });
    }
    None
}

fn collect<'a>(
    el: &'a Element,
    file: usize,
    kind: PrefabKind,
    is_override: bool,
    out: &mut Vec<Candidate<'a>>,
    clears: &mut bool,
    errors: &mut Vec<String>,
) {
    if el.is("override") {
        for child in &el.children {
            collect(child, file, kind, true, out, clears, errors);
        }
    } else if el.is("clear") {
        *clears = true;
    } else if plural(kind, &el.name) {
        for child in &el.children {
            collect(child, file, kind, is_override, out, clears, errors);
        }
    } else {
        match identifier_of(el, kind) {
            Some(identifier) => out.push(Candidate {
                element: el,
                file,
                is_override,
                identifier,
            }),
            None => errors.push(format!(
                "prefab <{}> (line {}) has no identifier",
                el.name, el.line
            )),
        }
    }
}

/// Picks the active candidate per identifier (§1.4): the override from the
/// lowest package index, else the base. Returns them in load order.
fn resolve_active<'a>(
    files: &[PrefabFile<'_>],
    candidates: Vec<Candidate<'a>>,
    clear_floor: Option<usize>,
    errors: &mut Vec<(usize, String)>,
) -> Vec<Candidate<'a>> {
    let mut order: Vec<String> = Vec::new();
    let mut chosen: HashMap<String, Candidate<'a>> = HashMap::default();
    for c in candidates {
        let priority = files[c.file].priority;
        if clear_floor.is_some_and(|floor| priority < floor) {
            continue;
        }
        let key = c.identifier.to_ascii_lowercase();
        match chosen.get(&key) {
            None => {
                order.push(key.clone());
                chosen.insert(key, c);
            }
            Some(existing) => {
                let existing_priority = files[existing.file].priority;
                if c.is_override {
                    if !existing.is_override || priority < existing_priority {
                        chosen.insert(key, c);
                    }
                } else if !existing.is_override {
                    errors.push((
                        priority,
                        format!(
                            "a prefab with the identifier \"{}\" already exists; try overriding",
                            c.identifier
                        ),
                    ));
                }
            }
        }
    }
    order
        .into_iter()
        .filter_map(|k| chosen.remove(&k))
        .collect()
}

/// Rewrites bare texture names in a variant's own XML to its folder when the
/// file exists there (§1.5 rule 1).
fn rewrite_variant_textures(el: &mut Element, folder: &str, resolve: &Resolve<'_>) {
    for (name, value) in &mut el.attributes {
        if name.eq_ignore_ascii_case("texture") && is_bare(value.trim()) {
            let candidate = format!("{}/{}", folder.trim_end_matches('/'), value.trim());
            if resolve(&candidate).is_some() {
                *value = candidate;
            }
        }
    }
    for child in &mut el.children {
        rewrite_variant_textures(child, folder, resolve);
    }
}

impl MapPrefabs {
    /// Builds the registries from the prefab files of the enabled packages.
    pub fn build(files: &[PrefabFile<'_>]) -> Self {
        Self::build_with(files, &extensions::Extensions::default())
    }

    /// [`Self::build`] with components that packages add to items.
    pub fn build_with(files: &[PrefabFile<'_>], extensions: &extensions::Extensions) -> Self {
        let mut out = Self::default();
        for kind in [PrefabKind::Structure, PrefabKind::Item] {
            let mut candidates = Vec::new();
            let mut clear_floor: Option<usize> = None;
            for (i, file) in files.iter().enumerate().filter(|(_, f)| f.kind == kind) {
                let mut clears = false;
                let mut errors = Vec::new();
                collect(
                    file.root,
                    i,
                    kind,
                    false,
                    &mut candidates,
                    &mut clears,
                    &mut errors,
                );
                out.errors
                    .extend(errors.into_iter().map(|e| (file.priority, e)));
                if clears {
                    clear_floor = Some(clear_floor.map_or(file.priority, |f| f.max(file.priority)));
                }
            }
            let active = resolve_active(files, candidates, clear_floor, &mut out.errors);
            match kind {
                PrefabKind::Structure => out.build_structures(files, &active),
                PrefabKind::Item => out.build_items(files, &active, extensions),
            }
        }
        out
    }

    fn build_structures(&mut self, files: &[PrefabFile<'_>], active: &[Candidate<'_>]) {
        for c in active {
            let file = &files[c.file];
            let ctx = TextureContext {
                folder: &file.folder,
                resolve: file.resolve,
            };
            let mut errors = Vec::new();
            let mut prefab =
                structure::parse_structure(c.element, c.identifier.clone(), ctx, &mut errors);
            self.errors
                .extend(errors.into_iter().map(|e| (file.priority, e)));
            self.structure_ids
                .insert(c.identifier.to_ascii_lowercase(), self.structures.len());
            prefab.package = file.package.to_owned();
            self.structures.push(prefab);
        }
    }

    /// Every item with the components other packages add to it: in the
    /// original they follow its own.
    fn build_items(
        &mut self,
        files: &[PrefabFile<'_>],
        active: &[Candidate<'_>],
        extensions: &extensions::Extensions,
    ) {
        let by_id: HashMap<String, usize> = active
            .iter()
            .enumerate()
            .map(|(i, c)| (c.identifier.to_ascii_lowercase(), i))
            .collect();
        // Merged element and the file whose folder resolves bare names.
        let mut merged: Vec<Option<(Element, usize)>> = vec![None; active.len()];
        for i in 0..active.len() {
            let mut stack = Vec::new();
            if let Err(e) = Self::merge_item(i, active, files, &by_id, &mut merged, &mut stack) {
                self.errors.push((files[active[i].file].priority, e));
            }
        }
        for (i, c) in active.iter().enumerate() {
            let Some((element, folder_file)) = &merged[i] else {
                continue;
            };
            let file = &files[c.file];
            let ctx = TextureContext {
                folder: &files[*folder_file].folder,
                resolve: file.resolve,
            };
            let added = extensions.of(&c.identifier, element);
            let extended = (!added.is_empty()).then(|| {
                let mut all = element.clone();
                all.children.extend(added);
                all
            });
            let element = extended.as_ref().unwrap_or(element);
            let mut prefab = item::parse_item(element, c.identifier.clone(), ctx);
            prefab.package = file.package.to_owned();
            self.item_files.push(c.file);
            prefab.from_override = c.is_override;
            for e in prefab
                .recipe_errors
                .iter()
                .chain(&prefab.supplies.errors)
                .chain(&prefab.prices.errors)
            {
                self.errors.push((file.priority, e.clone()));
            }
            for w in prefab.recipe_warnings.iter().chain(&prefab.prices.warnings) {
                tracing::warn!("{w}");
            }
            if prefab.sprite.is_none() {
                self.errors.push((
                    file.priority,
                    format!("item \"{}\" has no sprite", c.identifier),
                ));
            }
            self.item_ids
                .insert(c.identifier.to_ascii_lowercase(), self.items.len());
            self.items.push(Arc::new(prefab));
        }
        self.assign_item_numeric_ids();
    }

    /// Numeric ids of the item prefabs (`xml-reading.md` §4.8): the
    /// identifier hash, incremented past numbers already taken, in load
    /// order. The automatic item placer orders prefabs by it
    /// (`initial-supplies.md` §7.2).
    fn assign_item_numeric_ids(&mut self) {
        let mut taken = abyssal_core::collections::HashSet::default();
        for prefab in &mut self.items {
            let mut id = crate::afflictions::uint_identifier(&prefab.identifier);
            while !taken.insert(id) {
                tracing::warn!(
                    "item \"{}\": numeric id {id} is taken; using the next free one",
                    prefab.identifier
                );
                id = id.wrapping_add(1);
            }
            Arc::make_mut(prefab).uint_id = id;
        }
    }

    /// Merges item `i` with its ancestors (memoised in `merged`).
    fn merge_item(
        i: usize,
        active: &[Candidate<'_>],
        files: &[PrefabFile<'_>],
        by_id: &HashMap<String, usize>,
        merged: &mut Vec<Option<(Element, usize)>>,
        stack: &mut Vec<usize>,
    ) -> Result<(), String> {
        if merged[i].is_some() {
            return Ok(());
        }
        let c = &active[i];
        let Some(parent_id) = parent_identifier(c.element) else {
            merged[i] = Some((c.element.clone(), c.file));
            return Ok(());
        };
        if stack.contains(&i) {
            return Err(format!("variant cycle at \"{}\"", c.identifier));
        }
        let Some(&p) = by_id.get(&parent_id.to_ascii_lowercase()) else {
            return Err(format!(
                "item \"{}\" is a variant of \"{parent_id}\", which does not exist",
                c.identifier
            ));
        };
        stack.push(i);
        let result = Self::merge_item(p, active, files, by_id, merged, stack);
        stack.pop();
        result?;
        let Some((parent_el, parent_folder)) = merged[p].clone() else {
            return Err(format!("parent of \"{}\" failed to load", c.identifier));
        };
        let file = &files[c.file];
        let mut own = c.element.clone();
        rewrite_variant_textures(&mut own, &file.folder, file.resolve);
        let parent_file = &files[active[p].file];
        let pin = (parent_file.package != file.package).then_some(parent_file.package);
        merged[i] = Some((merge_variant(&parent_el, &own, pin), parent_folder));
        Ok(())
    }

    /// Structure prefab by identifier (case-insensitive).
    pub fn structure(&self, identifier: &str) -> Option<usize> {
        self.structure_ids
            .get(&identifier.to_ascii_lowercase())
            .copied()
    }

    /// Item prefab by identifier (case-insensitive).
    pub fn item(&self, identifier: &str) -> Option<usize> {
        self.item_ids.get(&identifier.to_ascii_lowercase()).copied()
    }

    /// The item a `.sub` `<Item>` element refers to (§1.7,
    /// `submarine-format.md` §8.1).
    pub fn find_item_for_sub(&self, identifier: &str, name: &str) -> Option<usize> {
        let identifier = if identifier.is_empty() {
            let compact: String = name.chars().filter(|c| *c != ' ').collect();
            format!("legacyitem_{compact}")
        } else {
            identifier.to_owned()
        };
        self.item(&identifier)
            .or_else(|| {
                (!name.is_empty())
                    .then(|| name.to_ascii_lowercase())
                    .and_then(|n| self.items.iter().position(|p| p.aliases.contains(&n)))
            })
            // Matches original behaviour: the identifier is compared as
            // written with lowercase aliases.
            .or_else(|| {
                self.items
                    .iter()
                    .position(|p| p.aliases.contains(&identifier))
            })
    }

    /// The structure a `.sub` `<Structure>` element refers to: by identifier
    /// only; legacy elements without one by name or alias (§1.7).
    pub fn find_structure_for_sub(&self, identifier: &str, name: &str) -> Option<usize> {
        if !identifier.is_empty() {
            return self.structure(identifier);
        }
        if name.is_empty() {
            return None;
        }
        self.structures.iter().position(|p| {
            p.name.eq_ignore_ascii_case(name)
                || p.aliases.iter().any(|a| a.eq_ignore_ascii_case(name))
        })
    }
}

/// Builds the registries from loaded package files. `selected` are the
/// enabled packages in priority order (core first) and `reports` their
/// loaded files; `installed` is every known package (for `%ModDir:<x>%`).
pub fn build_from_reports(
    selected: &[crate::ContentPackage],
    reports: &[crate::PackageLoadReport],
    installed: &[crate::ContentPackage],
    install_root: &std::path::Path,
    resolver: &abyssal_platform::CaseInsensitiveResolver,
) -> MapPrefabs {
    type Resolver<'a> = Box<dyn Fn(&str) -> Option<std::path::PathBuf> + 'a>;
    let resolvers: Vec<Resolver<'_>> = selected
        .iter()
        .map(|owner| {
            let f: Resolver<'_> = Box::new(move |raw: &str| {
                let wanted = crate::ContentPath::new(raw)
                    .resolve(owner, install_root, installed)
                    .ok()?;
                resolver.resolve(&wanted).map(|r| r.path)
            });
            f
        })
        .collect();
    let mut files = Vec::new();
    // The files as content paths, in the same order.
    let mut paths: Vec<String> = Vec::new();
    for report in reports {
        let owner = &selected[report.package];
        for (entry, result) in &report.files {
            let kind = if entry.kind.eq_ignore_ascii_case("item") {
                PrefabKind::Item
            } else if entry.kind.eq_ignore_ascii_case("structure") {
                PrefabKind::Structure
            } else {
                continue;
            };
            let Ok(loaded) = result else { continue };
            let Some(doc) = &loaded.document else {
                continue;
            };
            let raw = entry.path.raw().replace('\\', "/");
            let folder = raw.rsplit_once('/').map_or("", |(dir, _)| dir).to_owned();
            paths.push(raw);
            files.push(PrefabFile {
                root: &doc.root,
                priority: report.package,
                package: &owner.name,
                folder,
                resolve: resolvers[report.package].as_ref(),
                kind,
            });
        }
    }
    let extensions = extensions::Extensions::from_reports(reports);
    let mut out = MapPrefabs::build_with(&files, &extensions);
    for (item, &file) in out.items.iter_mut().zip(&out.item_files) {
        // Nobody else has it yet.
        if let (Some(item), Some(path)) = (Arc::get_mut(item), paths.get(file)) {
            item.file.clone_from(path);
        }
    }
    out.errors.extend(extensions.errors.iter().cloned());
    out.decals = decals::build_from_reports(selected, reports, installed, install_root, resolver);
    out.upgrades =
        upgrades::build_from_reports(selected, reports, installed, install_root, resolver);
    out.ballast_flora =
        ballast_flora::build_from_reports(selected, reports, installed, install_root, resolver);
    out.errors.extend(out.decals.errors.iter().cloned());
    out.errors.extend(out.upgrades.errors.iter().cloned());
    out.errors.extend(out.ballast_flora.errors.iter().cloned());
    for (package, w) in out
        .decals
        .warnings
        .iter()
        .chain(&out.upgrades.warnings)
        .chain(&out.ballast_flora.warnings)
    {
        tracing::warn!("package {package}: {w}");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_xml::Document;
    use std::path::PathBuf;

    fn none(_: &str) -> Option<PathBuf> {
        None
    }

    fn file<'a>(root: &'a Element, priority: usize, kind: PrefabKind) -> PrefabFile<'a> {
        PrefabFile {
            root,
            priority,
            package: if priority == 0 { "Vanilla" } else { "Mod" },
            folder: "Content/Items".to_owned(),
            resolve: &none,
            kind,
        }
    }

    #[test]
    fn dispatch_overrides_and_variants() {
        let core = Document::parse(
            r#"<Items>
                <Item identifier="lamp" name="Lamp" scale="1"><Sprite texture="lamp.png" sourcerect="0,0,10,20" depth="0.8"/><LightComponent range="300"/></Item>
                <Widget identifier="box" aliases="crate"><Sprite texture="box.png" sourcerect="0,0,4,4"/></Widget>
                <Item identifier="biglamp" variantof="lamp" scale="*2"><LightComponent range="600"/></Item>
                <Item name="Old Thing" category="Legacy"><Sprite texture="x.png" sourcerect="0,0,1,1"/></Item>
            </Items>"#,
        )
        .unwrap();
        let modded = Document::parse(
            r#"<Override><Item identifier="box"><Sprite texture="box2.png" sourcerect="0,0,8,8"/></Item></Override>"#,
        )
        .unwrap();
        let structures = Document::parse(
            r#"<prefabs><fin identifier="wall" body="true" aliases="oldwall"><Sprite texture="Content/w.png" sourcerect="0,0,32,32" depth="0.1"/></fin></prefabs>"#,
        )
        .unwrap();
        let files = [
            file(&core.root, 0, PrefabKind::Item),
            file(&modded.root, 1, PrefabKind::Item),
            file(&structures.root, 0, PrefabKind::Structure),
        ];
        let prefabs = MapPrefabs::build(&files);
        assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
        let lamp = &prefabs.items[prefabs.item("LAMP").unwrap()];
        assert_eq!(lamp.lights[0].range, 300.0);
        assert!(lamp.tags.contains(&"light".to_owned()));
        let big = &prefabs.items[prefabs.item("biglamp").unwrap()];
        assert_eq!(big.lights[0].range, 600.0);
        assert_eq!(big.scale, 2.0);
        assert_eq!(big.sprite.as_ref().unwrap().source, [0.0, 0.0, 10.0, 20.0]);
        let boxed = &prefabs.items[prefabs.item("box").unwrap()];
        assert_eq!(boxed.sprite.as_ref().unwrap().texture_raw, "box2.png");
        assert!(prefabs.item("legacyitem_OldThing").is_some());
        assert_eq!(
            prefabs.find_item_for_sub("", "Old Thing"),
            prefabs.item("legacyitem_oldthing")
        );
        assert_eq!(prefabs.find_item_for_sub("x", "lamp"), prefabs.item("lamp"));
        let wall = &prefabs.structures[prefabs.structure("wall").unwrap()];
        assert!(wall.is_wall() && wall.tags.contains(&"wall".to_owned()));
        assert_eq!(wall.size, [32.0, 32.0]);
        // Identifier lookups of structures never use aliases.
        assert_eq!(prefabs.find_structure_for_sub("oldwall", ""), None);
        assert_eq!(prefabs.find_structure_for_sub("", "oldwall"), Some(0));
    }

    #[test]
    fn duplicate_base_is_an_error_and_clear_hides_lower_indices() {
        let a = Document::parse(r#"<Items><Item identifier="a"><Sprite texture="a.png" sourcerect="0,0,1,1"/></Item></Items>"#).unwrap();
        let b = Document::parse(r#"<Items><Clear/><Item identifier="b"><Sprite texture="b.png" sourcerect="0,0,1,1"/></Item><Item identifier="a"><Sprite texture="c.png" sourcerect="0,0,1,1"/></Item></Items>"#).unwrap();
        let prefabs = MapPrefabs::build(&[
            file(&a.root, 0, PrefabKind::Item),
            file(&b.root, 1, PrefabKind::Item),
        ]);
        assert!(prefabs.errors.is_empty());
        assert_eq!(prefabs.items.len(), 2);
        assert_eq!(
            prefabs.items[prefabs.item("a").unwrap()]
                .sprite
                .as_ref()
                .unwrap()
                .texture_raw,
            "c.png"
        );
        let prefabs = MapPrefabs::build(&[
            file(&a.root, 0, PrefabKind::Item),
            file(&a.root, 1, PrefabKind::Item),
        ]);
        assert_eq!(prefabs.errors.len(), 1);
    }
}
