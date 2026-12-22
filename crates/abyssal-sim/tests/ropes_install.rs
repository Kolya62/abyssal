// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ropes on the install (`docs/specs/ropes.md` §18 item 14): the vanilla
//! rope items load with the spec's values (§14), and in Humpback a harpoon
//! spear fired into a crawler pulls it towards the shooter. Ignored by
//! default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-sim --test ropes_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
use abyssal_sim::sim::ropes::rules::RopeDef;
use abyssal_sim::sim::weapons::WeaponEvent;
use abyssal_sim::sim::{EntityOrder, HullState};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};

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

fn rope_def(prefabs: &MapPrefabs, id: &str) -> RopeDef {
    let p = prefabs
        .items
        .iter()
        .find(|p| p.identifier == id)
        .unwrap_or_else(|| panic!("{id}"));
    let c = p
        .components
        .iter()
        .find(|c| c.name.eq_ignore_ascii_case("rope"))
        .unwrap_or_else(|| panic!("{id} rope"));
    RopeDef::parse(&c.element)
}

/// §14: the vanilla values, including the coilgun harpoons' ignored pitch
/// slide on `<ReelSound>`.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_ropes_load_with_the_spec_values() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, _) = content(&install);
    let s = rope_def(&prefabs, "spear");
    assert_eq!(
        (s.source_pull, s.target_pull, s.projectile_pull),
        (300.0, 150.0, 5.0)
    );
    assert_eq!(s.max_length, 1500.0);
    assert!(!s.snap_on_collision && s.lerp_forces && s.tile);
    assert_eq!(
        (s.target_min_mass, s.snap_anim_duration, s.sprite_width),
        (10.0, 0.5, 3)
    );
    assert_eq!(s.reel_pitch, [1.0, 2.25]);
    let c = rope_def(&prefabs, "coilgunharpoon");
    assert_eq!((c.source_pull, c.target_pull), (20000.0, 20000.0));
    assert!(!c.snap_when_fired_again && !c.increase_escaping);
    assert_eq!(c.reel_pitch, [1.0, 1.0]);
    let t = rope_def(&prefabs, "tonguetendon");
    assert_eq!((t.max_angle, t.max_length), (60.0, 5000.0));
    assert!(!t.break_from_middle);
    let strong = rope_def(&prefabs, "coilgunharpoonstrong");
    assert_eq!(
        (strong.source_pull, strong.min_pull_distance),
        (200000.0, 2000.0)
    );
}

/// A spear stuck in a crawler pulls it towards the shooter (§5.8).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn humpback_harpoon_rope_pulls_a_crawler() {
    let mut h = humpback();
    let [left, bottom, width] = h.widest_hull();
    let x0 = left + width * 0.2;
    let human = h.spawn("Human", [x0, bottom + 100.0], true);
    let crawler = h.spawn(
        "Crawler",
        [x0 + 450.0_f32.min(width * 0.6), bottom + 80.0],
        false,
    );
    for _ in 0..60 {
        h.sim.tick();
    }
    // The crawler only gets reeled in: its own leap at the shooter would end
    // the test early (the rope snaps when the spear passes the shooter).
    h.sim.set_enemy_ai_enabled(false);
    let gun = h
        .sim
        .spawn_item_in_inventory(human, "harpoongun")
        .expect("harpoon gun");
    assert!(h.sim.equip_item(human, gun));
    assert!(h.sim.spawn_item_in_container(gun, 0, "spear").is_some());
    for _ in 0..120 {
        h.sim.tick();
    }
    let aim = |h: &mut Humpback, shoot: bool| {
        let target = h.collider(crawler);
        h.sim.set_character_cursor(human, Some(target));
        h.sim.set_interaction_input(
            human,
            InteractionInput {
                aim: held(true),
                shoot: held(shoot),
                ..InteractionInput::default()
            },
        );
        h.sim.tick();
    };
    for _ in 0..40 {
        aim(&mut h, false);
    }
    h.sim.take_weapon_events();
    let mut spear = None;
    for _ in 0..30 {
        aim(&mut h, true);
        for e in h.sim.take_weapon_events() {
            if let WeaponEvent::Launched { item, .. } = e {
                spear = Some(item);
            }
        }
        if spear.is_some() {
            break;
        }
    }
    let spear = spear.expect("the spear was launched");
    let mut stuck = false;
    for _ in 0..90 {
        aim(&mut h, false);
        let (_, _, dragged) = h.sim.rope_flags(crawler);
        if dragged {
            stuck = true;
            break;
        }
    }
    eprintln!("rope {:?}, stuck {stuck}", h.sim.rope_state(spear));
    assert!(stuck, "the spear did not stick in the crawler");
    assert!(h.sim.rope_flags(human).0, "the shooter holds a rope");
    // While it holds, the stuck limb is reeled in: the rope gets shorter,
    // and the spear stays stuck (`projectiles.md` §10: the locked slide and
    // the 1000 N break point hold under steady reeling).
    let stuck_now = |sim: &Simulation| {
        let e = sim
            .world()
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(spear)
            .expect("spear entity");
        sim.world()
            .get::<abyssal_sim::sim::weapons::Weapon>(e)
            .and_then(|w| w.projectile.as_ref())
            .is_some_and(|p| p.stick.is_some())
    };
    let (_, _, _, l0) = h.sim.rope_state(spear).expect("rope");
    let mut shortest = l0;
    for n in 0..120 {
        aim(&mut h, false);
        let (active, snapped, _, length) = h.sim.rope_state(spear).expect("rope");
        if n % 10 == 0 {
            eprintln!(
                "tick {n}: active {active} snapped {snapped} stuck {} length {length} crawler x {}",
                stuck_now(&h.sim),
                h.collider(crawler)[0]
            );
        }
        assert!(stuck_now(&h.sim), "the spear came loose at tick {n}");
        assert!(active && !snapped, "the rope snapped at tick {n}");
        shortest = shortest.min(length);
    }
    assert!(shortest < l0 - 30.0, "pulled in: {l0} → {shortest}");
}
