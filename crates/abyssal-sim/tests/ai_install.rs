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
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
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
    (sim, ids)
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

/// `ai-objectives.md` §20.1 as an order: the mechanic fetches a welder and
/// welds a bilge breach shut.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn mechanic_fixes_a_leak_when_ordered() {
    let (mut sim, crew) = humpback(true);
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
    eprintln!("wall {wall:?} section {section}: damage {damaged}");
    assert!(damaged > 50.0);
    assert!(
        sim.wall(wall).expect("wall").sections[section]
            .gap
            .is_some(),
        "no breach"
    );
    give(&mut sim, mechanic, captain, "fixleaks", "", None);
    let mut fixed = None;
    for t in 0..60 * 120 {
        sim.tick();
        if t % 300 == 0 {
            let ob = sim.ai_objective(mechanic);
            eprintln!(
                "t {:>3}s mechanic {:?} {:?} path {}",
                t / 60,
                position(&sim, mechanic),
                ob.map(|o| (o.identifier, o.priority)),
                sim.ai_path(mechanic).len()
            );
        }
        // The breach gap is removed below 10 % of the wall's health
        // (`wall-damage.md` §6).
        if sim.wall(wall).expect("wall").sections[section]
            .gap
            .is_none()
        {
            fixed = Some(t);
            break;
        }
    }
    let d = sim.wall(wall).expect("wall").sections[section].damage;
    eprintln!("fixed at tick {fixed:?}, damage {d}");
    assert!(fixed.is_some(), "the breach was not welded (damage {d})");
    assert!(d < 20.0);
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
