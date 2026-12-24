// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Weapons on the install (`handheld-weapons.md` §9 item 8,
//! `projectiles.md` §16 item 11, `attacks-and-explosions.md` §13 item 10,
//! `turrets.md` §18 item 9): every vanilla weapon, projectile, attack and
//! explosion loads without errors and with the spec's values; in Humpback a
//! human shoots a revolver at a crawler; the coilgun fires when its
//! periscope is used. Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-sim --test weapons_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::weapons::{ExplosionDef, WeaponDefs};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
use abyssal_sim::sim::weapons::WeaponEvent;
use abyssal_sim::sim::{EntityOrder, HullState};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Element;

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

fn explosions(el: &Element, out: &mut Vec<Element>) {
    for c in &el.children {
        if c.is("explosion") {
            out.push(c.clone());
        }
        explosions(c, out);
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_weapons_load_without_errors() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters) = content(&install);
    let reg = &characters.afflictions;
    let mut problems = Vec::new();
    let (mut ranged, mut melee, mut thrown, mut projectiles, mut turrets, mut blasts) =
        (0, 0, 0, 0, 0, 0);
    for p in &prefabs.items {
        let d = WeaponDefs::parse(p);
        for e in &d.errors {
            problems.push(format!("{}: {e}", p.identifier));
        }
        ranged += usize::from(d.ranged.is_some());
        melee += usize::from(d.melee.is_some());
        thrown += usize::from(d.throwable.is_some());
        projectiles += usize::from(d.projectile.is_some());
        turrets += usize::from(d.turret.is_some());
        for a in d.attacks() {
            for aff in &a.afflictions {
                if reg.index(&aff.identifier).is_none() {
                    problems.push(format!(
                        "{}: unknown affliction \"{}\"",
                        p.identifier, aff.identifier
                    ));
                }
            }
        }
        for c in &p.components {
            let mut list = Vec::new();
            explosions(&c.element, &mut list);
            for el in list {
                blasts += 1;
                let mut errors = Vec::new();
                let x = ExplosionDef::parse(&el, &mut errors);
                for e in errors {
                    problems.push(format!("{} explosion: {e}", p.identifier));
                }
                for aff in &x.attack.afflictions {
                    if reg.index(&aff.identifier).is_none() {
                        problems.push(format!(
                            "{} explosion: unknown affliction \"{}\"",
                            p.identifier, aff.identifier
                        ));
                    }
                }
            }
        }
    }
    eprintln!(
        "{ranged} ranged, {melee} melee, {thrown} throwables, {projectiles} projectiles, \
         {turrets} turrets, {blasts} explosions"
    );
    assert!(problems.is_empty(), "{problems:#?}");
    assert!(ranged >= 10 && melee >= 8 && projectiles >= 12 && turrets >= 6);
    let get = |id: &str| WeaponDefs::parse(&prefabs.items[prefabs.item(id).expect(id)]);
    // handheld-weapons.md §6.1.
    let r = get("revolver").ranged.expect("revolver");
    assert_eq!((r.reload, r.spread, r.unskilled_spread), (0.5, 0.1, 6.0));
    assert_eq!(
        (r.dual_wield_reload_penalty, r.dual_wield_accuracy_penalty),
        (1.75, 8.0)
    );
    let r = get("smg").ranged.expect("smg");
    assert_eq!(
        (r.reload, r.weapon_damage_modifier, r.penetration),
        (0.19, 1.3, 0.15)
    );
    let r = get("harpoongun").ranged.expect("harpoongun");
    assert_eq!((r.reload, r.launch_impulse), (1.75, 20.0));
    let r = get("rifle").ranged.expect("rifle");
    assert_eq!(
        (r.reload, r.reload_no_skill, r.reload_skill_requirement),
        (2.0, 5.0, 40.0)
    );
    // §6.2.
    let m = get("crowbar").melee.expect("crowbar");
    let a = m.attack.expect("attack");
    assert_eq!(
        (
            m.reload,
            a.structure_damage,
            a.item_damage,
            a.target_impulse
        ),
        (1.0, 8.0, 8.0, 10.0)
    );
    // §6.3.
    assert_eq!(get("fraggrenade").throwable.expect("frag").throw_force, 3.5);
    // projectiles.md §13.
    let p = get("revolverround").projectile.expect("round");
    assert!(p.hitscan && p.remove_on_hit);
    let a = p.attack.expect("attack");
    assert_eq!((a.structure_damage, a.item_damage), (10.0, 10.0));
    let p = get("shotgunshell").projectile.expect("shell");
    assert_eq!((p.hit_scan_count, p.spread), (8, 15.0));
    let p = get("spear").projectile.expect("spear");
    // projectiles.md §13: harpoon gun 20 + the spear's own 5.
    assert_eq!(p.launch_impulse, 5.0);
    // projectiles.md §7.1, §13: the body is the XML size × the item scale,
    // 160 × 10 px × 0.5 = 0.80 × 0.05 m at density 12 → 0.48 kg (the
    // projectile and the body code build it the same way).
    let spear = prefabs
        .items
        .iter()
        .find(|p| p.identifier == "spear")
        .expect("spear prefab");
    let body = spear.body.as_ref().expect("spear body");
    let (w, h) = (
        body.width * spear.scale * 0.01,
        body.height * spear.scale * 0.01,
    );
    assert_eq!(body.radius, 0.0);
    assert!(
        (w - 0.80).abs() < 1e-6 && (h - 0.05).abs() < 1e-6,
        "{w} × {h}"
    );
    let mass = w * h * abyssal_sim::physics::item_density(body, EntityId(1));
    assert!((mass - 0.48).abs() < 1e-5, "{mass}");
    assert!(p.stick_to_characters && p.stick_to_structures && !p.stick_to_doors);
    let p = get("railgunshell").projectile.expect("railgun shell");
    assert_eq!(p.max_targets_to_hit, 20);
    // turrets.md §15.
    let t = get("coilgun").turret.expect("coilgun");
    assert_eq!(
        (t.reload, t.launch_impulse, t.power_consumption),
        (0.25, 80.0, 1000.0)
    );
    assert_eq!(
        (t.barrel_pos, t.firing_offset, t.rotation_limits),
        ([126.0, 82.0], [0.0, -190.0], [180.0, 360.0])
    );
    let t = get("chaingun").turret.expect("chaingun");
    assert_eq!(
        (
            t.reload,
            t.max_charge_time,
            t.firing_rotation_speed_modifier
        ),
        (0.1, 1.0, 0.6)
    );
}

struct Humpback {
    sim: Simulation,
    characters: CharacterPrefabs,
    prefabs: MapPrefabs,
    /// The loaded submarine records, to start over.
    records: World,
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
        characters,
        prefabs,
        records: world,
    }
}

impl Humpback {
    /// A fresh simulation of the same submarine.
    fn reset(&mut self) {
        self.sim = Simulation::new(&self.records, &self.prefabs, SimOptions::default());
    }

    fn origin(&self) -> [f32; 2] {
        self.sim
            .physics()
            .submarine_world_position(0)
            .unwrap_or([0.0; 2])
    }

    fn spawn(&mut self, species: &str, local: [f32; 2], control: bool) -> EntityId {
        let o = self.origin();
        let id = self
            .sim
            .spawn_character(
                &self.characters,
                species,
                [local[0] + o[0], local[1] + o[1]],
            )
            .expect("spawn");
        if control {
            assert!(
                self.sim
                    .create_character_inventory(&self.characters, id, "")
            );
            assert!(
                self.sim
                    .set_character_input(id, Some(MovementInput::default()))
            );
        }
        id
    }

    fn collider(&self, ch: EntityId) -> [f32; 2] {
        self.sim
            .snapshot()
            .characters
            .into_iter()
            .find(|c| c.id == ch)
            .expect("character")
            .collider
            .position
    }

    /// The widest hull: (left, bottom, width) in sub-local px.
    fn widest_hull(&self) -> [f32; 3] {
        let world = self.sim.world();
        world
            .resource::<EntityOrder>()
            .hulls
            .iter()
            .filter_map(|&e| world.get::<HullState>(e))
            .map(|h| {
                [
                    h.rect.x as f32,
                    (h.rect.y - h.rect.h) as f32,
                    h.rect.w as f32,
                ]
            })
            .max_by(|a, b| a[2].total_cmp(&b[2]))
            .expect("hulls")
    }
}

fn held(held: bool) -> KeyState {
    KeyState { held, hit: false }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_revolver_damages_a_crawler() {
    let mut h = humpback();
    let [left, bottom, width] = h.widest_hull();
    eprintln!("widest hull: x {left}…{}, bottom {bottom}", left + width);
    let x0 = left + width * 0.25;
    let human = h.spawn("Human", [x0, bottom + 100.0], true);
    let crawler = h.spawn(
        "Crawler",
        [x0 + 300.0_f32.min(width * 0.5), bottom + 80.0],
        false,
    );
    for _ in 0..60 {
        h.sim.tick();
    }
    let gun = h
        .sim
        .spawn_item_in_inventory(human, "revolver")
        .expect("revolver");
    assert!(h.sim.equip_item(human, gun));
    for _ in 0..6 {
        assert!(
            h.sim
                .spawn_item_in_container(gun, 0, "revolverround")
                .is_some(),
            "rounds"
        );
    }
    for _ in 0..70 {
        h.sim.tick();
    }
    let reg_index = h
        .sim
        .affliction_prefabs()
        .and_then(|r| r.index("gunshotwound"))
        .expect("gunshotwound");
    let wounds = |sim: &Simulation| {
        sim.character_health(crawler).map_or(0.0, |hc| {
            hc.afflictions()
                .filter(|(a, _)| a.prefab == reg_index)
                .map(|(a, _)| a.strength)
                .sum::<f32>()
        })
    };
    let mut fired = 0;
    let mut impacts = Vec::new();
    for _ in 0..240 {
        let target = h.collider(crawler);
        h.sim.set_character_cursor(human, Some(target));
        h.sim.set_interaction_input(
            human,
            InteractionInput {
                aim: held(true),
                shoot: held(true),
                ..InteractionInput::default()
            },
        );
        h.sim.tick();
        for e in h.sim.take_weapon_events() {
            match e {
                WeaponEvent::Fired { .. } => fired += 1,
                WeaponEvent::Impact { target, damage, .. } => impacts.push((target, damage)),
                _ => {}
            }
        }
        if wounds(&h.sim) > 0.0 && fired >= 2 {
            break;
        }
    }
    eprintln!(
        "fired {fired}, impacts {impacts:?}, crawler wounds {}",
        wounds(&h.sim)
    );
    assert!(fired >= 1, "the revolver never fired");
    assert!(wounds(&h.sim) > 0.0, "the crawler was not hit");
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_coilgun_fires_from_its_periscope() {
    let mut h = humpback();
    let scope = EntityId(534);
    let coilgun = EntityId(584);
    // Ammunition: an ammo box in every loader linked to the coilgun; full
    // batteries.
    let loaders: Vec<EntityId> = {
        let world = h.sim.world();
        let e = world
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(coilgun)
            .expect("coilgun");
        world
            .get::<abyssal_sim::sim::interaction::ItemInteract>(e)
            .map(|ii| ii.links.clone())
            .unwrap_or_default()
            .into_iter()
            .filter_map(|l| world.get::<abyssal_sim::sim::GameId>(l).map(|g| g.0))
            .collect()
    };
    eprintln!("coilgun loaders: {loaders:?}");
    assert!(!loaders.is_empty());
    for &l in &loaders {
        let _ = h.sim.spawn_item_in_container(l, 0, "coilgunammobox");
    }
    {
        let mut net = h.sim.power_mut();
        for d in net.devices_mut() {
            if let abyssal_sim::sim::power::Role::Battery(b) = &mut d.role {
                let cap = b.effective_capacity();
                b.set_charge(cap);
            }
        }
    }
    let human = h.spawn("Human", [1366.0, 90.0], true);
    for _ in 0..60 {
        h.sim.tick();
    }
    let o = h.origin();
    let at = [1366.5 + o[0], 86.5 + o[1]];
    let press = |sim: &mut Simulation, f: &dyn Fn(&mut InteractionInput)| {
        let mut input = InteractionInput::default();
        f(&mut input);
        sim.set_character_cursor(human, Some(at));
        sim.set_interaction_input(human, input);
        sim.tick();
    };
    for _ in 0..4 {
        press(&mut h.sim, &|_| {});
    }
    press(&mut h.sim, &|i| {
        i.select = KeyState {
            held: true,
            hit: true,
        }
    });
    assert_eq!(
        h.sim.interaction(human).expect("view").selected,
        Some(scope)
    );
    for _ in 0..180 {
        h.sim.tick();
    }
    h.sim.take_weapon_events();
    let mut fired = false;
    let aim_at = [at[0] + 400.0, at[1] + 600.0];
    for _ in 0..120 {
        h.sim.set_character_cursor(human, Some(aim_at));
        h.sim.set_interaction_input(
            human,
            InteractionInput {
                aim: held(true),
                shoot: held(true),
                ..InteractionInput::default()
            },
        );
        let before = h.sim.turret_state(coilgun).expect("turret").rotation;
        h.sim.tick();
        if let Some(angle) = h.sim.take_weapon_events().iter().find_map(|e| match e {
            WeaponEvent::Fired { item, angle, .. } if *item == coilgun => Some(*angle),
            _ => None,
        }) {
            // `turrets.md` §13 (Abyssal timing note): the periscope shot
            // ran before this tick's item stage turned the barrel; its
            // particles start at the barrel drawn after the tick.
            let after = h.sim.turret_state(coilgun).expect("turret").rotation;
            eprintln!(
                "shot while turning {:.2}° this tick",
                (after - before).to_degrees()
            );
            assert!(
                (angle + after).abs() < 1e-4,
                "angle {angle}, barrel {after}"
            );
            fired = true;
            break;
        }
    }
    let st = h.sim.turret_state(coilgun).expect("turret");
    eprintln!(
        "coilgun: rotation {:.1}°, target {:.1}°",
        st.rotation.to_degrees(),
        st.target.to_degrees()
    );
    assert!(fired, "the coilgun never fired");
    assert!(!h.sim.projectiles().is_empty(), "a bolt flies");
}

/// `handheld-weapons.md` §5.3–§5.5, §9 item 7a: a thrown frag grenade arms
/// its fuse at release (`OnSecondaryUse` → `<Use/>`), burns down and
/// explodes about 250 ticks later; the explosion is the thrower's.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_thrown_frag_grenade_explodes() {
    let mut h = humpback();
    let [left, bottom, width] = h.widest_hull();
    let human = h.spawn("Human", [left + width * 0.3, bottom + 100.0], true);
    for _ in 0..60 {
        h.sim.tick();
    }
    let g = h
        .sim
        .spawn_item_in_inventory(human, "fraggrenade")
        .expect("grenade");
    assert!(h.sim.equip_item(human, g));
    h.sim.tick();
    let start = h.collider(human);
    let target = [start[0] + 300.0, start[1] + 100.0];
    let mut thrown_at = None;
    let mut exploded_at = None;
    for t in 0..600u32 {
        let throwing = thrown_at.is_none();
        h.sim.set_character_cursor(human, Some(target));
        h.sim.set_interaction_input(
            human,
            InteractionInput {
                aim: held(throwing),
                shoot: held(throwing),
                ..InteractionInput::default()
            },
        );
        h.sim.tick();
        for e in h.sim.take_weapon_events() {
            match e {
                WeaponEvent::Thrown { .. } if thrown_at.is_none() => thrown_at = Some(t),
                WeaponEvent::Exploded(_) if exploded_at.is_none() => exploded_at = Some(t),
                _ => {}
            }
        }
        if exploded_at.is_some() {
            break;
        }
    }
    eprintln!("thrown at tick {thrown_at:?}, exploded at {exploded_at:?}");
    let thrown = thrown_at.expect("never thrown");
    // 24 ticks of wind-up + 7 of swing (§5.3).
    assert!((29..=33).contains(&thrown), "release tick {thrown}");
    let boom = exploded_at.expect("never exploded");
    let fuse = boom - thrown;
    assert!((248..=253).contains(&fuse), "fuse {fuse} ticks");
    for _ in 0..2 {
        h.sim.tick();
    }
    assert!(h.sim.inventories().is_some());
    let gone = h
        .sim
        .world()
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(g)
        .is_none();
    assert!(gone, "the grenade is removed after exploding");
}

/// `holdable.md` §16 test 15: the vanilla holdables of §14 load with the
/// spec's values; every vanilla item with a holdable gets one.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_holdables_load_with_the_worked_example_values() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, _) = content(&install);
    let holdable = |id: &str| {
        let p = prefabs
            .items
            .iter()
            .find(|p| p.identifier.eq_ignore_ascii_case(id))
            .unwrap_or_else(|| panic!("{id}"));
        WeaponDefs::parse(p)
            .holdable()
            .cloned()
            .unwrap_or_else(|| panic!("{id} has a holdable"))
    };
    let revolver = holdable("revolver");
    assert_eq!(revolver.aim_pos, [70.0, 5.0]);
    assert_eq!(revolver.hold_pos, [0.0, 0.0]);
    assert_eq!(revolver.handle1, [-25.0, -7.0]);
    assert!(revolver.control_pose);
    let flashlight = holdable("flashlight");
    assert_eq!(flashlight.hold_pos, [30.0, -50.0]);
    assert_eq!(flashlight.aim_pos, [60.0, 0.0]);
    assert_eq!(flashlight.handle1, [-20.0, 0.0]);
    let wrench = holdable("wrench");
    assert_eq!(wrench.name, "meleeweapon");
    assert_eq!(wrench.aim_pos, [40.0, 5.0]);
    assert_eq!(wrench.handle1, [-8.0, 0.0]);
    assert_eq!(wrench.hold_angle, 60.0);
    let smg = holdable("smg");
    assert_eq!(smg.hold_pos, [40.0, -10.0]);
    assert_eq!(smg.aim_pos, [45.0, -10.0]);
    assert_eq!(smg.handle1, [-30.0, -15.0]);
    assert_eq!(smg.handle2, Some([26.0, 5.0]));
    assert_eq!(smg.hold_angle, -35.0);
    let extinguisher = holdable("extinguisher");
    assert!(extinguisher.control_pose);
    assert_eq!(extinguisher.handle2, Some([-10.0, 40.0]));
    for id in ["weldingtool", "plasmacutter"] {
        let h = holdable(id);
        assert!(h.aim_pos != [0.0; 2], "{id} aims");
    }
}

/// The condition of an item.
fn condition(sim: &Simulation, id: EntityId) -> Option<f32> {
    let world = sim.world();
    let e = world.resource::<abyssal_sim::sim::EntityIndex>().get(id)?;
    world
        .get::<abyssal_sim::sim::ItemCondition>(e)
        .map(|c| c.value)
}

/// Every vanilla item with `OnUse`/`OnSecondaryUse` effects on a
/// `Holdable`, `MeleeWeapon`, `Throwable`, `RangedWeapon`, `Pickable` or
/// `Wearable` component, held (or worn) by a human with Aim + Use + Shoot
/// held: does the use path trigger that component (`interaction.md` §10)?
/// Melee weapons apply `OnUse` at impact (they need a target) and are only
/// listed. The captain's pipe must smoke its tobacco.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn vanilla_usable_items_fire_their_use_effects() {
    use abyssal_sim::sim::interaction::InteractionEvent;
    let mut h = humpback();
    let [left, bottom, width] = h.widest_hull();
    let start = [left + width * 0.5, bottom + 100.0];
    let fresh = |h: &mut Humpback| {
        h.reset();
        let human = h.spawn("Human", start, true);
        for _ in 0..60 {
            h.sim.tick();
        }
        human
    };
    let mut human = fresh(&mut h);
    const KINDS: [&str; 6] = [
        "holdable",
        "meleeweapon",
        "throwable",
        "rangedweapon",
        "pickable",
        "wearable",
    ];
    struct Case {
        identifier: String,
        component: usize,
        kind: String,
        secondary: bool,
        contained: Vec<String>,
    }
    let mut cases = Vec::new();
    for p in &h.prefabs.items {
        for (k, c) in p.components.iter().enumerate() {
            let kind = c.name.to_ascii_lowercase();
            if !KINDS.contains(&kind.as_str()) {
                continue;
            }
            for se in c.element.children.iter().filter(|e| e.is("statuseffect")) {
                let t = se.attr("type").unwrap_or("").trim().to_ascii_lowercase();
                let secondary = match t.as_str() {
                    "onuse" => false,
                    "onsecondaryuse" => true,
                    _ => continue,
                };
                // Contained requirements of the effect and of the component
                // (rounds of ranged weapons).
                let contained = se
                    .children
                    .iter()
                    .chain(c.element.children.iter())
                    .filter(|r| r.is("requireditem") || r.is("requireditems"))
                    .filter(|r| {
                        r.attr("type")
                            .is_some_and(|t| t.trim().eq_ignore_ascii_case("contained"))
                    })
                    .filter_map(|r| r.attr("items").or_else(|| r.attr("identifiers")))
                    .filter_map(|v| v.split(',').next().map(|s| s.trim().to_lowercase()))
                    .collect();
                if !cases.iter().any(|x: &Case| {
                    x.identifier == p.identifier && x.component == k && x.secondary == secondary
                }) {
                    cases.push(Case {
                        identifier: p.identifier.clone(),
                        component: k,
                        kind: kind.clone(),
                        secondary,
                        contained,
                    });
                }
            }
        }
    }
    let (mut works, mut fails, mut skipped) = (Vec::new(), Vec::new(), Vec::new());
    let target = h.collider(human);
    for case in &cases {
        if case.kind == "meleeweapon" {
            skipped.push(format!("{} (melee: OnUse at impact)", case.identifier));
            continue;
        }
        // Earlier cases may have hurt the human (thrown grenades explode,
        // shells breach the hull): revive, and start over in a fresh
        // submarine when the place itself has become lethal.
        h.sim.revive_character(human, true);
        h.sim.tick();
        if h.sim.character_health(human).is_none_or(|hc| hc.dead) {
            human = fresh(&mut h);
        }
        let Some(item) = h.sim.spawn_item_in_inventory(human, &case.identifier) else {
            skipped.push(format!("{} (does not fit)", case.identifier));
            continue;
        };
        // Wearables are worn; the rest held like a player holds them
        // (`equip_item` only wears two-handed guns with a bag wearable).
        if case.kind == "wearable" || !h.sim.hold_item(human, item) {
            let _ = h.sim.equip_item(human, item);
        }
        for c in &case.contained {
            // An identifier, else the first prefab with that tag.
            let id = h
                .prefabs
                .items
                .iter()
                .find(|p| p.identifier.eq_ignore_ascii_case(c))
                .or_else(|| {
                    h.prefabs
                        .items
                        .iter()
                        .find(|p| p.tags.iter().any(|t| t.eq_ignore_ascii_case(c)))
                })
                .map(|p| p.identifier.clone());
            if let Some(id) = id {
                let _ = h.sim.spawn_item_in_container(item, 0, &id);
            }
        }
        h.sim.take_interaction_events();
        // Events name the entity; a consumed item's id may be reused at
        // once (a banana becomes a peel).
        let entity = h
            .sim
            .world()
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(item);
        let mut fired = false;
        for _ in 0..90 {
            h.sim
                .set_character_cursor(human, Some([target[0] + 200.0, target[1]]));
            h.sim.set_interaction_input(
                human,
                InteractionInput {
                    aim: held(true),
                    use_key: held(true),
                    shoot: held(true),
                    ..InteractionInput::default()
                },
            );
            h.sim.tick();
            for e in h.sim.take_interaction_events() {
                if let InteractionEvent::Used {
                    item: i,
                    component,
                    secondary,
                    ..
                } = e
                    && Some(i) == entity
                    && component == case.component
                    && secondary == case.secondary
                {
                    fired = true;
                }
            }
        }
        let label = format!(
            "{} [{} #{} {}] condition {:?}",
            case.identifier,
            case.kind,
            case.component,
            if case.secondary {
                "OnSecondaryUse"
            } else {
                "OnUse"
            },
            condition(&h.sim, item)
        );
        if fired {
            works.push(label);
        } else {
            fails.push(label);
        }
        h.sim
            .set_interaction_input(human, InteractionInput::default());
        h.sim.remove_item(item);
        h.sim.tick();
    }
    eprintln!("works ({}): {works:#?}", works.len());
    eprintln!("does not fire ({}): {fails:#?}", fails.len());
    eprintln!("skipped ({}): {skipped:#?}", skipped.len());

    // The captain's pipe smokes its tobacco: −4 per second (a fresh
    // submarine: the sweep may have wrecked this one).
    human = fresh(&mut h);
    let pipe = h
        .sim
        .spawn_item_in_inventory(human, "captainspipe")
        .expect("pipe");
    assert!(h.sim.equip_item(human, pipe));
    let owned = h
        .sim
        .inventories()
        .map(|s| {
            s.owned_by(pipe)
                .iter()
                .map(|&i| s.get(i).map(|x| x.all_items()))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let tobacco = h
        .sim
        .spawn_item_in_container(pipe, 0, "pipetobacco")
        .unwrap_or_else(|| panic!("tobacco; containers {owned:?}"));
    let before = condition(&h.sim, tobacco).expect("condition");
    for _ in 0..60 {
        h.sim.set_interaction_input(
            human,
            InteractionInput {
                aim: held(true),
                ..InteractionInput::default()
            },
        );
        h.sim.tick();
    }
    let after = condition(&h.sim, tobacco).expect("condition");
    assert!(
        (before - after - 4.0).abs() < 0.2,
        "tobacco {before} → {after} after 1 s of smoking"
    );
    assert!(
        works.iter().any(|w| w.starts_with("captainspipe")),
        "the pipe's secondary use fires"
    );
    // Food and drink with `characterusable="false"`: drinking runs the
    // secondary use until the condition is ≤ 1, then `<Use/>` runs OnUse
    // (afflictions on the drinker) and OnBroken removes the bottle.
    h.sim.remove_item(pipe);
    let drink = h
        .sim
        .spawn_item_in_inventory(human, "energydrink")
        .expect("drink");
    assert!(h.sim.equip_item(human, drink));
    let e = h
        .sim
        .world()
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(drink)
        .expect("entity");
    let mut gone = false;
    for _ in 0..600 {
        h.sim.set_interaction_input(
            human,
            InteractionInput {
                aim: held(true),
                ..InteractionInput::default()
            },
        );
        h.sim.tick();
        if h.sim.world().get_entity(e).is_err() {
            gone = true;
            break;
        }
    }
    assert!(gone, "the energy drink was drunk and removed");
}

/// The vanilla two-handed guns that also have `<Wearable slots="Bag">`
/// (`inventory.md` §6.2, §6.10, §12.3): spawned equipped they are worn on
/// the back (not held); the player's equip action (`hold_item`) puts them
/// into both hands, and loaded with their contained ammo they fire.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_two_handed_guns_are_held_in_both_hands_and_fire() {
    use abyssal_content::prefabs::inventory::slot;
    const GUNS: [&str; 7] = [
        "grenadelauncher",
        "hmg",
        "scrapcannon",
        "autoshotgun",
        "assaultrifle",
        "nucleargun",
        "arcemitter",
    ];
    let mut h = humpback();
    let [left, bottom, width] = h.widest_hull();
    let start = [left + width * 0.25, bottom + 100.0];
    let mut problems = Vec::new();
    for gun_id in GUNS {
        h.reset();
        let human = h.spawn("Human", start, true);
        for _ in 0..60 {
            h.sim.tick();
        }
        let types = h.sim.character_slot_types(human);
        let slots_of = |sim: &Simulation, item: EntityId| {
            let s = sim.inventories().expect("inventories");
            let inv = s.character_inventory(human).expect("inventory");
            s.get(inv).expect("inventory").find_all(item)
        };
        let held_now = |sim: &Simulation| sim.inventories().expect("inventories").held_items(human);
        let gun = h
            .sim
            .spawn_item_in_inventory(human, gun_id)
            .unwrap_or_else(|| panic!("{gun_id} spawns"));
        // §6.10: equipping as spawned gear wears it in the bag slot.
        assert!(h.sim.equip_item(human, gun), "{gun_id}: equip_item");
        let worn: Vec<u32> = slots_of(&h.sim, gun).iter().map(|&k| types[k]).collect();
        assert_eq!(worn, vec![slot::BAG], "{gun_id}: worn on the back");
        assert!(held_now(&h.sim).is_empty(), "{gun_id}: not held yet");
        // §12.3: the player's equip action takes it into both hands.
        assert!(h.sim.hold_item(human, gun), "{gun_id}: hold_item");
        let mut hands: Vec<u32> = slots_of(&h.sim, gun).iter().map(|&k| types[k]).collect();
        hands.sort_unstable();
        let mut both = vec![slot::RIGHT_HAND, slot::LEFT_HAND];
        both.sort_unstable();
        assert_eq!(hands, both, "{gun_id}: in both hands");
        assert_eq!(held_now(&h.sim), vec![gun], "{gun_id}: held");
        // Load every contained requirement of the ranged weapon.
        let prefab = h
            .prefabs
            .items
            .iter()
            .find(|p| p.identifier == gun_id)
            .expect("prefab");
        let mut needs: Vec<String> = Vec::new();
        for c in prefab
            .components
            .iter()
            .filter(|c| c.name.eq_ignore_ascii_case("rangedweapon"))
        {
            for r in c
                .element
                .children
                .iter()
                .filter(|r| r.is("requireditem") || r.is("requireditems"))
                .filter(|r| {
                    r.attr("type")
                        .is_some_and(|t| t.trim().eq_ignore_ascii_case("contained"))
                })
            {
                if let Some(first) = r
                    .attr("items")
                    .or_else(|| r.attr("identifiers"))
                    .and_then(|v| v.split(',').next())
                {
                    let first = first.trim().to_lowercase();
                    if !needs.contains(&first) {
                        needs.push(first);
                    }
                }
            }
        }
        let mut loaded = Vec::new();
        for need in &needs {
            let id = h
                .prefabs
                .items
                .iter()
                .find(|p| p.identifier.eq_ignore_ascii_case(need))
                .or_else(|| {
                    h.prefabs
                        .items
                        .iter()
                        .find(|p| p.tags.iter().any(|t| t.eq_ignore_ascii_case(need)))
                })
                .map(|p| p.identifier.clone());
            let Some(id) = id else {
                problems.push(format!("{gun_id}: no item for {need}"));
                continue;
            };
            match h.sim.spawn_item_in_container(gun, 0, &id) {
                Some(_) => loaded.push(id),
                None => problems.push(format!("{gun_id}: {id} does not go in")),
            }
        }
        // Equipping imposes a delay before the first shot.
        for _ in 0..90 {
            h.sim.tick();
        }
        let at = h.collider(human);
        let target = [at[0] + 300.0, at[1]];
        let mut fired = false;
        for _ in 0..180 {
            h.sim.set_character_cursor(human, Some(target));
            h.sim.set_interaction_input(
                human,
                InteractionInput {
                    aim: held(true),
                    shoot: held(true),
                    ..InteractionInput::default()
                },
            );
            h.sim.tick();
            if h.sim
                .take_weapon_events()
                .iter()
                .any(|e| matches!(e, WeaponEvent::Fired { .. }))
            {
                fired = true;
                break;
            }
        }
        eprintln!("{gun_id}: held in both hands, loaded {loaded:?}, fired {fired}");
        if !fired {
            problems.push(format!(
                "{gun_id}: held and loaded ({loaded:?}) but never fired"
            ));
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

/// Launches a vanilla projectile inside the submarine as a weapon with
/// `impulse` would.
fn launch(
    h: &mut Humpback,
    identifier: &str,
    at: [f32; 2],
    angle: f32,
    impulse: f32,
    user: Option<EntityId>,
) -> EntityId {
    use abyssal_sim::sim::EntityIndex;
    use abyssal_sim::sim::weapons::{projectile, to_space};
    let id = h.sim.spawn_item_at(identifier, at, Some(0)).expect("item");
    let entity = |sim: &Simulation, id| sim.world().resource::<EntityIndex>().get(id);
    let e = entity(&h.sim, id).expect("item");
    let user = user.and_then(|u| entity(&h.sim, u));
    let position = to_space(h.sim.world(), Some(0), at);
    assert!(projectile::internal_launch(
        h.sim.world_mut(),
        e,
        &projectile::Launch {
            user,
            launcher: None,
            space: Some(0),
            position,
            rotation: angle,
            ignored: Vec::new(),
            damage_multiplier: 1.0,
            extra_impulse: impulse,
        },
    ));
    id
}

/// Parity audit X1, X4, X5, X20: a vanilla flak bolt bursts next to a
/// monster, not at its start, and its 22 pieces of shrapnel fly on in a cone
/// around the bolt's direction.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_flak_bursts_next_to_a_monster() {
    let mut h = humpback();
    let [left, bottom, width] = h.widest_hull();
    let crawler = h.spawn("Crawler", [left + 120.0, bottom + 80.0], false);
    for _ in 0..30 {
        h.sim.tick();
    }
    let target = h.collider(crawler);
    let o = h.origin();
    let start = [o[0] + left + width - 100.0, target[1] + 20.0];
    eprintln!("crawler at {target:?}, bolt from {start:?}");
    assert!(start[0] - target[0] > 500.0, "a long room");
    h.sim.take_weapon_events();
    // To the left, as a flak cannon fires (launch impulse 70).
    launch(&mut h, "flakbolt", start, std::f32::consts::PI, 70.0, None);
    let mut burst = None;
    let mut shrapnel = Vec::new();
    for t in 0..30 {
        h.sim.tick();
        for e in h.sim.take_weapon_events() {
            match e {
                WeaponEvent::Exploded(x) if burst.is_none() => burst = Some((t, x.position)),
                WeaponEvent::Launched { angle, .. } if t > 0 => shrapnel.push(angle),
                _ => {}
            }
        }
        if !shrapnel.is_empty() {
            break;
        }
    }
    let (tick, at) = burst.expect("the bolt bursts");
    eprintln!("burst in tick {tick} at {at:?}, shrapnel {shrapnel:?}");
    let d = at[0] - target[0];
    // Within the sensor's 325 px and the crawler's own size, less what the
    // bolt flies on in the next ticks (about 100 px each).
    assert!((0.0..480.0).contains(&d), "{d} px from the crawler");
    assert_eq!(shrapnel.len(), 22);
    for a in shrapnel {
        let off = (a.abs() - std::f32::consts::PI).abs().to_degrees();
        assert!(off <= 121.0, "{off}°");
    }
}

/// Parity audit X10: a vanilla spear slows what it sticks in.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_spear_drags_on_its_target() {
    let mut h = humpback();
    let [left, bottom, width] = h.widest_hull();
    let victim = h.spawn("Human", [left + width * 0.5, bottom + 100.0], false);
    for _ in 0..60 {
        h.sim.tick();
    }
    let at = h.collider(victim);
    let spear = launch(
        &mut h,
        "spear",
        [at[0] - 250.0, at[1] + 10.0],
        0.0,
        20.0,
        None,
    );
    let drag = h
        .sim
        .affliction_prefabs()
        .and_then(|r| r.index("drag"))
        .expect("drag");
    let mut most = 0.0f32;
    for _ in 0..60 {
        h.sim.tick();
        let s = h.sim.character_health(victim).map_or(0.0, |hc| {
            hc.afflictions()
                .filter(|(a, _)| a.prefab == drag)
                .map(|(a, _)| a.strength)
                .sum::<f32>()
        });
        most = most.max(s);
    }
    let mass = h.sim.character(victim).map_or(0.0, |(_, rd)| rd.mass);
    eprintln!("drag {most} on {mass} kg");
    assert!(
        h.sim.projectiles().iter().any(|p| p.0 == spear),
        "the spear is still there"
    );
    assert!(most > 0.0, "the victim is not slowed");
}

/// The turrets of Home & Harbor on a hull of our own: a turret with its
/// loader and a battery, far from everything else.
fn mounted(h: &mut Humpback, turret: &str, loader: &str, ammo: &str) -> [EntityId; 2] {
    let xml = format!(
        r#"<Submarine name="Raft" gameversion="1.15.40.0">
          <Hull ID="1" rect="-1000,200,2000,400"/>
          <Structure ID="2" name="" identifier="shuttlewall" rect="-1016,216,2032,16"/>
          <Item ID="10" name="" identifier="{turret}" rect="0,360,144,136" linked="11">
            <Turret rotationlimits="180,360"/>
            <ConnectionPanel><input name="power_in"><link w="20" i="0"/></input>
              <input name="position_in"/><input name="trigger_in"/></ConnectionPanel></Item>
          <Item ID="11" name="" identifier="{loader}" rect="-300,0,93,177" linked="10"/>
          <Item ID="12" name="" identifier="supercapacitor" rect="-500,0,64,96">
            <PowerContainer charge="4000" capacity="4000"/>
            <ConnectionPanel><output name="power_out"><link w="20" i="1"/></output></ConnectionPanel></Item>
          <Item ID="20" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>
        </Submarine>"#
    );
    let doc = abyssal_xml::Document::parse(&xml).expect("a submarine");
    h.records = World::new();
    { h.records.load_submarine(&doc.root, &h.prefabs, [0.0; 2]) }.expect("loads");
    h.reset();
    let of = |sim: &Simulation, name: &str| {
        let prefab = sim.prefab_index(name).expect("a prefab");
        let world = sim.world();
        let mut all = world.resource::<EntityOrder>().items.iter();
        let is = |e: &&bevy_ecs::entity::Entity| {
            { world.get::<abyssal_sim::sim::ItemRef>(**e) }.is_some_and(|r| r.prefab == prefab)
        };
        let e = *all.find(is).expect("an item");
        world.get::<abyssal_sim::sim::GameId>(e).expect("an id").0
    };
    let (turret, loader) = (of(&h.sim, turret), of(&h.sim, loader));
    let box_ = h.sim.spawn_item_in_container(loader, 0, ammo);
    assert!(box_.is_some(), "{ammo} fits");
    for _ in 0..30 {
        h.sim.tick();
    }
    [turret, loader]
}

fn strength(sim: &Simulation, who: EntityId, affliction: &str) -> f32 {
    let index = sim.affliction_prefabs().and_then(|r| r.index(affliction));
    let index = index.expect("an affliction");
    sim.character_health(who).map_or(0.0, |h| {
        let of = h.afflictions().filter(|(a, _)| a.prefab == index);
        of.map(|(a, _)| a.strength).sum()
    })
}

/// `docs/specs/home-harbor/08-devices.md` §1, §3: the cutting laser burns
/// what its line reaches; its ammunition says how much and in which colour.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_cutting_laser_burns_what_its_line_reaches() {
    let mut h = humpback();
    let mut burns = Vec::new();
    for ammo in [
        "cuttinglaserammo_basic",
        "cuttinglaserammo_antiarmor",
        "cuttinglaserammo_antibio",
    ] {
        let [turret, _] = mounted(&mut h, "cuttinglaserturret", "cuttinglaserloader", ammo);
        assert!(h.sim.turret_lines().is_empty(), "off without a shot");
        let prey = h.spawn("Crawler", [72.0, 1500.0], false);
        let gunner = h.spawn("Human", [0.0, 60.0], true);
        // Straight up.
        assert!(h.sim.deliver_signal(turret, "position_in", "270"));
        let (mut hits, mut shown, mut fired) = (0, 0, 0);
        for _ in 0..240 {
            assert!(h.sim.deliver_signal(turret, "position_in", "270"));
            assert!(h.sim.deliver_signal(turret, "trigger_in", "1"));
            // A signal from nobody leaves the turret without a gunner.
            assert!(h.sim.seat_gunner(turret, gunner));
            h.sim.tick();
            shown += h.sim.turret_lines().len();
            let is =
                |e: &WeaponEvent| matches!(e, WeaponEvent::Fired { item, .. } if *item == turret);
            fired += h.sim.take_weapon_events().iter().filter(|e| is(e)).count();
            use abyssal_sim::sim::repair_tool::{HitTarget, RepairToolEvent as E};
            let is = |e: &E| matches!(e, E::Hit { item, target: HitTarget::Character, .. } if *item == turret);
            hits += h
                .sim
                .take_repair_tool_events()
                .iter()
                .filter(|e| is(e))
                .count();
        }
        let harm = [
            strength(&h.sim, prey, "burn"),
            strength(&h.sim, prey, "radiationsickness"),
        ];
        eprintln!("{ammo}: {fired} shots, {hits} hits, {shown} lines, {harm:?}");
        assert!(fired > 0 && hits > 0 && shown > 0, "{ammo}");
        burns.push(harm);
    }
    assert!(burns[0][0] > 0.0 && burns[1][0] > 0.0);
    assert!(burns[2][1] > 0.0, "the green one poisons");
}

/// §4: the arcs of the Thales cannon leave its muzzle to where it points;
/// the bolts change how far they reach.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_thales_cannon_strikes_from_its_muzzle() {
    use abyssal_sim::sim::misc_items::MiscEvent;
    let mut h = humpback();
    let mut lengths = Vec::new();
    for ammo in ["thalescannonammobox", "thalescannonammoboxchaining"] {
        let [turret, _] = mounted(&mut h, "thalescannon", "thalescannonloader", ammo);
        let prey = h.spawn("Crawler", [72.0, 2200.0], false);
        let gunner = h.spawn("Human", [0.0, 60.0], true);
        let mut strike = None;
        for _ in 0..400 {
            assert!(h.sim.deliver_signal(turret, "position_in", "270"));
            assert!(h.sim.deliver_signal(turret, "trigger_in", "1"));
            // A signal from nobody leaves the turret without a gunner.
            assert!(h.sim.seat_gunner(turret, gunner));
            h.sim.tick();
            strike = h.sim.take_misc_events().into_iter().find_map(|e| match e {
                MiscEvent::Discharged {
                    nodes, hits, ammo, ..
                } => Some((nodes, hits, ammo)),
                _ => None,
            });
            if strike.is_some() {
                break;
            }
        }
        let (nodes, hits, with) = strike.expect("a strike");
        let top = nodes.iter().map(|n| n.position[1]).fold(f32::MIN, f32::max);
        let shock = strength(&h.sim, prey, "electricshock");
        eprintln!(
            "{ammo}: {} nodes from {:?} up to {top}, {} hits, shock {shock}",
            nodes.len(),
            nodes[0].position,
            hits.len()
        );
        assert!(with.is_some(), "it knows its ammunition");
        assert!(nodes[0].position[1] > 350.0, "it starts at the muzzle");
        assert!(!hits.is_empty() && shock > 0.0);
        lengths.push(top);
    }
    assert!(lengths[0] > lengths[1], "{lengths:?}");
}
