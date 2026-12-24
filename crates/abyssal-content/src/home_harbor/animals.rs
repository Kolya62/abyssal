// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Farm animals: what a trough's room makes of the beasts in it, what they
//! eat, how they grow and multiply.
//! Rules: `docs/specs/home-harbor/09-animals.md` §1.

use abyssal_xml::Element;

use super::economy::{Condition, Conditions, Operand, Subject};
use super::generators::{GeneratorDef, Product, Yield};
use super::text;
use crate::prefabs::attrs::{f32_or, i32_or};
use crate::status_effects::conditional::{CompareOp, LogicOp};

/// How a kind multiplies.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Births {
    /// Chance in a world step.
    pub chance: f32,
    /// World steps from one to the next.
    pub after: i32,
    /// So many of them for each young one.
    pub group: usize,
}

/// One kind of beast.
#[derive(Debug, Clone, PartialEq)]
pub struct Beast {
    /// Species or group of species.
    pub species: String,
    /// The resource it eats and how much in a world step.
    pub eats: Option<(String, f32)>,
    /// What it grows into, after so many world steps.
    pub grows: Option<(String, i32)>,
    /// Its young.
    pub births: Births,
    /// What one of them makes in a world step.
    pub products: Vec<Product>,
}

/// The trough of a pen (`CreatureResourceGeneratorComponent`).
#[derive(Debug, Clone, PartialEq)]
pub struct Animals {
    /// Part of the starving ones that dies in a world step.
    pub kills: f32,
    /// Part of them that gets angry.
    pub angers: f32,
    /// Seconds between two meals.
    pub feed_every: f32,
    /// Chance in a second that one attacks a fence for no reason.
    pub fence_chance: f32,
    /// The kinds, the first that fits counts.
    pub beasts: Vec<Beast>,
}

impl Beast {
    fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let named = |name: &str| Some(text(el, name)).filter(|t| !t.is_empty());
        let made = el.children_named("producedresource");
        let out = Self {
            species: text(el, "speciesname"),
            eats: named("requiredresource").map(|r| (r, f32_or(el, "requiredamount", 1.0))),
            grows: named("growsintospeciesname")
                .map(|s| (s, i32_or(el, "growsafterworldsteps", 1))),
            births: Births {
                chance: f32_or(el, "reproductionchance", 0.0),
                after: i32_or(el, "minworldstepstoreproduce", 1),
                group: usize::try_from(i32_or(el, "mincreaturestoreproduce", 1)).unwrap_or(0),
            },
            products: made.map(|e| Product::read(e, errors)).collect(),
        };
        if out.species.is_empty() {
            errors.push("a farm animal without a species".to_owned());
        }
        out
    }

    /// It is of this species or group.
    pub fn is(&self, species: &str, group: &str) -> bool {
        let same = |x: &str| !x.is_empty() && self.species.eq_ignore_ascii_case(x);
        same(species) || same(group)
    }
}

impl Animals {
    /// Reads the component.
    pub fn read(el: &Element, errors: &mut Vec<String>) -> Self {
        let kinds = el.children_named("creaturegenerator");
        Self {
            kills: f32_or(el, "killpercentagewhenstarvingperworldstep", 0.25),
            angers: f32_or(el, "angerpercentagewhenstarvingperworldstep", 0.25),
            feed_every: f32_or(el, "feeddelay", 60.0),
            fence_chance: f32_or(el, "chancetorandomlyattackfencepersecond", 0.0),
            beasts: kinds.map(|e| Beast::read(e, errors)).collect(),
        }
    }

    /// The kind of a beast.
    pub fn kind(&self, species: &str, group: &str) -> Option<&Beast> {
        self.beasts.iter().find(|b| b.is(species, group))
    }

    /// What these beasts need of each resource.
    pub fn eaten<'a>(&self, herd: impl Iterator<Item = &'a Beast>) -> Vec<(String, f32)> {
        let mut out: Vec<(String, f32)> = Vec::new();
        for (resource, amount) in herd.filter_map(|b| b.eats.as_ref()) {
            match out
                .iter_mut()
                .find(|(r, _)| r.eq_ignore_ascii_case(resource))
            {
                Some(known) => known.1 += amount,
                None => out.push((resource.clone(), *amount)),
            }
        }
        out
    }

    /// What the pen makes with these beasts in it: `own` is what its
    /// `ResourceGenerator` says besides.
    pub fn generator(&self, own: &GeneratorDef, herd: &[&Beast]) -> GeneratorDef {
        let mut products: Vec<Product> = Vec::new();
        for p in herd.iter().flat_map(|b| &b.products) {
            let same = |x: &&mut Product| x.resource.eq_ignore_ascii_case(&p.resource);
            let Some(known) = products.iter_mut().find(same) else {
                products.push(p.clone());
                continue;
            };
            known.amount.flat += p.amount.flat;
            for (item, weight) in &p.items {
                match { known.items.iter_mut() }.find(|(i, _)| i.eq_ignore_ascii_case(item)) {
                    Some(i) => i.1 += weight,
                    None => known.items.push((item.clone(), *weight)),
                }
            }
        }
        let mut needs = Vec::new();
        for (resource, amount) in self.eaten(herd.iter().copied()) {
            products.push(Product {
                resource: resource.clone(),
                amount: Yield {
                    flat: -amount,
                    by_skill: None,
                },
                items: Vec::new(),
                biomes: Vec::new(),
                scaled_by: None,
                cap: None,
                max_items: None,
                upcoming: Vec::new(),
                name: String::new(),
            });
            // Matches original behaviour: there must be more than they eat.
            needs.push(Condition {
                subject: Subject::Amount {
                    resource,
                    with: Operand::Number(amount),
                },
                op: CompareOp::GreaterThan,
                of_destination: false,
                with_destination: false,
            });
        }
        GeneratorDef {
            products,
            needs: Conditions {
                op: LogicOp::And,
                list: needs,
            },
            ..own.clone()
        }
    }
}

/// The part that something with this chance in every step reaches in so
/// many steps.
pub fn compound(chance: f32, steps: i32) -> f32 {
    1.0 - (1.0 - chance).powi(steps.max(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TROUGH: &str = r#"<CreatureResourceGeneratorComponent FeedDelay="120"
          KillPercentageWhenStarvingPerWorldStep="0.1">
        <CreatureGenerator speciesname="chick" growsintospeciesname="hen" growsafterworldsteps="3"
          requiredresource="grain" requiredamount="1"/>
        <CreatureGenerator speciesname="hen" requiredresource="grain" requiredamount="2"
          reproductionchance="0.5" minworldstepstoreproduce="4" mincreaturestoreproduce="2">
          <ProducedResource identifier="food" amount="1.5"><Egg item="egg" weight="2"/></ProducedResource>
        </CreatureGenerator>
        <CreatureGenerator speciesname="goat">
          <ProducedResource identifier="food" amount="3"><Milk item="milk"/><Egg item="egg"/></ProducedResource>
        </CreatureGenerator>
      </CreatureResourceGeneratorComponent>"#;

    #[test]
    fn a_pen_makes_what_its_beasts_make() {
        let el = abyssal_xml::Document::parse(TROUGH).expect("xml").root;
        let mut errors = Vec::new();
        let a = Animals::read(&el, &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((a.feed_every, a.kills, a.angers), (120.0, 0.1, 0.25));
        // By species or by group.
        let hen = a.kind("Hen", "").expect("a hen");
        let goat = a.kind("mountaingoat", "Goat").expect("a goat");
        assert!(a.kind("cow", "").is_none());
        assert_eq!((hen.births.after, hen.births.group), (4, 2));
        let chick = a.kind("chick", "birds").expect("a chick");
        assert_eq!(chick.grows, Some(("hen".to_owned(), 3)));
        let g = a.generator(&GeneratorDef::default(), &[hen, hen, goat, chick]);
        let of = |r: &str| g.products.iter().find(|p| p.resource == r).expect("it");
        assert_eq!(of("food").amount.flat, 6.0);
        let weights = [("egg".to_owned(), 5.0), ("milk".to_owned(), 1.0)];
        assert_eq!(of("food").items, weights);
        assert_eq!(of("grain").amount.flat, -5.0);
        assert_eq!(g.needs.list.len(), 1);
        // Nobody there: nothing is made or needed.
        let empty = a.generator(&GeneratorDef::default(), &[]);
        assert!(empty.products.is_empty() && empty.needs.list.is_empty());
    }

    #[test]
    fn chances_add_up_over_steps() {
        assert_eq!(compound(0.5, 0), 0.0);
        assert_eq!(compound(0.5, 2), 0.75);
        assert_eq!(compound(1.0, 3), 1.0);
    }
}
