// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Item damage, deterioration and repair on the install's content
//! (`docs/specs/repair.md` §17 test 17, §15 on the Humpback). Ignored by
//! default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-sim --test repair_install -- --ignored`.

#![allow(clippy::print_stderr)]

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::repairable::{has_repairable, parse_repairable};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::repair::{RepairAction, RepairError, RepairEvent};
use abyssal_sim::sim::{EntityIndex, ItemCondition, ItemRef};
use abyssal_sim::{EntityId, EntityKind, SimOptions, Simulation, World};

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

struct Humpback {
    sim: Simulation,
    world: World,
    prefabs: MapPrefabs,
    characters: CharacterPrefabs,
}

fn humpback() -> Humpback {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters) = content(&install);
    let path = install.root.join("Content/Submarines/Humpback.sub");
    let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let sim = Simulation::new(&world, &prefabs, SimOptions::default());
    Humpback {
        sim,
        world,
        prefabs,
        characters,
    }
}

impl Humpback {
    fn origin(&self) -> [f32; 2] {
        self.sim
            .physics()
            .submarine_world_position(0)
            .unwrap_or([0.0; 2])
    }

    /// Items of the prefab `identifier` in list order.
    fn items(&self, identifier: &str) -> Vec<EntityId> {
        self.world.submarines[0]
            .entities
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::Item(i)
                    if self.prefabs.items[i.prefab]
                        .identifier
                        .eq_ignore_ascii_case(identifier) =>
                {
                    Some(e.id)
                }
                _ => None,
            })
            .collect()
    }

    fn identifier(&self, id: EntityId) -> String {
        let e = self
            .sim
            .world()
            .resource::<EntityIndex>()
            .get(id)
            .expect("e");
        let prefab = self.sim.world().get::<ItemRef>(e).expect("item").prefab;
        self.prefabs.items[prefab].identifier.clone()
    }

    fn condition(&self, id: EntityId) -> f32 {
        let e = self
            .sim
            .world()
            .resource::<EntityIndex>()
            .get(id)
            .expect("e");
        self.sim.world().get::<ItemCondition>(e).expect("c").value
    }

    /// An item's rect relative to the sub (left, top, width, height).
    fn rect(&self, item: EntityId) -> [f32; 4] {
        let o = self.origin();
        let (r, _) = self
            .sim
            .item_interaction_rects(item)
            .expect("interaction data");
        [r[0] - o[0], r[1] - o[1], r[2], r[3]]
    }

    /// A controlled human spawned at a sub-local point, settled for 1 s.
    fn human(&mut self, at: [f32; 2]) -> EntityId {
        let o = self.origin();
        let id = self
            .sim
            .spawn_character(&self.characters, "Human", [at[0] + o[0], at[1] + o[1]])
            .expect("human");
        assert!(
            self.sim
                .create_character_inventory(&self.characters, id, "")
        );
        let job = abyssal_content::jobs::Job::bare(std::sync::Arc::new(
            abyssal_content::jobs::JobPrefab::new("tester"),
        ));
        assert!(self.sim.set_character_info(
            id,
            abyssal_content::jobs::CharacterInfo::with_job("Human", "Tester", Some(job)),
        ));
        assert!(
            self.sim
                .set_character_input(id, Some(MovementInput::default()))
        );
        for _ in 0..60 {
            self.sim.tick();
        }
        id
    }

    fn give(&mut self, ch: EntityId, tool: &str) -> EntityId {
        let item = self.sim.spawn_item_in_inventory(ch, tool).expect("tool");
        assert!(self.sim.equip_item(ch, item));
        item
    }

    fn turn_reactors_on(&mut self) {
        let reactors: Vec<EntityId> = self.sim.snapshot().reactors.iter().map(|r| r.id).collect();
        for id in reactors {
            let mut r = self.sim.reactor_mut(id).expect("reactor");
            r.power_on = true;
            r.auto_temp = true;
        }
    }
}

/// One §4.4 table row: identifier, skill, level, speed, delay range, min
/// condition, threshold, max stress multiplier, fix low/high.
type Row = (
    &'static str,
    &'static str,
    f32,
    f32,
    [f32; 2],
    f32,
    f32,
    f32,
    [f32; 2],
);

/// §17 test 17: every vanilla `Repairable` loads without content errors,
/// with the values of §4.4; Humpback's saved values equal the prefabs'.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn every_vanilla_repairable_loads() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, _) = content(&install);
    let mut errors = Vec::new();
    let mut count = 0;
    for p in prefabs.items.iter().filter(|p| has_repairable(p)) {
        for k in 0..p.components.len() {
            if parse_repairable(p, k, None, &mut errors).is_some() {
                count += 1;
            }
        }
    }
    eprintln!("{count} Repairable components");
    assert!(count >= 60, "{count}");
    assert!(errors.is_empty(), "{errors:#?}");
    let get = |id: &str| {
        let p = &prefabs.items[prefabs.item(id).expect("prefab")];
        let k = p
            .components
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case("repairable"))
            .expect("repairable");
        parse_repairable(p, k, None, &mut Vec::new()).expect("parsed")
    };
    // (identifier, skill, level, speed, delay, min condition, threshold,
    // stress max, fix low/high) from §4.4.
    let table: [Row; 9] = [
        (
            "junctionbox",
            "electrical",
            55.0,
            0.1,
            [120.0, 720.0],
            0.0,
            80.0,
            1.0,
            [25.0, 5.0],
        ),
        (
            "battery",
            "electrical",
            55.0,
            0.125,
            [120.0, 240.0],
            0.0,
            80.0,
            1.0,
            [25.0, 5.0],
        ),
        (
            "pump",
            "mechanical",
            55.0,
            0.125,
            [60.0, 270.0],
            0.0,
            80.0,
            6.0,
            [25.0, 5.0],
        ),
        (
            "smallpump",
            "mechanical",
            55.0,
            0.2,
            [60.0, 240.0],
            0.0,
            80.0,
            6.0,
            [25.0, 5.0],
        ),
        (
            "engine",
            "mechanical",
            55.0,
            0.125,
            [120.0, 300.0],
            0.0,
            80.0,
            6.0,
            [25.0, 5.0],
        ),
        (
            "oxygenerator",
            "mechanical",
            55.0,
            0.125,
            [120.0, 750.0],
            0.0,
            80.0,
            1.0,
            [25.0, 5.0],
        ),
        (
            "reactor1",
            "electrical",
            55.0,
            0.125,
            [120.0, 720.0],
            10.0,
            50.0,
            1.0,
            [25.0, 5.0],
        ),
        (
            "navterminal",
            "electrical",
            40.0,
            0.125,
            [180.0, 720.0],
            0.0,
            80.0,
            1.0,
            [25.0, 5.0],
        ),
        (
            "fabricator",
            "mechanical",
            55.0,
            0.5,
            [60.0, 120.0],
            50.0,
            80.0,
            1.0,
            [25.0, 5.0],
        ),
    ];
    for (id, skill, level, speed, delay, min, threshold, stress, fix) in table {
        let r = get(id);
        assert_eq!(r.skills.len(), 1, "{id}");
        assert_eq!(r.skills[0].identifier, skill, "{id}");
        assert_eq!(r.skills[0].level, level, "{id}");
        assert_eq!(r.deterioration_speed, speed, "{id}");
        assert_eq!(
            [r.min_deterioration_delay, r.max_deterioration_delay],
            delay,
            "{id}"
        );
        assert_eq!(r.min_deterioration_condition, min, "{id}");
        assert_eq!(r.repair_threshold, threshold, "{id}");
        assert_eq!(r.max_stress_multiplier, stress, "{id}");
        assert_eq!(
            [r.fix_duration_low_skill, r.fix_duration_high_skill],
            fix,
            "{id}"
        );
        assert!(r.has_status_effects, "{id}: OnFailure effects");
    }
    let pump = get("pump");
    assert_eq!(
        [
            pump.stress_threshold,
            pump.stress_increase_speed,
            pump.stress_decrease_speed
        ],
        [0.9, 0.05, 0.1]
    );
    assert_eq!(get("reactor1").min_sabotage_condition, 10.0);
    // Humpback: the saved values equal the prefab values.
    let h = humpback();
    let mut repairables = 0;
    for e in &h.world.submarines[0].entities {
        let EntityKind::Item(i) = &e.kind else {
            continue;
        };
        let p = &h.prefabs.items[i.prefab];
        for k in 0..p.components.len() {
            let saved = i.components.get(k).and_then(Option::as_ref);
            let mut errors = Vec::new();
            let (Some(a), Some(b)) = (
                parse_repairable(p, k, saved, &mut errors),
                parse_repairable(p, k, None, &mut errors),
            ) else {
                continue;
            };
            repairables += 1;
            assert!(errors.is_empty(), "{errors:?}");
            assert_eq!(a, b, "{} ({})", p.identifier, e.id.0);
        }
    }
    eprintln!("Humpback: {repairables} repairables");
    assert!(repairables > 20);
}

/// Humpback with the reactor running: machines in use deteriorate once
/// their delays are over; the reactor stops at its 10 % floor only.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_machines_deteriorate() {
    let mut h = humpback();
    h.turn_reactors_on();
    let ids: Vec<EntityId> = h.world.submarines[0]
        .entities
        .iter()
        .map(|e| e.id)
        .filter(|&id| h.sim.item_repair(id).is_some())
        .collect();
    for &id in &ids {
        let mut r = h.sim.item_repair_mut(id).expect("repairable");
        for u in &mut r.units {
            u.deterioration_timer = 0.0;
        }
    }
    for _ in 0..60 * 30 {
        h.sim.tick();
    }
    let mut worn = Vec::new();
    for &id in &ids {
        let c = h.condition(id);
        if c < 100.0 {
            worn.push((h.identifier(id), id.0, c));
        }
    }
    eprintln!("worn after 30 s: {worn:#?}");
    let has = |name: &str| worn.iter().any(|(i, _, _)| i.eq_ignore_ascii_case(name));
    assert!(has("reactor1"), "the hot reactor is in use");
    assert!(has("junctionbox"), "powered junction boxes are in use");
    // 0.1/s for at most 30 s.
    for (name, id, c) in &worn {
        if name.eq_ignore_ascii_case("junctionbox") {
            assert!(*c >= 96.9, "{id}: {c}");
        }
    }
    let snap = h.sim.snapshot();
    assert!(snap.repairs.iter().any(|r| r.deteriorating));
    assert!(snap.repairs.iter().all(|r| !r.broken));
}

/// §5.1: a Humpback junction box on an overvolted grid breaks (zap hook)
/// and becomes a cut in its grid.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_overloaded_junction_box_breaks() {
    let mut h = humpback();
    let boxes = h.items("junctionbox");
    assert!(!boxes.is_empty());
    let jb = boxes[0];
    // Turn the box itself into a huge source: its grid is overvolted.
    {
        let mut net = h.sim.power_mut();
        let item = net.item_index(jb).expect("in the power net");
        let d = net.items()[item].devices[0];
        net.devices_mut()[d].power_consumption = -1.0e6;
    }
    let mut broke = None;
    for _ in 0..60 * 120 {
        h.sim.tick();
        if h.condition(jb) <= 0.0 {
            broke = Some(h.sim.ticks());
            break;
        }
    }
    let t = broke.expect("the box breaks");
    eprintln!("junction box {} broke after {:.1} s", jb.0, t as f64 / 60.0);
    assert!(t as f64 / 60.0 > 5.0);
    let events = h.sim.take_repair_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, RepairEvent::Zap { item } if *item == jb))
    );
}

/// A human with a wrench repairs a Humpback pump from 40 % (mechanical 50:
/// 558 ticks once started; a failed start lacerates and is retried).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_human_repairs_a_pump() {
    let mut h = humpback();
    let pumps = h.items("pump");
    eprintln!(
        "pumps: {:?}",
        pumps.iter().map(|&p| (p.0, h.rect(p))).collect::<Vec<_>>()
    );
    let pump = *pumps.first().expect("a pump");
    let r = h.rect(pump);
    let ch = h.human([r[0] + r[2] / 2.0, r[1] - r[3] + 80.0]);
    h.give(ch, "wrench");
    assert!(h.sim.set_character_skill(ch, "mechanical", 50.0));
    assert!(h.sim.set_item_condition(pump, 40.0));
    assert!(h.sim.select_item(ch, Some(pump)));
    assert!(
        h.sim.can_interact_with(ch, pump).is_some(),
        "the human reaches the pump"
    );
    let mut tries = 0;
    loop {
        tries += 1;
        match h.sim.start_repair(ch, pump, RepairAction::Repair) {
            Ok(()) => break,
            Err(RepairError::Failed) => assert!(tries < 100),
            Err(e) => panic!("{e}"),
        }
    }
    eprintln!("started after {tries} tries");
    h.sim.take_repair_events();
    let start = h.condition(pump);
    let mut n = 0;
    loop {
        h.sim.tick();
        n += 1;
        let events = h.sim.take_repair_events();
        if events
            .iter()
            .any(|e| matches!(e, RepairEvent::Completed { .. }))
        {
            break;
        }
        assert!(
            n < 2000,
            "no completion; condition {} fixer {:?}",
            h.condition(pump),
            h.sim.repair_progress(pump)
        );
    }
    eprintln!("repaired from {start:.1} in {n} ticks");
    // F = lerp(25, 5, 0.475) = 15.5 s for a full repair.
    let expected = ((100.0 - start) / (100.0 / 15.5) * 60.0).ceil() as i32;
    assert!((n - expected).abs() <= 1, "{n} vs {expected}");
    assert!(h.condition(pump) > 99.99);
}

/// §7.2: a failed start on a powered junction box shocks the repairer
/// (vanilla OnFailure: electric shock and burns on both hands).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_failed_electrical_repair_shocks() {
    let mut h = humpback();
    h.turn_reactors_on();
    for _ in 0..60 * 20 {
        h.sim.tick();
    }
    let boxes = h.items("junctionbox");
    let powered = boxes
        .iter()
        .copied()
        .find(|&b| {
            let net = h.sim.power();
            net.item_index(b)
                .and_then(|i| net.items()[i].devices.first().copied())
                .is_some_and(|d| net.voltage(&net.devices()[d]) > 0.5)
        })
        .expect("a powered junction box");
    let r = h.rect(powered);
    let ch = h.human([r[0] + r[2] / 2.0, r[1] - r[3] + 80.0]);
    h.give(ch, "screwdriver");
    assert!(h.sim.select_item(ch, Some(powered)));
    let mut failed = false;
    for _ in 0..100 {
        match h.sim.start_repair(ch, powered, RepairAction::Repair) {
            Ok(()) => {
                h.sim.stop_repair(ch, powered);
            }
            Err(RepairError::Failed) => {
                failed = true;
                break;
            }
            Err(e) => panic!("{e}"),
        }
    }
    assert!(failed, "skill 0 against 55 fails 55 % of the starts");
    h.sim.tick();
    let reg = h.sim.affliction_prefabs().expect("afflictions");
    let health = h.sim.character_health(ch).expect("health");
    let names: Vec<String> = health
        .afflictions()
        .map(|(a, _)| reg.prefabs[a.prefab].identifier.to_lowercase())
        .collect();
    eprintln!("afflictions after the shock: {names:?}");
    assert!(names.iter().any(|n| n == "burn"), "{names:?}");
}

/// `repair.md` §15.5 and `power.md` §7.7: the Humpback's twelve junction
/// boxes share one grid with `OverloadVoltage` 1.7 and `FireProbability`
/// 0.15; each box, the oxygen generator and the status monitor start
/// wearing at the first deterioration step after their drawn delay runs
/// out (delay × 60 ticks, steps every 10 ticks), never earlier. Runs
/// 752 s, past the longest delay (≈ 20 s in release).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_timeline_start() {
    use abyssal_sim::sim::power::Role;
    let mut h = humpback();
    // In use from tick 1 needs a live grid from tick 1 (`repair.md` §4.1: the
    // delay does not count down while unpowered), so the reactor starts already
    // running (`reactor.md` §13) instead of warming up for a few seconds.
    assert!(h.sim.power_up_reactors() > 0);
    let boxes = h.items("junctionbox");
    assert_eq!(boxes.len(), 12);
    let mut grids = Vec::new();
    for &jb in &boxes {
        let dev = h.sim.power().first_device(jb).expect("transfer");
        let Role::Transfer(t) = &dev.role else {
            panic!("{}: not a junction box", jb.0);
        };
        assert_eq!(t.overload_voltage, 1.7, "{}", jb.0);
        assert_eq!(t.fire_probability, 0.15, "{}", jb.0);
        grids.push(dev.power_outs.first().copied());
    }
    h.sim.tick();
    let grid_of = |h: &Humpback, c| h.sim.power().connection_grid(c).map(|g| g.2.to_bits());
    let first = grids[0].and_then(|c| grid_of(&h, c));
    assert!(first.is_some());
    // One grid: every box's output reads the same grid state.
    for g in &grids {
        let g = g.expect("output");
        assert_eq!(
            h.sim.power().connection_grid(g),
            h.sim.power().connection_grid(grids[0].expect("o"))
        );
    }
    let mut watched: Vec<(EntityId, f32, (f32, f32))> = Vec::new();
    for (name, range) in [
        ("junctionbox", (120.0, 720.0)),
        ("oxygenerator", (120.0, 750.0)),
        ("statusmonitor", (120.0, 480.0)),
    ] {
        for id in h.items(name) {
            let delay = h.sim.item_repair(id).expect("repairable").units[0].deterioration_timer;
            assert!(
                (range.0..=range.1).contains(&delay),
                "{name} {}: delay {delay}",
                id.0
            );
            watched.push((id, delay, range));
        }
    }
    let mut first_wear: Vec<Option<u64>> = vec![None; watched.len()];
    // First tick on which each delay counted down: an item is "in use" only
    // with power or flow (§4.1), and after the power-up the grid is dark for
    // about 45 ticks (`reactor.md` §13), the oxygen generator's flow later.
    let mut first_count: Vec<Option<u64>> = vec![None; watched.len()];
    // Steps that found the item not in use after its countdown began.
    let mut idle_steps = vec![0u32; watched.len()];
    let mut last_timer: Vec<f32> = watched.iter().map(|w| w.1).collect();
    for _ in 0..60 * 752 {
        h.sim.tick();
        let t = h.sim.ticks();
        for (k, (id, _, _)) in watched.iter().enumerate() {
            let timer = h.sim.item_repair(*id).expect("repairable").units[0].deterioration_timer;
            if timer < last_timer[k] && first_count[k].is_none() {
                first_count[k] = Some(t);
            } else if t % 10 == first_count[k].map_or(u64::MAX, |s| s % 10)
                && timer > 0.0
                && timer == last_timer[k]
            {
                idle_steps[k] += 1;
            }
            last_timer[k] = timer;
            if first_wear[k].is_none() && h.condition(*id) < 100.0 {
                first_wear[k] = Some(t);
            }
        }
    }
    for (k, (id, delay, _)) in watched.iter().enumerate() {
        let start = first_count[k].unwrap_or_else(|| panic!("{}: delay never counted", id.0));
        if h.identifier(*id) == "junctionbox" {
            // The grid is dark for ~45 ticks after the power-up (`reactor.md`
            // §13), so the first counting step comes at tick 50.
            assert!((40..=60).contains(&start), "{}: counted from {start}", id.0);
        }
        // One step per 10 ticks of dt × 10 (§4.2): the delay runs out on step
        // ceil(delay × 6) counted from the first one, the next step wears.
        let steps = (f64::from(*delay) * 6.0).ceil() as u64 + u64::from(idle_steps[k]);
        let due = start + 10 * (steps - 1);
        match first_wear[k] {
            Some(t) => {
                eprintln!(
                    "{} {}: delay {delay:.2} s, counted from tick {start}, {} idle steps, first wear at tick {t}",
                    h.identifier(*id),
                    id.0,
                    idle_steps[k]
                );
                assert!(t > due, "{}: wore at {t}, not after {due}", id.0);
                assert!(t <= due + 20, "{}: wore at {t}, due {due}", id.0);
            }
            None => panic!("{}: never wore", id.0),
        }
    }
}

/// The repair interface replaces the old select-to-repair stand-in: a
/// human selects a damaged Humpback pump (wrench) and junction box
/// (screwdriver) with the Use key, the interface shows, and its Repair
/// button (a request, retried after failed rolls) repairs each to full.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_interface_repairs_pump_and_junction_box() {
    use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
    for (identifier, tool) in [("pump", "wrench"), ("junctionbox", "screwdriver")] {
        let mut h = humpback();
        assert!(!h.sim.repair_config().start_on_select, "no stand-in");
        let item = *h.items(identifier).first().expect("item");
        let r = h.rect(item);
        let ch = h.human([r[0] + r[2] / 2.0, r[1] - r[3] + 80.0]);
        h.give(ch, tool);
        assert!(h.sim.set_character_skill(ch, "mechanical", 100.0));
        assert!(h.sim.set_character_skill(ch, "electrical", 100.0));
        assert!(h.sim.set_item_condition(item, 30.0));
        let o = h.origin();
        let centre = [r[0] + r[2] / 2.0 + o[0], r[1] - r[3] / 2.0 + o[1]];
        for _ in 0..4 {
            h.sim.set_character_cursor(ch, Some(centre));
            h.sim.tick();
        }
        for hit in [true, false] {
            h.sim.set_character_cursor(ch, Some(centre));
            h.sim.set_interaction_input(
                ch,
                InteractionInput {
                    use_key: KeyState { held: true, hit },
                    ..InteractionInput::default()
                },
            );
            h.sim.tick();
        }
        h.sim.set_interaction_input(ch, InteractionInput::default());
        h.sim.tick();
        let view = h
            .sim
            .repair_interfaces(ch, item)
            .into_iter()
            .find(|v| v.shown)
            .unwrap_or_else(|| panic!("{identifier}: the repair interface shows"));
        assert!(h.condition(item) < 31.0, "selecting alone repairs nothing");
        let mut n = 0;
        loop {
            let fixing = h.sim.repair_interfaces(ch, item)[0].viewer_is_fixer;
            if !fixing && h.condition(item) < 99.99 {
                // The Repair button (released): a request for the next
                // update; a failed roll needs another press.
                h.sim
                    .request_component_repair(ch, item, view.component, RepairAction::Repair)
                    .expect("request");
            }
            h.sim.tick();
            n += 1;
            if h.condition(item) > 99.99 {
                break;
            }
            assert!(n < 3000, "{identifier}: condition {}", h.condition(item));
        }
        eprintln!("{identifier} repaired through the interface in {n} ticks");
    }
}
