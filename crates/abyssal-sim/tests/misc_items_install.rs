// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Misc item components on the install (`misc-item-components.md` §11
//! item 15, §12): the vanilla submarines load and run their discharge
//! coils, trigger components, wall weak points, propulsion items and
//! labels; a scooter pulls a diver; a text display takes `set_text`; a
//! reactor with `ExplosionDamagesOtherSubs` false spares another sub
//! (`reactor.md` §8.2). Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-sim --test misc_items_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

use std::path::{Path, PathBuf};

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
use abyssal_sim::sim::misc_items::{MiscEvent, MiscKind, MiscParts};
use abyssal_sim::sim::{EntityOrder, GameId, HullState, MachineEvent};
use abyssal_sim::{EntityId, EntityKind, SimOptions, Simulation, World};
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

fn sub_files(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("submarines folder")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("sub")))
        .collect();
    out.sort();
    out
}

fn load(prefabs: &MapPrefabs, path: &Path) -> World {
    let doc = abyssal_formats::sub_file::read_submarine_file(path).expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, prefabs, [0.0; 2])
        .expect("loads");
    world
}

#[derive(Debug, Default)]
struct Counts {
    dischargers: usize,
    discharger_subs: usize,
    triggers: usize,
    trigger_subs: usize,
    labels: usize,
    propulsion: usize,
    inherit: usize,
    inherit_linked_75: usize,
}

/// §12: every vanilla submarine builds and runs with its misc components;
/// the counts of the survey.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_subs_run_misc_components() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, _) = content(&install);
    let mut c = Counts::default();
    let mut unknown: std::collections::BTreeMap<String, usize> = Default::default();
    let mut coil_ranges = Vec::new();
    for path in sub_files(&install.root.join("Content/Submarines")) {
        let world = load(&prefabs, &path);
        for e in &world.submarines[0].entities {
            if let EntityKind::Item(i) = &e.kind {
                for u in &i.unknown_components {
                    *unknown.entry(u.element.name.clone()).or_default() += 1;
                }
            }
        }
        let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
        for _ in 0..120 {
            sim.tick();
        }
        let ecs = sim.world();
        let (mut d, mut t) = (0, 0);
        for &e in &ecs.resource::<EntityOrder>().items {
            let Some(parts) = ecs.get::<MiscParts>(e) else {
                continue;
            };
            let mut prop = false;
            for s in &parts.0 {
                match &s.kind {
                    MiscKind::Discharger(x) => {
                        d += 1;
                        coil_ranges.push((x.range, x.range_multiplier_in_walls));
                    }
                    MiscKind::Trigger(_) => t += 1,
                    MiscKind::Label(_) => c.labels += 1,
                    MiscKind::Spawner(_)
                    | MiscKind::GunPanel(_)
                    | MiscKind::Nest(_)
                    | MiscKind::Fence(_)
                    | MiscKind::Singularity(_)
                    | MiscKind::Distortion(_)
                    | MiscKind::Catalog(_) => {}
                    MiscKind::Propulsion(_) => prop = true,
                    MiscKind::Inherit(i) => {
                        c.inherit += 1;
                        if !i.walls.is_empty()
                            && i.walls.iter().all(|&w| {
                                ecs.get::<abyssal_sim::sim::WallState>(w)
                                    .is_some_and(|w| w.max_health == 75.0)
                            })
                        {
                            c.inherit_linked_75 += 1;
                        }
                    }
                }
            }
            c.propulsion += usize::from(prop);
        }
        c.dischargers += d;
        c.triggers += t;
        c.discharger_subs += usize::from(d > 0);
        c.trigger_subs += usize::from(t > 0);
    }
    eprintln!("{c:?}");
    eprintln!("unknown component elements: {unknown:?}");
    assert_eq!((c.dischargers, c.discharger_subs), (15, 11));
    assert_eq!((c.triggers, c.trigger_subs), (60, 5));
    assert_eq!(c.labels, 244);
    assert_eq!(c.propulsion, 41);
    assert_eq!((c.inherit, c.inherit_linked_75), (8, 8));
    // Orca's coil (§2.2): range 500, wall multiplier 25.
    assert!(coil_ranges.contains(&(500.0, 25.0)));
    assert!(coil_ranges.contains(&(1000.0, 25.0)));
}

/// §9.5: a scooter with a battery pulls a diver in a flooded Humpback
/// hull towards the cursor; the battery drains 0.2 per second of use.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn scooter_moves_a_diver_in_humpback() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters) = content(&install);
    let world = load(
        &prefabs,
        &install.root.join("Content/Submarines/Humpback.sub"),
    );
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let origin = sim
        .physics()
        .submarine_world_position(0)
        .unwrap_or([0.0; 2]);
    let [left, bottom, width, height] = {
        let ecs = sim.world();
        ecs.resource::<EntityOrder>()
            .hulls
            .iter()
            .filter_map(|&e| ecs.get::<HullState>(e))
            .map(|h| {
                [
                    h.rect.x as f32,
                    (h.rect.y - h.rect.h) as f32,
                    h.rect.w as f32,
                    h.rect.h as f32,
                ]
            })
            .max_by(|a, b| a[2].total_cmp(&b[2]))
            .expect("hulls")
    };
    let centre = [
        left + width * 0.3 + origin[0],
        bottom + height * 0.5 + origin[1],
    ];
    assert!(sim.edit_water(centre, 1.0e9));
    let diver = sim
        .spawn_character(&characters, "Human", centre)
        .expect("human");
    assert!(sim.create_character_inventory(&characters, diver, ""));
    assert!(sim.set_character_input(diver, Some(MovementInput::default())));
    let scooter = sim
        .spawn_item_in_inventory(diver, "underwaterscooter")
        .expect("scooter");
    let battery = sim
        .spawn_item_in_container(scooter, 0, "batterycell")
        .expect("battery");
    assert!(sim.equip_item(diver, scooter));
    for _ in 0..60 {
        sim.tick();
    }
    let x = |sim: &Simulation| {
        sim.snapshot()
            .characters
            .into_iter()
            .find(|c| c.id == diver)
            .expect("diver")
            .collider
            .position[0]
    };
    let battery_condition = |sim: &Simulation| {
        let ecs = sim.world();
        let e = ecs
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(battery)
            .expect("battery");
        ecs.get::<abyssal_sim::sim::ItemCondition>(e)
            .expect("condition")
            .value
    };
    let (x0, b0) = (x(&sim), battery_condition(&sim));
    let mut particles = 0;
    for _ in 0..60 {
        sim.set_character_cursor(diver, Some([x(&sim) + 600.0, centre[1]]));
        sim.set_interaction_input(
            diver,
            InteractionInput {
                aim: KeyState {
                    held: true,
                    hit: false,
                },
                shoot: KeyState {
                    held: true,
                    hit: false,
                },
                ..InteractionInput::default()
            },
        );
        sim.tick();
        particles += sim
            .take_misc_events()
            .iter()
            .filter(|e| matches!(e, MiscEvent::PropulsionParticle { .. }))
            .count();
    }
    let moved = x(&sim) - x0;
    let drained = b0 - battery_condition(&sim);
    eprintln!("moved {moved} px, battery −{drained}, {particles} particles");
    assert!(moved > 50.0, "moved {moved} px");
    assert!(particles >= 55);
    assert!(drained > 0.15 && drained < 0.3, "drained {drained}");
}

/// §6.2: a vanilla text display shows what `set_text` sends.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn text_display_changes_text_by_signal() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, _) = content(&install);
    let display = prefabs
        .items
        .iter()
        .position(|p| p.identifier == "textdisplay")
        .expect("textdisplay prefab");
    for path in sub_files(&install.root.join("Content/Submarines")) {
        let world = load(&prefabs, &path);
        let Some(id) = world.submarines[0]
            .entities
            .iter()
            .find_map(|e| match &e.kind {
                EntityKind::Item(i) if i.prefab == display => Some(e.id),
                _ => None,
            })
        else {
            continue;
        };
        let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
        let before = sim.item_label(id).expect("label");
        assert!(sim.deliver_signal(id, "set_text", "ABYSSAL"));
        assert!(sim.deliver_signal(id, "set_text_color", "255,0,0,255"));
        let after = sim.item_label(id).expect("label");
        assert_eq!(after.text, "ABYSSAL");
        assert_eq!(after.color, [255, 0, 0, 255]);
        assert!(after.version > before.version);
        eprintln!("{}: display {} was {:?}", path.display(), id.0, before.text);
        return;
    }
    panic!("no text display in the vanilla submarines");
}

/// `reactor.md` §8.2: Humpback's reactor melts down next to another sub;
/// its OnBroken explosion damages that sub's wall unless
/// `ExplosionDamagesOtherSubs` is false.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn reactor_meltdown_spares_other_subs() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, _) = content(&install);
    let humpback = load(
        &prefabs,
        &install.root.join("Content/Submarines/Humpback.sub"),
    );
    // A wall prefab of Humpback's own walls.
    let wall_identifier = humpback.submarines[0]
        .entities
        .iter()
        .find_map(|e| match &e.kind {
            EntityKind::Structure(s) => prefabs
                .structures
                .get(s.prefab)
                .filter(|p| p.body)
                .map(|p| p.identifier.clone()),
            _ => None,
        })
        .expect("a wall");
    let probe = Simulation::new(&humpback, &prefabs, SimOptions::default());
    let reactor = probe.snapshot().reactors[0].id;
    let at = probe.item_audio(reactor).expect("reactor").position;
    let border = abyssal_sim::physics::hull_bounds(&humpback.submarines[0]).expect("hulls");
    let o = humpback.submarines[0].position;
    // The border edge nearest to the reactor; the other sub's wall stands
    // 150 px beyond it.
    let (l, r, t, b) = (
        border.x as f32 + o[0],
        (border.x + border.w) as f32 + o[0],
        border.y as f32 + o[1],
        (border.y - border.h) as f32 + o[1],
    );
    let options = [
        (at[0] - l, [l - 150.0, at[1]]),
        (r - at[0], [r + 150.0, at[1]]),
        (t - at[1], [at[0], t + 150.0]),
        (at[1] - b, [at[0], b - 150.0]),
    ];
    let (gap, place) = options
        .iter()
        .copied()
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .expect("edges");
    eprintln!("reactor at {at:?}, nearest edge {gap} px away, other sub at {place:?}");
    assert!(
        gap + 150.0 < 700.0,
        "the other sub would be out of the explosion's range"
    );
    let other = format!(
        r#"<Submarine name="Other" gameversion="1.15.40.0">
          <Hull ID="1" rect="-60,60,120,120"/>
          <Structure ID="2" name="" identifier="{wall_identifier}" rect="-16,48,32,96"/>
        </Submarine>"#
    );
    let doc = Document::parse(&other).expect("sub");
    let run = |damages_other_subs: bool| -> f32 {
        let mut world = load(
            &prefabs,
            &install.root.join("Content/Submarines/Humpback.sub"),
        );
        world
            .load_submarine(&doc.root, &prefabs, place)
            .expect("other sub loads");
        let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
        sim.power_up_reactors();
        let wall = {
            let ecs = sim.world();
            ecs.resource::<EntityOrder>()
                .structures
                .iter()
                .find(|&&e| {
                    ecs.get::<abyssal_sim::sim::SubIndex>(e)
                        .is_some_and(|s| s.0 == 1)
                })
                .and_then(|&e| ecs.get::<GameId>(e))
                .map(|g| g.0)
                .expect("other wall")
        };
        let mut melted = false;
        for _ in 0..(60 * 120) {
            if let Some(mut r) = sim.reactor_mut(reactor) {
                r.auto_temp = false;
                r.target_fission_rate = 100.0;
                r.target_turbine_output = 0.0;
                r.explosion_damages_other_subs = damages_other_subs;
                r.meltdown_timer = r.meltdown_timer.max(r.meltdown_delay() - 0.1);
            }
            sim.tick();
            if sim
                .machine_events()
                .iter()
                .any(|e| matches!(e, MachineEvent::ReactorMeltdown { .. }))
            {
                melted = true;
                break;
            }
        }
        assert!(melted, "no meltdown");
        for _ in 0..5 {
            sim.tick();
        }
        sim.wall(wall)
            .map_or(f32::NAN, |w| w.sections.iter().map(|s| s.damage).sum())
    };
    let _: EntityId = reactor;
    let control = run(true);
    let spared = run(false);
    eprintln!("other sub's wall damage: {control} (true), {spared} (false)");
    assert!(control > 0.0);
    assert_eq!(spared, 0.0);
}
