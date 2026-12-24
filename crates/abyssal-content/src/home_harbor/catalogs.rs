// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Catalogs to furnish one's own outpost from (`ItemCatalog`) and the
//! blueprints bought there (`ItemCatalogBlueprint`).
//!
//! Rules: `docs/specs/home-harbor/11-catalogs.md`.

use abyssal_xml::Element;

use super::text;
use crate::prefabs::ItemPrefab;
use crate::prefabs::attrs::{bool_or, f32_or, i32_or, str_or};
use crate::prefabs::upgrades::ResourceCost;

/// How a thing bought from a catalog may be put up.
#[derive(Debug, Clone, PartialEq)]
pub struct PlacingRules {
    /// How many there may be in an outpost, a submarine, a module and a room;
    /// below 0: as many as one likes.
    pub most: Limits,
    /// It stands on the floor.
    pub on_floor: bool,
    /// It may stand in a doorway.
    pub in_doorways: bool,
    /// The player chooses how far back it is.
    pub depth_editing: bool,
    /// The player may mirror it.
    pub flipping: bool,
    /// How far back it can be, from and to.
    pub depths: [f32; 2],
    /// Where it is at first; `None`: where its picture is.
    pub depth: Option<f32>,
    /// Tags or identifiers of what it may not hang over (lower case).
    pub not_over: Vec<String>,
}

/// See [`PlacingRules::most`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// In an outpost.
    pub outpost: i32,
    /// In a submarine.
    pub submarine: i32,
    /// In a module.
    pub module: i32,
    /// In a room.
    pub hull: i32,
}

/// Something a catalog offers.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    /// The item.
    pub item: String,
    /// The category it stands in (index).
    pub category: usize,
    /// What it costs.
    pub price: i32,
    /// The technology it needs, or empty.
    pub technology: String,
    /// The materials it takes.
    pub costs: Vec<ResourceCost>,
    /// How it is put up.
    pub rules: PlacingRules,
    /// The item one gets for it, when not the catalog's own.
    pub blueprint: String,
}

/// A catalog.
#[derive(Debug, Clone, PartialEq)]
pub struct FurnishingCatalog {
    /// Index among the item's components.
    pub component: usize,
    /// The item one gets for anything bought.
    pub blueprint: String,
    /// It is gone when nobody carries it or outside outposts, and in
    /// another level.
    pub vanishes: [bool; 2],
    /// Its categories, in order.
    pub categories: Vec<String>,
    /// What it offers, by category.
    pub offers: Vec<Offer>,
}

/// The item a blueprint is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blueprint {
    /// Index among the item's components.
    pub component: usize,
    /// The item, or empty: it is told when it is bought.
    pub item: String,
    /// The catalog whose rules it takes.
    pub catalog: String,
    /// It may be put up in submarines and outposts of others.
    pub anywhere: bool,
}

fn names(v: &str) -> Vec<String> {
    let all = abyssal_xml::values::identifier_list(v);
    all.map(str::to_lowercase).collect()
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

impl PlacingRules {
    fn read(el: &Element) -> Self {
        let outpost = i32_or(el, "maxperoutpost", -1);
        let depth = f32_or(el, "defaultspritedepth", -1.0);
        // Matches original behaviour: the range of depths by default.
        let depths = [
            f32_or(el, "minspritedepth", 0.6),
            f32_or(el, "maxspritedepth", 0.9),
        ];
        Self {
            most: Limits {
                outpost,
                submarine: i32_or(el, "maxpersubmarine", -1),
                module: i32_or(el, "maxpermodule", outpost),
                hull: i32_or(el, "maxperhull", -1),
            },
            on_floor: bool_or(el, "attachestofloor", false),
            in_doorways: bool_or(el, "allowattachinsidedoors", false),
            depth_editing: bool_or(el, "allowingamespritedepthediting", true),
            flipping: bool_or(el, "allowingameflipping", true),
            depths,
            depth: (depth >= 0.0).then(|| depth.clamp(depths[0], depths[1].max(depths[0]))),
            not_over: names(str_or(el, "disallowattachingovertags")),
        }
    }
}

impl Offer {
    fn read(el: &Element, item: &str, category: usize) -> Self {
        let costs = el
            .children
            .iter()
            .filter(|c| c.is("resourcecost") || c.is("requireditem"));
        let technology = el.children.iter().rfind(|c| c.is("requiredresearch"));
        Self {
            item: item.to_owned(),
            category,
            price: i32_or(el, "cost", 0),
            technology: technology.map_or_else(String::new, |c| text(c, "identifier")),
            costs: costs.map(ResourceCost::read).collect(),
            rules: PlacingRules::read(el),
            blueprint: text(el, "overrideblueprintitem"),
        }
    }
}

impl FurnishingCatalog {
    /// The catalog of an item, with what other items add to it themselves.
    pub fn read(prefab: &ItemPrefab, all: &[&ItemPrefab]) -> Option<Self> {
        let mut parts = prefab.components.iter().enumerate();
        let (component, def) = parts.find(|(_, c)| same(&c.name, "itemcatalog"))?;
        let el = &def.element;
        let mut categories: Vec<String> = Vec::new();
        let mut offers = Vec::new();
        for c in el.children.iter().filter(|c| c.is("category")) {
            let k = categories.len();
            categories.push(text(c, "identifier"));
            for o in c.children.iter().filter(|c| c.is("catalogitem")) {
                offers.push(Offer::read(o, &text(o, "identifier"), k));
            }
        }
        let own: Vec<(&str, &Element)> = own_offers(prefab, all).collect();
        for (item, el) in own {
            let category = text(el, "category");
            if category.is_empty() {
                tracing::warn!("{item}: its entry for a catalog names no category");
                continue;
            }
            offers.retain(|o: &Offer| !same(&o.item, item));
            let known = categories.iter().position(|c| same(c, &category));
            let k = known.unwrap_or_else(|| {
                categories.push(category);
                categories.len() - 1
            });
            offers.push(Offer::read(el, item, k));
        }
        offers.retain(|o| {
            let known = all.iter().any(|p| same(&p.identifier, &o.item));
            if !known {
                tracing::warn!("a catalog offers {:?}, which does not exist", o.item);
            }
            known
        });
        offers.sort_by_key(|o| o.category);
        // What may not be hung over: the catalog's tags, and by default
        // everything else it offers.
        let tags = names(str_or(el, "disallowattachingovertags"));
        let everything = bool_or(el, "disallowplacingoveranycatalogitembydefault", false);
        let items: Vec<String> = offers.iter().map(|o| o.item.to_lowercase()).collect();
        for o in &mut offers {
            let list = &mut o.rules.not_over;
            if everything && list.is_empty() {
                list.extend(items.iter().cloned());
            }
            for t in &tags {
                if !list.contains(t) {
                    list.push(t.clone());
                }
            }
        }
        let blueprint = text(el, "blueprintitem");
        Some(Self {
            component,
            blueprint: if blueprint.is_empty() {
                "blueprint".to_owned()
            } else {
                blueprint
            },
            vanishes: [
                bool_or(el, "removeifnotinplayerinventoryoroutpostlevel", true),
                bool_or(el, "removeiflevelchanged", true),
            ],
            categories,
            offers,
        })
    }

    /// Its entry for an item.
    pub fn offer(&self, item: &str) -> Option<&Offer> {
        self.offers.iter().find(|o| same(&o.item, item))
    }
}

/// The entries that items bring for a catalog themselves, in the order of
/// their identifiers.
fn own_offers<'a>(
    catalog: &'a ItemPrefab,
    all: &[&'a ItemPrefab],
) -> impl Iterator<Item = (&'a str, &'a Element)> {
    let mut items: Vec<&ItemPrefab> = { all.iter().copied() }
        .filter(|p| !p.catalog_entries.is_empty())
        .collect();
    items.sort_by_key(|p| p.identifier.to_lowercase());
    items.into_iter().flat_map(move |p| {
        let meant = move |el: &&Element| {
            names(str_or(el, "catalog"))
                .iter()
                .any(|n| same(n, &catalog.identifier) || catalog.tags.iter().any(|t| same(t, n)))
        };
        let own = p.catalog_entries.iter().filter(meant);
        own.map(|el| (p.identifier.as_str(), el))
    })
}

impl Blueprint {
    /// What the blueprint item `prefab` is for.
    pub fn read(prefab: &ItemPrefab) -> Option<Self> {
        let mut parts = prefab.components.iter().enumerate();
        let (component, def) = parts.find(|(_, c)| same(&c.name, "itemcatalogblueprint"))?;
        let el = &def.element;
        Some(Self {
            component,
            item: text(el, "itemtoplaceidentifier"),
            catalog: text(el, "inheritcatalogpropertiesfrom"),
            anywhere: bool_or(el, "allowattachinginotherteamssubs", false),
        })
    }
}
