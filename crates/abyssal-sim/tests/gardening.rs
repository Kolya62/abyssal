// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Plants, planters and the bots that tend them, on hand-written fixtures:
//! `docs/specs/growables.md`, `docs/specs/ai-objectives.md` §17.8.

#[allow(dead_code)]
#[path = "bots/scene.rs"]
mod scene;

use abyssal_sim::sim::effects::{Target, Value};
use abyssal_sim::sim::gardening::{Planter, SeedChoice, Work};
use abyssal_sim::sim::live_save::LiveComponent;
use abyssal_sim::{EntityId, Simulation};
use abyssal_xml::Element;
use scene::*;

/// A planter on the floor, a cabinet beside it.
const GARDEN: &str = r#"
  <Item ID="10" name="" identifier="pot" rect="200,-160,50,40"><Holdable attached="true"/></Item>
  <Item ID="14" name="" identifier="cabinet" rect="700,-100,40,40"/>"#;

fn seeds_in(sim: &Simulation, pot: EntityId) -> Option<EntityId> {
    sim.planted_in(pot).first().copied().flatten()
}

/// Puts a seed into the planter as a save would.
fn sown(sim: &mut Simulation, kind: &str) -> (EntityId, EntityId) {
    let pot = item(sim, "pot");
    let seed = sim.spawn_item_in_container(pot, 0, kind).expect("seed");
    sim.tick();
    assert_eq!(seeds_in(sim, pot), Some(seed));
    (pot, seed)
}

fn feed(sim: &mut Simulation, pot: EntityId, level: f32) {
    assert!(sim.edit_planter(pot, |p| {
        p.set_water(level);
        p.set_fertilizer(level);
    }));
}

fn count(sim: &Simulation, kind: &str) -> usize {
    let kind = sim.prefab_index(kind).expect("prefab");
    sim.item_draw_states()
        .iter()
        .filter(|i| i.prefab == kind)
        .count()
}

#[test]
fn a_seed_grows_and_bears_fruit() {
    let mut sim = deck(GARDEN);
    let (pot, seed) = sown(&mut sim, "beanseed");
    feed(&mut sim, pot, 60.0);
    let grown = until(&mut sim, 60 * 200, |s| {
        s.plant(seed).is_some_and(|p| p.grown)
    });
    let plant = sim.plant(seed).expect("plant").clone();
    assert!(grown, "{} vines", plant.vines.len());
    assert_eq!(plant.vines.len(), 8);
    assert_eq!(plant.max_health(), 180.0);
    assert!(plant.vitality() > 0.99);
    // Nothing grows into the pot (50 × 40 px, its place is 32 px up).
    assert!(plant.vines.iter().all(|v| v.position[1] >= 0.0));
    assert_eq!(
        plant.vines.iter().filter(|v| v.leaf.variant == 0).count(),
        7
    );
    let before = count(&sim, "bean");
    ticks(&mut sim, 60 * 20);
    assert!(count(&sim, "bean") > before, "no fruit");
    // What a grown plant drinks: 0.001 × 8 vines a second.
    let water = sim.planter(pot).expect("pot").water();
    ticks(&mut sim, 60 * 10);
    let used = water - sim.planter(pot).expect("pot").water();
    assert!((used - 0.08).abs() < 0.01, "{used}");
}

#[test]
fn a_neglected_plant_dies_and_can_be_pulled_out() {
    let chars = characters();
    let mut sim = deck(GARDEN);
    let (pot, seed) = sown(&mut sim, "beanseed");
    let gardener = human(&mut sim, &chars, "mechanic", 150.0);
    assert!(until(&mut sim, 60 * 60, |s| {
        s.plant(seed).is_some_and(|p| p.decayed)
    }));
    let died = sim.ticks();
    // 10 health a second of 100.
    assert!((60 * 9..60 * 12).contains(&died), "{died}");
    feed(&mut sim, pot, 60.0);
    ticks(&mut sim, 120);
    assert_eq!(sim.planter(pot).expect("pot").water(), 60.0, "it drinks");
    assert!(sim.start_planter_work(gardener, pot, Work::PlantOrUproot));
    assert_eq!(sim.planter_work_text(pot), Some("progressbar.uprooting"));
    ticks(&mut sim, 70);
    assert_eq!(seeds_in(&sim, pot), None);
    assert!(sim.plant(seed).is_none(), "the seed is still there");
    // Emptying.
    assert!(sim.start_planter_work(gardener, pot, Work::Empty));
    ticks(&mut sim, 70);
    assert!(!sim.planter(pot).expect("pot").has_contents());
}

#[test]
fn planting_from_the_hand_and_by_dragging() {
    let chars = characters();
    let mut sim = deck(GARDEN);
    let gardener = human(&mut sim, &chars, "mechanic", 150.0);
    let pot = item(&sim, "pot");
    let give = |sim: &mut Simulation, kind: &str| {
        let i = sim
            .spawn_item_at(kind, [150.0, -100.0], Some(0))
            .expect("item");
        assert!(sim.put_in_character(gardener, i, None, None));
        i
    };
    let tree = give(&mut sim, "treeseed");
    let bean = give(&mut sim, "beanseed");
    ticks(&mut sim, 5);
    assert_eq!(sim.seed_choice(pot, tree), SeedChoice::TooBig);
    assert_eq!(
        sim.plant_seed(gardener, pot, tree),
        Err("ItemMsgPlanterTooSmall")
    );
    assert_eq!(sim.seed_choice(pot, bean), SeedChoice::Fits(bean));
    assert_eq!(sim.plant_seed(gardener, pot, bean), Ok(true));
    assert_eq!(sim.planter_work_text(pot), Some("progressbar.planting"));
    // One at a time.
    assert_eq!(sim.plant_seed(gardener, pot, bean), Ok(false));
    ticks(&mut sim, 70);
    assert_eq!(seeds_in(&sim, pot), Some(bean));
    // The pot is full now and cannot be taken away.
    let second = give(&mut sim, "beanseed");
    assert_eq!(sim.seed_choice(pot, second), SeedChoice::Nothing);
    assert!(!sim.pick_item(gardener, pot) || seeds_in(&sim, pot).is_some());
}

#[test]
fn properties_and_salt() {
    let mut sim = deck(GARDEN);
    let (pot, seed) = sown(&mut sim, "beanseed");
    let e = entity(&sim, pot);
    let read = |sim: &Simulation, name: &str| {
        (0..6).find_map(|k| sim.effect_property(Target::Component(e, k), name))
    };
    assert_eq!(read(&sim, "haslivingplant"), Some(Value::Bool(true)));
    assert_eq!(read(&sim, "waterabovetarget"), Some(Value::Bool(false)));
    feed(&mut sim, pot, 60.0);
    assert_eq!(read(&sim, "waterabovetarget"), Some(Value::Bool(true)));
    sim.edit_plant(seed, |p| p.set_health(0.0));
    ticks(&mut sim, 5);
    assert_eq!(read(&sim, "haslivingplant"), Some(Value::Bool(false)));
    // Seawater comes in with the water, and a trace of salt is none.
    assert!(sim.edit_water([0.0, 0.0], 1.0e9));
    ticks(&mut sim, 60);
    let p: &Planter = sim.planter(pot).expect("pot");
    assert!(p.water() > 90.0 && p.salinity() > 0.02, "{p:?}");
    sim.edit_planter(pot, |p| {
        p.set_salinity(0.06);
        p.set_salinity(0.04);
        assert_eq!(p.salinity(), 0.0);
    });
}

/// The live state of the seed as an element of a save.
fn element(components: &[LiveComponent]) -> Element {
    let of = |c: &LiveComponent| Element {
        name: c.name.clone(),
        attributes: c
            .attributes
            .iter()
            .map(|a| (a.name.clone(), a.value.clone()))
            .collect(),
        children: c.children.iter().flat_map(|c| c.elements.clone()).collect(),
        ..Element::default()
    };
    Element {
        name: "Item".into(),
        children: components.iter().map(of).collect(),
        ..Element::default()
    }
}

#[test]
fn a_half_grown_plant_survives_a_save() {
    let mut sim = deck(GARDEN);
    let (pot, seed) = sown(&mut sim, "beanseed");
    feed(&mut sim, pot, 60.0);
    assert!(until(&mut sim, 60 * 200, |s| {
        s.plant(seed).is_some_and(|p| p.vines.len() >= 4)
    }));
    sim.edit_plant(seed, |p| p.set_health(33.0));
    let saved = element(&sim.live_components(seed));
    let pot_saved = element(&sim.live_components(pot));
    let was = sim.plant(seed).expect("plant").clone();
    let mut next = deck(GARDEN);
    let (pot, seed) = sown(&mut next, "beanseed");
    next.load_growth(seed, &saved);
    next.load_growth(pot, &pot_saved);
    let now = next.plant(seed).expect("plant");
    assert_eq!(now.vines.len(), was.vines.len());
    for (a, b) in now.vines.iter().zip(&was.vines) {
        assert_eq!(
            (a.position, a.tile, a.sides, a.blocked, a.failed),
            (b.position, b.tile, b.sides, b.blocked, b.failed)
        );
        assert_eq!((a.flower, a.leaf, a.step), (b.flower, b.leaf, b.step));
    }
    assert_eq!((now.health(), &now.flower_tiles), (33.0, &was.flower_tiles));
    assert!(next.planter(pot).expect("pot").water() > 50.0);
    // It goes on growing.
    assert!(until(&mut next, 60 * 200, |s| {
        s.plant(seed).is_some_and(|p| p.grown)
    }));
}

/// The bot fetches the can and the sack, supplies the plant, and pulls out
/// a dead one.
#[test]
fn a_bot_tends_the_garden() {
    let chars = characters();
    let mut sim = deck(GARDEN);
    let (pot, seed) = sown(&mut sim, "beanseed");
    sim.edit_plant(seed, |p| {
        p.props.dryness_damage = 0.01;
        p.props.underfertilized_damage = 0.01;
    });
    let gardener = bot(&mut sim, &chars, "mechanic", -300.0);
    let cabinet = item(&sim, "cabinet");
    for tool in ["can", "sack"] {
        assert!(sim.spawn_item_in_container(cabinet, 0, tool).is_some());
    }
    ticks(&mut sim, 5);
    order(&mut sim, gardener, "gardening", "", None);
    let mut said = Vec::new();
    let ok = until(&mut sim, 60 * 180, |s| {
        said.extend(lines(s));
        let l = s.planter(pot).expect("pot").levels();
        // Half way from 0.1 to 0.9: nothing is urgent any more.
        l[0] > 0.5 && l[1] > 0.5
    });
    let state = format!(
        "{:?} {}\n{said:?}",
        sim.planter(pot).expect("pot").levels(),
        sim.ai_debug(gardener)
    );
    assert!(ok, "{state}");
    for line in [
        "dialoggardening.findwateringcan",
        "dialoggardening.waterplant",
        "dialoggardening.findfertilizer",
        "dialoggardening.fertilizeplant",
    ] {
        assert!(said.iter().any(|l| l == line), "{line} in {state}");
    }
    sim.edit_plant(seed, |p| p.set_health(0.0));
    let gone = until(&mut sim, 60 * 120, |s| {
        said.extend(lines(s));
        seeds_in(s, pot).is_none() && s.plant(seed).is_none()
    });
    assert!(gone, "{}\n{said:?}", sim.ai_debug(gardener));
}

/// `ai-human.md` §6.7: a visitor pulls out a plant of the outpost. Whoever
/// sees it and has nothing to do turns round, stays and complains.
#[test]
fn somebody_idle_watches_who_pulls_out_a_plant() {
    use abyssal_content::jobs::Team;
    use abyssal_sim::sim::info::{Info, SubAccess};
    let chars = characters();
    let mut sim = deck(GARDEN);
    let (pot, _) = sown(&mut sim, "beanseed");
    let world = sim.world_mut();
    world.resource_mut::<SubAccess>().0[0].team = Team::FriendlyNpc;
    let visitor = human(&mut sim, &chars, "mechanic", 200.0);
    let host = bot(&mut sim, &chars, "mechanic", 500.0);
    let e = entity(&sim, host);
    let mut info = sim.world_mut().get_mut::<Info>(e).expect("info");
    info.0.team = Team::FriendlyNpc;
    sim.set_controlled(Some(visitor));
    ticks(&mut sim, 30);
    assert!(sim.set_character_facing(host, 1.0));
    ticks(&mut sim, 5);
    lines(&mut sim);
    assert!(sim.start_planter_work(visitor, pot, Work::PlantOrUproot));
    assert!(until(&mut sim, 90, |s| seeds_in(s, pot).is_none()));
    let at = sim.character_brief(host).expect("host").position[0];
    let dir = |sim: &Simulation| {
        let all = sim.snapshot().characters;
        let c = all.iter().find(|c| c.id == host).expect("host");
        c.limbs[0].dir
    };
    // Five seconds at least, to the left, where the visitor is.
    ticks(&mut sim, 30);
    for _ in 0..250 {
        sim.tick();
        assert_eq!(dir(&sim), -1.0);
    }
    let now = sim.character_brief(host).expect("host").position[0];
    assert!((now - at).abs() < 20.0, "{at} -> {now}");
    assert!(lines(&mut sim).contains(&"dialogplantuprooted".to_owned()));
}
