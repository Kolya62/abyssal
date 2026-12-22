// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Genes on hand-written fixtures: `docs/specs/genetics.md`.

#[allow(dead_code)]
#[path = "bots/scene.rs"]
mod scene;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_sim::sim::genetics::Mixing;
use abyssal_sim::sim::inventory::PutOptions;
use abyssal_sim::sim::live_save::LiveComponent;
use abyssal_sim::{EntityId, Simulation};
use abyssal_xml::Element;
use scene::*;

const LAB: &str = r#"
  <Item ID="10" name="" identifier="lab" rect="200,-60,100,100"/>
  <Item ID="11" name="" identifier="cabinet" rect="700,-100,40,40"/>"#;

fn scene() -> (Simulation, CharacterPrefabs, EntityId) {
    let chars = characters();
    let mut sim = deck(LAB);
    let doctor = human(&mut sim, &chars, "medicaldoctor", 150.0);
    ticks(&mut sim, 5);
    (sim, chars, doctor)
}

/// A gene of this quality in the cabinet.
fn gene(sim: &mut Simulation, kind: &str, quality: f32) -> EntityId {
    let cabinet = item(sim, "cabinet");
    let id = sim.spawn_item_in_container(cabinet, 0, kind).expect("gene");
    sim.set_item_condition(id, quality);
    id
}

/// Runs the station on two items; returns what lies in the output.
fn run(sim: &mut Simulation, user: EntityId, a: EntityId, b: EntityId) -> Vec<EntityId> {
    let lab = item(sim, "lab");
    let inventories = |s: &Simulation| {
        let store = s.inventories().expect("store");
        let own = store.owned_by(lab).to_vec();
        (own[0], own[1])
    };
    let (input, output) = inventories(sim);
    for (slot, i) in [a, b].into_iter().enumerate() {
        assert!(sim.put_item_at(input, slot, i, PutOptions::plain(None)));
    }
    sim.set_deconstructor_active(lab, true, Some(user));
    ticks(sim, 60 * 4);
    let all = |s: &Simulation, i| {
        s.inventories()
            .and_then(|x| x.get(i))
            .map(|i| i.all_items())
    };
    assert_eq!(all(sim, input), Some(Vec::new()), "something is left");
    let out = all(sim, output).unwrap_or_default();
    for &o in &out {
        sim.drop_item(o, None);
    }
    out
}

fn count(sim: &Simulation, kind: &str) -> usize {
    let kind = sim.prefab_index(kind).expect("prefab");
    sim.item_draw_states()
        .iter()
        .filter(|i| i.prefab == kind)
        .count()
}

fn strength(sim: &Simulation, who: EntityId, affliction: &str) -> f32 {
    let i = sim
        .affliction_prefabs()
        .and_then(|r| r.index(affliction))
        .expect("affliction");
    sim.character_health(who)
        .expect("health")
        .afflictions()
        .filter(|(a, _)| a.prefab == i)
        .map(|(a, _)| a.strength)
        .sum()
}

/// Gives the character a splicer in the health interface.
fn splicer(sim: &mut Simulation, who: EntityId) -> EntityId {
    let s = sim
        .spawn_item_at("splicer", [100.0, -100.0], Some(0))
        .expect("splicer");
    assert!(sim.equip_item(who, s));
    s
}

#[test]
fn research_uses_up_the_reagent() {
    let (mut sim, _, doctor) = scene();
    for order in [["slime", "reagent"], ["reagent", "slime"]] {
        let [a, b] = order.map(|k| gene(&mut sim, k, 100.0));
        let out = run(&mut sim, doctor, a, b);
        assert_eq!(out.len(), 1, "{order:?}");
        let g = &sim.genes(out[0])[0];
        assert_eq!(g.species_name, "character.fish");
        let q = condition(&sim, out[0]).expect("condition");
        assert!((20.0..=40.0).contains(&q), "{q}");
        for used in ["slime", "reagent"] {
            assert_eq!(count(&sim, used), 0, "{used}");
        }
    }
}

#[test]
fn like_genes_are_refined_and_unlike_ones_combined() {
    let (mut sim, _, doctor) = scene();
    let (a, b) = (
        gene(&mut sim, "fishgene", 40.0),
        gene(&mut sim, "fishgene", 20.0),
    );
    // Medical 80 for a required 30: degree of success 0.75.
    let (m, risk) = sim.gene_mixing(a, b, Some(doctor)).expect("genes");
    assert_eq!(m, Mixing::Refined);
    assert!(
        (risk - 0.99 * 0.4 * (1.0 - 0.75 * 0.75)).abs() < 0.02,
        "{risk}"
    );
    let out = run(&mut sim, doctor, a, b);
    assert_eq!(out, [a]);
    // 40 + (4 + 16 × 20/80).
    assert_eq!(condition(&sim, a), Some(48.0));
    assert!(condition(&sim, b).is_none(), "the other one is used up");

    let c = gene(&mut sim, "crabgene", 20.0);
    assert_eq!(
        sim.gene_mixing(a, c, Some(doctor)).map(|m| m.0),
        Some(Mixing::Combined)
    );
    let out = run(&mut sim, doctor, a, c);
    assert_eq!(out, [a]);
    assert_eq!(
        (condition(&sim, a), condition(&sim, c)),
        (Some(34.0), Some(34.0))
    );
    let both = sim.genes(a);
    assert_eq!(both.len(), 2);
    assert_eq!(both[1].species_name, "character.crab");
    // Without the talent combining always taints.
    assert!(both[0].tainted && !both[1].tainted);
    assert_eq!(both[0].drawback.as_deref(), Some("itch"));

    // A third gene: refined on either species, the pair stays a pair.
    let d = gene(&mut sim, "crabgene", 34.0);
    let out = run(&mut sim, doctor, d, a);
    assert_eq!(out, [d]);
    let kinds: Vec<_> = sim.genes(d).into_iter().map(|g| g.species_name).collect();
    assert_eq!(kinds, ["character.crab", "character.fish"]);
    // 34 + (4 + 16 × 34/80) / 2 = 39.4.
    for g in [d, a] {
        assert!((condition(&sim, g).expect("gene") - 39.4).abs() < 1e-3);
    }
    assert!(
        condition(&sim, c).is_none(),
        "the inner crab gene is used up"
    );
}

#[test]
fn two_pairs_do_not_mix() {
    let (mut sim, _, doctor) = scene();
    let pair = |sim: &mut Simulation| {
        let a = gene(sim, "fishgene", 40.0);
        let b = gene(sim, "crabgene", 40.0);
        run(sim, doctor, a, b)[0]
    };
    let (p, q) = (pair(&mut sim), pair(&mut sim));
    assert_eq!(
        sim.gene_mixing(p, q, Some(doctor)).map(|m| m.0),
        Some(Mixing::Nothing)
    );
    let mut out = run(&mut sim, doctor, p, q);
    out.sort();
    let mut both = vec![p, q];
    both.sort();
    assert_eq!(out, both);
    assert_eq!(condition(&sim, p), Some(40.0));
}

#[test]
fn a_perfect_gene_cleans() {
    let (mut sim, _, doctor) = scene();
    let (a, b) = (
        gene(&mut sim, "fishgene", 60.0),
        gene(&mut sim, "fishgene", 100.0),
    );
    assert!(sim.set_gene_tainted(a, true));
    run(&mut sim, doctor, a, b);
    assert_eq!(condition(&sim, a), Some(100.0));
    assert!(!sim.genes(a)[0].tainted);
}

#[test]
fn a_spliced_gene_works_until_it_is_torn_out() {
    let (mut sim, _, doctor) = scene();
    let s = splicer(&mut sim, doctor);
    let fish = gene(&mut sim, "fishgene", 50.0);
    let crab = gene(&mut sim, "crabgene", 40.0);
    sim.set_gene_tainted(crab, true);
    for g in [fish, crab] {
        assert!(sim.put_in_container(s, 0, g, None));
    }
    ticks(&mut sim, 70);
    assert_eq!(strength(&sim, doctor, "gills"), 50.0);
    // 40 % of its largest strength of 50, and the drawback.
    assert_eq!(strength(&sim, doctor, "scales"), 20.0);
    assert_eq!(strength(&sim, doctor, "itch"), 40.0);
    assert_eq!(strength(&sim, doctor, "organdamage"), 0.0);
    // Off with the splicer: everything goes, and it hurts once.
    assert!(sim.unequip_item(doctor, s));
    ticks(&mut sim, 3);
    for a in ["gills", "scales", "itch"] {
        assert_eq!(strength(&sim, doctor, a), 0.0, "{a}");
    }
    assert!((strength(&sim, doctor, "organdamage") - 10.0).abs() < 0.1);
    // Two like genes add up; one taken out leaves the other.
    assert!(sim.equip_item(doctor, s));
    sim.drop_item(crab, None);
    let second = gene(&mut sim, "fishgene", 30.0);
    assert!(sim.put_in_container(s, 0, second, None));
    ticks(&mut sim, 70);
    assert_eq!(strength(&sim, doctor, "gills"), 80.0);
    sim.drop_item(second, None);
    ticks(&mut sim, 3);
    assert_eq!(strength(&sim, doctor, "gills"), 50.0);
}

#[test]
fn death_taints_and_saves_keep_the_drawback() {
    let (mut sim, _, doctor) = scene();
    let s = splicer(&mut sim, doctor);
    let fish = gene(&mut sim, "fishgene", 50.0);
    assert!(sim.put_in_container(s, 0, fish, None));
    ticks(&mut sim, 70);
    assert!(!sim.genes(fish)[0].tainted);
    wound(&mut sim, doctor, "internaldamage", 5000.0);
    ticks(&mut sim, 5);
    assert!(sim.genes(fish)[0].tainted);
    let mut state: Vec<LiveComponent> = sim.live_components(fish);
    state.retain(|c| c.name.eq_ignore_ascii_case("geneticmaterial"));
    let saved = Element {
        name: "Item".into(),
        children: vec![Element {
            name: state[0].name.clone(),
            attributes: state[0]
                .attributes
                .iter()
                .map(|a| (a.name.clone(), a.value.clone()))
                .collect(),
            ..Element::default()
        }],
        ..Element::default()
    };
    let other = gene(&mut sim, "fishgene", 50.0);
    sim.load_growth(other, &saved);
    let g = &sim.genes(other)[0];
    assert!(g.tainted);
    assert_eq!(g.drawback.as_deref(), Some("itch"));
}

#[test]
fn genes_are_not_put_together_by_hand() {
    let (mut sim, _, _) = scene();
    let (a, b) = (
        gene(&mut sim, "fishgene", 50.0),
        gene(&mut sim, "crabgene", 50.0),
    );
    assert!(!sim.combine_items(a, b, None));
    assert_eq!(sim.genes(a).len(), 1);
}
