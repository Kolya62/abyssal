// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Crew AI on the install: Humpback's waypoint graph and the §12.1 path
//! (`docs/specs/ai-pathfinding.md` §14 item 15), a mechanic ordered to fix
//! leaks welds a breach, an engineer ordered to operate the reactor powers
//! it up (`docs/specs/ai-objectives.md` §22 item 13), idle bots show the
//! idle objective. Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-sim --test ai_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

use std::sync::Arc;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::crew::parse_start_item_sets;
use abyssal_content::jobs::CrewContent;
use abyssal_content::orders::OrderPrefabs;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::ai::Vec2;
use abyssal_sim::sim::ai::pathfinder::{Node, Request, SearchEnv, find_path, search};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::crew::{Order, OrderTarget};
use abyssal_sim::sim::supplies::RoundStart;
use abyssal_sim::sim::{EntityOrder, GameId, ReactorState, WallState};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};

fn content(install: &GameInstall) -> (MapPrefabs, CharacterPrefabs, CrewContent) {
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
    let crew = abyssal_content::jobs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
        &characters,
    );
    (prefabs, characters, crew)
}

fn xml(install: &GameInstall, rel: &str) -> abyssal_xml::Document {
    let text = std::fs::read_to_string(install.root.join(rel)).expect(rel);
    abyssal_xml::Document::parse(&text).expect("parses")
}

/// The play setup of `play --sub Humpback`: test crew (captain
/// controlled), supplies, order prefabs.
fn humpback(reactor_on: bool) -> (Simulation, Vec<EntityId>) {
    humpback_seeded(reactor_on, 0)
}

/// As [`humpback`] with an unsynced seed and the viewer's submarine forces.
fn humpback_seeded(reactor_on: bool, seed: u32) -> (Simulation, Vec<EntityId>) {
    let (sim, crew, _) = humpback_full(reactor_on, seed);
    (sim, crew)
}

/// As [`humpback_seeded`], also returning the character prefabs.
fn humpback_full(reactor_on: bool, seed: u32) -> (Simulation, Vec<EntityId>, CharacterPrefabs) {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters, crew) = content(&install);
    let doc = abyssal_formats::sub_file::read_submarine_file(
        &install.root.join("Content/Submarines/Humpback.sub"),
    )
    .expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut options = SimOptions {
        unsynced_seed: seed,
        ..SimOptions::default()
    };
    options.physics.submarine_forces = true;
    let mut sim = Simulation::new(&world, &prefabs, options);
    if reactor_on {
        sim.power_up_reactors();
    }
    sim.neutralize_ballast(0);
    sim.set_crew_content(Arc::new(crew), false, false);
    let ids = sim.init_test_crew(&characters, 0);
    sim.reseed_synced(1);
    let sets = Arc::new(parse_start_item_sets(
        &xml(&install, "Content/Items/StartItems.xml").root,
    ));
    sim.place_initial_supplies(&RoundStart::test_mode(0, sets));
    let mut orders = OrderPrefabs::default();
    orders.add_file(&xml(&install, "Content/Orders.xml").root);
    sim.set_order_prefabs(Arc::new(orders));
    let captain = ids[0];
    sim.set_controlled(Some(captain));
    sim.set_character_input(captain, Some(MovementInput::default()));
    (sim, ids, characters)
}

fn member(sim: &Simulation, crew: &[EntityId], job: &str) -> EntityId {
    *crew
        .iter()
        .find(|&&c| {
            sim.character_info(c)
                .and_then(|i| i.job.as_ref().map(|j| j.identifier().to_owned()))
                .is_some_and(|j| j == job)
        })
        .unwrap_or_else(|| panic!("no {job}"))
}

fn position(sim: &Simulation, id: EntityId) -> [f32; 2] {
    sim.snapshot()
        .characters
        .into_iter()
        .find(|c| c.id == id)
        .map(|c| c.collider.position)
        .expect("character")
}

fn give(
    sim: &mut Simulation,
    to: EntityId,
    giver: EntityId,
    id: &str,
    option: &str,
    target: Option<EntityId>,
) {
    let prefab = sim.order_prefabs().get(id).cloned().expect("order prefab");
    let mut order = Order::new(prefab);
    order.option = option.to_owned();
    order.giver = Some(giver);
    if let Some(t) = target {
        order.target = OrderTarget::Entity(t);
    }
    assert!(
        sim.set_character_order(to, order, true),
        "order {id} refused"
    );
}

struct Flat;

impl SearchEnv for Flat {
    fn temp_pos(&self, n: &Node) -> Vec2 {
        n.sim_pos()
    }
    fn other_sub(&self, _n: &Node) -> bool {
        false
    }
}

/// The offset from Humpback's file coordinates to the loaded sub-local
/// ones (waypoint 796 sits at (1819, 33) in the file, §12.1).
fn offset(sim: &Simulation) -> [f32; 2] {
    let g = sim.waypoint_graph().expect("graph");
    let n = &g.nodes[g.index_of(EntityId(796)).expect("796")];
    [n.pos[0] - 1819.0, n.pos[1] - 33.0]
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_waypoint_graph() {
    let (sim, _) = humpback(false);
    let g = sim.waypoint_graph().expect("graph");
    let n = &g.nodes;
    let outdoor = n.iter().filter(|x| x.hull.is_none()).count();
    let ladder = n.iter().filter(|x| x.ladder.is_some()).count();
    let gap = n.iter().filter(|x| x.gap.is_some()).count();
    let door = n.iter().filter(|x| x.door.is_some()).count();
    eprintln!(
        "nodes {}, outdoor {outdoor}, ladder {ladder}, gap {gap}, door {door}",
        n.len()
    );
    assert_eq!(n.len(), 227);
    assert_eq!(outdoor, 99);
    assert_eq!(ladder, 16);
    assert_eq!(gap, 13);
    assert_eq!(door, 13);
    // All connected.
    let mut seen = vec![false; n.len()];
    let mut stack = vec![0usize];
    while let Some(i) = stack.pop() {
        if std::mem::replace(&mut seen[i], true) {
            continue;
        }
        stack.extend(n[i].connections.iter().copied());
    }
    assert!(seen.iter().all(|s| *s), "the graph is not connected");
    // Every hull with nodes is reachable from the command room.
    let start = g.index_of(EntityId(796)).expect("796");
    let mut hulls: Vec<_> = n.iter().filter_map(|x| x.hull).collect();
    hulls.dedup();
    let req = |end: Vec2| Request {
        start: n[start].sim_pos(),
        end,
        inside_submarine: true,
        penalize_outdoor: true,
        check_end_visibility: false,
        check_start_visibility: false,
        outside_penalty: 0.0,
        current: None,
        start_hull: None,
    };
    for h in &hulls {
        let end = n.iter().position(|x| x.hull == Some(*h)).expect("node");
        let p = search(&g, &Flat, &req(n[end].sim_pos()), start, end, None);
        assert!(!p.unreachable, "hull {h:?} unreachable");
    }
    // §12.1: the nav terminal to the port ballast pump.
    let o = offset(&sim);
    let r = Request {
        start: Vec2::new((1784.0 + o[0]) / 100.0, (40.5 + o[1]) / 100.0),
        end: Vec2::new((1705.0 + o[0]) / 100.0, (-280.0 + o[1]) / 100.0),
        outside_penalty: 100.0,
        start_hull: n[start].hull,
        ..req(Vec2::ZERO)
    };
    let path = find_path(&g, &Flat, &r, None);
    let ids: Vec<u16> = path.nodes.iter().map(|&i| n[i].id.0).collect();
    eprintln!("path {ids:?} cost {}", path.cost);
    assert_eq!(ids, vec![796, 795, 794, 793, 913, 908, 904, 799, 800, 801]);
    assert!((path.cost - 65.69).abs() < 0.1, "cost {}", path.cost);
}

/// The section of a wall containing a sub-local point.
fn wall_section_at(sim: &Simulation, p: [f32; 2]) -> Option<(EntityId, usize)> {
    let world = sim.world();
    for &e in &world.resource::<EntityOrder>().structures {
        let Some(w) = world.get::<WallState>(e) else {
            continue;
        };
        if w.platform || !w.has_body {
            continue;
        }
        for (i, s) in w.sections.iter().enumerate() {
            let r = s.rect;
            if p[0] >= r.x as f32
                && p[0] <= (r.x + r.w) as f32
                && p[1] <= r.y as f32
                && p[1] >= (r.y - r.h) as f32
            {
                return Some((w.id, i));
            }
        }
    }
    None
}

/// `ai-objectives.md` §2.2 step 3: the tanks in the welders are empty; the
/// mechanic changes the one in its welder and welds the breach.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_welder_without_fuel_gets_a_new_tank() {
    let (fixed, d, _) = weld_bilge_breach_with(0, true);
    assert!(fixed.is_some(), "not welded, damage {d}");
}

/// `ai-objectives.md` §20.1 as an order: the mechanic fetches a welder and
/// welds a bilge breach shut.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn mechanic_fixes_a_leak_when_ordered() {
    // §2.3: once the gap is gone the bot keeps welding the section below 0.1
    // and says the leak-fixed line, unless the loop's own target refresh
    // drops the fix-leak first (quirk: welding then stops below 20 without a
    // line). Which one happens depends on timing, so at least one of the
    // seeds must show the full weld.
    let mut full = false;
    for seed in [0u32, 1, 2] {
        let (fixed, d, lines) = weld_bilge_breach(seed);
        let ids: Vec<&str> = lines.iter().map(|l| l.identifier.as_str()).collect();
        eprintln!("seed {seed}: gap removed at tick {fixed:?}, damage {d}, lines {ids:?}");
        assert!(
            fixed.is_some(),
            "seed {seed}: the breach was not welded (damage {d})"
        );
        assert!(d < 20.0, "seed {seed}: welding stopped at {d}");
        let report = lines
            .iter()
            .find(|l| l.identifier.starts_with("OrderDialog.report"));
        if let Some(r) = report {
            assert!(r.hull.is_some(), "{r:?}");
        }
        if d >= 0.1 {
            continue;
        }
        full = true;
        // The leak line names the bilge (`[roomname]` from the line's hull).
        let fixed_line = lines
            .iter()
            .find(|l| l.identifier == "DialogLeaksFixed" || l.identifier == "DialogLeakFixed")
            .unwrap_or_else(|| panic!("no leak-fixed line: {lines:?}"));
        assert!(fixed_line.hull.is_some(), "{fixed_line:?}");
    }
    assert!(full, "no seed welded the section below 0.1");
}

/// One ordered bilge-breach weld: the tick the gap went away, the section
/// damage 2 s later and the AI lines.
fn weld_bilge_breach(seed: u32) -> (Option<u32>, f32, Vec<abyssal_sim::sim::ai::AiLine>) {
    weld_bilge_breach_with(seed, false)
}

/// The same; `dry` empties the tanks that are in welders first.
fn weld_bilge_breach_with(
    seed: u32,
    dry: bool,
) -> (Option<u32>, f32, Vec<abyssal_sim::sim::ai::AiLine>) {
    let (mut sim, crew) = humpback_seeded(true, seed);
    if dry {
        let mut tanks = 0;
        for (_, welder) in items_tagged(&sim, "weldingequipment") {
            for t in abyssal_sim::sim::ai::items::contained(sim.world(), welder) {
                let id = sim.world().get::<GameId>(t).expect("id").0;
                assert!(sim.set_item_condition(id, 0.0));
                tanks += 1;
            }
        }
        assert!(tanks > 0, "no welder with a tank aboard");
    }
    let captain = crew[0];
    let mechanic = member(&sim, &crew, "mechanic");
    let o = offset(&sim);
    let (wall, section) =
        wall_section_at(&sim, [-16.0 + o[0], -454.0 + o[1] - 20.0]).expect("bilge shell");
    for _ in 0..30 {
        sim.tick();
    }
    assert!(sim.damage_wall_section(wall, section, 90.0, None));
    sim.tick();
    let damaged = sim.wall(wall).expect("wall").sections[section].damage;
    assert!(damaged > 50.0);
    assert!(
        sim.wall(wall).expect("wall").sections[section]
            .gap
            .is_some(),
        "no breach"
    );
    give(&mut sim, mechanic, captain, "fixleaks", "", None);
    let mut fixed = None;
    let mut lines = Vec::new();
    for t in 0..60 * 120 {
        sim.tick();
        lines.extend(sim.take_ai_lines());
        // The breach gap is removed below 10 % of the wall's health
        // (`wall-damage.md` §6).
        if fixed.is_none()
            && sim.wall(wall).expect("wall").sections[section]
                .gap
                .is_none()
        {
            fixed = Some(t);
        }
        // Welding goes on after the gap is gone (§2.3): up to 2 s more.
        if fixed.is_some_and(|f| t > f + 120) {
            break;
        }
    }
    let d = sim.wall(wall).expect("wall").sections[section].damage;
    (fixed, d, lines)
}

/// The engineer, ordered to operate the reactor, walks to it and powers it
/// up (`ai-objectives.md` §5.3).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn engineer_operates_the_reactor_when_ordered() {
    let (mut sim, crew) = humpback(false);
    let captain = crew[0];
    let engineer = member(&sim, &crew, "engineer");
    let reactor = {
        let world = sim.world();
        world
            .resource::<EntityOrder>()
            .items
            .iter()
            .find(|&&e| world.get::<ReactorState>(e).is_some())
            .and_then(|&e| world.get::<GameId>(e).map(|g| g.0))
            .expect("reactor")
    };
    for _ in 0..30 {
        sim.tick();
    }
    assert!(!sim.reactor(reactor).expect("reactor").power_on);
    give(
        &mut sim,
        engineer,
        captain,
        "operatereactor",
        "powerup",
        Some(reactor),
    );
    let mut on = None;
    for t in 0..60 * 60 {
        sim.tick();
        if t % 300 == 0 {
            eprintln!(
                "t {:>3}s engineer {:?} {:?}",
                t / 60,
                position(&sim, engineer),
                sim.ai_objective(engineer).map(|o| o.identifier)
            );
        }
        if sim.reactor(reactor).is_some_and(|r| r.power_on) {
            on = Some(t);
            break;
        }
    }
    eprintln!("reactor on at tick {on:?}");
    assert!(on.is_some(), "the engineer did not power up the reactor");
    let ob = sim.ai_objective(engineer).expect("objective");
    assert_eq!(ob.identifier, "operatereactor");
    assert!(ob.is_order);
}

/// Without problems the bots end up idle (the crew list's idle icon,
/// `crew-and-orders.md` §4.4) and wander; the controlled captain has no AI
/// objective shown.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn idle_crew_wanders() {
    let (mut sim, crew) = humpback(true);
    let engineer = member(&sim, &crew, "engineer");
    let mechanic = member(&sim, &crew, "mechanic");
    let start = [position(&sim, engineer), position(&sim, mechanic)];
    let mut moved = [0.0f32; 2];
    for t in 0..60 * 90 {
        sim.tick();
        for (k, id) in [engineer, mechanic].into_iter().enumerate() {
            let p = position(&sim, id);
            moved[k] = moved[k].max((p[0] - start[k][0]).abs());
        }
        if t % 600 == 0 {
            eprintln!(
                "t {:>2}s engineer {:?} mechanic {:?}",
                t / 60,
                sim.ai_objective(engineer)
                    .map(|o| (o.identifier, o.priority)),
                sim.ai_objective(mechanic)
                    .map(|o| (o.identifier, o.priority))
            );
        }
    }
    eprintln!("moved {moved:?}");
    for id in [engineer, mechanic] {
        let o = sim.ai_objective(id).expect("objective");
        assert_eq!(o.identifier, "idle", "{o:?}");
    }
    assert!(moved.iter().any(|m| *m > 50.0), "nobody walked: {moved:?}");
}

fn items_tagged(sim: &Simulation, tag: &str) -> Vec<(EntityId, bevy_ecs::entity::Entity)> {
    let world = sim.world();
    world
        .resource::<EntityOrder>()
        .items
        .iter()
        .filter(|&&e| abyssal_sim::sim::ai::items::has_tag(world, e, tag))
        .filter_map(|&e| world.get::<GameId>(e).map(|g| (g.0, e)))
        .collect()
}

fn condition_pct(sim: &Simulation, e: bevy_ecs::entity::Entity) -> f32 {
    abyssal_sim::sim::ai::items::condition_pct(sim.world(), e)
}

/// `ai-objectives.md` §4.1: once a bot repairs an item, the repair threshold
/// no longer applies to it: a junction box reported at 39 % is repaired to
/// 100 % (Completed, no Stopped before) and leaves the reported sets.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn reported_junction_box_is_repaired_to_full() {
    use abyssal_sim::sim::repair::RepairEvent;
    let (mut sim, crew) = humpback(true);
    let captain = crew[0];
    let engineer = member(&sim, &crew, "engineer");
    for _ in 0..60 {
        sim.tick();
    }
    let eng_hull = sim.member_state(engineer).and_then(|m| m.hull);
    let jbs = items_tagged(&sim, "junctionbox");
    let hull_of = |sim: &Simulation, e| {
        abyssal_sim::sim::ai::objectives::item_hull(sim.world(), e)
            .and_then(|h| sim.world().get::<GameId>(h).map(|g| g.0))
    };
    let (jb, jb_e) = jbs
        .iter()
        .copied()
        .find(|&(_, e)| hull_of(&sim, e) == eng_hull)
        .or_else(|| jbs.first().copied())
        .expect("junction box");
    let max = sim
        .world()
        .get::<abyssal_sim::sim::ItemCondition>(jb_e)
        .expect("condition")
        .max;
    assert!(sim.set_item_condition(jb, 0.39 * max));
    let hull = hull_of(&sim, jb_e).expect("hull");
    let prefab = sim
        .order_prefabs()
        .get("reportbrokendevices")
        .cloned()
        .expect("report");
    let mut report = Order::new(prefab);
    report.giver = Some(captain);
    report.target = OrderTarget::Entity(hull);
    assert!(sim.issue_order(None, report, "", true));
    let mut events = Vec::new();
    let mut done = None;
    for t in 0..60 * 300 {
        sim.tick();
        for ev in sim.take_repair_events() {
            match &ev {
                RepairEvent::Stopped { item, .. } | RepairEvent::Completed { item, .. }
                    if *item == jb =>
                {
                    events.push((t, ev.clone()));
                }
                _ => {}
            }
        }
        if condition_pct(&sim, jb_e) >= 100.0 {
            done = Some(t);
            break;
        }
    }
    eprintln!(
        "junction box {jb:?} at {:.1} % (tick {done:?}), events {events:?}",
        condition_pct(&sim, jb_e)
    );
    assert!(
        done.is_some(),
        "not repaired to full: {:.1} %",
        condition_pct(&sim, jb_e)
    );
    // The repairable stops its fixer right after completing (same update):
    // no Stopped may come before the Completed.
    let completed = events
        .iter()
        .position(|(_, e)| matches!(e, RepairEvent::Completed { .. }))
        .expect("Completed");
    assert!(
        !events[..completed]
            .iter()
            .any(|(_, e)| matches!(e, RepairEvent::Stopped { .. })),
        "stopped before full: {events:?}"
    );
    for _ in 0..120 {
        sim.tick();
    }
    let reported = sim
        .world()
        .resource::<abyssal_sim::sim::ai::Reported>()
        .0
        .values()
        .any(|v| v.contains(&jb_e));
    assert!(!reported, "the repaired item is still reported");
}

/// `ai-objectives.md` §5.3: the engineer refuels the reactor from the
/// supplies when the rod runs out (one rod lasts ≈ 1110 s).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn engineer_refuels_the_reactor() {
    let (mut sim, _) = humpback(true);
    let reactor = sim.snapshot().reactors.first().expect("reactor").id;
    let rods_at_start = |sim: &Simulation| {
        let world = sim.world();
        let e = abyssal_sim::sim::ai::items::entity_of(world, reactor).expect("reactor");
        abyssal_sim::sim::ai::items::contained(world, e)
    };
    let first = rods_at_start(&sim);
    eprintln!("rods at start {first:?}");
    let mut dark = 0u32;
    let mut longest_dark = 0u32;
    for t in 0..60 * 1300 {
        sim.tick();
        if t % 60 == 0 {
            let r = sim.snapshot().reactors.into_iter().next().expect("reactor");
            if r.output <= 0.0 && r.load > 0.0 {
                dark += 1;
                longest_dark = longest_dark.max(dark);
            } else {
                dark = 0;
            }
            if t % (60 * 100) == 0 {
                eprintln!(
                    "t {:>4}s output {:.0} load {:.0} rods {:?}",
                    t / 60,
                    r.output,
                    r.load,
                    rods_at_start(&sim)
                );
            }
        }
    }
    let now = rods_at_start(&sim);
    let r = sim.snapshot().reactors.into_iter().next().expect("reactor");
    eprintln!(
        "rods at 1300 s {now:?}, output {:.0}, load {:.0}, longest dark {longest_dark} s",
        r.output, r.load
    );
    assert!(
        now.iter().any(|i| !first.contains(i)),
        "no new rod was loaded"
    );
    assert!(
        r.output >= r.load - 1.0,
        "output {} < load {}",
        r.output,
        r.load
    );
    assert!(longest_dark <= 30, "dark for {longest_dark} s");
}

/// Different unsynced seeds draw different wear delays (the viewer seeds
/// from the clock unless `--seed`).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn unsynced_seed_changes_wear_delays() {
    let delays = |seed| {
        let (sim, _) = humpback_seeded(true, seed);
        let world = sim.world();
        world
            .resource::<EntityOrder>()
            .items
            .iter()
            .filter_map(|&e| world.get::<abyssal_sim::sim::repair::ItemRepair>(e))
            .flat_map(|r| r.units.iter().map(|u| u.deterioration_timer))
            .collect::<Vec<f32>>()
    };
    let a = delays(1);
    let b = delays(2);
    assert!(!a.is_empty());
    assert_ne!(a, b);
    assert_eq!(a, delays(1), "the same seed must reproduce");
}

/// `ai-human.md` §13: an Active-idle bot changes hulls (new targets every
/// 40–60 s). The target is a weighted random pick that may be the current
/// hull again, so the check runs over three seeds and needs most of them.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn active_idle_bot_visits_several_hulls() {
    let mut moved = 0;
    for seed in 0..3u32 {
        let (mut sim, crew) = humpback_seeded(true, seed);
        let mechanic = member(&sim, &crew, "mechanic");
        let mut hulls = Vec::new();
        for t in 0..60 * 600 {
            sim.tick();
            if t % 60 == 0
                && let Some(h) = sim.member_state(mechanic).and_then(|m| m.hull)
                && !hulls.contains(&h)
            {
                hulls.push(h);
            }
        }
        eprintln!("seed {seed}: the mechanic visited {hulls:?}");
        if hulls.len() >= 2 {
            moved += 1;
        }
    }
    assert!(
        moved >= 2,
        "the mechanic stayed in one hull on {} seeds",
        3 - moved
    );
}

/// The available fuel of the (first) reactor.
fn reactor_fuel(sim: &Simulation) -> f32 {
    let world = sim.world();
    world
        .resource::<EntityOrder>()
        .items
        .iter()
        .find_map(|&e| world.get::<ReactorState>(e).map(|r| r.available_fuel))
        .unwrap_or(0.0)
}

/// The audit setup (`play --sub Humpback --reactor-on`, crew AI) for 30
/// minutes, asserting what the original guarantees (`ai-human.md` §4.7,
/// §5.6): the reactor stays fuelled and powered, items the crew saw and
/// finished repairing are repaired, and the gear logic does not lock up.
/// Unseen rooms (and the junction boxes in them) may stay unrepaired, and
/// an idle-only crew may keep moving between 569 and 571 with every other
/// hull stale-unsafe, as in the original.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR); long"]
fn humpback_thirty_minutes_maintained() {
    let (mut sim, crew) = humpback_seeded(true, 7);
    let mut longest_dark = 0u32;
    let mut dark = 0u32;
    let mut visited: Vec<(EntityId, EntityId)> = Vec::new();
    let ladder399 = abyssal_sim::sim::ai::items::entity_of(sim.world(), EntityId(399));
    let mut ladder_users: Vec<(u64, EntityId)> = Vec::new();
    let mut door_open_ticks = 0u32;
    // Items ever reported, and per bot the current run of ticks with a
    // diving-gear search in its current objective's tree.
    let mut reported_now: Vec<bevy_ecs::entity::Entity> = Vec::new();
    // Items that left the reported sets, with their condition then, and
    // whether they reached full condition afterwards.
    let mut left: Vec<(bevy_ecs::entity::Entity, f32, bool)> = Vec::new();
    let mut gear_run = vec![0u32; crew.len()];
    let mut longest_gear_run = 0u32;
    for t in 0..60 * 1800 {
        sim.tick();
        {
            let world = sim.world();
            let mut now: Vec<bevy_ecs::entity::Entity> = world
                .resource::<abyssal_sim::sim::ai::Reported>()
                .0
                .values()
                .flatten()
                .copied()
                .collect();
            now.sort();
            now.dedup();
            for &i in &reported_now {
                if !now.contains(&i)
                    && world
                        .get::<abyssal_sim::sim::repair::ItemRepair>(i)
                        .is_some()
                {
                    left.push((i, condition_pct(&sim, i), false));
                }
            }
            reported_now = now;
            for l in left.iter_mut() {
                l.2 |= condition_pct(&sim, l.0) > 99.0;
            }
            let ais = world.resource::<abyssal_sim::sim::ai::HumanAis>();
            for (k, &c) in crew.iter().enumerate().skip(1) {
                let e = entity(&sim, c);
                let searching = ais
                    .0
                    .get(&e)
                    .and_then(|ctl| ctl.manager.current_objective())
                    .is_some_and(|cur| {
                        let mut all = Vec::new();
                        cur.walk(&mut all);
                        all.iter().any(|o| o.identifier == "find diving gear")
                    });
                gear_run[k] = if searching { gear_run[k] + 1 } else { 0 };
                longest_gear_run = longest_gear_run.max(gear_run[k]);
            }
        }
        if sim
            .snapshot()
            .doors
            .iter()
            .any(|d| d.id == EntityId(265) && d.amount > 0.9)
        {
            door_open_ticks += 1;
        }
        for &c in &crew[1..] {
            let on = abyssal_sim::sim::ai::items::entity_of(sim.world(), c)
                .and_then(|e| {
                    sim.world()
                        .get::<abyssal_sim::sim::interaction::Interactor>(e)
                })
                .is_some_and(|st| st.secondary.is_some() && st.secondary == ladder399);
            if on
                && ladder_users
                    .last()
                    .is_none_or(|&(lt, lc)| lc != c || t > lt + 600)
            {
                ladder_users.push((t, c));
            }
        }
        if t % 60 == 0 {
            for &c in &crew[1..] {
                if let Some(h) = sim.member_state(c).and_then(|m| m.hull)
                    && !visited.contains(&(c, h))
                {
                    visited.push((c, h));
                }
            }
            if t % (60 * 60) == 0 {
                let r = sim.snapshot().reactors.into_iter().next().expect("reactor");
                let objs: Vec<_> = crew[1..]
                    .iter()
                    .map(|&c| {
                        let h = sim.member_state(c).and_then(|m| m.hull);
                        let ox = h.and_then(|h| sim.hull_oxygen_fraction(h));
                        let conscious = sim
                            .world()
                            .get::<abyssal_sim::sim::characters::Character>(entity(&sim, c))
                            .is_some_and(|ch| ch.alive && !ch.incapacitated);
                        (
                            sim.ai_objective(c)
                                .map(|o| (o.identifier, o.priority as i32)),
                            h.map(|h| h.0),
                            ox.map(|x| (x * 100.0) as i32),
                            conscious,
                            worn_gear(&sim, c),
                        )
                    })
                    .collect();
                eprintln!(
                    "t {:>4}s reactor on {} out {:.0} load {:.0} fission {:.0} fuel {:.0} | {objs:?}",
                    t / 60,
                    r.power_on,
                    r.output,
                    r.load,
                    r.fission_rate,
                    reactor_fuel(&sim)
                );
            }
            // The reactor is unfuelled (reachable in engineering 569).
            if reactor_fuel(&sim) <= 0.0 {
                dark += 1;
                longest_dark = longest_dark.max(dark);
            } else {
                dark = 0;
            }
        }
    }
    let world = sim.world();
    let mut rows = Vec::new();
    for &e in &world.resource::<EntityOrder>().items {
        if world
            .get::<abyssal_sim::sim::repair::ItemRepair>(e)
            .is_none()
        {
            continue;
        }
        let id = abyssal_sim::sim::ai::items::identifier(world, e).unwrap_or_default();
        let g = world.get::<GameId>(e).map(|g| g.0.0).unwrap_or(0);
        let hull = abyssal_sim::sim::ai::objectives::item_hull(world, e);
        let wet = hull
            .and_then(|h| world.get::<abyssal_sim::sim::HullState>(h))
            .is_some_and(|h| h.is_wet_room);
        if id.contains("junctionbox") {
            let hid = hull.and_then(|h| world.get::<GameId>(h).map(|g| g.0));
            eprintln!("jb {g} in hull {hid:?} (wet room {wet})");
        }
        rows.push((id, g, condition_pct(&sim, e), wet));
    }
    rows.sort_by(|a, b| a.2.total_cmp(&b.2));
    for (id, g, c, _) in rows.iter().take(25) {
        eprintln!("{id:>24} {g:>5} {c:6.1} %");
    }
    let r = sim.snapshot().reactors.into_iter().next().expect("reactor");
    eprintln!(
        "reactor output {:.0} load {:.0}, longest without fuel {longest_dark} s",
        r.output, r.load
    );
    eprintln!("visited {visited:?}");
    eprintln!("ladder 399 grabbed (tick, bot): {ladder_users:?}");
    eprintln!("door 265 open for {door_open_ticks} ticks");
    for &c in &crew[1..] {
        eprintln!("{c:?} objective {:?}", sim.ai_objective(c));
    }
    eprintln!(
        "longest diving-gear search {:.1} s",
        longest_gear_run as f32 / 60.0
    );
    // The reactor (in engineering, reachable) stays fuelled and on. The
    // grid may still go dark when junction boxes in unseen rooms break
    // (§5.6).
    assert!(r.power_on, "the reactor was switched off");
    assert!(reactor_fuel(&sim) > 0.0, "the reactor ran out of fuel");
    assert!(
        longest_dark < 120,
        "the reactor was without fuel for {longest_dark} s"
    );
    // Seen items: a reported item leaves the reported sets when its repair
    // completes (`ai-objectives.md` §4.1: repairs run to full).
    for &i in &reported_now {
        let id = sim.world().get::<GameId>(i).map(|g| g.0.0);
        eprintln!("still reported: {id:?} at {:.1} %", condition_pct(&sim, i));
    }
    // An item also leaves them when another bot seems to repair it
    // (completed for this one, `ai-objectives.md` §4.2): it must then reach
    // full condition later, or be under repair when the test ends.
    for &(i, pct, full_later) in &left {
        let id = sim.world().get::<GameId>(i).map(|g| g.0.0);
        let now = condition_pct(&sim, i);
        eprintln!("repaired: {id:?} at {pct:.1} % (full later: {full_later}, now {now:.1} %)");
        assert!(
            pct > 99.0 || full_later || now > pct + 1.0,
            "reported item {id:?} left the reports at {pct:.1} % and was never repaired"
        );
    }
    eprintln!("{} reported items repaired", left.len());
    // No lock-up in the gear logic: no bot keeps a diving-gear search going
    // for two minutes.
    assert!(
        longest_gear_run < 60 * 120,
        "a diving-gear search ran for {:.0} s",
        longest_gear_run as f32 / 60.0
    );
}

/// `ai-human.md` §5.6: the motion sensor 349 → OR 389 → door 265 chain
/// only closes the door (the gate's empty chosen output sends nothing), so
/// the door stays closed for a character in the sensor zone; once a
/// character opens it, a bot in engineering sees the airlock access 568
/// through the open gap and reports JB 367.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn door_265_opens_and_jb_367_is_reported() {
    let (mut sim, crew) = humpback_seeded(true, 7);
    let captain = crew[0];
    let mechanic = member(&sim, &crew, "mechanic");
    let o = offset(&sim);
    let world_origin = |sim: &Simulation| {
        // Sub-local → world: the captain's snapshot position minus its local
        // position is not available; use the hull frame of sub 0.
        abyssal_sim::sim::ai::body::origin(sim.world(), Some(0))
    };
    let jb = abyssal_sim::sim::ai::items::entity_of(sim.world(), EntityId(367)).expect("jb 367");
    let max = sim
        .world()
        .get::<abyssal_sim::sim::ItemCondition>(jb)
        .expect("cond")
        .max;
    assert!(sim.set_item_condition(EntityId(367), 0.3 * max));
    for _ in 0..60 {
        sim.tick();
    }
    let door = |sim: &Simulation| {
        sim.snapshot()
            .doors
            .into_iter()
            .find(|d| d.id == EntityId(265))
            .expect("door 265")
    };
    assert!(!door(&sim).open, "door 265 starts closed");
    // The captain (no AI) stands in the sensor zone, engineering floor:
    // motion sensor 349 detects him (minimum velocity 0), but OR 389 is
    // saved with `Output=""`, so the chain sends nothing while someone is
    // detected and only closes the door 4 s after the last detection
    // (`ai-human.md` §5.6). The door stays closed.
    let w = world_origin(&sim);
    let at = |x: f32, y: f32| [x + o[0] + w[0], y + o[1] + w[1]];
    assert!(sim.teleport_character(captain, at(470.0, -215.0)));
    let detected = |sim: &Simulation| {
        let world = sim.world();
        let e = abyssal_sim::sim::ai::items::entity_of(world, EntityId(349)).expect("sensor");
        world
            .get::<abyssal_sim::sim::signals::logic::LogicParts>(e)
            .is_some_and(|lp| format!("{lp:?}").contains("detected: true"))
    };
    let mut seen_detection = false;
    for _ in 0..120 {
        sim.tick();
        seen_detection |= detected(&sim);
        assert!(door(&sim).amount < 1.0, "the sensor chain opened door 265");
    }
    assert!(
        seen_detection,
        "motion sensor 349 did not detect the captain"
    );
    // A character uses the door (as a bot whose path goes through it
    // would); with the captain still detected the chain keeps it open.
    let d = door(&sim);
    let p = sim
        .world()
        .get::<abyssal_sim::sim::LocalRect>(
            abyssal_sim::sim::ai::items::entity_of(sim.world(), d.id).expect("door"),
        )
        .map(|r| r.0.center())
        .expect("rect");
    assert_eq!(
        sim.toggle_door_at([p[0] + w[0], p[1] + w[1]], 5.0),
        Some(true)
    );
    for _ in 0..60 {
        sim.tick();
    }
    assert!(door(&sim).amount >= 1.0);
    // The mechanic in engineering near the door sees 568 and reports 367.
    assert!(sim.teleport_character(mechanic, at(250.0, -215.0)));
    let hull568 = EntityId(568);
    let mut seen = None;
    let mut reported = None;
    for t in 0..60 * 4 {
        sim.tick();
        if seen.is_none() && sim.ai_visible_hulls(mechanic).contains(&hull568) {
            seen = Some(t);
        }
        let rep = sim
            .world()
            .resource::<abyssal_sim::sim::ai::Reported>()
            .0
            .values()
            .any(|v| v.contains(&jb));
        if rep {
            reported = Some(t);
            break;
        }
    }
    eprintln!(
        "mechanic sees {:?}; 568 seen at {seen:?}, JB 367 reported at {reported:?}",
        sim.ai_visible_hulls(mechanic)
    );
    assert!(
        seen.is_some(),
        "hull 568 never visible through the open door"
    );
    assert!(reported.is_some(), "JB 367 was not reported");
}

/// A bot that keeps steering while its position stays within a small box
/// (pressing into an obstacle, or turning back and forth in place).
#[derive(Debug, Default, Clone)]
struct StuckWatch {
    window: Vec<([f32; 2], f32)>,
}

impl StuckWatch {
    /// Feeds one sample (position, target movement x); true when, over the
    /// last 10 s, the bot moved less than 40 px while steering at least half
    /// of the samples.
    fn feed(&mut self, p: [f32; 2], tm_x: f32) -> bool {
        self.window.push((p, tm_x));
        if self.window.len() > 20 {
            self.window.remove(0);
        }
        if self.window.len() < 20 {
            return false;
        }
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for (q, _) in &self.window {
            for k in 0..2 {
                lo[k] = lo[k].min(q[k]);
                hi[k] = hi[k].max(q[k]);
            }
        }
        let steering = self.window.iter().filter(|(_, x)| x.abs() > 0.3).count();
        hi[0] - lo[0] < 40.0 && hi[1] - lo[1] < 40.0 && steering >= 10
    }
}

fn target_movement_x(sim: &Simulation, id: EntityId) -> f32 {
    abyssal_sim::sim::ai::items::entity_of(sim.world(), id)
        .and_then(|e| sim.world().get::<abyssal_sim::sim::characters::Ragdoll>(e))
        .map_or(0.0, |r| r.target_movement.x)
}

/// User report: bots walk into a corner and cannot get out, or turn back and
/// forth in place. No bot may steer for 10 s without moving.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR); long"]
fn bots_do_not_get_stuck() {
    let mut problems = Vec::new();
    for seed in [3u32, 11, 29, 47] {
        let (mut sim, crew) = humpback_seeded(true, seed);
        let mut watches = vec![StuckWatch::default(); crew.len()];
        for t in 0..60 * 600 {
            sim.tick();
            if t % 30 != 0 {
                continue;
            }
            for (k, &c) in crew.iter().enumerate().skip(1) {
                let p = position(&sim, c);
                if watches[k].feed(p, target_movement_x(&sim, c)) {
                    let o = sim.ai_objective(c).map(|o| o.identifier);
                    let hull = sim.member_state(c).and_then(|m| m.hull);
                    problems.push((seed, t / 60, c, p, hull, o));
                    watches[k] = StuckWatch::default();
                }
            }
        }
    }
    for p in &problems {
        eprintln!(
            "stuck: seed {} t {}s bot {:?} at {:?} hull {:?} objective {:?}",
            p.0, p.1, p.2, p.3, p.4, p.5
        );
    }
    assert!(problems.is_empty(), "{} stuck episodes", problems.len());
}

fn lines_of(sim: &mut Simulation, who: EntityId) -> Vec<String> {
    sim.take_ai_lines()
        .into_iter()
        .filter(|l| l.speaker == who)
        .map(|l| l.identifier)
        .collect()
}

/// `ai-human.md` §6.5: the player hits a crew bot above minor (10 for the
/// same team): the bot retreats, says the line, and never fights back.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn player_hit_makes_bot_retreat_and_complain() {
    use abyssal_sim::sim::ai::objectives::combat::Mode;
    let (mut sim, crew) = humpback(true);
    let captain = crew[0];
    let mechanic = member(&sim, &crew, "mechanic");
    for _ in 0..60 {
        sim.tick();
    }
    sim.take_ai_lines();
    sim.ai_report_attack(mechanic, Some(captain), 12.0);
    let mut lines = Vec::new();
    let mut modes = Vec::new();
    for _ in 0..60 * 15 {
        sim.tick();
        lines.extend(lines_of(&mut sim, mechanic));
        if let Some((enemy, mode)) = sim.ai_combat(mechanic)
            && !modes.contains(&(enemy, mode))
        {
            modes.push((enemy, mode));
        }
    }
    eprintln!(
        "lines {lines:?} combat {modes:?} now {:?}",
        sim.ai_combat(mechanic)
    );
    assert!(
        lines.iter().any(|l| l == "DialogAttackedByFriendly"),
        "{lines:?}"
    );
    assert_eq!(modes, vec![(captain, Mode::Retreat)]);
    // The retreat ends after the 10 s cool-down.
    assert!(sim.ai_combat(mechanic).is_none());
}

/// Welder touches (real damage below 1 each, below minor in all) get no
/// reaction.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn welder_touch_gets_no_reaction() {
    let (mut sim, crew) = humpback(true);
    let captain = crew[0];
    let mechanic = member(&sim, &crew, "mechanic");
    for _ in 0..60 {
        sim.tick();
    }
    sim.take_ai_lines();
    let mut lines = Vec::new();
    for t in 0..60 * 3 {
        // A few short touches, 3 damage in all: below the same-team minor
        // threshold 10 even summed over the attacker's history (§6.5 step 8;
        // continuous welding past 10 would make the bot retreat).
        if t % 30 == 0 {
            sim.ai_report_attack(mechanic, Some(captain), 0.5);
        }
        sim.tick();
        lines.extend(lines_of(&mut sim, mechanic));
        assert!(
            sim.ai_combat(mechanic).is_none(),
            "reacted to a welder touch"
        );
    }
    assert!(
        !lines
            .iter()
            .any(|l| l.to_ascii_lowercase().contains("attacked")),
        "{lines:?}"
    );
}

/// A monster attacks a bot: the bot fights or retreats by its job, and
/// witnesses in the sub are informed (`ai-human.md` §6.5 step 9, §6.6).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn monster_attack_makes_bots_react() {
    let (mut sim, crew, characters) = humpback_full(true, 5);
    let mechanic = member(&sim, &crew, "mechanic");
    let engineer = member(&sim, &crew, "engineer");
    for _ in 0..60 {
        sim.tick();
    }
    // Put the engineer next to the mechanic so it witnesses.
    let p = position(&sim, mechanic);
    assert!(sim.teleport_character(engineer, [p[0] + 60.0, p[1]]));
    let crawler = sim
        .spawn_character(&characters, "crawler", [p[0] - 120.0, p[1]])
        .expect("crawler");
    for _ in 0..30 {
        sim.tick();
    }
    // Whatever the crawler does, an attack on the mechanic is answered.
    sim.ai_report_attack(mechanic, Some(crawler), 15.0);
    let mut seen = (None, None);
    for _ in 0..60 * 5 {
        sim.tick();
        if seen.0.is_none() {
            seen.0 = sim.ai_combat(mechanic);
        }
        if seen.1.is_none() {
            seen.1 = sim.ai_combat(engineer);
        }
    }
    eprintln!("mechanic {:?}, engineer {:?}", seen.0, seen.1);
    let (enemy, _) = seen.0.expect("the mechanic did not react");
    assert_eq!(enemy, crawler);
    let (enemy, _) = seen.1.expect("the engineer (a witness) was not informed");
    assert_eq!(enemy, crawler);
}

// ---------------------------------------------------------------------------
// Diving gear and per-bot hull safety (`ai-human.md` §4.4, §7, §14;
// `ai-objectives.md` §12).

fn entity(sim: &Simulation, id: EntityId) -> bevy_ecs::entity::Entity {
    abyssal_sim::sim::ai::items::entity_of(sim.world(), id).expect("entity")
}

/// The worn gear of a character: (suit worn, mask worn).
fn worn_gear(sim: &Simulation, id: EntityId) -> (bool, bool) {
    let world = sim.world();
    let e = entity(sim, id);
    let worn = abyssal_sim::sim::ai::items::worn(world, e);
    let has = |tag: &str| {
        worn.iter()
            .any(|&i| abyssal_sim::sim::ai::items::has_tag(world, i, tag))
    };
    (has("deepdiving"), has("lightdiving"))
}

/// Sets every hull's oxygen to a percentage.
fn set_all_oxygen(sim: &mut Simulation, pct: f32) {
    let world = sim.world_mut();
    let hulls = world.resource::<EntityOrder>().hulls.clone();
    for h in hulls {
        if let Some(mut s) = world.get_mut::<abyssal_sim::sim::HullState>(h) {
            s.oxygen = s.volume() * pct / 100.0;
        }
    }
}

fn gear_inventory(sim: &Simulation) {
    let world = sim.world();
    for tag in ["deepdiving", "lightdiving", "oxygensource"] {
        let rows: Vec<_> = items_tagged(sim, tag)
            .into_iter()
            .map(|(id, e)| {
                let hull = abyssal_sim::sim::ai::objectives::item_hull(world, e)
                    .and_then(|h| world.get::<GameId>(h).map(|g| g.0.0));
                let root = abyssal_sim::sim::ai::items::root_of(world, e);
                (
                    id.0,
                    hull,
                    world.get::<GameId>(root).map(|g| g.0.0),
                    condition_pct(sim, e) as i32,
                )
            })
            .collect();
        eprintln!("{tag}: {rows:?}");
    }
}

/// Low oxygen everywhere: bots fetch masks (`ai-human.md` §7.1 step 2 asks
/// for a mask, not a suit); once the air is back the gear comes off
/// (§7.4).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn low_oxygen_brings_masks_and_safe_air_removes_them() {
    let (mut sim, crew) = humpback_seeded(true, 3);
    gear_inventory(&sim);
    for _ in 0..120 {
        sim.tick();
    }
    let bots: Vec<EntityId> = crew[1..].to_vec();
    let mut masked = Vec::new();
    for t in 0..60 * 90 {
        set_all_oxygen(&mut sim, 20.0);
        sim.tick();
        for &b in &bots {
            let (suit, mask) = worn_gear(&sim, b);
            if (suit || mask) && !masked.iter().any(|(x, _, _)| *x == b) {
                eprintln!("t {:>3}s {b:?} suit {suit} mask {mask}", t / 60);
                masked.push((b, suit, mask));
            }
        }
        if t % 600 == 0 {
            let objs: Vec<_> = bots
                .iter()
                .map(|&c| {
                    sim.ai_objective(c)
                        .map(|o| (o.identifier, o.priority as i32))
                })
                .collect();
            eprintln!("t {:>3}s {objs:?}", t / 60);
        }
        if masked.len() == bots.len() {
            break;
        }
    }
    let lines: Vec<String> = sim
        .take_ai_lines()
        .into_iter()
        .map(|l| l.identifier)
        .collect();
    eprintln!("lines {lines:?}");
    assert!(!masked.is_empty(), "nobody put on gear");
    assert!(
        masked.iter().all(|(_, suit, mask)| *mask && !*suit),
        "low oxygen asks for masks: {masked:?}"
    );
    // The air comes back: the masks come off.
    let mut off = Vec::new();
    for t in 0..60 * 60 {
        set_all_oxygen(&mut sim, 100.0);
        sim.tick();
        for &(b, _, _) in &masked {
            let (suit, mask) = worn_gear(&sim, b);
            if !suit && !mask && !off.contains(&b) {
                eprintln!("t {:>3}s {b:?} took the gear off", t / 60);
                off.push(b);
            }
        }
        if off.len() == masked.len() {
            break;
        }
    }
    assert_eq!(off.len(), masked.len(), "gear kept on in safe air");
}

/// A breach in the bilge opens Humpback's engineering area to the outside
/// (`ai-human.md` §7.1: an open (> 0.55) non-room-to-room gap among the
/// depth-5 connected hulls): bots there fetch suits, not masks.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn flooding_to_outside_brings_suits() {
    let (mut sim, crew) = humpback_seeded(true, 5);
    let o = offset(&sim);
    let (wall, section) =
        wall_section_at(&sim, [-16.0 + o[0], -454.0 + o[1] - 20.0]).expect("bilge shell");
    for _ in 0..60 {
        sim.tick();
    }
    for &c in &crew[1..] {
        eprintln!(
            "{c:?} in hull {:?}",
            sim.member_state(c).and_then(|m| m.hull)
        );
    }
    // Full damage: the breach opens to 0.75 (`wall-damage.md` §6.6).
    assert!(sim.damage_wall_section(wall, section, 1.0e6, None));
    sim.tick();
    let gap = sim.wall(wall).expect("wall").sections[section]
        .gap
        .expect("breach");
    let open = sim
        .world()
        .get::<abyssal_sim::sim::water::GapState>(gap)
        .map(|g| g.open);
    eprintln!("breach {gap:?} open {open:?}");
    let mut suited = Vec::new();
    let mut masked = Vec::new();
    for t in 0..60 * 120 {
        sim.tick();
        for &b in &crew[1..] {
            let (suit, mask) = worn_gear(&sim, b);
            if suit && !suited.contains(&b) {
                eprintln!("t {:>3}s {b:?} wears a suit", t / 60);
                suited.push(b);
            }
            if mask && !masked.contains(&b) {
                masked.push(b);
            }
        }
        if t % 600 == 0 {
            let objs: Vec<_> = crew[1..]
                .iter()
                .map(|&c| {
                    (
                        sim.ai_objective(c)
                            .map(|o| (o.identifier, o.priority as i32)),
                        sim.member_state(c).and_then(|m| m.hull),
                    )
                })
                .collect();
            eprintln!("t {:>3}s {objs:?}", t / 60);
        }
        if suited.len() == crew.len() - 1 {
            break;
        }
    }
    let lines: Vec<String> = sim
        .take_ai_lines()
        .into_iter()
        .map(|l| l.identifier)
        .collect();
    eprintln!("lines {lines:?}; masks {masked:?}");
    assert!(!suited.is_empty(), "nobody fetched a suit");
    assert!(
        masked.is_empty(),
        "a gap to outside asks for a suit: {masked:?}"
    );
}

/// §4.4: a suited and an unsuited bot in the same low-oxygen hull judge it
/// differently; the seeing bot's verdict is not copied.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn suited_and_unsuited_bots_judge_low_oxygen_differently() {
    let (mut sim, crew) = humpback_seeded(true, 3);
    let (a, b) = (crew[1], crew[2]);
    for _ in 0..60 {
        sim.tick();
    }
    // Bot a puts on the suit 1138 (with its tank) from the airlock locker.
    let ea = entity(&sim, a);
    let suit = entity(&sim, EntityId(1138));
    assert!(abyssal_sim::sim::ai::items::take_and_equip(
        sim.world_mut(),
        ea,
        suit,
        true
    ));
    assert_eq!(worn_gear(&sim, a), (true, false));
    // Both stand in the same hull.
    let p = position(&sim, a);
    assert!(sim.teleport_character(b, [p[0] + 40.0, p[1]]));
    for _ in 0..30 {
        sim.tick();
    }
    let hull = sim.member_state(a).and_then(|m| m.hull).expect("hull a");
    assert_eq!(sim.member_state(b).and_then(|m| m.hull), Some(hull));
    let hull_e = entity(&sim, hull);
    let unsafe_for = |sim: &Simulation, bot: EntityId| {
        let e = entity(sim, bot);
        sim.world()
            .resource::<abyssal_sim::sim::ai::HumanAis>()
            .0
            .get(&e)
            .is_some_and(|c| c.brain.unsafe_hulls.contains(&hull_e))
    };
    let mut seen = (false, false);
    for _ in 0..90 {
        if let Some(mut s) = sim
            .world_mut()
            .get_mut::<abyssal_sim::sim::HullState>(hull_e)
        {
            s.oxygen = s.volume() * 0.2;
        }
        sim.tick();
        seen.0 |= unsafe_for(&sim, a);
        seen.1 |= unsafe_for(&sim, b);
    }
    eprintln!("unsafe for suited {}, unsuited {}", seen.0, seen.1);
    assert!(!seen.0, "the suited bot ignores oxygen");
    assert!(seen.1, "the unsuited bot finds the hull unsafe");
}

/// A full breach in the bilge shell with no level (the sub sinks): the
/// fix-leak go-to reaches the leak and the leak is welded shut; no bot
/// stands still on an unfinished task for 10 s (`ai-objectives.md` §2.2:
/// the leak go-to measures from the aim source; `ai-human.md` §15.1: item
/// go-tos use the item's interact distance).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn bilge_breach_is_welded_without_stalls() {
    for seed in [5u32, 6] {
        let (mut sim, crew) = humpback_seeded(true, seed);
        let o = offset(&sim);
        let (wall, section) =
            wall_section_at(&sim, [-16.0 + o[0], -454.0 + o[1] - 20.0]).expect("bilge shell");
        for _ in 0..60 {
            sim.tick();
        }
        assert!(sim.damage_wall_section(wall, section, 1.0e6, None));
        sim.tick();
        let open = |sim: &Simulation| {
            sim.wall(wall).expect("wall").sections[section]
                .gap
                .is_some()
        };
        assert!(open(&sim), "no breach");
        let mut still: Vec<([f32; 2], String, u32)> =
            vec![([0.0; 2], String::new(), 0); crew.len()];
        let mut welded = None;
        for t in 0..60 * 120 {
            sim.tick();
            if welded.is_none() && !open(&sim) {
                welded = Some(t / 60);
            }
            if t % 30 != 0 {
                continue;
            }
            let o = offset(&sim);
            for (k, &c) in crew.iter().enumerate().skip(1) {
                let p = position(&sim, c);
                let p = [p[0] - o[0], p[1] - o[1]];
                let d = sim.ai_debug(c);
                let chain = d.split(" | ").next().unwrap_or("").to_owned();
                let s = &mut still[k];
                let busy = !chain.is_empty()
                    && !chain.starts_with("idle")
                    && !chain.ends_with("operateitem(0)")
                    && !chain.contains("operateitem(0)#");
                if busy && chain == s.1 && (p[0] - s.0[0]).hypot(p[1] - s.0[1]) < 5.0 {
                    s.2 += 1;
                    assert!(s.2 < 20, "seed {seed}: {c:?} stands still at {p:?}: {d}");
                } else {
                    *s = (p, chain, 0);
                }
            }
        }
        eprintln!("seed {seed}: breach welded at {welded:?} s");
        assert!(
            welded.is_some(),
            "seed {seed}: the bilge breach was not welded"
        );
    }
}

/// An engineer ordered to operate the reactor and then to repair
/// electrical devices stays at the reactor while nothing is broken and
/// leaves it for a broken junction box: an order sees its targets without
/// reports, and the newer order outranks the older one (`ai-human.md`
/// §11.9, §5.6).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn reactor_operator_repairs_when_also_ordered_to() {
    let (mut sim, crew) = humpback(true);
    let captain = crew[0];
    let engineer = member(&sim, &crew, "engineer");
    let reactor = {
        let world = sim.world();
        world
            .resource::<EntityOrder>()
            .items
            .iter()
            .find(|&&e| world.get::<ReactorState>(e).is_some())
            .and_then(|&e| world.get::<GameId>(e).map(|g| g.0))
            .expect("reactor")
    };
    for _ in 0..30 {
        sim.tick();
    }
    give(
        &mut sim,
        engineer,
        captain,
        "operatereactor",
        "powerup",
        Some(reactor),
    );
    give(&mut sim, engineer, captain, "repairelectrical", "", None);
    for _ in 0..60 * 20 {
        sim.tick();
    }
    let ob = sim.ai_objective(engineer).expect("objective");
    assert_eq!(ob.identifier, "operatereactor", "nothing to repair yet");
    let (jb, jb_e) = items_tagged(&sim, "junctionbox")[0];
    let max = sim
        .world()
        .get::<abyssal_sim::sim::ItemCondition>(jb_e)
        .expect("condition")
        .max;
    assert!(sim.set_item_condition(jb, 0.3 * max));
    let mut left = None;
    for t in 0..60 * 120 {
        sim.tick();
        if left.is_none()
            && sim
                .ai_objective(engineer)
                .is_some_and(|o| o.identifier == "repairelectrical")
        {
            left = Some(t);
        }
        if condition_pct(&sim, jb_e) >= 99.0 {
            break;
        }
    }
    eprintln!(
        "left the reactor at {left:?}, jb at {:.0} %",
        condition_pct(&sim, jb_e)
    );
    assert!(left.is_some(), "the engineer never left the reactor");
    assert!(
        condition_pct(&sim, jb_e) > 50.0,
        "the junction box was not repaired"
    );
}

/// Without orders: a bot that sees a broken junction box reports it (the
/// report line) and a crew bot with a repair job repairs it on its own
/// (`ai-human.md` §5.1–§5.6). The box is broken in the room of a bot, so
/// somebody sees it.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_seen_broken_device_is_reported_and_repaired() {
    let (mut sim, crew) = humpback(true);
    for _ in 0..120 {
        sim.tick();
    }
    let hulls: Vec<Option<EntityId>> = crew
        .iter()
        .skip(1)
        .map(|&c| sim.member_state(c).and_then(|m| m.hull))
        .collect();
    let hull_of = |sim: &Simulation, e| {
        abyssal_sim::sim::ai::objectives::item_hull(sim.world(), e)
            .and_then(|h| sim.world().get::<GameId>(h).map(|g| g.0))
    };
    let (jb, jb_e) = items_tagged(&sim, "junctionbox")
        .into_iter()
        .find(|&(_, e)| {
            let h = hull_of(&sim, e);
            h.is_some() && hulls.contains(&h)
        })
        .expect("a junction box in a bot's room");
    let max = sim
        .world()
        .get::<abyssal_sim::sim::ItemCondition>(jb_e)
        .expect("condition")
        .max;
    assert!(sim.set_item_condition(jb, 0.3 * max));
    let mut reported = None;
    let mut lines = Vec::new();
    for t in 0..60 * 180 {
        sim.tick();
        for l in sim.take_ai_lines() {
            if reported.is_none() && l.identifier == "OrderDialog.reportbrokendevices" {
                reported = Some(t);
            }
            lines.push(l.identifier);
        }
        if condition_pct(&sim, jb_e) >= 99.0 {
            break;
        }
    }
    eprintln!(
        "reported at {reported:?}, jb at {:.0} %, lines {lines:?}",
        condition_pct(&sim, jb_e)
    );
    assert!(
        reported.is_some(),
        "nobody reported the broken junction box"
    );
    assert!(
        condition_pct(&sim, jb_e) > 50.0,
        "nobody repaired the reported junction box"
    );
}

/// A crew bot in the flooded ballast tank (lethal-pressure flag set, so it
/// does not go for diving gear first, `ai-human.md` §14.3 step 2) climbs
/// out through the hatch. With the Abyssal deviation
/// (`AiTweaks::crew_seeks_safe_hull`) it walks to a safe hull found by the
/// best-hull search; the original's crew rule (§23 item 1) finds none.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn bot_leaves_a_flooded_ballast_tank() {
    let run = |seek: bool| {
        let (mut sim, crew) = humpback(true);
        sim.set_crew_seeks_safe_hull(seek);
        let mechanic = member(&sim, &crew, "mechanic");
        for _ in 0..60 {
            sim.tick();
        }
        // The port ballast pump room (hull 566, `ai-pathfinding.md` §12.1).
        let o = offset(&sim);
        assert!(sim.teleport_character(mechanic, [1615.0 + o[0], -223.0 + o[1]]));
        let ballast =
            abyssal_sim::sim::ai::items::entity_of(sim.world(), EntityId(566)).expect("566");
        let mut seen_goto = false;
        for t in 0..60 * 40 {
            if let Some(mut s) = sim
                .world_mut()
                .get_mut::<abyssal_sim::sim::HullState>(ballast)
            {
                s.water = s.volume();
                // Below the knock-out pressure (80), above 0.
                s.lethal = 1.0;
            }
            sim.tick();
            seen_goto |= sim
                .ai_debug(mechanic)
                .starts_with("find safety(100) > goto");
            let h = sim.member_state(mechanic).and_then(|m| m.hull);
            if h.is_some_and(|h| h != EntityId(566)) {
                return (Some(t), seen_goto);
            }
        }
        (None, seen_goto)
    };
    let on = run(true);
    let off = run(false);
    eprintln!("left the ballast (tick, safe-hull go-to): tweak {on:?}, original {off:?}");
    assert!(on.0.is_some(), "the bot stayed in the flooded ballast tank");
    assert!(on.1, "the safe-hull search gave no go-to");
    assert!(!off.1, "the original rule found a hull");
}

/// Abyssal deviation (`AiTweaks::return_diving_gear`, `ai-human.md` §7.4):
/// a bot that no longer needs a suit puts it back into the locker it took
/// it from; with the original's rules it goes to the best-scoring container
/// (§7.5), which is another one here.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn bot_returns_a_suit_to_its_locker() {
    let run = |give_back: bool| {
        let (mut sim, crew) = humpback(true);
        sim.set_return_diving_gear(give_back);
        for _ in 0..60 {
            sim.tick();
        }
        let container_of = |sim: &Simulation, id: EntityId| {
            sim.world()
                .resource::<abyssal_sim::sim::inventory::Inventories>()
                .container_of(id)
        };
        let bot = crew[1];
        let (sid, se) = items_tagged(&sim, "deepdiving")
            .into_iter()
            .find(|&(id, _)| container_of(&sim, id).is_some_and(|c| !crew.contains(&c)))
            .expect("a suit in a locker");
        let from = container_of(&sim, sid).expect("locker");
        let be = entity(&sim, bot);
        assert!(abyssal_sim::sim::ai::items::take_and_equip(
            sim.world_mut(),
            be,
            se,
            true
        ));
        assert!(worn_gear(&sim, bot).0, "the suit is worn");
        for t in 0..60 * 60 {
            sim.tick();
            if t % 30 == 0
                && let Some(c) = container_of(&sim, sid)
            {
                return (from, Some(c));
            }
        }
        (from, container_of(&sim, sid))
    };
    let (from, to) = run(true);
    eprintln!("taken from {from:?}, returned to {to:?}");
    assert_eq!(to, Some(from), "the suit did not go back to its locker");
    let (from, to) = run(false);
    eprintln!("original rules: taken from {from:?}, stowed in {to:?}");
    assert!(to.is_some(), "the suit was not stowed");
}

/// `ai-objectives.md` §8.1: a bot speaks once of each character with small
/// wounds and never of itself (reported from play 2026-12-22).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn small_wounds_are_mentioned_once_and_never_ones_own() {
    let (mut sim, crew, characters) = humpback_full(true, 0);
    let doctor = recruit(&mut sim, &crew, &characters, "medicaldoctor");
    // Ordered, it looks at everybody, also at those it has not seen.
    give(&mut sim, doctor, crew[0], "rescue", "", None);
    for _ in 0..60 * 6 {
        sim.tick();
    }
    let burn = sim
        .affliction_prefabs()
        .and_then(|r| r.index("burn"))
        .expect("burn");
    let mut said = |who: EntityId| {
        sim.take_ai_lines();
        sim.damage_character(
            who,
            abyssal_sim::sim::characters::health::DamageTarget::Limb(0),
            &[abyssal_sim::sim::characters::health::AttackAffliction::new(
                burn, 3.0,
            )],
            0.0,
            1.0,
            None,
        );
        let mut speakers = Vec::new();
        for _ in 0..60 * 30 {
            sim.tick();
            speakers.extend(
                sim.take_ai_lines()
                    .into_iter()
                    .filter(|l| l.identifier == "dialogignoreminorinjuries")
                    .map(|l| l.speaker),
            );
        }
        speakers.sort();
        speakers
    };
    let own = said(doctor);
    assert!(
        !own.contains(&doctor),
        "the doctor spoke of itself: {own:?}"
    );
    let of_captain = said(crew[0]);
    assert!(of_captain.contains(&doctor), "{of_captain:?}");
    let mut once = of_captain.clone();
    once.dedup();
    assert_eq!(once, of_captain, "somebody repeated it");
}

/// A suit or a mask the player put on comes off once the player controls
/// somebody else (`ai-human.md` §7.4; reported from play 2026-12-22). The
/// player's own hand leaves no note of the locker it came from.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn gear_comes_off_after_the_player_switches_away() {
    // Also a bot at the helm, whose work is urgent (user, 2026-12-23).
    for (tag, helm) in [
        ("deepdiving", false),
        ("lightdiving", false),
        ("deepdiving", true),
        ("lightdiving", true),
    ] {
        let (mut sim, crew) = humpback(true);
        let (first, second) = (crew[0], crew[1]);
        let idle = Some(MovementInput::default());
        sim.set_controlled(Some(first));
        assert!(sim.set_character_input(first, idle));
        for _ in 0..60 {
            sim.tick();
        }
        let container_of = |sim: &Simulation, id: EntityId| {
            sim.world()
                .resource::<abyssal_sim::sim::inventory::Inventories>()
                .container_of(id)
        };
        let (gear, ge) = items_tagged(&sim, tag)
            .into_iter()
            .find(|&(id, _)| container_of(&sim, id).is_some_and(|c| !crew.contains(&c)))
            .expect("gear in a locker");
        let me = entity(&sim, first);
        assert!(abyssal_sim::sim::ai::items::take_and_equip(
            sim.world_mut(),
            me,
            ge,
            true
        ));
        sim.world_mut()
            .resource_mut::<abyssal_sim::sim::ai::GearOrigins>()
            .0
            .clear();
        for _ in 0..120 {
            sim.tick();
        }
        assert!(sim.set_character_input(first, None));
        sim.set_controlled(Some(second));
        assert!(sim.set_character_input(second, idle));
        if helm {
            let terminal = items_tagged(&sim, "navterminal")[0].0;
            give(
                &mut sim,
                first,
                second,
                "steer",
                "maintainposition",
                Some(terminal),
            );
        }
        let worn = |sim: &Simulation| {
            let (suit, mask) = worn_gear(sim, first);
            suit || mask
        };
        assert!(worn(&sim), "{tag}: worn");
        for t in 0..60 * 60 {
            sim.tick();
            if t % 300 == 0 {
                eprintln!("{tag} {gear:?} {}: {}", t / 60, sim.ai_debug(first));
            }
            if !worn(&sim) {
                break;
            }
        }
        assert!(!worn(&sim), "{tag}: still worn after a minute");
    }
}

/// A bot following the captain through closed doors with buttons opens
/// them (`ai-pathfinding.md` §7.3): the captain stands behind door 265
/// (hull 568), the mechanic starts in hull 569.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn follower_opens_a_door_with_buttons() {
    let (mut sim, crew) = humpback(true);
    let captain = crew[0];
    let mechanic = member(&sim, &crew, "mechanic");
    for _ in 0..60 {
        sim.tick();
    }
    let o = offset(&sim);
    assert!(sim.teleport_character(captain, [800.0 + o[0], -216.0 + o[1]]));
    assert!(sim.teleport_character(mechanic, [150.0 + o[0], -216.0 + o[1]]));
    for _ in 0..30 {
        sim.tick();
    }
    let door = |sim: &Simulation| {
        sim.snapshot()
            .doors
            .into_iter()
            .find(|d| d.id == EntityId(265))
            .expect("door 265")
    };
    assert!(!door(&sim).open, "door 265 starts closed");
    give(&mut sim, mechanic, captain, "follow", "", Some(captain));
    let mut opened = None;
    let mut crossed = None;
    for t in 0..60 * 40 {
        sim.tick();
        if opened.is_none() && door(&sim).open {
            opened = Some(t);
        }
        if sim.member_state(mechanic).and_then(|m| m.hull) == Some(EntityId(568)) {
            crossed = Some(t);
            break;
        }
        if t % 120 == 0 {
            let p = position(&sim, mechanic);
            eprintln!(
                "t {:>2}s at ({:.0}, {:.0}) door {:?} | {}",
                t / 60,
                p[0] - o[0],
                p[1] - o[1],
                door(&sim).amount,
                sim.ai_debug(mechanic)
            );
        }
    }
    eprintln!("door opened at {opened:?}, crossed at {crossed:?}");
    assert!(opened.is_some(), "the bot never opened door 265");
    assert!(crossed.is_some(), "the bot never got through door 265");
}

/// `ai-objectives.md` §6: pumps driven by signals (auto-controlled) are not
/// pump-water targets; a bot that took one kept switching it against its
/// circuit and walked back and forth (the user's run, pump 406).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn bots_leave_auto_controlled_pumps_alone() {
    let (mut sim, crew) = humpback(true);
    let mut auto_seen = false;
    for t in 0..60 * 300 {
        sim.tick();
        if t % 30 != 0 {
            continue;
        }
        for &c in crew.iter().skip(1) {
            let d = sim.ai_debug(c);
            let Some(rest) = d.split("pumpwater").nth(1) else {
                continue;
            };
            let Some(id) = rest
                .split('#')
                .nth(1)
                .and_then(|x| x.split(|ch: char| !ch.is_ascii_digit()).next())
                .and_then(|x| x.parse::<u16>().ok())
            else {
                continue;
            };
            let Some(e) = abyssal_sim::sim::ai::items::entity_of(sim.world(), EntityId(id)) else {
                continue;
            };
            let auto = sim
                .world()
                .get::<abyssal_sim::sim::PumpState>(e)
                .is_some_and(|p| p.is_auto_controlled());
            auto_seen |= auto;
            assert!(
                !auto,
                "t {}s: {c:?} targets auto-controlled pump {id}: {d}",
                t / 60
            );
        }
    }
    let autos: Vec<u16> = items_tagged(&sim, "pump")
        .into_iter()
        .filter(|&(_, e)| {
            sim.world()
                .get::<abyssal_sim::sim::PumpState>(e)
                .is_some_and(|p| p.is_auto_controlled())
        })
        .map(|(id, _)| id.0)
        .collect();
    eprintln!("auto-controlled pumps at the end: {autos:?} (seen targeted: {auto_seen})");
}

/// Abyssal deviation (`AiTweaks::leave_forbidden_rooms`, `ai-human.md`
/// §13.2): an idle bot left in the ballast tank (a wet room idle avoids)
/// without a path walks out within seconds; with the original's rules it
/// wanders there until its target timer runs out.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn idle_bot_leaves_the_ballast_tank_soon() {
    let run = |leave: bool| {
        let (mut sim, crew) = humpback(true);
        sim.set_leave_forbidden_rooms(leave);
        let mechanic = member(&sim, &crew, "mechanic");
        // Long enough for idle to pick a target hull and arm its 40–60 s
        // timer.
        for _ in 0..60 * 15 {
            sim.tick();
        }
        let o = offset(&sim);
        assert!(sim.teleport_character(mechanic, [1615.0 + o[0], -223.0 + o[1]]));
        // As after a task finished in the tank: no path.
        let e = entity(&sim, mechanic);
        if let Some(c) = sim
            .world_mut()
            .resource_mut::<abyssal_sim::sim::ai::HumanAis>()
            .0
            .get_mut(&e)
        {
            c.brain.steering.path = None;
        }
        for t in 0..60 * 60 {
            sim.tick();
            if sim.member_state(mechanic).and_then(|m| m.hull) != Some(EntityId(566)) && t > 30 {
                return Some(t);
            }
        }
        None
    };
    let on = run(true);
    let off = run(false);
    eprintln!("left the ballast at tick: tweak {on:?}, original {off:?}");
    assert!(
        on.is_some_and(|t| t < 60 * 15),
        "the idle bot lingered in the ballast tank"
    );
}

/// Abyssal deviation (`AiTweaks::return_diving_gear`, `ai-human.md` §7.4),
/// through the real gear search: low oxygen sends the bots for masks; once
/// the air is back each mask that leaves a bot goes into the container it
/// was taken from.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn fetched_masks_go_back_to_their_cabinets() {
    let (mut sim, crew) = humpback_seeded(true, 3);
    for _ in 0..120 {
        sim.tick();
    }
    let container_of = |sim: &Simulation, id: EntityId| {
        sim.world()
            .resource::<abyssal_sim::sim::inventory::Inventories>()
            .container_of(id)
    };
    let masks: Vec<(EntityId, Option<EntityId>)> = items_tagged(&sim, "lightdiving")
        .into_iter()
        .map(|(id, _)| (id, container_of(&sim, id)))
        .collect();
    let bots: Vec<EntityId> = crew[1..].to_vec();
    for _ in 0..60 * 90 {
        set_all_oxygen(&mut sim, 20.0);
        sim.tick();
        if bots.iter().all(|&b| worn_gear(&sim, b).1) {
            break;
        }
    }
    let taken: Vec<(EntityId, Option<EntityId>)> = masks
        .iter()
        .copied()
        .filter(|&(id, from)| {
            let now = container_of(&sim, id);
            now != from && from.is_some_and(|f| !crew.contains(&f))
        })
        .collect();
    eprintln!("masks taken from cabinets: {taken:?}");
    assert!(!taken.is_empty(), "nobody took a mask from a cabinet");
    set_all_oxygen(&mut sim, 100.0);
    for _ in 0..60 * 90 {
        sim.tick();
        if taken
            .iter()
            .all(|&(id, _)| container_of(&sim, id).is_some_and(|c| !crew.contains(&c)))
        {
            break;
        }
    }
    for &(id, from) in &taken {
        let now = container_of(&sim, id);
        eprintln!("mask {id:?}: from {from:?}, now {now:?}");
        if now.is_some_and(|c| !crew.contains(&c)) {
            assert_eq!(now, from, "mask {id:?} went to another container");
        }
    }
}

/// `ai-objectives.md` §4.1: an item another bot is already repairing at
/// least as well is not a repair target. Engineer ordered to repair
/// electrical devices, mechanic ordered to repair systems, one broken
/// junction box: only one of them goes for it (the user's run: both ran
/// to the same box, one kept turning back).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn two_repair_orders_do_not_share_one_box() {
    let (mut sim, crew) = humpback(true);
    let captain = crew[0];
    let engineer = member(&sim, &crew, "engineer");
    let mechanic = member(&sim, &crew, "mechanic");
    for _ in 0..30 {
        sim.tick();
    }
    give(&mut sim, engineer, captain, "repairelectrical", "", None);
    give(&mut sim, mechanic, captain, "repairsystems", "", None);
    for _ in 0..60 {
        sim.tick();
    }
    let (jb, jb_e) = items_tagged(&sim, "junctionbox")[0];
    let max = sim
        .world()
        .get::<abyssal_sim::sim::ItemCondition>(jb_e)
        .expect("condition")
        .max;
    assert!(sim.set_item_condition(jb, 0.3 * max));
    let tag = format!("#{}", jb.0);
    let mut both = 0u32;
    let mut starts = [0u32; 2];
    let mut was = [false; 2];
    for _ in 0..60 * 90 {
        sim.tick();
        let on: Vec<bool> = [engineer, mechanic]
            .iter()
            .map(|&b| {
                sim.ai_debug(b)
                    .split(" | ")
                    .next()
                    .is_some_and(|c| c.contains("repairitem") && c.contains(&tag))
            })
            .collect();
        for k in 0..2 {
            if on[k] && !was[k] {
                starts[k] += 1;
            }
            was[k] = on[k];
        }
        if on[0] && on[1] {
            both += 1;
        }
        if condition_pct(&sim, jb_e) >= 99.0 {
            break;
        }
    }
    eprintln!(
        "ticks both on the box {both}, starts engineer {} mechanic {}, box {:.0} %",
        starts[0],
        starts[1],
        condition_pct(&sim, jb_e)
    );
    assert!(condition_pct(&sim, jb_e) > 50.0, "the box was not repaired");
    assert!(both < 60, "both bots went for the box for {both} ticks");
    assert!(
        starts[0] + starts[1] <= 3,
        "the bots kept retaking the box: {starts:?}"
    );
}

/// A breach in the flooded ballast tank's floor right under ladder 398:
/// the mechanic ordered to fix leaks welds it and then gets off the ladder
/// to a safe hull (the user's run: the bot hung on the ladder; find safety
/// kept the handle of a go-to that had been dropped and never added a new
/// one).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn leak_under_the_ballast_ladder_is_fixed_and_the_bot_gets_out() {
    let (mut sim, crew) = humpback(true);
    let captain = crew[0];
    let mechanic = member(&sim, &crew, "mechanic");
    for _ in 0..60 {
        sim.tick();
    }
    let o = offset(&sim);
    let (wall, section) = wall_section_at(&sim, [1446.0 + o[0], -328.0 + o[1] - 8.0])
        .expect("floor under the ladder");
    assert!(sim.damage_wall_section(wall, section, 90.0, None));
    sim.tick();
    give(&mut sim, mechanic, captain, "fixleaks", "", None);
    let ballast = abyssal_sim::sim::ai::items::entity_of(sim.world(), EntityId(566)).expect("566");
    let mut fixed = None;
    let mut out_after_fix = None;
    for t in 0..60 * 90 {
        if let Some(mut s) = sim
            .world_mut()
            .get_mut::<abyssal_sim::sim::HullState>(ballast)
        {
            let v = s.volume();
            s.water = s.water.max(v * 0.8);
        }
        sim.tick();
        if fixed.is_none()
            && sim.wall(wall).expect("wall").sections[section]
                .gap
                .is_none()
        {
            fixed = Some(t);
        }
        if fixed.is_some() && sim.member_state(mechanic).and_then(|m| m.hull) != Some(EntityId(566))
        {
            out_after_fix = Some(t);
            break;
        }
    }
    eprintln!("fixed at {fixed:?}, out of the tank at {out_after_fix:?}");
    assert!(fixed.is_some(), "the leak under the ladder was not fixed");
    assert!(
        out_after_fix.is_some(),
        "the bot stayed in the flooded tank: {}",
        sim.ai_debug(mechanic)
    );
}

/// A bot ordered to steer walks to the nav terminal and sets the ordered
/// destination (`ai-objectives.md` §5.4, `engine-steering.md` §9.5, §12).
/// The navigation options need a level that connects two locations.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn ordered_pilot_sets_the_destination() {
    use abyssal_sim::sim::level::LevelRoute;
    use abyssal_sim::sim::{Destination, SteeringState};
    let (mut sim, crew) = humpback(true);
    let captain = crew[0];
    let pilot = member(&sim, &crew, "mechanic");
    let terminal = {
        let world = sim.world();
        world
            .resource::<EntityOrder>()
            .items
            .iter()
            .find(|&&e| world.get::<SteeringState>(e).is_some())
            .and_then(|&e| world.get::<GameId>(e).map(|g| g.0))
            .expect("nav terminal")
    };
    let prefab = sim.order_prefabs().get("steer").cloned().expect("steer");
    let mut order = Order::new(prefab);
    order.option = "navigatetodestination".to_owned();
    order.giver = Some(captain);
    order.target = OrderTarget::Entity(terminal);
    assert!(
        !sim.set_character_order(pilot, order, true),
        "no level connects two locations"
    );
    sim.set_level_route(LevelRoute {
        start_exit: [-10_000.0, 0.0],
        end_exit: [10_000.0, 0.0],
        connection: true,
    });
    for (option, wanted) in [
        ("navigatetodestination", Destination::LevelEnd),
        ("navigateback", Destination::LevelStart),
        ("maintainposition", Destination::Maintain),
    ] {
        give(&mut sim, pilot, captain, "steer", option, Some(terminal));
        let mut reached = None;
        for t in 0..60 * 60 {
            sim.tick();
            let s = sim.steering(terminal).expect("steering");
            if s.autopilot() && s.destination() == wanted && s.user.is_some() {
                reached = Some(t);
                break;
            }
        }
        eprintln!("{option}: after {reached:?} ticks");
        assert!(reached.is_some(), "{option}");
        let s = sim.steering(terminal).expect("steering");
        assert_eq!(s.position.is_some(), wanted == Destination::Maintain);
    }
}

/// A number for the whole state: characters, item conditions, water, air and
/// signals to the last bit. Two builds that differ only in speed print the
/// same one.
fn state_digest(sim: &Simulation) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    let mut put = |v: f32| v.to_bits().hash(&mut h);
    for c in sim.drawn_characters() {
        for b in std::iter::once(&c.collider).chain(c.limbs.iter().map(|l| &l.body)) {
            put(b.position[0]);
            put(b.position[1]);
            put(b.rotation);
        }
    }
    for hull in sim.hull_snapshots() {
        put(hull.water);
        put(hull.oxygen);
    }
    let world = sim.world();
    for &e in &world.resource::<EntityOrder>().items {
        if let Some(c) = world.get::<abyssal_sim::sim::ItemCondition>(e) {
            put(c.value);
        }
    }
    let stats = world
        .resource::<abyssal_sim::sim::signals::SignalBus>()
        .stats;
    (stats.sends, stats.deliveries, stats.dropped).hash(&mut h);
    h.finish()
}

/// The time of a tick with a full crew at work and monsters inside and
/// around the submarine. Prints the numbers; a build with optimisation keeps
/// far below the 16.7 ms a tick has.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR); run with --release"]
fn a_full_crew_and_monsters_keep_the_pace() {
    let (mut sim, crew, chars) = humpback_full(true, 5);
    let o = offset(&sim);
    let at = position(&sim, crew[0]);
    for k in 0..6 {
        let p = [o[0] + 300.0 * k as f32 - 900.0, o[1] - 1500.0];
        sim.spawn_character(&chars, "crawler", p).expect("crawler");
    }
    for species in ["crawler", "mudraptor"] {
        sim.spawn_character(&chars, species, at).expect("boarder");
    }
    let mut times = Vec::new();
    for _ in 0..3600 {
        let t = std::time::Instant::now();
        sim.tick();
        times.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    let mean = times.iter().sum::<f64>() / times.len() as f64;
    times.sort_by(f64::total_cmp);
    let (p50, p99) = (times[times.len() / 2], times[times.len() * 99 / 100]);
    let max = times[times.len() - 1];
    eprintln!("tick: mean {mean:.2} ms, median {p50:.2}, 99 % {p99:.2}, longest {max:.2}");
    eprintln!("state after it: {:016x}", state_digest(&sim));
    assert!(
        cfg!(debug_assertions) || mean < 8.0,
        "{mean:.2} ms per tick"
    );
}

/// Adds a bot with a job to the crew, where the captain stands, with the
/// job's items and the ID card of a spawn point of that job.
fn recruit(
    sim: &mut Simulation,
    crew: &[EntityId],
    characters: &CharacterPrefabs,
    name: &str,
) -> EntityId {
    let job = sim.crew_content().jobs.get(name).cloned().expect("job");
    let mut info = sim.create_info(characters, "Human", Some((job, 0)), "Bo");
    info.team = abyssal_content::jobs::Team::Team1;
    let at = position(sim, crew[0]);
    let id = sim.spawn_with_info(characters, info, at).expect("spawns");
    let point = sim
        .waypoints()
        .iter()
        .find(|p| {
            p.job
                .as_deref()
                .is_some_and(|j| j.eq_ignore_ascii_case(name))
        })
        .cloned();
    sim.initialize_crew_member(id, point.as_ref());
    assert!(sim.add_to_crew(id));
    id
}

/// `ai-objectives.md` §5.5 (audit A3): on Humpback the security officer mans
/// the coilgun on top and hits a crawler above the submarine, loading the
/// gun first if need be.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_gunner_hits_a_monster() {
    let (mut sim, crew, characters) = humpback_full(true, 3);
    let gunner = recruit(&mut sim, &crew, &characters, "securityofficer");
    let turrets: Vec<(EntityId, [f32; 2])> = items_tagged(&sim, "turret")
        .into_iter()
        .filter(|(id, _)| sim.turret_state(*id).is_some())
        .map(|(id, e)| {
            (
                id,
                abyssal_sim::sim::weapons::item_world_position(sim.world(), e),
            )
        })
        .collect();
    // The highest one that turns.
    let (turret, at) = turrets
        .iter()
        .filter(|(id, _)| {
            sim.turret_state(*id)
                .is_some_and(|t| t.limits[1] - t.limits[0] > 1.0)
        })
        .max_by(|a, b| a.1[1].total_cmp(&b.1[1]))
        .copied()
        .expect("a turret");
    for _ in 0..60 {
        sim.tick();
    }
    let prey = sim
        .spawn_character(&characters, "Crawler", [at[0] + 300.0, at[1] + 1100.0])
        .expect("crawler");
    give(
        &mut sim,
        gunner,
        crew[0],
        "operateweapons",
        "",
        Some(turret),
    );
    let mut said = Vec::new();
    let whole = sim.character_health(prey).expect("health").vitality_read();
    let mut hit = None;
    let mut shots = 0;
    for t in 0..60 * 180 {
        sim.tick();
        said.extend(sim.take_ai_lines().into_iter().map(|l| l.identifier));
        shots += sim
            .take_weapon_events()
            .iter()
            .filter(|e| {
                matches!(e, abyssal_sim::sim::weapons::WeaponEvent::Fired { item, .. }
                    if *item == turret)
            })
            .count();
        let left = sim
            .character_health(prey)
            .map_or(0.0, |h| h.vitality_read());
        if left < whole - 5.0 {
            hit = Some(t);
            break;
        }
    }
    eprintln!("{turret:?} at {at:?}: hit {hit:?} after {shots} shots; {said:?}");
    assert!(hit.is_some(), "{}", sim.ai_debug(gunner));
}

/// `ai-objectives.md` §8 (A2): an unconscious engineer is found, treated
/// with what the medical compartment holds and wakes up.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_doctor_brings_a_crew_member_back() {
    let (mut sim, crew, characters) = humpback_full(true, 4);
    let doctor = recruit(&mut sim, &crew, &characters, "medicaldoctor");
    let patient = member(&sim, &crew, "engineer");
    for _ in 0..120 {
        sim.tick();
    }
    let kind = |s: &Simulation, k: &str| {
        s.affliction_prefabs()
            .and_then(|r| r.index(k))
            .expect("affliction")
    };
    let wounds = [
        ("lacerations", 150.0),
        ("bleeding", 15.0),
        ("gunshotwound", 80.0),
    ];
    for (k, strength) in wounds {
        let p = kind(&sim, k);
        sim.damage_character(
            patient,
            abyssal_sim::sim::characters::health::DamageTarget::Limb(0),
            &[abyssal_sim::sim::characters::health::AttackAffliction::new(
                p, strength,
            )],
            0.0,
            1.0,
            None,
        );
    }
    sim.tick();
    // Nobody has seen it: only an order makes the doctor look everywhere.
    give(&mut sim, doctor, crew[0], "rescue", "", None);
    let at_start = sim
        .character_health(patient)
        .expect("health")
        .vitality_read();
    let mut said = Vec::new();
    let mut back = None;
    let mut near = false;
    for t in 0..60 * 240 {
        sim.tick();
        said.extend(sim.take_ai_lines().into_iter().map(|l| l.identifier));
        let v = sim
            .character_health(patient)
            .expect("health")
            .vitality_read();
        if t % 600 == 0 {
            eprintln!(
                "{t}: vitality {v:.0}, doctor {:?} patient {:?}: {}",
                position(&sim, doctor),
                position(&sim, patient),
                sim.ai_debug(doctor)
            );
        }
        assert!(
            sim.character_alive(patient),
            "it died after {t} ticks: {said:?}"
        );
        let (d, p) = (position(&sim, doctor), position(&sim, patient));
        near |= (d[0] - p[0]).hypot(d[1] - p[1]) < 150.0;
        if v > 60.0 {
            back = Some(t);
            break;
        }
    }
    eprintln!("from {at_start:.0}; back after {back:?}; {said:?}");
    assert!(at_start < 0.0, "it was unconscious: {at_start}");
    assert!(near, "the doctor was with it");
    assert!(back.is_some(), "{}", sim.ai_debug(doctor));
}

/// `ai-human.md` §7.5: a spent fuel rod that was dropped is tidied into a
/// cabinet, never back into the reactor it came from, which takes it too
/// (reported from play 2026-12-23: the crew kept carrying spent rods).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_spent_rod_is_not_put_back_into_the_reactor() {
    let (mut sim, crew) = humpback(true);
    sim.set_controlled(Some(crew[0]));
    let holder = |sim: &Simulation, id: EntityId| {
        sim.world()
            .resource::<abyssal_sim::sim::inventory::Inventories>()
            .container_of(id)
    };
    let is_reactor =
        |sim: &Simulation, id: EntityId| sim.world().get::<ReactorState>(entity(sim, id)).is_some();
    let (rod, _) = items_tagged(&sim, "reactorfuel")
        .into_iter()
        .find(|&(id, _)| holder(&sim, id).is_some_and(|c| is_reactor(&sim, c)))
        .expect("a rod in the reactor");
    let engineer = member(&sim, &crew, "engineer");
    assert!(sim.set_item_condition(rod, 0.0));
    let (me, re) = (entity(&sim, engineer), entity(&sim, rod));
    abyssal_sim::sim::ai::items::drop_item(sim.world_mut(), me, re);
    assert_eq!(holder(&sim, rod), None);
    give(&mut sim, engineer, crew[0], "cleanupitems", "", None);
    let mut stored = None;
    for t in 0..90 * 60 {
        sim.tick();
        if let Some(c) = holder(&sim, rod).filter(|c| !crew.contains(c)) {
            stored = Some((t / 60, c));
            break;
        }
    }
    let (after, place) = stored.expect("the rod is put away");
    eprintln!("stored after {after} s in {place:?}");
    assert!(!is_reactor(&sim, place), "back in the reactor");
}

/// `ai-objectives.md` §12 step 3: a bot in a suit where nobody can breathe
/// changes the empty tank for a full one; when every tank is empty it does
/// not carry empty ones about.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_suited_bot_changes_its_empty_tank() {
    use abyssal_sim::sim::ai::items::{condition_pct, contained, has_tag, take_and_equip};
    for spare in [true, false] {
        let (mut sim, crew) = humpback(true);
        sim.set_controlled(Some(crew[0]));
        let bot = crew[1];
        for _ in 0..60 {
            sim.tick();
        }
        let tank_of = |sim: &Simulation, suit| {
            contained(sim.world(), suit)
                .into_iter()
                .find(|&i| has_tag(sim.world(), i, "oxygensource"))
        };
        let suit = items_tagged(&sim, "deepdiving")
            .into_iter()
            .map(|(_, e)| e)
            .find(|&e| tank_of(&sim, e).is_some())
            .expect("a suit with a tank");
        let me = entity(&sim, bot);
        assert!(take_and_equip(sim.world_mut(), me, suit, true));
        let first = tank_of(&sim, suit).expect("its tank");
        for (id, e) in items_tagged(&sim, "oxygensource") {
            if !spare || e == first {
                assert!(sim.set_item_condition(id, 0.0));
            }
        }
        let mut changed = None;
        for t in 0..60 * 60 {
            set_all_oxygen(&mut sim, 0.0);
            sim.tick();
            if let Some(tank) = tank_of(&sim, suit).filter(|&x| x != first) {
                changed = Some((t / 60, condition_pct(sim.world(), tank)));
                break;
            }
        }
        eprintln!("spare tanks {spare}: changed {changed:?}");
        if spare {
            let (_, air) = changed.expect("the tank is changed");
            assert!(air > 9.0, "{air} % in the new tank");
        } else {
            assert_eq!(changed, None, "an empty tank for an empty one");
        }
    }
}

/// Abyssal deviation (`AiTweaks::recharge_unnamed_batteries`,
/// `ai-objectives.md` §10.12): a bot changes the empty battery of an arc
/// emitter; without the setting it puts the gun aside, as the original's.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_bot_changes_the_battery_of_an_arc_emitter() {
    use abyssal_sim::sim::ai::arms::{Arm, ArmKind, Load, reload};
    use abyssal_sim::sim::ai::items::{condition_pct, contained};
    for on in [true, false] {
        let (mut sim, crew) = humpback(true);
        let bot = crew[1];
        sim.world_mut()
            .resource_mut::<abyssal_sim::sim::ai::objectives::safety::AiTweaks>()
            .recharge_unnamed_batteries = on;
        let gun = sim
            .spawn_item_in_inventory(bot, "arcemitter")
            .expect("an arc emitter");
        let ge = entity(&sim, gun);
        let me = entity(&sim, bot);
        let arm = Arm::of(sim.world(), ge)
            .into_iter()
            .find(|a| a.def.kind == ArmKind::Ranged)
            .expect("its weapon component");
        for i in contained(sim.world(), ge) {
            let id = sim.world().get::<GameId>(i).expect("id").0;
            assert!(sim.set_item_condition(id, 0.0));
        }
        assert!(!arm.ready(sim.world()));
        let first = reload(sim.world_mut(), me, &arm);
        if !on {
            assert_eq!(first, Load::Failed);
            continue;
        }
        // Nothing in the pockets: it goes and looks for a battery.
        assert_eq!(first, Load::Needs(vec!["mobilebattery".to_owned()]));
        assert!(sim.spawn_item_in_inventory(bot, "batterycell").is_some());
        assert_eq!(reload(sim.world_mut(), me, &arm), Load::Ready(true));
        assert!(
            contained(sim.world(), ge)
                .into_iter()
                .any(|i| condition_pct(sim.world(), i) > 0.0)
        );
    }
}
