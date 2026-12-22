// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Light components and the holdable active rule on vanilla items
//! (`docs/specs/light-component.md` §16 install tests, §15.1;
//! `holdable.md` §4.1): a flashlight with a battery lights only while held
//! or worn on the head, drains its battery only then, and goes dark on the
//! floor and in the hotbar; the cargo scooter (`misc-item-components.md`
//! §5, `item-containers.md`) and the alien artifacts in and out of the
//! artifact transport case (`status-effects.md` conditionals,
//! `item-containers.md` `excludebroken`, `power.md` §4.2 stored voltage).
//! Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-sim --test lights_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::inventory::slot;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::effects::HookKind;
use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
use abyssal_sim::sim::inventory::Inventories;
use abyssal_sim::sim::inventory::PutOptions;
use abyssal_sim::sim::lights::LightView;
use abyssal_sim::sim::{EntityIndex, EntityOrder, GameId, ItemCondition, ItemRef};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

fn content(install: &GameInstall) -> (MapPrefabs, CharacterPrefabs) {
    let discovery = abyssal_content::discover(install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| {
            matches!(
                p.origin,
                abyssal_content::PackageOrigin::Vanilla | abyssal_content::PackageOrigin::Dlc
            )
        })
        .cloned()
        .collect();
    shipped.sort_by_key(|p| !p.is_core);
    let resolver = CaseInsensitiveResolver::new();
    let reports = abyssal_content::load_package_files(
        &shipped,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let prefabs = abyssal_content::prefabs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let characters = abyssal_content::characters::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    (prefabs, characters)
}

/// A room with a floor whose top is at y = −200.
fn room(prefabs: &MapPrefabs) -> Simulation {
    let wall = prefabs
        .structures
        .iter()
        .find(|s| s.body && s.identifier.contains("wall"))
        .map(|s| s.identifier.clone())
        .expect("a wall prefab");
    let xml = format!(
        r#"<Submarine name="Room" gameversion="1.15.40.0">
          <Hull ID="1" rect="-1000,200,2000,400"/>
          <Structure ID="90" name="" identifier="{wall}" rect="-1016,-200,2032,32"/>
        </Submarine>"#
    );
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, prefabs, SimOptions::default())
}

fn first_of(sim: &Simulation, identifier: &str) -> EntityId {
    let prefab = sim.prefab_index(identifier).expect("prefab");
    let world = sim.world();
    world
        .resource::<EntityOrder>()
        .items
        .iter()
        .find(|&&e| world.get::<ItemRef>(e).is_some_and(|r| r.prefab == prefab))
        .and_then(|&e| world.get::<GameId>(e))
        .map(|g| g.0)
        .expect("item")
}

fn condition(sim: &Simulation, id: EntityId) -> f32 {
    let world = sim.world();
    let e = world.resource::<EntityIndex>().get(id).expect("item");
    world.get::<ItemCondition>(e).expect("condition").value
}

fn lights_of(sim: &Simulation, id: EntityId) -> Vec<LightView> {
    sim.item_lights()
        .into_iter()
        .filter(|l| l.item == id)
        .collect()
}

fn run(sim: &mut Simulation, ticks: usize) {
    for _ in 0..ticks {
        sim.tick();
    }
}

/// A human with an inventory, standing in the room.
fn human(sim: &mut Simulation, characters: &CharacterPrefabs) -> EntityId {
    let ch = sim
        .spawn_character(characters, "Human", [0.0, -100.0])
        .expect("human");
    assert!(sim.create_character_inventory(characters, ch, ""));
    assert!(sim.set_character_input(ch, Some(MovementInput::default())));
    ch
}

/// The slot types the item occupies in its parent inventory.
fn slot_types(sim: &Simulation, item: EntityId) -> u32 {
    let store = sim.world().resource::<Inventories>();
    let Some(inv) = store.parent(item).and_then(|i| store.get(i)) else {
        return 0;
    };
    (0..inv.slots.len())
        .filter(|&k| inv.slots[k].contains(&item))
        .fold(0, |acc, k| acc | inv.slot_type(k).unwrap_or(0))
}

/// §15.1 steps 1–6 on the vanilla flashlight with a full battery.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn flashlight_lights_only_while_held_or_worn() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters) = content(&install);
    let mut sim = room(&prefabs);
    let ch = human(&mut sim, &characters);
    let light = sim
        .spawn_item_in_inventory(ch, "flashlight")
        .expect("flashlight");
    let battery = sim
        .spawn_item_in_container(light, 0, "batterycell")
        .expect("battery");
    // In the hotbar: holdable inactive → both lights off, no drain.
    run(&mut sim, 60);
    let l = lights_of(&sim, light);
    assert_eq!(l.len(), 2, "two light components");
    assert!(l.iter().all(|l| !l.enabled), "dark in the hotbar: {l:?}");
    assert_eq!(condition(&sim, battery), 100.0, "no drain in the hotbar");

    // Held: light A on and fading in, light B off; battery −0.2/s.
    assert!(sim.hold_item(ch, light));
    run(&mut sim, 60);
    let l = lights_of(&sim, light);
    eprintln!("held: {l:?}, battery {}", condition(&sim, battery));
    assert!(l[0].enabled, "light A lit while held");
    assert!(!l[1].enabled, "light B waits for a low battery");
    assert!(l[0].brightness > 0.9 && l[0].brightness <= 1.0, "{l:?}");
    let drained = 100.0 - condition(&sim, battery);
    // 0.2/s for about one second (the first tick of the equip has no pose).
    assert!((0.18..=0.21).contains(&drained), "drained {drained}");

    // Back to the hotbar: off again, the drain stops.
    assert!(sim.unequip_item(ch, light));
    run(&mut sim, 2);
    let before = condition(&sim, battery);
    run(&mut sim, 60);
    assert!(lights_of(&sim, light).iter().all(|l| !l.enabled));
    assert_eq!(condition(&sim, battery), before, "no drain after unequip");

    // Both hands busy → the flashlight goes to the head and shines there.
    let a = sim.spawn_item_in_inventory(ch, "wrench").expect("wrench");
    let b = sim.spawn_item_in_inventory(ch, "wrench").expect("wrench");
    assert!(sim.hold_item(ch, a));
    assert!(sim.hold_item(ch, b));
    sim.hold_item(ch, light);
    assert_ne!(slot_types(&sim, light) & slot::HEAD, 0, "worn on the head");
    run(&mut sim, 30);
    let l = lights_of(&sim, light);
    eprintln!("head: {l:?}");
    assert!(l[0].enabled, "head-worn flashlight shines");

    // Dropped: inactive on the floor.
    assert!(sim.drop_item(light, Some(ch)));
    run(&mut sim, 10);
    assert!(
        lights_of(&sim, light).iter().all(|l| !l.enabled),
        "dark on the floor"
    );
}

/// The lamps of diving suits, the exosuits' among them: they shine while
/// worn with fuel, not without it, and not once the wearer is dead.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn suit_lamps_need_their_fuel_and_a_living_wearer() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters) = content(&install);
    for (suit, fuel) in [
        ("divingsuit", None),
        ("exosuit", Some("fuelrod")),
        ("clownexosuit", Some("fuelrod")),
    ] {
        let mut sim = room(&prefabs);
        let ch = human(&mut sim, &characters);
        let id = sim.spawn_item_in_inventory(ch, suit).expect("a suit");
        assert!(sim.equip_item(ch, id), "{suit}");
        run(&mut sim, 60);
        // As the client draws it: a light without brightness is dark.
        let shines = |l: &LightView| l.enabled && l.brightness > 0.0;
        let lit = |sim: &Simulation| lights_of(sim, id).iter().any(shines);
        if let Some(fuel) = fuel {
            assert!(!lit(&sim), "{suit} shines without fuel");
            sim.spawn_item_in_container(id, 0, fuel).expect("fuel");
            run(&mut sim, 60);
        }
        let l = lights_of(&sim, id);
        assert!(lit(&sim), "{suit}: {l:?}");
        assert!(
            l[0].range >= 100.0 && l[0].brightness > 0.9,
            "{suit}: {l:?}"
        );
        assert!(sim.kill_character(ch));
        run(&mut sim, 300);
        assert!(!lit(&sim), "{suit} of the dead: {:?}", lights_of(&sim, id));
    }
}

/// §4.3 / §15.5: an unpowered static light (no body, no power use, no
/// parent, no conditionals) is fully bright at once; a powered lamp fades
/// in toward its voltage.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn static_and_powered_lamps() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, _) = content(&install);
    let xml = r#"<Submarine name="Room" gameversion="1.15.40.0">
          <Hull ID="1" rect="-1000,200,2000,400"/>
          <Item ID="2" name="" identifier="emergencylight" rect="-100,100,16,16"/>
          <Item ID="3" name="" identifier="lamp" rect="100,100,16,16"><LightComponent IsOn="True"/></Item>
        </Submarine>"#;
    let doc = Document::parse(xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    sim.tick();
    let emergency = lights_of(&sim, first_of(&sim, "emergencylight"));
    let lamp = lights_of(&sim, first_of(&sim, "lamp"));
    eprintln!("emergency {emergency:?} lamp {lamp:?}");
    assert!(emergency[0].enabled && emergency[0].brightness == 1.0);
    // An unwired lamp has no voltage: on but dark.
    assert!(lamp[0].enabled && lamp[0].brightness < 0.01, "{lamp:?}");
}

fn entity(sim: &Simulation, id: EntityId) -> bevy_ecs::prelude::Entity {
    sim.world()
        .resource::<EntityIndex>()
        .get(id)
        .expect("entity")
}

fn aim_and_use(sim: &mut Simulation, ch: EntityId, shoot: bool) {
    sim.set_interaction_input(
        ch,
        InteractionInput {
            aim: KeyState {
                held: true,
                hit: false,
            },
            shoot: KeyState {
                held: shoot,
                hit: false,
            },
            ..InteractionInput::default()
        },
    );
}

/// The cargo scooter (user request 2026-12-21): propulsion force 150 in
/// water only, battery −0.2/s while used (+0.05/s for the light while
/// aiming), a battery slot plus 11 slots for small and medium items
/// except tool belts, toolboxes, bandoliers, cargo scooters and large
/// mobile containers, and a cone light lit while held and aimed.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn cargo_scooter_propulsion_containment_and_light() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters) = content(&install);
    let p = prefabs
        .items
        .iter()
        .find(|p| p.identifier == "cargoscooter")
        .expect("cargoscooter");
    let propulsion = p
        .components
        .iter()
        .find(|c| c.name.eq_ignore_ascii_case("propulsion"))
        .expect("propulsion");
    assert_eq!(propulsion.element.attr("force"), Some("150"));
    assert_eq!(propulsion.element.attr("usablein"), Some("water"));
    assert_eq!(p.lights.len(), 1, "one light");

    // Containment.
    let mut sim = room(&prefabs);
    let ch = human(&mut sim, &characters);
    let scooter = sim
        .spawn_item_in_inventory(ch, "cargoscooter")
        .expect("scooter");
    let inv = sim
        .world()
        .resource::<Inventories>()
        .own(scooter)
        .expect("scooter inventory");
    let slots = sim
        .world()
        .resource::<Inventories>()
        .get(inv)
        .map(|i| i.slots.len());
    assert_eq!(slots, Some(12), "battery slot + 11");
    let put = |sim: &mut Simulation, identifier: &str, slot: usize| -> bool {
        let item = sim
            .spawn_item_in_inventory(ch, identifier)
            .or_else(|| sim.spawn_item_at(identifier, [300.0, 100.0], Some(0)))
            .unwrap_or_else(|| panic!("spawn {identifier}"));
        let ok = sim.put_item_at(inv, slot, item, PutOptions::default());
        eprintln!("{identifier} → slot {slot}: {ok}");
        ok
    };
    assert!(!put(&mut sim, "wrench", 0), "slot 0 takes batteries only");
    assert!(put(&mut sim, "batterycell", 0), "battery slot");
    assert!(put(&mut sim, "wrench", 1), "small item");
    assert!(put(&mut sim, "weldingtool", 2), "medium item");
    for excluded in ["toolbelt", "toolbox", "bandolier", "cargoscooter"] {
        assert!(!put(&mut sim, excluded, 3), "{excluded} is excluded");
    }
    if prefabs
        .items
        .iter()
        .any(|p| p.identifier == "largemobilecontainer")
    {
        assert!(!put(&mut sim, "largemobilecontainer", 3));
    }

    // Propulsion and drain in water, light while aiming.
    let mut sim = room(&prefabs);
    let centre = [0.0, -200.0];
    assert!(sim.edit_water(centre, 1.0e9), "flood the room");
    let ch = human(&mut sim, &characters);
    let scooter = sim
        .spawn_item_in_inventory(ch, "cargoscooter")
        .expect("scooter");
    let battery = sim
        .spawn_item_in_container(scooter, 0, "batterycell")
        .expect("battery");
    assert!(sim.hold_item(ch, scooter), "held in both hands");
    run(&mut sim, 60);
    assert!(
        lights_of(&sim, scooter).iter().all(|l| l.brightness < 0.5),
        "no voltage without aiming"
    );
    let x = |sim: &Simulation| {
        sim.snapshot()
            .characters
            .into_iter()
            .find(|c| c.id == ch)
            .expect("diver")
            .collider
            .position[0]
    };
    let (x0, b0) = (x(&sim), condition(&sim, battery));
    for _ in 0..60 {
        sim.set_character_cursor(ch, Some([x(&sim) + 600.0, centre[1]]));
        aim_and_use(&mut sim, ch, true);
        sim.tick();
    }
    let moved = x(&sim) - x0;
    let drained = b0 - condition(&sim, battery);
    let l = lights_of(&sim, scooter);
    eprintln!("cargo scooter: moved {moved} px, battery −{drained}, light {l:?}");
    assert!(moved > 50.0, "moved {moved} px");
    // 0.2/s propulsion + 0.05/s light for one second.
    assert!((0.2..0.3).contains(&drained), "drained {drained}");
    assert!(
        l[0].enabled && l[0].brightness > 0.5,
        "lit while aimed: {l:?}"
    );

    // Out of water: no push, the use still drains (OnUse runs).
    let mut sim = room(&prefabs);
    let ch = human(&mut sim, &characters);
    let scooter = sim
        .spawn_item_in_inventory(ch, "cargoscooter")
        .expect("scooter");
    sim.spawn_item_in_container(scooter, 0, "batterycell")
        .expect("battery");
    assert!(sim.hold_item(ch, scooter));
    run(&mut sim, 60);
    let x0 = x(&sim);
    for _ in 0..60 {
        sim.set_character_cursor(ch, Some([x(&sim) + 600.0, -100.0]));
        aim_and_use(&mut sim, ch, true);
        sim.tick();
    }
    let moved = (x(&sim) - x0).abs();
    eprintln!("cargo scooter in air: moved {moved} px");
    assert!(moved < 30.0, "no push out of water: {moved}");
}

/// The transport case's voltage: its light component's (`power.md` §4.2).
fn case_voltage(sim: &Simulation, case: EntityId) -> Option<f32> {
    sim.component_power(case, 0).map(|p| p.voltage)
}

/// Status-effect hooks of an item this tick (its active behaviour).
fn active_hooks(sim: &Simulation, e: bevy_ecs::prelude::Entity) -> usize {
    sim.effect_hooks()
        .iter()
        .filter(|h| h.entity == Some(e) && matches!(h.kind, HookKind::Presentation { .. }))
        .count()
}

fn hooks_over(sim: &mut Simulation, e: bevy_ecs::prelude::Entity, ticks: usize) -> usize {
    let mut n = 0;
    for _ in 0..ticks {
        sim.tick();
        n += active_hooks(sim, e);
    }
    n
}

/// The artifacts (user question 2026-12-21): outside the transport case
/// they act; in the case with a charged battery they are calm (the case's
/// voltage is 1) and the battery drains 0.15/s; with a dead battery the
/// case's voltage falls to 0 within a second and they act again
/// (`excludebroken` stops the battery's `OnContaining` effects).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn artifacts_in_and_out_of_the_transport_case() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, _) = content(&install);
    let artifacts: Vec<String> = prefabs
        .items
        .iter()
        .filter(|p| p.tags.iter().any(|t| t == "alienartifact"))
        .filter(|p| !p.identifier.ends_with("_noeffect"))
        .map(|p| p.identifier.clone())
        .collect();
    eprintln!("artifacts: {artifacts:?}");
    assert!(artifacts.len() >= 5);
    for id in &artifacts {
        // Outside the case, dry.
        let mut sim = room(&prefabs);
        let a = sim
            .spawn_item_at(id, [-300.0, -150.0], Some(0))
            .expect("artifact");
        let ae = entity(&sim, a);
        let outside = hooks_over(&mut sim, ae, 120);

        // In the case with a charged battery.
        let mut sim = room(&prefabs);
        let case = sim
            .spawn_item_at("artifacttransportcase", [-300.0, -150.0], Some(0))
            .expect("case");
        let battery = sim
            .spawn_item_in_container(case, 0, "batterycell")
            .expect("battery");
        let a = sim
            .spawn_item_in_container(case, 0, id)
            .expect("artifact in case");
        let ae = entity(&sim, a);
        run(&mut sim, 30);
        let b0 = condition(&sim, battery);
        let calm = hooks_over(&mut sim, ae, 120);
        let drained = b0 - condition(&sim, battery);
        let voltage = case_voltage(&sim, case);

        // The battery dies.
        assert!(sim.set_item_condition(battery, 0.0));
        run(&mut sim, 90);
        let dead_voltage = case_voltage(&sim, case);
        let dead = hooks_over(&mut sim, ae, 120);
        eprintln!(
            "{id}: outside {outside} hooks; in case {calm} hooks, voltage {voltage:?}, \
             battery −{drained} in 2 s; dead battery: voltage {dead_voltage:?}, {dead} hooks"
        );
        assert!(calm == 0, "{id}: calm in a powered case");
        assert!(voltage.is_some_and(|v| v > 0.5), "{id}: case powered");
        assert!(
            dead_voltage.is_some_and(|v| v <= 0.0),
            "{id}: voltage falls to 0"
        );
        assert!((0.25..0.35).contains(&drained), "{id}: drain {drained}");
        assert_eq!(
            outside > 0,
            dead > 0,
            "{id}: a dead battery acts like no case"
        );
    }
}

/// `wiring.md` §7.10: with the reactor running, Humpback's power wires
/// carry voltage and the signal wires carry signals (the electrician's
/// goggles' debug wiring view).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn debug_wiring_sees_powered_and_signal_wires() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, _) = content(&install);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    sim.power_up_reactors();
    run(&mut sim, 600);
    let wires = sim.wire_debug();
    let powered = wires.iter().filter(|w| w.voltage > 0.0).count();
    let signals = wires
        .iter()
        .filter(|w| w.signal.as_ref().is_some_and(|s| s.0 < 1.0))
        .count();
    eprintln!(
        "{} wires with both ends: {powered} powered, {signals} with a signal in the last second",
        wires.len()
    );
    assert!(powered > 5, "powered wires");
    assert!(signals > 0, "signal wires");
}

/// `signal-components.md` §25.3: the tick box of the sonar beacon switches
/// its light on and off, with a battery inside.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_sonar_beacon_can_be_switched_on() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, _) = content(&install);
    let mut sim = room(&prefabs);
    let beacon = sim
        .spawn_item_at("sonarbeacon", [-300.0, -150.0], Some(0))
        .expect("beacon");
    let battery = sim
        .spawn_item_in_container(beacon, 0, "batterycell")
        .expect("battery");
    run(&mut sim, 10);
    let lit = |sim: &mut Simulation| {
        (0..120).any(|_| {
            sim.tick();
            lights_of(sim, beacon)
                .iter()
                .any(|l| l.enabled && l.brightness > 0.5)
        })
    };
    assert!(!lit(&mut sim), "off at first");
    assert!(sim.set_interface_tick_box(beacon, 0, true));
    assert!(lit(&mut sim), "blinks");
    let full = condition(&sim, battery);
    run(&mut sim, 120);
    assert!(condition(&sim, battery) < full, "uses the battery");
    assert!(sim.set_interface_tick_box(beacon, 0, false));
    run(&mut sim, 10);
    assert!(!lit(&mut sim), "off again");
}

/// The alarm of a diving suit (`status-effects.md` §5.2,
/// `PlaySoundOnRequiredItemFailure`): it beeps without a tank, with an empty
/// one and with something else in its place, and is quiet with air.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_suit_without_air_beeps() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters) = content(&install);
    for (tank, condition, beeps) in [
        (None, 100.0, true),
        (Some("oxygentank"), 0.0, true),
        (Some("weldingfueltank"), 100.0, true),
        (Some("oxygentank"), 100.0, false),
    ] {
        let mut sim = room(&prefabs);
        let ch = human(&mut sim, &characters);
        let suit = sim.spawn_item_in_inventory(ch, "divingsuit").expect("suit");
        assert!(sim.equip_item(ch, suit));
        if let Some(t) = tank {
            let t = sim.spawn_item_in_container(suit, 0, t).expect("tank");
            assert!(sim.set_item_condition(t, condition));
        }
        run(&mut sim, 30);
        let mut heard = 0;
        for _ in 0..60 {
            sim.tick();
            heard += sim
                .effect_hooks()
                .iter()
                .filter(|h| matches!(h.kind, HookKind::Alarm | HookKind::Presentation { .. }))
                .flat_map(|h| h.effect.sounds.iter())
                .filter(|s| s.attr("file").is_some_and(|f| f.contains("WarningBeep")))
                .count();
        }
        assert_eq!(heard > 0, beeps, "{tank:?} at {condition}: {heard}");
    }
}
