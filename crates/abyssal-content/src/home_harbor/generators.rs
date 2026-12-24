// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a workstation, a machine or a plant of an outpost makes in a world
//! step (`ResourceGenerator` elements).
//! Rules: `docs/specs/home-harbor/02-resources.md` §9.

use abyssal_xml::Element;

use super::economy::Conditions;
use super::{list, text};
use crate::hash::Md5Hash;
use crate::prefabs::attrs::{bool_or, f32_or, i32_or, str_or};
use crate::status_effects::conditional::CompareOp;

/// An amount that may depend on the skill of who works there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Yield {
    /// Without a skill.
    pub flat: f32,
    /// At skill 0 and at 100, in place of [`Yield::flat`].
    pub by_skill: Option<[f32; 2]>,
}

impl Yield {
    fn read(el: &Element, default: f32) -> Self {
        let ends = ["amountatminskill", "amountatmaxskill"];
        let both = ends.iter().all(|a| el.attr(a).is_some());
        Self {
            flat: f32_or(el, "amount", default),
            by_skill: both.then(|| ends.map(|a| f32_or(el, a, 0.0))),
        }
    }

    /// The amount at a skill level.
    pub fn at(&self, skill: f32) -> f32 {
        self.by_skill
            .map_or(self.flat, |[a, b]| a + (b - a) * (skill / 100.0))
    }
}

/// Something a generator adds to a resource.
#[derive(Debug, Clone, PartialEq)]
pub struct Product {
    /// The resource.
    pub resource: String,
    /// How much.
    pub amount: Yield,
    /// Which items, by weight; none: what the resource chooses.
    pub items: Vec<(String, f32)>,
    /// Only in these biomes (none: in all).
    pub biomes: Vec<String>,
    /// Times the amount of this resource and the number.
    pub scaled_by: Option<(String, f32)>,
    /// Never more than this.
    pub cap: Option<f32>,
    /// Not while there are so many of its items.
    pub max_items: Option<f32>,
    /// The amounts of the next steps, set by a plant.
    pub upcoming: Vec<f32>,
    /// What a window calls it.
    pub name: String,
}

impl Product {
    /// Reads a `ProducedResource`.
    pub fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let resource = text(el, "identifier");
        if resource.is_empty() {
            errors.push("a product without a resource".to_owned());
        }
        let number = |name: &str| el.attr(name).map(|_| f32_or(el, name, 0.0));
        let mut items: Vec<(String, f32)> = Vec::new();
        for e in &el.children {
            let item = text(e, "item");
            if item.is_empty() {
                errors.push(format!("<{}> names no item", e.name));
                continue;
            }
            let weight = f32_or(e, "weight", 1.0);
            match items.iter_mut().find(|i| i.0.eq_ignore_ascii_case(&item)) {
                Some(known) => known.1 = weight,
                None => items.push((item, weight)),
            }
        }
        let by = text(el, "scalebyresource");
        let upcoming = list(el, "upcomingamountsschedule");
        Self {
            resource,
            amount: Yield::read(el, 0.0),
            items,
            biomes: list(el, "biomes"),
            scaled_by: (!by.is_empty()).then(|| (by, f32_or(el, "resourcescalingmultiplier", 1.0))),
            cap: number("amountcap"),
            max_items: number("maxitemcount"),
            upcoming: upcoming.iter().filter_map(|x| x.parse().ok()).collect(),
            name: text(el, "displaynametag"),
        }
    }
}

/// An item and how much of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Ingredient {
    /// Identifier or tag.
    pub item: String,
    /// How much.
    pub amount: Yield,
    /// What a window calls it.
    pub name: String,
}

/// Items turned into others (`ConvertItem`).
#[derive(Debug, Clone, PartialEq)]
pub struct Recipe {
    /// The resource they are taken from.
    pub from: String,
    /// The resource they go to; empty: the same.
    pub to: String,
    /// What is used.
    pub uses: Vec<Ingredient>,
    /// What is made.
    pub makes: Vec<Ingredient>,
    /// How many of an item there must be.
    pub needs: Vec<(String, CompareOp, f32)>,
    /// Works unless the player switches it off.
    pub on: bool,
    /// Tells recipes apart in a save.
    pub hash: u32,
}

impl Recipe {
    fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let ingredients = |name: &'static str| {
            let found = el.children.iter().filter(move |e| e.is(name));
            found.map(|e| Ingredient {
                item: text(e, "item"),
                amount: Yield::read(e, 1.0),
                name: text(e, "displaynametag"),
            })
        };
        let mut needs = Vec::new();
        for e in el.children.iter().filter(|e| e.is("requirement")) {
            let (op, value) = CompareOp::split(str_or(e, "condition"));
            match value.trim().parse() {
                Ok(value) => needs.push((text(e, "item"), op, value)),
                Err(_) => errors.push(format!("recipe: \"{value}\" is no number")),
            }
        }
        let mut out = Self {
            from: text(el, "resource"),
            to: text(el, "outputresource"),
            uses: ingredients("consumeditem").collect(),
            makes: ingredients("produceditem").collect(),
            needs,
            on: bool_or(el, "enabledbydefault", true),
            hash: 0,
        };
        if out.from.is_empty() || out.uses.is_empty() || out.makes.is_empty() {
            errors.push("a recipe needs a resource, ingredients and products".to_owned());
        }
        out.hash = out.make_hash();
        out
    }

    /// Matches original behaviour: the text that is hashed and how the
    /// digest becomes a number, because saves name recipes by it.
    fn make_hash(&self) -> u32 {
        use std::fmt::Write;
        let mut key = format!("{}|{}|", self.from, self.to);
        for (mark, list) in [('c', &self.uses), ('p', &self.makes)] {
            for i in list {
                let _ = write!(key, "{mark}:{}|{}|", i.item, i.amount.flat);
            }
        }
        for (item, op, value) in &self.needs {
            let _ = write!(key, "{item}|{op:?}|{value}");
        }
        let digest = Md5Hash::of(key.as_bytes()).0;
        digest
            .iter()
            .fold(0u32, |h, b| h.rotate_left(5) ^ u32::from(*b))
    }
}

/// What makes resources.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GeneratorDef {
    /// Added in every step.
    pub products: Vec<Product>,
    /// Items turned into others, before the products.
    pub recipes: Vec<Recipe>,
    /// What the outpost must have.
    pub needs: Conditions,
    /// Tiers of technologies it opens.
    pub tiers: Vec<String>,
    /// How many recipes and products a step has; 0 or less: all.
    pub most: f32,
    /// Generators of this group make less for each one before them: the
    /// name and the share each takes.
    pub less_for: Option<(String, f32)>,
    /// Its work was done by the outpost itself while the player was there.
    pub not_after_visit: bool,
}

impl GeneratorDef {
    /// Reads a `ResourceGenerator` element.
    pub fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let children = |name: &'static str| el.children.iter().filter(move |e| e.is(name));
        for e in &el.children {
            if !["producedresource", "convertitem", "requirement"]
                .iter()
                .any(|n| e.is(n))
            {
                errors.push(format!("generator: <{}>?", e.name));
            }
        }
        let (group, less) = (
            text(el, "diminishingreturnid"),
            f32_or(el, "diminishingreturn", 0.0),
        );
        if less > 0.0 && group.is_empty() {
            errors.push("generator: diminishing returns need a group".to_owned());
        }
        Self {
            products: children("producedresource")
                .map(|e| Product::read(e, errors))
                .collect(),
            recipes: children("convertitem")
                .map(|e| Recipe::read(e, errors))
                .collect(),
            needs: Conditions::read_named(el, "requirement", errors),
            tiers: list(el, "unlockresearchtiers"),
            most: f32_or(el, "maximumrecipespertick", -1.0),
            less_for: (!group.is_empty()).then_some((group, less)),
            not_after_visit: bool_or(el, "disablegenerationwhileinoutpost", false),
        }
    }
}

/// Where the definition of a saved generator stands: the item, the name of
/// its component and which of those with this name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Origin {
    /// Item identifier.
    pub item: String,
    /// The component's element.
    pub component: String,
    /// 0 for the first one of the item.
    pub index: i32,
}

impl Origin {
    /// From the saved element.
    pub fn read(el: &Element) -> Self {
        Self {
            item: text(el, "itemprefabidentifier"),
            component: text(el, "itemcomponentname"),
            index: i32_or(el, "itemcomponentindex", -1),
        }
    }

    /// The definition among an item's component elements.
    pub fn find<'a>(&self, components: impl Iterator<Item = &'a Element>) -> Option<&'a Element> {
        let index = usize::try_from(self.index).ok()?;
        let mut same = components.filter(|e| e.is(&self.component));
        same.nth(index)?.child("resourcegenerator")
    }
}
