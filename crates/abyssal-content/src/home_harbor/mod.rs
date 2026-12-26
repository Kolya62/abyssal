// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The content types of the Home & Harbor DLC that only its plugin knows.
//! Rules: `docs/specs/home-harbor/01-data-and-saves.md` §1–§4, §6.

pub mod animals;
pub mod catalogs;
pub mod economy;
pub mod events;
pub mod generators;
pub mod items;
pub mod makers;
pub mod modules;
pub mod research;

use abyssal_xml::Element;

use crate::prefab_files::{Candidate, PrefabSource, Shape, active, sources};
use crate::prefabs::attrs::{bool_or, f32_or, i32_or, str_or};

pub use economy::Behavior;
pub use generators::GeneratorDef;
pub use items::ItemCatalog;
pub use modules::{Module, Opening, Side};
pub use research::{Research, ResearchState, Technology, TechnologyTree};

/// The expansion's number at Steam.
pub const APP: u32 = 3_714_450;

/// The types of content files that the expansion's plugin brings. Abyssal reads them itself, those
/// of mods too, while the expansion is there.
const TYPES: [&str; 9] = [
    "EconomySettings",
    "OutpostCatalog",
    "OutpostResources",
    "OutpostSettings",
    "OutpostSwappableInfo",
    "PurchasableOutpostModules",
    "Technology",
    "TechnologyRecipeUnlock",
    "TechnologyTree",
];

/// Whether the expansion knows this type of content files.
#[must_use]
pub fn knows_type(kind: &str) -> bool {
    TYPES.iter().any(|t| t.eq_ignore_ascii_case(kind))
}

/// Whether a package is the expansion itself. What its plugin does is part of Abyssal, so the
/// plugin is never missed.
#[must_use]
pub fn is_package(package: &crate::ContentPackage) -> bool {
    package.origin == crate::PackageOrigin::Dlc && package.steam_app_id == Some(APP)
}

/// A name or an identifier for a text: shown as written when no text has it.
pub type TextOrKey = String;

/// The length of a tooltip's bar (§2 `softmaxvalueintooltip`).
#[derive(Debug, Clone, PartialEq)]
pub enum SoftMax {
    /// A fixed amount.
    Amount(f32),
    /// The amount of another resource.
    Resource(String),
}

/// What a window and the campaign need to know of a resource (§2).
#[derive(Debug, Clone, PartialEq)]
pub struct Resource {
    /// `identifier`.
    pub identifier: String,
    /// The element's name: the kind.
    pub kind: String,
    /// `name`, shown as written; empty: the text `resource.<identifier>`.
    pub name: String,
    /// `description`, likewise with `.description`.
    pub description: String,
    /// Nobody may change the amount.
    pub readonly: bool,
    /// Not shown.
    pub hidden: bool,
    /// Ascending order in windows.
    pub menu_order: i32,
    /// Shown as this other resource.
    pub shown_as: String,
    /// Shown in the resources window.
    pub shown: bool,
    /// Its items are shown there.
    pub items_shown: bool,
    /// Changes of its parts are logged as its own.
    pub consists_of_parts: bool,
    /// `logevents`.
    pub log_events: bool,
    /// The order in which resources place items.
    pub spawn_order: i32,
    /// Only at these location types (none: at all).
    pub location_types: Vec<String>,
    /// Only at locations of these factions (none: at all).
    pub factions: Vec<String>,
    /// Taken when a character dies, and for how many world steps.
    pub on_death: (f32, i32),
    /// `softmaxvalueintooltip`.
    pub soft_max: Option<SoftMax>,
    /// The text of an amount none of [`Resource::amount_texts`] reaches.
    pub default_amount_text: Option<String>,
    /// Texts from an amount on, the highest amount first.
    pub amount_texts: Vec<(f32, TextOrKey)>,
    /// Where its amount comes from and what changes it.
    pub behavior: Behavior,
    /// `Icon`, a sprite.
    pub icon: Option<Element>,
    /// The package it comes from (index of the load report).
    pub package: usize,
}

impl Resource {
    fn read(c: &Candidate<'_>, errors: &mut Vec<(usize, String)>) -> Option<Self> {
        let el = c.element;
        let mut found = Vec::new();
        let behavior = Behavior::read(el, &mut found);
        errors.extend(
            found
                .into_iter()
                .map(|e| (c.priority, format!("resource \"{}\": {e}", c.identifier))),
        );
        let behavior = behavior?;
        let shown_as = str_or(el, "showinresourcesuias").trim().to_owned();
        let soft_max = el.attr("softmaxvalueintooltip").map(|v| {
            let v = v.trim();
            v.parse()
                .map_or_else(|_| SoftMax::Resource(v.to_owned()), SoftMax::Amount)
        });
        let mut default_amount_text = None;
        let mut amount_texts = Vec::new();
        for text in list(el, "amounttexts") {
            let mut parts = text.split(':');
            match (parts.next(), parts.next(), parts.next()) {
                (Some(text), None, _) if default_amount_text.is_none() => {
                    default_amount_text = Some(text.to_owned());
                }
                (Some(amount), Some(text), None) => {
                    if let Ok(amount) = amount.trim().parse::<f32>() {
                        amount_texts.push((amount, text.to_owned()));
                    }
                }
                _ => {}
            }
        }
        // Stable, as in the original.
        amount_texts.sort_by(|a, b| b.0.total_cmp(&a.0));
        let types = if el.attr("locationtypes").is_some() {
            "locationtypes"
        } else {
            "locationtype"
        };
        Some(Self {
            identifier: c.identifier.clone(),
            kind: el.name.clone(),
            name: str_or(el, "name").to_owned(),
            description: str_or(el, "description").to_owned(),
            readonly: bool_or(el, "readonly", false),
            hidden: bool_or(el, "hidden", false),
            menu_order: i32_or(el, "menuorder", 0),
            shown: bool_or(el, "showinresourcesui", !shown_as.is_empty()),
            shown_as,
            items_shown: bool_or(el, "showitemsinresourcesui", false),
            consists_of_parts: bool_or(el, "consistsofsubresources", true),
            log_events: bool_or(el, "logevents", false),
            spawn_order: i32_or(el, "spawnorder", 0),
            location_types: list(el, types),
            factions: list(el, "faction"),
            on_death: (
                f32_or(el, "decreaseonnpcdeath", 0.0),
                i32_or(el, "decreasedurationonnpcdeath", 0),
            ),
            soft_max,
            default_amount_text,
            amount_texts,
            behavior,
            icon: el.child("icon").cloned(),
            package: c.priority,
        })
    }

    /// Whether a location of this type and faction has the resource.
    pub fn applies_to(&self, location_type: &str, faction: Option<&str>) -> bool {
        let among = |list: &[String], what: &str| {
            list.is_empty() || list.iter().any(|x| x.eq_ignore_ascii_case(what))
        };
        among(&self.location_types, location_type) && among(&self.factions, faction.unwrap_or(""))
    }
}

/// An economy entry (§3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EconomySettings {
    /// `identifier`.
    pub identifier: String,
    /// Least and most inhabitants.
    pub population: [i32; 2],
}

/// How outposts of the player get dirty between two visits (§3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutpostSettings {
    /// `hulldirtinessmultiplier`.
    pub hull_dirtiness: f32,
    /// `oildecalchancemultiplier`.
    pub oil_decal_chance: f32,
}

impl Default for OutpostSettings {
    fn default() -> Self {
        Self {
            hull_dirtiness: 1.0,
            oil_decal_chance: 1.0,
        }
    }
}

/// A catalog in the builder window (§6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalog {
    /// `identifier`.
    pub identifier: String,
    /// `displayname`.
    pub name: TextOrKey,
    /// `tooltip`.
    pub tooltip: TextOrKey,
    /// Only with the right to manage the outpost.
    pub requires_management: bool,
    /// The item whose catalog it is.
    pub item: String,
    /// The technology it needs, or empty.
    pub technology: String,
    /// The style of its button, enabled and disabled; empty: a text button.
    pub styles: [String; 2],
}

/// The technology an exchangeable item needs (§6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwappableInfo {
    /// The item.
    pub item: String,
    /// The technology, or empty.
    pub technology: String,
}

/// Everything the DLC's own files define. Empty without the DLC.
#[derive(Debug, Clone, Default)]
pub struct HomeHarbor {
    /// Resources in definition order.
    pub resources: Vec<Resource>,
    /// Economy entries.
    pub economy: Vec<EconomySettings>,
    /// The active outpost settings.
    pub outposts: OutpostSettings,
    /// Technologies.
    pub technologies: Vec<Technology>,
    /// Technology trees.
    pub trees: Vec<TechnologyTree>,
    /// Which recipes a technology unlocks.
    pub recipes: Vec<research::RecipeUnlock>,
    /// Modules for outposts.
    pub modules: Vec<Module>,
    /// Catalogs.
    pub catalogs: Vec<Catalog>,
    /// What exchangeable items need.
    pub swappables: Vec<SwappableInfo>,
    /// Every item, for the definitions that name some; filled in by the
    /// caller.
    pub items: ItemCatalog,
    /// Package index and message.
    pub errors: Vec<(usize, String)>,
}

/// The files of each type (their roots and package indices).
#[derive(Debug, Clone, Default)]
pub struct Files<'a> {
    /// `OutpostResources`.
    pub resources: Vec<PrefabSource<'a>>,
    /// `EconomySettings`.
    pub economy: Vec<PrefabSource<'a>>,
    /// `OutpostSettings`.
    pub outposts: Vec<PrefabSource<'a>>,
    /// `Technology`.
    pub technologies: Vec<PrefabSource<'a>>,
    /// `TechnologyTree`.
    pub trees: Vec<PrefabSource<'a>>,
    /// `TechnologyRecipeUnlock`.
    pub recipes: Vec<PrefabSource<'a>>,
    /// `PurchasableOutpostModules`.
    pub modules: Vec<PrefabSource<'a>>,
    /// `OutpostCatalog`.
    pub catalogs: Vec<PrefabSource<'a>>,
    /// `OutpostSwappableInfo`.
    pub swappables: Vec<PrefabSource<'a>>,
}

impl HomeHarbor {
    /// The DLC is there.
    pub fn is_on(&self) -> bool {
        !self.resources.is_empty()
    }

    /// From the loaded packages.
    pub fn from_reports(reports: &[crate::PackageLoadReport]) -> Self {
        let of = |kind| sources(reports, kind);
        Self::build(&Files {
            resources: of("OutpostResources"),
            economy: of("EconomySettings"),
            outposts: of("OutpostSettings"),
            technologies: of("Technology"),
            trees: of("TechnologyTree"),
            recipes: of("TechnologyRecipeUnlock"),
            modules: of("PurchasableOutpostModules"),
            catalogs: of("OutpostCatalog"),
            swappables: of("OutpostSwappableInfo"),
        })
    }

    /// Replaces `%ModDir%` in the icons of resources; `folders` are those
    /// of the loaded packages, in their order.
    pub fn find_icons(&mut self, folders: &[&std::path::Path]) {
        for r in &mut self.resources {
            let Some(folder) = folders.get(r.package) else {
                continue;
            };
            let states = r.behavior.indicators.iter_mut().map(|i| &mut i.icon);
            for icon in states.chain([&mut r.icon]).flatten() {
                for (_, value) in &mut icon.attributes {
                    const TOKEN: &str = "%moddir%";
                    if value.to_ascii_lowercase().starts_with(TOKEN) {
                        *value = format!("{}{}", folder.display(), &value[TOKEN.len()..]);
                    }
                }
            }
        }
    }

    /// From the files' roots.
    pub fn build(files: &Files<'_>) -> Self {
        let mut errors = Vec::new();
        let shape = |plural, prefab, id_attr| Shape {
            plural,
            prefab,
            id_attr,
        };
        let id = "identifier";
        let resources = active(&files.resources, shape(&["resources"], "", id), &mut errors)
            .iter()
            .filter_map(|c| Resource::read(c, &mut errors))
            .collect();
        let economy = active(
            &files.economy,
            shape(&["economysettings"], "", id),
            &mut errors,
        )
        .iter()
        .map(|c| EconomySettings {
            identifier: c.identifier.clone(),
            population: population(c.element),
        })
        .collect();
        let technologies = active(
            &files.technologies,
            shape(&["technologies"], "technology", id),
            &mut errors,
        )
        .iter()
        .map(|c| Technology::read(c, &mut errors))
        .collect();
        let trees = active(
            &files.trees,
            shape(&["technologytrees"], "", id),
            &mut errors,
        )
        .iter()
        .map(|c| TechnologyTree::read(c, &mut errors))
        .collect();
        let recipes = active(
            &files.recipes,
            shape(&["technologyrecipeunlocks"], "", "overrideidentifier"),
            &mut errors,
        )
        .iter()
        .map(|c| research::RecipeUnlock {
            identifier: c.identifier.clone(),
            technology: text(c.element, "technologyprefab"),
            items: list(c.element, "unlockitemidentifiers"),
        })
        .collect();
        let modules = active(
            &files.modules,
            shape(
                &["purchasableoutpostmodules"],
                "purchasableoutpostmodule",
                id,
            ),
            &mut errors,
        )
        .iter()
        .filter_map(|c| Module::read(c, &mut errors))
        .collect();
        let catalogs = active(
            &files.catalogs,
            shape(&["outpostcatalogs"], "outpostcatalog", id),
            &mut errors,
        )
        .iter()
        .map(|c| Catalog {
            identifier: c.identifier.clone(),
            name: text(c.element, "displayname"),
            tooltip: text(c.element, "tooltip"),
            requires_management: bool_or(c.element, "requiresoutpostmanagement", false),
            item: text(c.element, "catalogitemidentifier"),
            technology: text(c.element, "requiredtechnologyidentifier"),
            styles: ["buttonstyle", "disabledbuttonstyle"].map(|a| text(c.element, a)),
        })
        .collect();
        let swappables = active(
            &files.swappables,
            shape(
                &["outpostswappableinfos"],
                "outpostswappableinfo",
                "swappableitem",
            ),
            &mut errors,
        )
        .iter()
        .map(|c| SwappableInfo {
            item: c.identifier.clone(),
            technology: text(c.element, "requiredtechnology"),
        })
        .collect();
        Self {
            resources,
            economy,
            outposts: outpost_settings(&files.outposts, &mut errors),
            technologies,
            trees,
            recipes,
            modules,
            catalogs,
            swappables,
            items: ItemCatalog::default(),
            errors,
        }
    }

    /// A technology by its identifier.
    pub fn technology(&self, identifier: &str) -> Option<&Technology> {
        let same = |t: &&Technology| t.identifier.eq_ignore_ascii_case(identifier);
        self.technologies.iter().find(same)
    }

    /// A resource by its identifier.
    pub fn resource(&self, identifier: &str) -> Option<&Resource> {
        let same = |r: &&Resource| r.identifier.eq_ignore_ascii_case(identifier);
        self.resources.iter().find(same)
    }
}

fn population(el: &Element) -> [i32; 2] {
    if let &[a, b] = &list(el, "population")
        .iter()
        .filter_map(|x| x.parse().ok())
        .collect::<Vec<i32>>()[..]
        && a > 0
        && b > 0
    {
        return [a, b];
    }
    ["populationmin", "populationmax"].map(|n| i32_or(el, n, 0))
}

/// The active settings: the override of the package loaded last, else the
/// first (§1).
fn outpost_settings(
    files: &[PrefabSource<'_>],
    errors: &mut Vec<(usize, String)>,
) -> OutpostSettings {
    let mut chosen: Option<(&Element, usize, bool)> = None;
    for f in files {
        let is_override = f.root.is("override");
        let el = if is_override {
            f.root.children.first()
        } else {
            Some(f.root)
        };
        let Some(el) = el else {
            let e = "outpost settings: the override element is empty";
            errors.push((f.priority, e.to_owned()));
            continue;
        };
        match chosen {
            None => chosen = Some((el, f.priority, is_override)),
            Some((_, p, o)) if is_override && (!o || f.priority < p) => {
                chosen = Some((el, f.priority, true));
            }
            Some((_, _, false)) if !is_override => errors.push((
                f.priority,
                "outpost settings already exist; try overriding".to_owned(),
            )),
            Some(_) => {}
        }
    }
    chosen.map_or_else(OutpostSettings::default, |(el, _, _)| OutpostSettings {
        hull_dirtiness: f32_or(el, "hulldirtinessmultiplier", 1.0).max(0.0),
        oil_decal_chance: f32_or(el, "oildecalchancemultiplier", 1.0).max(0.0),
    })
}

/// A trimmed string attribute, empty if missing.
fn text(el: &Element, name: &str) -> String {
    str_or(el, name).trim().to_owned()
}

/// A comma-separated attribute without empty parts.
fn list(el: &Element, name: &str) -> Vec<String> {
    str_or(el, name)
        .split(',')
        .map(str::trim)
        .filter(|x| !x.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests;
