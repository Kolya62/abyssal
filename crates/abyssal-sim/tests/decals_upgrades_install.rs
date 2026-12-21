// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Upgrades stored in a vanilla submarine and blood decals on the install's
//! content (`upgrades.md` §12, §18 item 7; `decals.md` §17 item 11).
//! The upgrades are injected into the loaded Humpback in memory; nothing
//! is written anywhere. Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-sim --test decals_upgrades_install -- --ignored`.

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::characters::health::{AttackAffliction, DamageTarget};
use abyssal_sim::sim::power::Role;
use abyssal_sim::sim::walls::WallState;
use abyssal_sim::sim::{EntityIndex, EntityOrder, ItemCondition, PumpState};
use abyssal_sim::{EntityId, EntityKind, SimOptions, Simulation, World};
use abyssal_xml::{Document, Element};

fn content(install: &GameInstall) -> (MapPrefabs, CharacterPrefabs) {
    let discovery = abyssal_content::discover(install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| p.origin == abyssal_content::PackageOrigin::Vanilla)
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

fn humpback_root(install: &GameInstall) -> Element {
    let path = install.root.join("Content/Submarines/Humpback.sub");
    abyssal_formats::sub_file::read_submarine_file(&path)
        .expect("readable")
        .root
}

fn load(root: &Element, prefabs: &MapPrefabs) -> (World, Simulation) {
    let mut world = World::new();
    world
        .load_submarine(root, prefabs, [0.0; 2])
        .expect("loads");
    let sim = Simulation::new(&world, prefabs, SimOptions::default());
    (world, sim)
}

/// Index of the first root child that is an item of `identifier`.
fn first_item(root: &Element, identifier: &str) -> usize {
    root.children
        .iter()
        .position(|c| {
            c.is("item")
                && c.attr("identifier")
                    .is_some_and(|i| i.eq_ignore_ascii_case(identifier))
        })
        .unwrap_or_else(|| panic!("no {identifier}"))
}

fn upgrade(identifier: &str, level: i32) -> Element {
    Document::parse(&format!(
        r#"<Upgrade identifier="{identifier}" level="{level}"/>"#
    ))
    .expect("xml")
    .root
}

fn file_id(el: &Element) -> u16 {
    el.attr("ID").and_then(|v| v.parse().ok()).expect("ID")
}

struct Values {
    capacity: f32,
    overload: f32,
    jb_max_condition: f32,
    wall_max_health: f32,
    pump_flow: f32,
}

fn values(sim: &Simulation, bat: EntityId, jb: EntityId, wall: EntityId, pump: EntityId) -> Values {
    let net = sim.power();
    let devices = |id: EntityId| (0..32).filter_map(move |k| net.device_of(id, k));
    let capacity = devices(bat)
        .find_map(|d| match &d.role {
            Role::Battery(b) => Some(b.effective_capacity()),
            _ => None,
        })
        .expect("battery");
    let overload = devices(jb)
        .find_map(|d| d.role.transfer().map(|t| t.overload_voltage))
        .expect("junction box");
    let index = sim.world().resource::<EntityIndex>();
    let e = |id| index.get(id).expect("entity");
    Values {
        capacity,
        overload,
        jb_max_condition: sim.world().get::<ItemCondition>(e(jb)).expect("c").max,
        wall_max_health: sim
            .world()
            .get::<WallState>(e(wall))
            .expect("wall")
            .max_health,
        pump_flow: sim
            .world()
            .get::<PumpState>(e(pump))
            .expect("pump")
            .max_flow,
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn upgrades_injected_into_a_vanilla_sub_apply() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, _) = content(&install);
    let root = humpback_root(&install);
    let (world, sim) = load(&root, &prefabs);
    assert!(
        world.submarines[0].entities.iter().all(|e| match &e.kind {
            EntityKind::Item(i) => i.upgrades.is_empty(),
            EntityKind::Structure(s) => s.upgrades.is_empty(),
            _ => true,
        }),
        "vanilla subs store no upgrades"
    );
    let bat_i = first_item(&root, "battery");
    let jb_i = first_item(&root, "junctionbox");
    let pump_i = first_item(&root, "pump");
    let sonar_i = first_item(&root, "navterminal");
    let wall_i = root
        .children
        .iter()
        .position(|c| {
            c.is("structure")
                && c.attr("identifier")
                    .and_then(|i| prefabs.structure(i))
                    .is_some_and(|p| {
                        prefabs.structures[p].body && !prefabs.structures[p].indestructible
                    })
        })
        .expect("a wall");
    let ids = |r: &Element| {
        (
            EntityId(file_id(&r.children[bat_i])),
            EntityId(file_id(&r.children[jb_i])),
            EntityId(file_id(&r.children[wall_i])),
            EntityId(file_id(&r.children[pump_i])),
        )
    };
    let (bat, jb, wall, pump) = ids(&root);
    let base = values(&sim, bat, jb, wall, pump);
    let base_crush = abyssal_sim::upgrades::crush_depth(&world.submarines[0], &prefabs);
    assert_eq!(base_crush, Some(3500.0));

    // Humpback: tier 2, attack class (§16).
    let mut up = root.clone();
    up.children[bat_i]
        .children
        .push(upgrade("increasebatterycapacity", 2));
    up.children[jb_i]
        .children
        .push(upgrade("increaseovervoltageresistance", 2));
    up.children[jb_i]
        .children
        .push(upgrade("decreasedeteriorationspeed", 2));
    up.children[pump_i]
        .children
        .push(upgrade("increasemaxpumpflow", 1));
    up.children[wall_i]
        .children
        .push(upgrade("increasewallhealth", 2));
    up.children[sonar_i]
        .children
        .push(upgrade("enablemineralscanner", 1));
    let (world2, sim2) = load(&up, &prefabs);
    let v = values(&sim2, bat, jb, wall, pump);
    assert_eq!(v.capacity, (1.0 + 0.2f32 * 2.0) * base.capacity);
    assert_eq!(v.overload, (1.0 + 0.1f32 * 2.0) * base.overload);
    assert!((v.jb_max_condition - base.jb_max_condition * 1.4).abs() < 1e-3);
    assert_eq!(v.wall_max_health, base.wall_max_health * 1.4);
    assert_eq!(v.pump_flow, base.pump_flow * 1.1);
    // The wall's own crush depth rises; the sub's is the minimum over its
    // walls, so one upgraded wall leaves it at 3500.
    let wall_crush = world2.submarines[0]
        .entity(wall)
        .and_then(|e| match &e.kind {
            EntityKind::Structure(s) => Some(s.crush_depth),
            _ => None,
        });
    assert_eq!(wall_crush, Some(4550.0));
    assert_eq!(
        abyssal_sim::upgrades::crush_depth(&world2.submarines[0], &prefabs),
        Some(3500.0)
    );
    let sonar = EntityId(file_id(&up.children[sonar_i]));
    assert!(
        sim2.upgrades_of(sonar).is_empty(),
        "an attack sub refuses the mineral scanner"
    );
    // §16.4: the same Humpback declared a scout takes it on its nav
    // terminal and the sonar gets the scanner.
    let mut scout = up.clone();
    scout
        .attributes
        .retain(|(k, _)| !k.eq_ignore_ascii_case("class"));
    scout
        .attributes
        .push(("class".to_owned(), "Scout".to_owned()));
    let (_, sim_scout) = load(&scout, &prefabs);
    assert_eq!(sim_scout.upgrades_of(sonar).len(), 1);
    let index = sim_scout.world().resource::<EntityIndex>();
    let e = index.get(sonar).expect("nav terminal");
    assert!(
        sim_scout
            .world()
            .get::<abyssal_sim::sim::SonarState>(e)
            .is_some_and(|s| s.has_mineral_scanner)
    );

    // Save the upgrades back (§9), load again: the same values.
    let mut again = up.clone();
    for i in [bat_i, jb_i, pump_i, wall_i, sonar_i] {
        let id = EntityId(file_id(&again.children[i]));
        let saved = sim2.save_upgrades(id);
        let el = &mut again.children[i];
        el.children.retain(|c| !c.is("upgrade"));
        el.children.extend(saved);
    }
    let (_, sim3) = load(&again, &prefabs);
    let w = values(&sim3, bat, jb, wall, pump);
    assert_eq!(
        (w.capacity, w.overload, w.wall_max_health, w.pump_flow),
        (v.capacity, v.overload, v.wall_max_health, v.pump_flow)
    );
    assert_eq!(w.jb_max_condition, v.jb_max_condition);
    assert_eq!(sim3.save_upgrades(bat), sim2.save_upgrades(bat));
    assert_eq!(sim3.save_upgrades(wall), sim2.save_upgrades(wall));
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn bleeding_hits_leave_blood_in_the_hull() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters) = content(&install);
    let root = humpback_root(&install);
    let (world, mut sim) = load(&root, &prefabs);
    // The largest hull's centre.
    let (hull, centre) = world.submarines[0]
        .entities
        .iter()
        .filter(|e| matches!(e.kind, EntityKind::Hull(_)))
        .max_by_key(|e| e.rect.w * e.rect.h)
        .map(|e| (e.id, e.rect.center()))
        .expect("hull");
    let o = sim
        .physics()
        .submarine_world_position(0)
        .unwrap_or([0.0; 2]);
    let human = sim
        .spawn_character(&characters, "human", [centre[0] + o[0], centre[1] + o[1]])
        .expect("human");
    for _ in 0..30 {
        sim.tick();
    }
    let in_hull = sim
        .snapshot()
        .characters
        .iter()
        .find(|c| c.id == human)
        .and_then(|c| c.hull)
        .expect("in a hull");
    assert_eq!(in_hull, hull);
    let before = sim.hull_decals(hull).map_or(0, |d| d.list.len());
    let reg = sim.affliction_prefabs().expect("afflictions");
    let bleeding = reg.index("bleeding").expect("bleeding");
    let gunshot = reg.index("gunshotwound").expect("gunshotwound");
    // §16.1: a revolver round.
    sim.damage_character(
        human,
        DamageTarget::Limb(0),
        &[
            AttackAffliction::new(gunshot, 24.0),
            AttackAffliction::new(bleeding, 16.0),
        ],
        0.0,
        1.0,
        None,
    )
    .expect("hit");
    sim.tick();
    let decals = sim.hull_decals(hull).expect("decals");
    assert_eq!(decals.list.len(), before + 1);
    let d = decals.list.last().expect("blood");
    let prefabs_d = sim.decal_prefabs();
    assert_eq!(prefabs_d.prefabs[d.prefab].identifier, "blood");
    assert!((0.5..=0.75).contains(&d.scale), "{}", d.scale);
    assert!(!sim.decal_snapshot().is_empty());
    // An explosion decal in the same hull (`decals.md` §7).
    let at = [centre[0] + o[0], centre[1] + o[1]];
    abyssal_sim::sim::decals::explosion_decal(sim.world_mut(), at, "explosion", 0.5);
    assert_eq!(
        sim.hull_decals(hull).map(|d| d.list.len()),
        Some(before + 2)
    );
    let order = sim.world().resource::<EntityOrder>().hulls.len();
    assert!(order > 1);
}
