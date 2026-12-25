// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the disembark perks of a lobby round do.
//!
//! Rules: `docs/specs/net-pvp.md` §5. Modules are in the submarine's document before it is loaded:
//! every side does that alike. Everything else only the server does, once the crews are there.

use std::sync::Arc;

use abyssal_content::perks::{Perk, PerkEffect, PerkItems};
use abyssal_content::prefabs::MapPrefabs;
use abyssal_core::random::random_index;
use abyssal_sim::sim::Unsynced;
use abyssal_sim::sim::supplies::SuitableSpawn;
use abyssal_sim::upgrades::{category_accepts, item_admits};
use abyssal_sim::{EntityId, Simulation};
use abyssal_xml::Element;

/// The points perks cost.
#[must_use]
pub fn cost(perks: &[Arc<Perk>]) -> i32 {
    perks.iter().map(|p| p.cost).sum()
}

/// Puts the modules of the perks onto everything of the submarine they go on.
pub(super) fn install_modules(root: &mut Element, perks: &[Arc<Perk>], prefabs: &MapPrefabs) {
    for effect in perks.iter().flat_map(|p| &p.effects) {
        let PerkEffect::Upgrade {
            module,
            category,
            level,
        } = effect
        else {
            continue;
        };
        let upgrades = &prefabs.upgrades;
        let Some(m) = upgrades.module(module) else {
            tracing::error!("a perk wants the module \"{module}\", which does not exist");
            continue;
        };
        let wall = upgrades.is_wall_module(m);
        let known =
            { upgrades.categories.iter() }.find(|c| c.identifier.eq_ignore_ascii_case(category));
        if known.is_none() && !wall {
            tracing::error!("a perk wants the category \"{category}\", which does not exist");
            continue;
        }
        let takes = |el: &Element| {
            let id = el.attr("identifier").unwrap_or("").trim();
            if wall {
                el.is("structure") && {
                    prefabs
                        .structure(id)
                        .and_then(|i| prefabs.structures.get(i))
                }
                .is_some_and(|p| p.body)
            } else {
                el.is("item") && { prefabs.item(id).and_then(|i| prefabs.items.get(i)) }
                    .is_some_and(|p| {
                        known.is_some_and(|c| category_accepts(c, p))
                            && item_admits(upgrades, m, p, None, None)
                    })
            }
        };
        add_module(root, &m.identifier, *level, &takes);
    }
}

fn add_module(el: &mut Element, module: &str, level: i32, takes: &dyn Fn(&Element) -> bool) {
    for child in &mut el.children {
        if child.is("linkedsubmarine") {
            add_module(child, module, level, takes);
            continue;
        }
        if !takes(child) {
            continue;
        }
        let there = child.children.iter_mut().find(|c| {
            c.is("upgrade")
                && c.attr("identifier")
                    .is_some_and(|i| i.trim().eq_ignore_ascii_case(module))
        });
        let mut now = level;
        if let Some(old) = there {
            // A level more is a level more, also of what somebody has built in.
            let had = old.attr("level").and_then(|l| l.trim().parse::<i32>().ok());
            now = now.saturating_add(had.unwrap_or(1));
            old.attributes
                .retain(|(n, _)| !n.eq_ignore_ascii_case("level"));
            old.attributes.push(("level".to_owned(), now.to_string()));
            continue;
        }
        child.children.push(Element {
            name: "Upgrade".to_owned(),
            attributes: vec![
                ("identifier".to_owned(), module.to_owned()),
                ("level".to_owned(), now.to_string()),
            ],
            line: child.line,
            ..Element::default()
        });
    }
}

/// A crew that has perks.
#[derive(Debug, Clone, Copy)]
pub struct Favoured<'a> {
    /// Its people.
    pub crew: &'a [EntityId],
    /// Where they begin: their submarine, or the outpost.
    pub place: usize,
    /// Its perks.
    pub perks: &'a [Arc<Perk>],
}

/// Gives a crew what its perks bring, on the server.
pub fn grant(sim: &mut Simulation, prefabs: &MapPrefabs, to: Favoured<'_>) {
    for perk in to.perks {
        for effect in &perk.effects {
            match effect {
                PerkEffect::TalentPoints(n) => {
                    for &c in to.crew {
                        sim.add_talent_points(c, *n);
                    }
                }
                PerkEffect::Items(items) => bring(sim, prefabs, to, items),
                // Is there already ([`super::exchange`]).
                PerkEffect::Swap { .. } | PerkEffect::Upgrade { .. } => {}
            }
        }
    }
}

fn bring(sim: &mut Simulation, prefabs: &MapPrefabs, to: Favoured<'_>, items: &PerkItems) {
    let amount = items.amount(to.crew.len());
    let given = |t: &String| Some(t.clone()).filter(|t| !t.is_empty());
    let mut left: Vec<(String, i32)> = Vec::new();
    let mut place = |sim: &mut Simulation, identifier: &str, amount: i32| {
        let (_, rest) = sim.spawn_in_suitable_containers(&SuitableSpawn {
            identifier: identifier.to_owned(),
            amount,
            sub: to.place,
            priority_tag: given(&items.priority_container),
            fallback_tag: None,
            spawn_in_crates: true,
        });
        if rest > 0 {
            left.push((identifier.to_owned(), rest));
        }
    };
    if !items.identifier.is_empty() {
        place(sim, &items.identifier, amount);
    } else {
        let tagged: Vec<&str> = { prefabs.items.iter() }
            .filter(|p| p.tags.iter().any(|t| t.eq_ignore_ascii_case(&items.tag)))
            .map(|p| p.identifier.as_str())
            .collect();
        if tagged.is_empty() {
            tracing::error!("a perk brings items with the tag \"{}\": none", items.tag);
        }
        for _ in 0..amount {
            let pick = {
                let mut unsynced = sim.world_mut().resource_mut::<Unsynced>();
                random_index(&mut unsynced.0, tagged.len())
            };
            if let Some(i) = pick {
                place(sim, tagged[i], 1);
            }
        }
    }
    if !left.is_empty() {
        sim.deliver_cargo(to.place, &left);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_goes_onto_what_takes_it() {
        let el = |name: &str, children: Vec<Element>| Element {
            name: name.to_owned(),
            children,
            ..Element::default()
        };
        let mut had = el("Upgrade", Vec::new());
        had.attributes = vec![
            ("identifier".to_owned(), "Hull".to_owned()),
            ("level".to_owned(), "1".to_owned()),
        ];
        let linked = el("LinkedSubmarine", vec![el("Wall", Vec::new())]);
        let mut root = el(
            "Submarine",
            vec![
                el("Wall", Vec::new()),
                el("Wall", vec![had]),
                el("Item", Vec::new()),
                linked,
            ],
        );
        add_module(&mut root, "hull", 2, &|e| e.is("wall"));
        let level = |e: &Element| {
            e.child("upgrade")
                .and_then(|u| u.attr("level"))
                .map(str::to_owned)
        };
        assert_eq!(level(&root.children[0]).as_deref(), Some("2"));
        assert_eq!(level(&root.children[1]).as_deref(), Some("3"));
        assert_eq!(level(&root.children[2]), None);
        assert_eq!(level(&root.children[3].children[0]).as_deref(), Some("2"));
    }
}
