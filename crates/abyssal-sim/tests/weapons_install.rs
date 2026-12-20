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
    Humpback { sim, characters }
}

impl Humpback {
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
        h.sim.tick();
        if h.sim
            .take_weapon_events()
            .iter()
            .any(|e| matches!(e, WeaponEvent::Fired { item, .. } if *item == coilgun))
        {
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
