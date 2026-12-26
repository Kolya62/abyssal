// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the entity menu shows of the content.
//! Rules: `docs/specs/sub-editor/01-screen.md` §5.2, §5.5.

use abyssal_content::prefabs::editing::EditingDef;
use abyssal_content::prefabs::{ItemPrefab, MapPrefabs, SpriteDef, StructurePrefab};
use abyssal_editor::assembly::Assembly;
use abyssal_editor::document::EntityType;
use abyssal_editor::tool::Placing;
use abyssal_ui::Color;
use abyssal_ui::screens::sub_editor::menu::{Entry, Icon};
use abyssal_xml::lossless::RawDocument;

/// Texts by their keys; `None`: there is none.
pub type Lookup<'a> = &'a dyn Fn(&str) -> Option<String>;

/// The entities that need no content.
const CORE: [(&str, Placing); 4] = [
    ("hull", Placing::Hull),
    ("gap", Placing::Gap),
    ("waypoint", Placing::WayPoint),
    ("spawnpoint", Placing::SpawnPoint),
];
/// The package whose things are not marked as those of a mod.
const VANILLA: &str = "Vanilla";

fn some(text: Option<String>) -> Option<String> {
    text.filter(|t| !t.trim().is_empty())
}

/// The name of an item as the game shows it (`map-entity-prefabs.md` §1.6).
pub fn item_name(prefab: &ItemPrefab, texts: Lookup<'_>) -> String {
    let ui = &prefab.inventory_ui;
    let own = ui.name_identifier.as_deref().unwrap_or(&prefab.identifier);
    let fallback = ui.fallback_name_identifier.as_deref();
    let name = some(texts(&format!("entityname.{own}")))
        .or_else(|| some(texts(&format!("entityname.{}", fallback?))))
        .unwrap_or_else(|| prefab.name.clone());
    match texts("wreckeditemformat") {
        Some(format) if ui.wrecked => format.replace("[name]", &name),
        _ => name,
    }
}

/// The name of a structure.
pub fn structure_name(prefab: &StructurePrefab, texts: Lookup<'_>) -> String {
    let name = texts(&format!("entityname.{}", prefab.identifier));
    some(name).unwrap_or_else(|| prefab.name.clone())
}

/// The name of an entity in a document.
pub fn name_of(
    kind: EntityType,
    identifier: &str,
    prefabs: &MapPrefabs,
    texts: Lookup<'_>,
) -> String {
    let core = |id: &str| texts(&format!("entityname.{id}")).unwrap_or_else(|| id.to_owned());
    let name = match kind {
        EntityType::Item => { prefabs.item(identifier) }.map_or_else(
            || identifier.to_owned(),
            |i| item_name(&prefabs.items[i], texts),
        ),
        EntityType::Structure => { prefabs.structure(identifier) }.map_or_else(
            || identifier.to_owned(),
            |i| structure_name(&prefabs.structures[i], texts),
        ),
        EntityType::Hull => core("hull"),
        EntityType::Gap => core("gap"),
        EntityType::WayPoint => core("waypoint"),
        EntityType::LinkedSubmarine => texts("submarine").unwrap_or_else(|| identifier.to_owned()),
    };
    // Some things of the game have no name at all.
    if name.trim().is_empty() {
        identifier.to_owned()
    } else {
        name
    }
}

fn icon(sprite: &SpriteDef, color: [u8; 4]) -> Option<Icon> {
    let [r, g, b, a] = color;
    Some(Icon {
        texture: sprite.texture.clone()?,
        source: sprite.source,
        color: Color::rgba(r, g, b, a),
    })
}

fn entry(
    identifier: &str,
    name: String,
    editing: &EditingDef,
    package: &str,
    texts: Lookup<'_>,
) -> Entry {
    let description = some(texts(&format!("entitydescription.{identifier}")));
    let legacy = editing.categories & (1 << 13) != 0;
    let name = match texts("legacyitemformat") {
        Some(format) if legacy => format.replace("[name]", &name),
        _ => name,
    };
    let raw = &editing.subcategory;
    Entry {
        identifier: identifier.to_owned(),
        structure: false,
        name: if name.is_empty() {
            identifier.to_owned()
        } else {
            name
        },
        description: description.unwrap_or_else(|| editing.description.clone()),
        categories: editing.categories,
        subcategory: raw.clone(),
        subcategory_name: some(texts(&format!("subcategory.{raw}"))).unwrap_or_else(|| raw.clone()),
        icon: None,
        picture: Vec::new(),
        legacy,
        // Magenta: the colour of a package that names none.
        package: (package != VANILLA).then(|| (package.to_owned(), Color::rgba(255, 0, 255, 255))),
    }
}

/// Everything that can be placed, and what each entry places.
pub fn entries(
    prefabs: &MapPrefabs,
    assemblies: &[Assembly],
    texts: Lookup<'_>,
) -> (Vec<Entry>, Vec<Placing>) {
    let mut all = Vec::new();
    for (identifier, what) in CORE {
        let editing = EditingDef {
            categories: 1,
            ..EditingDef::default()
        };
        let name = texts(&format!("entityname.{identifier}"));
        let name = name.unwrap_or_else(|| identifier.to_owned());
        all.push((entry(identifier, name, &editing, VANILLA, texts), what));
    }
    for (i, p) in prefabs.structures.iter().enumerate() {
        if p.editing.hidden {
            continue;
        }
        let name = structure_name(p, texts);
        let mut e = entry(&p.identifier, name, &p.editing, &p.package, texts);
        e.structure = true;
        e.icon = p.sprite.as_ref().and_then(|s| icon(s, [255; 4]));
        all.push((e, Placing::Structure(i)));
    }
    for (i, p) in prefabs.items.iter().enumerate() {
        if p.editing.hidden {
            continue;
        }
        let mut e = entry(
            &p.identifier,
            item_name(p, texts),
            &p.editing,
            &p.package,
            texts,
        );
        let ui = &p.inventory_ui;
        e.icon = { ui.icon.as_ref() }
            .and_then(|s| icon(s, ui.icon_color))
            .or_else(|| icon(p.sprite.as_ref()?, p.sprite_color));
        all.push((e, Placing::Item(i)));
    }
    for (i, a) in assemblies.iter().enumerate().filter(|(_, a)| !a.hidden) {
        let editing = EditingDef {
            categories: 1 << 12,
            description: a.description.clone(),
            ..EditingDef::default()
        };
        let name = some(texts(&format!("entityname.{}", a.identifier)));
        let name = name.unwrap_or_else(|| a.name.clone());
        let mut e = entry(&a.identifier, name, &editing, &a.package, texts);
        e.picture = picture(prefabs, a);
        all.push((e, Placing::Assembly(i)));
    }
    all.into_iter().unzip()
}

/// The things of an assembly with their places in the unit square, for its picture.
fn picture(prefabs: &MapPrefabs, assembly: &Assembly) -> Vec<(Icon, [f32; 4])> {
    let [left, top, right, bottom] = assembly.bounds;
    let size = (right - left).max(top - bottom).max(1.0);
    let middle = [(left + right) / 2.0, (top + bottom) / 2.0];
    let of = |identifier: &str| {
        let item = prefabs.item(identifier).map(|i| &prefabs.items[i]);
        if let Some(item) = item {
            return icon(item.sprite.as_ref()?, item.sprite_color);
        }
        let structure = &prefabs.structures[prefabs.structure(identifier)?];
        icon(structure.sprite.as_ref()?, structure.sprite_color)
    };
    { assembly.parts.iter() }
        .filter_map(|p| {
            let [x, y, w, h] = p.rect;
            let at = [
                0.5 + (x - middle[0]) / size,
                0.5 + (middle[1] - y) / size,
                w / size,
                h / size,
            ];
            Some((of(&p.identifier)?, at))
        })
        .collect()
}

/// The assemblies of all enabled packages.
pub fn assemblies(content: &crate::play::Content) -> Vec<Assembly> {
    let resolver = abyssal_platform::CaseInsensitiveResolver::new();
    let packages = &content.mods.packages;
    let mut all: Vec<Assembly> = Vec::new();
    for package in content
        .mods
        .enabled
        .in_priority_order()
        .filter_map(|i| packages.get(i))
    {
        for file in package
            .files
            .iter()
            .filter(|f| f.kind.eq_ignore_ascii_case("ItemAssembly"))
        {
            let path = file
                .path
                .resolve(package, &content.install_root, packages)
                .ok();
            let Some(path) = path.and_then(|p| resolver.resolve(&p)).map(|r| r.path) else {
                continue;
            };
            let read = std::fs::read(&path).ok();
            let Some(document) = read.and_then(|b| RawDocument::parse_bytes(&b).ok()) else {
                tracing::error!("{}: no item assembly", path.display());
                continue;
            };
            for assembly in Assembly::read(&document.root, &package.name, path) {
                // The later package wins.
                all.retain(|a| !a.identifier.eq_ignore_ascii_case(&assembly.identifier));
                all.push(assembly);
            }
        }
    }
    all
}

/// All subcategories in the order they come in the content: as written, and their names.
pub fn subcategories(prefabs: &MapPrefabs, texts: Lookup<'_>) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = Vec::new();
    let structures = prefabs.structures.iter().map(|p| &p.editing.subcategory);
    let items = prefabs.items.iter().map(|p| &p.editing.subcategory);
    for raw in structures.chain(items).filter(|s| !s.is_empty()) {
        if all.iter().all(|(known, _)| known != raw) {
            let name = some(texts(&format!("subcategory.{raw}")));
            all.push((raw.clone(), name.unwrap_or_else(|| raw.clone())));
        }
    }
    all
}
