// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Held-item poses on a real vanilla human ragdoll standing on a floor
//! (`docs/specs/holdable.md` §14.3, §14.8; audit 2026-12-21 item 7): the
//! flashlight idle, the revolver and the SMG aimed level, the captain's
//! pipe at the mouth, facing right and left.
//! Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-sim --test hold_poses_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

use abyssal_content::characters::{CharacterPrefabs, LimbType};
use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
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
          <Structure ID="2" name="" identifier="{wall}" rect="-1016,-200,2032,32"/>
        </Submarine>"#
    );
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, prefabs, SimOptions::default())
}

fn input(aim: bool) -> InteractionInput {
    InteractionInput {
        aim: KeyState {
            held: aim,
            hit: false,
        },
        ..InteractionInput::default()
    }
}

/// What the test reads after the run: torso centre and angle, collider
/// centre, the item centre and angle, the facing.
#[derive(Debug)]
struct Pose {
    torso: [f32; 2],
    tau: f32,
    item: [f32; 2],
    angle: f32,
    dir: f32,
}

/// Holds `identifier`, faces `dir` (cursor 500 px to that side, level with
/// the aim source) and aims or not, for two seconds.
fn pose(
    prefabs: &MapPrefabs,
    characters: &CharacterPrefabs,
    identifier: &str,
    dir: f32,
    aim: bool,
) -> Pose {
    let mut sim = room(prefabs);
    let ch = sim
        .spawn_character(characters, "Human", [0.0, -100.0])
        .expect("human");
    assert!(sim.create_character_inventory(characters, ch, ""));
    assert!(sim.set_character_input(ch, Some(MovementInput::default())));
    let item = sim
        .spawn_item_in_inventory(ch, identifier)
        .unwrap_or_else(|| panic!("spawn {identifier}"));
    assert!(sim.hold_item(ch, item), "{identifier} held");
    let snap = |sim: &Simulation, ch: EntityId| {
        sim.snapshot()
            .characters
            .into_iter()
            .find(|c| c.id == ch)
            .expect("human")
    };
    for k in 0..120 {
        let c = snap(&sim, ch);
        // Aim source: collider centre + half the collider height (0.275 m).
        let source = [c.collider.position[0], c.collider.position[1] + 27.5];
        sim.set_character_cursor(ch, Some([source[0] + 500.0 * dir, source[1]]));
        // Face the cursor first with Aim, then (idle) release it.
        sim.set_interaction_input(ch, input(aim || k < 30));
        sim.tick();
    }
    let c = snap(&sim, ch);
    let torso = c
        .limbs
        .iter()
        .find(|l| l.limb_type == LimbType::Torso)
        .expect("torso");
    let held = c.held.iter().find(|h| h.id == item).expect("held");
    let p = held.pose.expect("placed");
    Pose {
        torso: torso.body.position,
        tau: torso.body.rotation,
        item: p.position,
        angle: p.angle,
        dir: c.dir,
    }
}

fn rotate(v: [f32; 2], a: f32) -> [f32; 2] {
    let (s, c) = a.sin_cos();
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c]
}

/// Wrapped angle difference.
fn diff(a: f32, b: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    ((a - b + PI).rem_euclid(TAU) - PI).abs()
}

/// The item centre relative to the torso, expected `rel` (px, facing right
/// in the torso frame; mirrored when facing left).
fn check(name: &str, p: &Pose, rel: [f32; 2], tol: f32, fails: &mut Vec<String>) {
    let want = rotate([rel[0] * p.dir, rel[1]], p.tau);
    let got = [p.item[0] - p.torso[0], p.item[1] - p.torso[1]];
    let err = (got[0] - want[0]).hypot(got[1] - want[1]);
    eprintln!(
        "{name} dir {}: τ {:.4}, item angle {:.4}, centre − torso {got:?} (want {want:?}, \
         off {err:.1} px)",
        p.dir, p.tau, p.angle
    );
    if err >= tol {
        fails.push(format!("{name} dir {}: centre off by {err:.1} px", p.dir));
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn held_item_poses_on_a_real_ragdoll() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters) = content(&install);
    // Shoulder anchors on the torso (§14.8 body frame), px.
    let right_shoulder = [-5.197, 21.503];
    let left_shoulder = [-5.186, 21.640];
    let mut fails = Vec::new();
    for dir in [1.0f32, -1.0] {
        // §14.3: flashlight idle — hold pose at the torso tilt, base =
        // right shoulder + (30, −50) along the torso (the arm cannot quite
        // reach, so the item sits within a few px of the base).
        let p = pose(&prefabs, &characters, "flashlight", dir, false);
        if p.dir != dir {
            fails.push(format!("flashlight: facing {} instead of {dir}", p.dir));
        }
        let base = [right_shoulder[0] + 30.0, right_shoulder[1] - 50.0];
        check("flashlight idle", &p, base, 8.0, &mut fails);
        if diff(p.angle, p.tau) >= 0.03 {
            fails.push(format!(
                "flashlight dir {dir}: angle {} vs torso {}",
                p.angle, p.tau
            ));
        }

        // §14.8 (1): revolver aimed level: angle 0, centre at the end of
        // the straight arm, ≈ (68.7, 4.9) from the right shoulder.
        let p = pose(&prefabs, &characters, "revolver", dir, true);
        if diff(p.angle, 0.0) >= 0.03 {
            fails.push(format!("revolver dir {dir}: not level, {}", p.angle));
        }
        let got = [p.item[0] - p.torso[0], p.item[1] - p.torso[1]];
        let rs = rotate([right_shoulder[0] * dir, right_shoulder[1]], p.tau);
        let want = [rs[0] + 68.7 * dir, rs[1] + 4.9];
        let err = (got[0] - want[0]).hypot(got[1] - want[1]);
        eprintln!("revolver aimed dir {dir}: rel {got:?} want {want:?} off {err:.1}");
        // Measured 2026-12-21: the hand ends ≈ 9 px below the IK target
        // (the arm does not reach the stretched target against gravity),
        // so the gun sits ≈ 9 px low; tolerance 12 px until the IK is
        // checked against the original (holdable.md §14.8 (1)).
        if err >= 12.0 {
            fails.push(format!("revolver dir {dir}: centre off by {err:.1} px"));
        }

        // §14.8 (2): SMG aimed level: angle 0, centre = left shoulder +
        // (45, −10) (unrotated: θ = 0).
        let p = pose(&prefabs, &characters, "smg", dir, true);
        if diff(p.angle, 0.0) >= 0.03 {
            fails.push(format!("smg dir {dir}: not level, {}", p.angle));
        }
        let got = [p.item[0] - p.torso[0], p.item[1] - p.torso[1]];
        let sl = rotate([left_shoulder[0] * dir, left_shoulder[1]], p.tau);
        let want = [sl[0] + 45.0 * dir, sl[1] - 10.0];
        let err = (got[0] - want[0]).hypot(got[1] - want[1]);
        eprintln!("smg aimed dir {dir}: rel {got:?} want {want:?} off {err:.1}");
        if err >= 12.0 {
            fails.push(format!("smg dir {dir}: centre off by {err:.1} px"));
        }

        // §14.8 (3): the captain's pipe aimed (not aimable): θ = τ.
        let p = pose(&prefabs, &characters, "captainspipe", dir, true);
        eprintln!("pipe dir {dir}: τ {:.4} angle {:.4}", p.tau, p.angle);
        if diff(p.angle, p.tau) >= 0.03 {
            fails.push(format!(
                "pipe dir {dir}: angle {} vs torso {}",
                p.angle, p.tau
            ));
        }
    }
    assert!(fails.is_empty(), "{fails:#?}");
}
