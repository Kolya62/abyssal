// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Weapons on hand-written fixtures (`docs/specs/handheld-weapons.md` §9,
//! `projectiles.md` §16, `attacks-and-explosions.md` §13, `turrets.md`
//! §18): a controlled walker aims and shoots a hitscan gun at a dummy and
//! at a wall, a physical spear hits a wall in the next tick, explosions
//! fall off with distance and push limbs, an item takes explosion damage,
//! a turret fires through its `trigger_in`.

mod weapon_support;

use abyssal_sim::sim::interaction::InteractionInput;
use abyssal_sim::sim::weapons::WeaponEvent;
use abyssal_sim::{EntityId, Simulation};
use weapon_support::*;

#[test]
fn aimed_hitscan_gun_damages_a_dummy() {
    let chars = characters();
    let mut sim = build("");
    let shooter = walker(&mut sim, &chars, -300.0, true);
    let dummy = walker(&mut sim, &chars, 100.0, false);
    let gun = arm(&mut sim, shooter, "gun", "round", 3);
    assert_eq!(rounds_left(&sim, gun), 3);
    let at = sim.character(dummy).map(|(_, rd)| rd.sub).expect("dummy");
    let _ = at;
    let torso = {
        let snap = sim.snapshot();
        let c = snap
            .characters
            .iter()
            .find(|c| c.id == dummy)
            .expect("dummy");
        c.collider.position
    };
    // Without aiming nothing happens.
    sim.set_character_cursor(shooter, Some(torso));
    sim.set_interaction_input(
        shooter,
        InteractionInput {
            shoot: held(true),
            ..InteractionInput::default()
        },
    );
    sim.tick();
    assert_eq!(rounds_left(&sim, gun), 3);
    aim_at(&mut sim, shooter, torso, 30);
    let events = shoot(&mut sim, shooter, torso, 1);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WeaponEvent::Fired { .. })),
        "{events:?}"
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WeaponEvent::Tracer { .. }))
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WeaponEvent::Impact { damage, .. } if *damage > 0.0)),
        "{events:?}"
    );
    assert_eq!(rounds_left(&sim, gun), 2);
    let gsw = affliction(&sim, dummy, "gunshotwound");
    assert!((gsw - 24.0).abs() < 1e-3, "gunshot wound {gsw}");
    assert!(affliction(&sim, dummy, "bleeding") > 0.0);
    // Reload 0.5 s: holding the trigger fires again after 30 ticks.
    shoot(&mut sim, shooter, torso, 20);
    assert_eq!(rounds_left(&sim, gun), 2);
    shoot(&mut sim, shooter, torso, 15);
    assert_eq!(rounds_left(&sim, gun), 1);
    assert!(affliction(&sim, dummy, "gunshotwound") > 40.0);
}

#[test]
fn hitscan_round_damages_a_wall() {
    let chars = characters();
    let mut sim = build("");
    let shooter = walker(&mut sim, &chars, 300.0, true);
    arm(&mut sim, shooter, "gun", "round", 1);
    assert_eq!(wall_damage(&sim, TARGET_WALL), 0.0);
    aim_at(&mut sim, shooter, [700.0, -100.0], 30);
    let events = shoot(&mut sim, shooter, [700.0, -100.0], 1);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WeaponEvent::Tracer { .. }))
    );
    let d = wall_damage(&sim, TARGET_WALL);
    // Structure damage 10 on every section the 15 px circle touches.
    assert!(d >= 10.0, "wall damage {d}");
}

#[test]
fn physical_spear_hits_the_wall_next_tick() {
    let chars = characters();
    let mut sim = build("");
    let shooter = walker(&mut sim, &chars, 0.0, true);
    arm(&mut sim, shooter, "speargun", "spear", 1);
    aim_at(&mut sim, shooter, [700.0, -80.0], 30);
    let events = shoot(&mut sim, shooter, [700.0, -80.0], 1);
    let launched = events
        .iter()
        .find_map(|e| match e {
            WeaponEvent::Launched { item, .. } => Some(*item),
            _ => None,
        })
        .expect("launched");
    // The spear flies at impulse 20 + 5 = 25 m/s.
    let p0 = sim
        .projectiles()
        .iter()
        .find(|p| p.0 == launched)
        .map(|p| p.2)
        .expect("flying");
    sim.tick();
    let p1 = sim
        .projectiles()
        .iter()
        .find(|p| p.0 == launched)
        .map(|p| p.2)
        .expect("flying");
    let speed = (p1[0] - p0[0]).hypot(p1[1] - p0[1]) * 60.0 / 100.0;
    assert!((speed - 25.0).abs() < 1.5, "speed {speed} m/s");
    let mut hit = false;
    for _ in 0..120 {
        sim.tick();
        if wall_damage(&sim, TARGET_WALL) > 0.0 {
            hit = true;
            break;
        }
    }
    assert!(hit, "the spear never damaged the wall");
    assert!(wall_damage(&sim, TARGET_WALL) >= 15.0);
}

#[test]
fn explosion_falls_off_and_pushes() {
    let chars = characters();
    let mut sim = build(r#"<Item ID="10" name="" identifier="crate" rect="-420,-150,40,40"/>"#);
    let near = walker(&mut sim, &chars, -200.0, false);
    let far = walker(&mut sim, &chars, 200.0, false);
    let centre = [-200.0, FLOOR + 60.0];
    let vel_before = sim
        .character(near)
        .map(|(_, rd)| rd.limbs.len())
        .unwrap_or(0);
    assert!(vel_before > 0);
    assert!(sim.explode_at(
        r#"<Explosion range="500" force="5" structuredamage="20" itemdamage="100">
             <Affliction identifier="explosiondamage" strength="150"/>
           </Explosion>"#,
        centre,
        None,
    ));
    let a = affliction(&sim, near, "explosiondamage");
    let b = affliction(&sim, far, "explosiondamage");
    assert!(a > 0.0, "near {a}");
    assert!(b > 0.0 && b < a, "far {b} near {a}");
    // Divided over the limbs in range: the whole body never gets more
    // than the undivided strength.
    assert!(a <= 150.0 + 1e-3, "{a}");
    // The floor below the centre takes structure damage, falling off.
    let floor = sim.wall(EntityId(2)).expect("floor");
    let damaged: Vec<f32> = floor.sections.iter().map(|s| s.damage).collect();
    assert!(damaged.iter().any(|&d| d > 0.0));
    // Item damage × explosion damage multiplier × falloff.
    let crate_id = item_id(&sim, "crate");
    let crate_condition = sim
        .world()
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(crate_id)
        .and_then(|e| sim.world().get::<abyssal_sim::sim::ItemCondition>(e))
        .map(|c| c.value)
        .expect("crate");
    assert!(
        crate_condition < 100.0 && crate_condition > 50.0,
        "crate {crate_condition}"
    );
    // The client hears about it.
    let events = sim.take_weapon_events();
    assert!(events.iter().any(|e| matches!(e, WeaponEvent::Exploded(_))));
}

#[test]
fn turret_fires_through_trigger_in() {
    let chars = characters();
    let _ = &chars;
    // Turret 10, loader 11 (linked) with a bolt, battery 12 wired to the
    // turret's power_in.
    let mut sim = build(
        r#"<Item ID="10" name="" identifier="turret" rect="-100,150,100,100" linked="11">
             <ConnectionPanel><input name="power_in"><link w="20" i="0"/></input><input name="position_in"/><input name="trigger_in"/></ConnectionPanel></Item>
           <Item ID="11" name="" identifier="loader" rect="-300,0,60,60" linked="10"/>
           <Item ID="12" name="" identifier="battery" rect="-500,0,32,32">
             <ConnectionPanel><output name="power_out"><link w="20" i="1"/></output></ConnectionPanel></Item>
           <Item ID="20" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>"#,
    );
    let turret = item_id(&sim, "turret");
    let loader = item_id(&sim, "loader");
    let bolt = sim
        .spawn_item_in_container(loader, 0, "bolt")
        .expect("bolt");
    for _ in 0..5 {
        sim.tick();
    }
    let st = sim.turret_state(turret).expect("turret");
    assert!(
        (st.rotation - std::f32::consts::PI).abs() < 1e-4,
        "{}",
        st.rotation
    );
    sim.take_weapon_events();
    // A sender-less trigger (a circuit): the generic use fires.
    assert!(sim.deliver_signal(turret, "trigger_in", "1"));
    let events = sim.take_weapon_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WeaponEvent::Fired { .. })),
        "{events:?}"
    );
    assert!(
        sim.projectiles().iter().any(|p| p.0 == bolt),
        "the bolt flies"
    );
}

/// `turrets.md` §13 (Abyssal timing note): a turret fired while its barrel
/// turns reports its launch particles at the barrel pose drawn after the
/// tick (the rotation of the same tick's item stage), not at the pose of
/// the moment it fired.
#[test]
fn rotating_turret_reports_its_shot_at_the_drawn_barrel() {
    let mut sim = build(
        r#"<Item ID="10" name="" identifier="turret" rect="-100,150,100,100" linked="11">
             <ConnectionPanel><input name="power_in"><link w="20" i="0"/></input><input name="position_in"/><input name="trigger_in"/></ConnectionPanel></Item>
           <Item ID="11" name="" identifier="loader" rect="-300,0,60,60" linked="10"/>
           <Item ID="12" name="" identifier="battery" rect="-500,0,32,32">
             <ConnectionPanel><output name="power_out"><link w="20" i="1"/></output></ConnectionPanel></Item>
           <Item ID="20" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>"#,
    );
    let turret = item_id(&sim, "turret");
    let loader = item_id(&sim, "loader");
    sim.spawn_item_in_container(loader, 0, "bolt")
        .expect("bolt");
    for _ in 0..5 {
        sim.tick();
    }
    // Turn from 180° towards 300° and let the barrel pick up speed.
    assert!(sim.deliver_signal(turret, "position_in", "300"));
    for _ in 0..10 {
        sim.tick();
    }
    sim.take_weapon_events();
    let at_shot = sim.turret_view(turret).expect("turret").rotation;
    // Fired before the next tick's item stage turns the barrel (like a
    // periscope shot in the character stage).
    assert!(sim.deliver_signal(turret, "trigger_in", "1"));
    sim.tick();
    let drawn = sim.turret_view(turret).expect("turret");
    assert!(
        (drawn.rotation - at_shot).abs() > 1e-3,
        "the barrel turned during the tick: {at_shot} → {}",
        drawn.rotation
    );
    let (position, angle) = sim
        .take_weapon_events()
        .into_iter()
        .find_map(|e| match e {
            WeaponEvent::Fired {
                item,
                position,
                angle,
                ..
            } if item == turret => Some((position, angle)),
            _ => None,
        })
        .expect("the turret fired");
    // Shot direction = −firing rotation (§3.1); the tip is `firingoffset`
    // "0,−60" = 60 px along the barrel from the pivot (§3.2, scale 1).
    assert!(
        (angle + drawn.rotation).abs() < 1e-4,
        "angle {angle}, drawn barrel {}",
        drawn.rotation
    );
    let tip = [
        drawn.pivot[0] + 60.0 * drawn.rotation.cos(),
        drawn.pivot[1] - 60.0 * drawn.rotation.sin(),
    ];
    assert!(
        (position[0] - tip[0]).abs() < 1e-2 && (position[1] - tip[1]).abs() < 1e-2,
        "shot at {position:?}, drawn barrel tip {tip:?}"
    );
}

#[test]
fn melee_swing_hits_a_dummy() {
    let chars = characters();
    let mut sim = build("");
    let fighter = walker(&mut sim, &chars, -60.0, true);
    let dummy = walker(&mut sim, &chars, 0.0, false);
    let club = sim.spawn_item_in_inventory(fighter, "club").expect("club");
    assert!(sim.equip_item(fighter, club));
    for _ in 0..70 {
        sim.tick();
    }
    let torso = {
        let snap = sim.snapshot();
        snap.characters
            .iter()
            .find(|c| c.id == dummy)
            .expect("dummy")
            .collider
            .position
    };
    // Wind up with Aim (16 ticks), then swing with Shoot.
    let mut swung = false;
    let mut hit = false;
    for t in 0..80 {
        sim.set_character_cursor(fighter, Some(torso));
        sim.set_interaction_input(
            fighter,
            InteractionInput {
                aim: held(true),
                shoot: held(t >= 20),
                ..InteractionInput::default()
            },
        );
        sim.tick();
        for e in sim.take_weapon_events() {
            match e {
                WeaponEvent::Swing { .. } => swung = true,
                WeaponEvent::Impact { .. } => hit = true,
                _ => {}
            }
        }
    }
    assert!(swung, "no swing");
    assert!(hit, "the swing hit nothing");
    assert!(affliction(&sim, dummy, "gunshotwound") > 0.0);
}

/// `holdable.md` §6.2: a held gun sits with its `handle1` at the holding
/// hand (handle × item scale, mirrored with the facing, rotated with the
/// item's angle *before* the placement, so a few px off while the rotation
/// is still smoothing); while aiming it points at the cursor and the
/// snapshot carries the pose the view draws.
#[test]
fn held_gun_handle_sits_in_the_hand() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let gun = arm(&mut sim, ch, "pistol", "round", 0);
    let check = |sim: &Simulation, aiming_at: Option<[f32; 2]>| {
        let snap = sim.snapshot();
        let c = snap.characters.iter().find(|c| c.id == ch).expect("walker");
        let held = c.held.iter().find(|h| h.id == gun).expect("held gun");
        assert!(held.right_hand);
        let pose = held.pose.expect("placed");
        let hand = c
            .limbs
            .iter()
            .find(|l| l.limb_type == abyssal_content::characters::LimbType::RightHand)
            .expect("hand");
        // The handle point (−25, −7) px × 0.5, mirrored when facing left.
        let x = -25.0 * 0.5 * pose.dir;
        let y = -7.0 * 0.5;
        let (s, k) = pose.angle.sin_cos();
        let handle = [
            pose.position[0] + x * k - y * s,
            pose.position[1] + x * s + y * k,
        ];
        let d = (handle[0] - hand.body.position[0]).hypot(handle[1] - hand.body.position[1]);
        assert!(
            d < 6.0,
            "handle {handle:?} vs hand {:?}",
            hand.body.position
        );
        if let Some(t) = aiming_at {
            // Facing right, the body angle is the direction to the target
            // from the aim source; the gun lies on that line's side.
            let a = (t[1] - pose.position[1]).atan2(t[0] - pose.position[0]);
            assert!((a - pose.angle).abs() < 0.2, "angle {} vs {a}", pose.angle);
        }
    };
    check(&sim, None);
    let target = [300.0, FLOOR + 400.0];
    for _ in 0..30 {
        sim.set_character_cursor(ch, Some(target));
        sim.set_interaction_input(
            ch,
            InteractionInput {
                aim: held(true),
                ..InteractionInput::default()
            },
        );
        sim.tick();
    }
    check(&sim, Some(target));
}

/// `holdable.md` §6: a plain holdable (no weapon component) is placed in
/// the hand like a weapon: it gets a pose for drawing.
#[test]
fn plain_holdable_gets_a_pose() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let lamp = sim.spawn_item_in_inventory(ch, "lamp").expect("lamp");
    assert!(sim.equip_item(ch, lamp));
    for _ in 0..30 {
        sim.tick();
    }
    let snap = sim.snapshot();
    let c = snap.characters.iter().find(|c| c.id == ch).expect("walker");
    let held = c.held.iter().find(|h| h.id == lamp).expect("held");
    let pose = held.pose.expect("placed");
    // Hold pose: the item is in front of the body, below the shoulder.
    assert!(pose.position[0] > c.collider.position[0] - 50.0);
    // The hold position pulls the hand: the right hand is disabled for the
    // stance code, so the lamp hangs at about the hold angle 0.
    assert!(pose.angle.is_finite());
}

/// `holdable.md` §4.1, `light-component.md` §4.2, §5.3: a light nested
/// in a holdable shines only while the holdable is equipped in one of its
/// own slots (hand, head), not in the hotbar or on the floor; an unpowered
/// light fades in to 1.
#[test]
fn holdable_child_light_follows_the_equip() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let torch = sim.spawn_item_in_inventory(ch, "torch").expect("torch");
    let lit = |sim: &Simulation| {
        sim.item_lights()
            .into_iter()
            .find(|l| l.item == torch)
            .expect("light")
    };
    for _ in 0..10 {
        sim.tick();
    }
    assert!(!lit(&sim).enabled, "dark in the hotbar");
    assert!(sim.hold_item(ch, torch));
    for _ in 0..44 {
        sim.tick();
    }
    let l = lit(&sim);
    assert!(l.enabled, "lit in the hand");
    // 44 updates of 10 % toward 1 (§15): ≥ 0.98.
    assert!(l.brightness > 0.97, "{l:?}");
    assert!(sim.drop_item(torch, Some(ch)));
    for _ in 0..5 {
        sim.tick();
    }
    assert!(!lit(&sim).enabled, "dark on the floor");
}

/// `item_bodies`: an item spawned loose in a hull gets a free body and
/// falls to the floor.
#[test]
fn spawned_loose_item_has_a_body_and_falls() {
    let mut sim = build("");
    let id = sim
        .spawn_item_at("lamp", [0.0, 100.0], Some(0))
        .expect("spawned");
    assert!(sim.physics().body(id).is_some(), "free body");
    let y0 = sim
        .physics()
        .item_transform(id)
        .expect("transform")
        .position[1];
    for _ in 0..120 {
        sim.tick();
    }
    let y1 = sim
        .physics()
        .item_transform(id)
        .expect("transform")
        .position[1];
    assert!(y1 < y0 - 100.0, "fell from {y0} to {y1}");
    assert!(y1 > FLOOR - 20.0, "rests on the floor: {y1}");
}

/// `inventory.md` §8.3: an item spawned into an inventory has no body;
/// dropping it gives it one, at the hand.
#[test]
fn dropped_item_gets_a_body_at_the_hand() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let lamp = sim.spawn_item_in_inventory(ch, "lamp").expect("lamp");
    assert!(sim.equip_item(ch, lamp));
    sim.tick();
    assert!(sim.physics().body(lamp).is_none());
    assert!(sim.drop_item(lamp, Some(ch)));
    assert!(sim.physics().body(lamp).is_some(), "body after the drop");
    let p = sim
        .physics()
        .item_transform(lamp)
        .expect("transform")
        .position;
    assert!(
        (p[0] + 300.0).abs() < 80.0,
        "dropped near the walker: {p:?}"
    );
}

/// A projectile that came to rest is an ordinary item again and can be
/// picked up (`item_bodies::adopt_weapon_body`).
#[test]
fn landed_dart_can_be_picked_up_again() {
    let chars = characters();
    let mut sim = build("");
    let shooter = walker(&mut sim, &chars, 0.0, true);
    arm(&mut sim, shooter, "dartgun", "dart", 1);
    let target = [150.0, FLOOR - 50.0];
    aim_at(&mut sim, shooter, target, 30);
    let events = shoot(&mut sim, shooter, target, 1);
    let dart = events
        .iter()
        .find_map(|e| match e {
            WeaponEvent::Launched { item, .. } => Some(*item),
            _ => None,
        })
        .expect("launched");
    let mut adopted = false;
    for _ in 0..600 {
        sim.set_interaction_input(shooter, InteractionInput::default());
        sim.tick();
        if sim.physics().body(dart).is_some() {
            adopted = true;
            break;
        }
    }
    assert!(adopted, "the dart never came to rest");
    assert!(sim.projectiles().iter().all(|p| p.0 != dart));
    assert!(
        sim.try_interact(shooter, dart, abyssal_sim::sim::interaction::Force::Select),
        "picked up"
    );
    let store = sim.inventories().expect("inventories");
    assert!(store.parent(dart).is_some(), "in an inventory");
}

/// `holdable.md` §7.1, §8: Use with Aim attaches an attachable holdable
/// at the snapped attach position; it loses its body and leaves the hand.
#[test]
fn attachable_holdable_attaches_to_the_wall() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let panel = sim.spawn_item_in_inventory(ch, "panel").expect("panel");
    assert!(sim.equip_item(ch, panel));
    sim.tick();
    let target = [-250.0, FLOOR + 120.0];
    for t in 0..10 {
        sim.set_character_cursor(ch, Some(target));
        sim.set_interaction_input(
            ch,
            InteractionInput {
                aim: held(true),
                use_key: held(t >= 5),
                ..InteractionInput::default()
            },
        );
        sim.tick();
    }
    let view = sim.item_draw_state(panel).expect("view");
    assert!(view.attached, "attached");
    assert!(
        sim.physics().body(panel).is_none(),
        "no body while attached"
    );
    let store = sim.inventories().expect("inventories");
    assert!(store.parent(panel).is_none(), "left the hand");
}

/// `physics.md` §6.5: a projectile leaving every hull of its submarine
/// moves to world space without a jump in its world position.
#[test]
fn dart_leaving_the_hull_moves_to_world_space() {
    let chars = characters();
    let mut sim = build("");
    let shooter = walker(&mut sim, &chars, -900.0, true);
    arm(&mut sim, shooter, "dartgun", "dart", 1);
    let target = [-1400.0, FLOOR + 150.0];
    aim_at(&mut sim, shooter, target, 30);
    let events = shoot(&mut sim, shooter, target, 1);
    let dart = events
        .iter()
        .find_map(|e| match e {
            WeaponEvent::Launched { item, .. } => Some(*item),
            _ => None,
        })
        .expect("launched");
    let space = |sim: &Simulation| {
        let world = sim.world();
        let e = world
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(dart)
            .expect("dart");
        world
            .get::<abyssal_sim::sim::weapons::Weapon>(e)
            .and_then(|w| w.body)
            .map(|b| b.space)
    };
    assert_eq!(space(&sim), Some(Some(0)));
    let mut last = sim.projectiles().iter().find(|p| p.0 == dart).map(|p| p.2);
    let mut left = false;
    for _ in 0..60 {
        sim.set_interaction_input(shooter, InteractionInput::default());
        sim.tick();
        let Some(p) = sim.projectiles().iter().find(|p| p.0 == dart).map(|p| p.2) else {
            break;
        };
        if let Some(l) = last {
            assert!(
                (p[0] - l[0]).hypot(p[1] - l[1]) < 100.0,
                "jump {l:?} → {p:?}"
            );
        }
        last = Some(p);
        if space(&sim) == Some(None) {
            left = true;
            assert!(p[0] < -1000.0, "outside the hull: {p:?}");
            break;
        }
    }
    assert!(left, "the dart never left the sub's space");
}

/// `character-health.md` §5.5.1: a worn item's damage modifiers apply to
/// the limbs its sprites name (hitscan rounds have no penetration here).
#[test]
fn worn_armour_halves_gunshot_wounds() {
    let chars = characters();
    let mut sim = build("");
    let shooter = walker(&mut sim, &chars, -300.0, true);
    let dummy = walker(&mut sim, &chars, 100.0, false);
    let vest = sim.spawn_item_in_inventory(dummy, "vest").expect("vest");
    assert!(sim.equip_item(dummy, vest), "worn");
    arm(&mut sim, shooter, "gun", "round", 1);
    let torso = {
        let snap = sim.snapshot();
        snap.characters
            .iter()
            .find(|c| c.id == dummy)
            .expect("dummy")
            .collider
            .position
    };
    aim_at(&mut sim, shooter, torso, 30);
    shoot(&mut sim, shooter, torso, 1);
    let gsw = affliction(&sim, dummy, "gunshotwound");
    assert!((gsw - 12.0).abs() < 1e-3, "gunshot wound {gsw}");
}

/// `character-health.md` §5.5.1: a limb's own modifiers come first, then
/// the worn ones on the limb types their sprites name.
#[test]
fn limb_modifier_lists_combine_own_and_worn() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, 100.0, false);
    let counts = |sim: &Simulation| {
        let world = sim.world();
        let e = world
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(ch)
            .expect("walker");
        let c = world
            .get::<abyssal_sim::sim::characters::Character>(e)
            .expect("character");
        (
            c.armour[0].len(),
            c.armour[1].len(),
            c.armour[0][0].identifiers.clone(),
        )
    };
    assert_eq!(counts(&sim), (1, 0, vec!["lacerations".to_owned()]));
    let vest = sim.spawn_item_in_inventory(ch, "vest").expect("vest");
    assert!(sim.equip_item(ch, vest));
    sim.tick();
    let (torso, head, first) = counts(&sim);
    assert_eq!((torso, head), (2, 1));
    assert_eq!(first, vec!["lacerations".to_owned()], "own first");
}

/// The limb index of a type in the walker fixture (ids = indices).
const RIGHT_FOREARM: usize = 13;
const RIGHT_HAND: usize = 14;
const RIGHT_ELBOW: usize = 12;
const HEAD: usize = 1;

fn severed(sim: &Simulation, ch: EntityId, limb: usize) -> bool {
    let world = sim.world();
    let e = world
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(ch)
        .expect("character");
    world
        .get::<abyssal_sim::sim::characters::Ragdoll>(e)
        .is_some_and(|rd| rd.limbs[limb].severed)
}

fn plan(
    sim: &Simulation,
    ch: EntityId,
    alive: bool,
    vitality: f32,
    a: abyssal_sim::sim::characters::sever::Attempt,
    r: f32,
) -> Option<Vec<usize>> {
    let world = sim.world();
    let e = world
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(ch)
        .expect("character");
    let rd = world
        .get::<abyssal_sim::sim::characters::Ragdoll>(e)
        .expect("ragdoll");
    abyssal_sim::sim::characters::sever::planned_breaks(rd, alive, vitality, true, &a, r)
}

/// `prosthetics.md` §2.1 on the human-like fixture (§1.3 data).
#[test]
fn severance_attempt_rules() {
    use abyssal_sim::sim::characters::sever::Attempt;
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, 100.0, false);
    let hit = |limb: usize, p: f32, d: f32, by_damage: bool, beheading: bool| Attempt {
        limb,
        probability: p,
        damage: d,
        allow_beheading: beheading,
        by_damage,
        attacker: None,
    };
    // Alive, by damage: the elbow with q = p × 0.1.
    assert_eq!(
        plan(
            &sim,
            ch,
            true,
            100.0,
            hit(RIGHT_FOREARM, 2.0, 40.0, true, true),
            0.19
        ),
        Some(vec![RIGHT_ELBOW])
    );
    assert_eq!(
        plan(
            &sim,
            ch,
            true,
            100.0,
            hit(RIGHT_FOREARM, 2.0, 40.0, true, true),
            0.21
        ),
        Some(vec![])
    );
    // Threshold 30, 10 below zero vitality; d ≤ 0 skips the test.
    assert_eq!(
        plan(
            &sim,
            ch,
            true,
            100.0,
            hit(RIGHT_FOREARM, 2.0, 20.0, true, true),
            0.0
        ),
        None
    );
    assert_eq!(
        plan(
            &sim,
            ch,
            true,
            -5.0,
            hit(RIGHT_FOREARM, 2.0, 20.0, true, true),
            0.0
        ),
        Some(vec![RIGHT_ELBOW])
    );
    assert_eq!(
        plan(
            &sim,
            ch,
            true,
            100.0,
            hit(RIGHT_FOREARM, 1.0, -1.0, false, true),
            1.0
        ),
        Some(vec![RIGHT_ELBOW])
    );
    // A hand alone cannot be cut off alive (the wrist is blocked).
    assert_eq!(
        plan(
            &sim,
            ch,
            true,
            100.0,
            hit(RIGHT_HAND, 10.0, 40.0, true, true),
            0.0
        ),
        Some(vec![])
    );
    // Dead: every joint, no modifier.
    assert_eq!(
        plan(
            &sim,
            ch,
            false,
            -200.0,
            hit(RIGHT_HAND, 1.0, 40.0, true, true),
            0.5
        ),
        Some(vec![13])
    );
    // The head: amputable alive, the neck modifier 0 blocks damage; no
    // beheading → nothing; deliberately → the neck.
    assert_eq!(
        plan(
            &sim,
            ch,
            true,
            100.0,
            hit(HEAD, 10.0, 40.0, true, true),
            0.0
        ),
        Some(vec![])
    );
    assert_eq!(
        plan(
            &sim,
            ch,
            true,
            100.0,
            hit(HEAD, 1.0, -1.0, false, false),
            0.0
        ),
        None
    );
    assert_eq!(
        plan(
            &sim,
            ch,
            true,
            100.0,
            hit(HEAD, 1.0, -1.0, false, true),
            0.5
        ),
        Some(vec![0])
    );
    // An upper arm cannot be severed alive (limb level).
    assert_eq!(
        plan(&sim, ch, true, 100.0, hit(12, 1.0, -1.0, false, true), 0.0),
        None
    );
}

/// `ragdoll.md` §9.5 and `prosthetics.md` §2.3: a broken elbow severs the
/// forearm and hand; the hand's item drops.
#[test]
fn severed_forearm_drops_the_held_item() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, 100.0, false);
    let gun = arm(&mut sim, ch, "gun", "round", 0);
    assert!(sim.try_sever_limb(ch, RIGHT_FOREARM, 1.0, -1.0, true, false));
    assert!(severed(&sim, ch, RIGHT_FOREARM) && severed(&sim, ch, RIGHT_HAND));
    let store = sim.inventories().expect("inventories");
    assert!(store.parent(gun).is_none(), "the gun dropped");
    assert_eq!(sim.severed_joints(ch).as_deref(), Some("12"));
}

/// Beheading kills (`ragdoll.md` §3.4).
#[test]
fn beheading_kills() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, 100.0, false);
    assert!(sim.try_sever_limb(ch, HEAD, 1.0, -1.0, true, false));
    assert!(sim.character_health(ch).is_some_and(|h| h.dead));
}

/// `prosthetics.md` §5.2–§5.5: a prosthesis is refused over an intact
/// limb, fits after the loss (limbs back), and removing it severs them
/// again; the install effects are reported.
#[test]
fn prosthesis_fit_and_removal() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, 100.0, false);
    let hook = sim.spawn_item_in_inventory(ch, "hookarm").expect("hook");
    let inv = sim
        .inventories()
        .and_then(|s| s.character_inventory(ch))
        .expect("inventory");
    let slot = sim
        .character_slot_types(ch)
        .iter()
        .position(|&t| t == abyssal_content::prefabs::inventory::slot::RIGHT_HAND_PROSTHETIC)
        .expect("prosthetic slot");
    let opts = abyssal_sim::sim::inventory::PutOptions::default();
    assert!(
        !sim.put_item_at(inv, slot, hook, opts),
        "refused over an intact limb"
    );
    assert!(sim.try_sever_limb(ch, RIGHT_FOREARM, 1.0, -1.0, true, false));
    assert!(
        sim.put_item_at(inv, slot, hook, opts),
        "fits after the loss"
    );
    sim.tick();
    assert!(!severed(&sim, ch, RIGHT_FOREARM) && !severed(&sim, ch, RIGHT_HAND));
    assert!(
        sim.prosthetic_events()
            .iter()
            .any(|e| matches!(e, abyssal_sim::sim::characters::prosthetics::ProstheticEvent::Fitted { item, .. } if *item == hook))
    );
    // Saved: the elbow and the wrist touch replaced limbs.
    assert_eq!(sim.severed_joints(ch).as_deref(), Some("12,13"));
    // The hand holds items again.
    let gun = sim.spawn_item_in_inventory(ch, "gun").expect("gun");
    assert!(sim.equip_item(ch, gun), "the prosthetic hand holds");
    // Removing it: limbs severed again (restored state: "disable sever
    // effects", no blood, `ragdoll.md` §9.5), the gun drops.
    let _ = sim.take_character_events();
    assert!(sim.drop_item(hook, Some(ch)));
    sim.tick();
    assert!(severed(&sim, ch, RIGHT_FOREARM) && severed(&sim, ch, RIGHT_HAND));
    let flags: Vec<bool> = sim
        .take_character_events()
        .iter()
        .filter_map(|e| match e {
            abyssal_sim::sim::CharacterEvent::Severed {
                disable_effects, ..
            } => Some(*disable_effects),
            _ => None,
        })
        .collect();
    assert!(!flags.is_empty() && flags.iter().all(|&f| f), "{flags:?}");
    let store = sim.inventories().expect("inventories");
    assert!(store.parent(gun).is_none(), "the hand's item dropped");
    assert_eq!(sim.severed_joints(ch).as_deref(), Some("12,13"));
}

/// `attacks-and-explosions.md` §9.3 step 6: an explosion with a sever
/// probability cuts knees and elbows of a living human-like character.
#[test]
fn explosion_severs_elbows_and_knees() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, 100.0, false);
    // Survives 15 × 35 damage: max vitality 1000.
    sim.character_health_mut(ch)
        .expect("health")
        .prefab_health_multiplier = 10.0;
    sim.tick();
    let at = sim
        .snapshot()
        .characters
        .iter()
        .find(|c| c.id == ch)
        .expect("walker")
        .collider
        .position;
    assert!(sim.explode_at(
        r#"<Explosion range="300" distancefalloff="false" severlimbsprobability="100"><Affliction identifier="explosiondamage" strength="35" dividebylimbcount="false"/></Explosion>"#,
        at,
        None,
    ));
    let lost: Vec<usize> = (0..15).filter(|&l| severed(&sim, ch, l)).collect();
    // 35 per limb ≥ the threshold 30; the character survives.
    let h = sim.character_health(ch).expect("health");
    assert!(!h.dead, "vitality {}", h.vitality);
    assert!(!lost.is_empty(), "nothing severed");
    // Only elbows and knees break alive: forearms/hands and shins/feet.
    for l in &lost {
        assert!([4, 5, 7, 8, 10, 11, 13, 14].contains(l), "limb {l} severed");
    }
}

/// `holdable.md` §6.9 table: which selections let a character aim.
#[test]
fn selected_controllers_and_aiming() {
    use abyssal_sim::sim::weapons::hold::{can_aim, using_controller};
    let chars = characters();
    let mut sim = build(
        r#"<Item ID="10" name="" identifier="scope" rect="-320,-150,32,32"/>
           <Item ID="11" name="" identifier="lever" rect="-280,-150,32,32"/>
           <Item ID="12" name="" identifier="locker" rect="-240,-150,32,32"/>
           <Item ID="13" name="" identifier="bunk" rect="-200,-150,32,32"/>"#,
    );
    let ch = walker(&mut sim, &chars, -300.0, true);
    let id = |sim: &Simulation, i: &str| item_id(sim, i);
    let (scope, lever, locker, bunk) = (
        id(&sim, "scope"),
        id(&sim, "lever"),
        id(&sim, "locker"),
        id(&sim, "bunk"),
    );
    let check = |sim: &mut Simulation, primary: Option<EntityId>, secondary: Option<EntityId>| {
        assert!(sim.select_item(ch, primary));
        let world = sim.world_mut();
        let e = world
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(ch)
            .expect("walker");
        let sec = secondary.and_then(|s| world.resource::<abyssal_sim::sim::EntityIndex>().get(s));
        world
            .get_mut::<abyssal_sim::sim::interaction::Interactor>(e)
            .expect("interactor")
            .secondary = sec;
        let world = sim.world();
        (can_aim(world, e), using_controller(world, e))
    };
    assert_eq!(
        check(&mut sim, None, None),
        (true, false),
        "nothing selected"
    );
    assert_eq!(
        check(&mut sim, Some(lever), None),
        (true, false),
        "lever allows"
    );
    assert_eq!(
        check(&mut sim, Some(scope), None),
        (false, true),
        "periscope forbids"
    );
    assert_eq!(
        check(&mut sim, Some(locker), None),
        (false, false),
        "no controller"
    );
    assert_eq!(
        check(&mut sim, None, Some(bunk)),
        (true, true),
        "bed: hanging pose"
    );
}

/// `holdable.md` §10 / §16 15d: the drop hand is decided while the item is
/// still in the slots: two-handed items drop at the left hand.
#[test]
fn two_handed_items_drop_at_the_left_hand() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let item = sim.spawn_item_in_inventory(ch, "twohander").expect("item");
    assert!(sim.equip_item(ch, item));
    for _ in 0..10 {
        sim.tick();
    }
    let hands = |sim: &Simulation| {
        let snap = sim.snapshot();
        let c = snap.characters.iter().find(|c| c.id == ch).expect("walker");
        let pos = |t: abyssal_content::characters::LimbType| {
            c.limbs
                .iter()
                .find(|l| l.limb_type == t)
                .map(|l| l.body.position)
                .expect("limb")
        };
        (
            pos(abyssal_content::characters::LimbType::LeftHand),
            pos(abyssal_content::characters::LimbType::RightHand),
        )
    };
    let (left, right) = hands(&sim);
    let hooks_before = sim.inventory_hooks().len();
    let _ = hooks_before;
    assert!(sim.drop_item(item, Some(ch)));
    let left_flag = sim.inventory_hooks().iter().any(|e| {
        matches!(e, abyssal_sim::sim::inventory::InventoryEvent::Dropped { item: i, left_hand: true, .. } if *i == item)
    });
    assert!(left_flag, "dropped from the left hand");
    let p = sim.physics().item_transform(item).expect("body").position;
    let dl = (p[0] - left[0]).hypot(p[1] - left[1]);
    let dr = (p[0] - right[0]).hypot(p[1] - right[1]);
    assert!(dl < 40.0, "near the left hand: {dl} (right {dr})");
}

/// `holdable.md` §2.1, `handheld-weapons.md` §5.2: a throwable without
/// `characterusable` is character-usable (holdable default): its use
/// succeeds (flares light up through `OnUse`).
#[test]
fn throwable_use_succeeds_by_default() {
    use abyssal_sim::sim::interaction::InteractionEvent;
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let flare = sim.spawn_item_in_inventory(ch, "testflare").expect("flare");
    assert!(sim.equip_item(ch, flare));
    sim.tick();
    sim.take_interaction_events();
    let mut used = false;
    for _ in 0..3 {
        sim.set_interaction_input(
            ch,
            InteractionInput {
                aim: held(true),
                use_key: held(true),
                ..InteractionInput::default()
            },
        );
        sim.tick();
        used |= sim.take_interaction_events().iter().any(|e| {
            matches!(
                e,
                InteractionEvent::Used {
                    secondary: false,
                    ..
                }
            )
        });
    }
    assert!(used, "the throwable's use succeeded");
}

/// `holdable.md` §7.2, `status-effects.md`: aiming with a pipe runs its
/// holdable's `OnSecondaryUse` effects; a `Contained` requirement and a
/// `Contained` target burn the tobacco at −4 per second (the captain's
/// pipe of the install).
#[test]
fn pipe_smokes_its_tobacco() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let pipe = sim.spawn_item_in_inventory(ch, "testpipe").expect("pipe");
    assert!(sim.equip_item(ch, pipe));
    let tobacco = sim
        .spawn_item_in_container(pipe, 0, "testtobacco")
        .expect("tobacco");
    let condition = |sim: &Simulation| {
        let world = sim.world();
        let e = world
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(tobacco)
            .expect("tobacco");
        world
            .get::<abyssal_sim::sim::ItemCondition>(e)
            .map(|c| c.value)
            .expect("condition")
    };
    let before = condition(&sim);
    for _ in 0..60 {
        sim.set_interaction_input(
            ch,
            InteractionInput {
                aim: held(true),
                ..InteractionInput::default()
            },
        );
        sim.tick();
    }
    let after = condition(&sim);
    assert!(
        (before - after - 4.0).abs() < 0.1,
        "tobacco {before} → {after}"
    );
}

/// Slots of the walker's inventory holding `item`.
fn slots_of(sim: &Simulation, ch: EntityId, item: EntityId) -> Vec<usize> {
    let s = sim.inventories().expect("inventories");
    let inv = s.character_inventory(ch).expect("inventory");
    s.get(inv).expect("inventory").find_all(item)
}

fn held_items(sim: &Simulation, ch: EntityId) -> Vec<EntityId> {
    sim.inventories().expect("inventories").held_items(ch)
}

/// `inventory.md` §6.4 step 6, §6.10, §12.3: a two-handed gun that also
/// has `<Wearable slots="Bag">` (vanilla heavy guns) spawns into the empty
/// bag slot, and spawning it equipped keeps it worn there (not held). The
/// player's equip action takes it into both hands, where it fires.
#[test]
fn two_handed_gun_with_a_bag_wearable_is_held_by_the_equip_action() {
    let chars = characters();
    let mut sim = build("");
    let shooter = walker(&mut sim, &chars, -300.0, true);
    let dummy = walker(&mut sim, &chars, 100.0, false);
    // Walker slots: 1 right hand, 2 left hand, 6 bag.
    let gun = sim
        .spawn_item_in_inventory(shooter, "heavygun")
        .expect("gun");
    assert_eq!(
        slots_of(&sim, shooter, gun),
        vec![6],
        "into the empty bag slot"
    );
    assert!(sim.equip_item(shooter, gun), "already where §6.10 puts it");
    assert_eq!(slots_of(&sim, shooter, gun), vec![6], "worn, not held");
    assert!(held_items(&sim, shooter).is_empty());
    assert!(sim.hold_item(shooter, gun), "the equip action holds it");
    assert_eq!(slots_of(&sim, shooter, gun), vec![1, 2], "both hands");
    assert_eq!(held_items(&sim, shooter), vec![gun]);
    for _ in 0..3 {
        assert!(sim.spawn_item_in_container(gun, 0, "round").is_some());
    }
    for _ in 0..120 {
        sim.tick();
    }
    let torso = sim
        .snapshot()
        .characters
        .iter()
        .find(|c| c.id == dummy)
        .map(|c| c.collider.position)
        .expect("dummy");
    aim_at(&mut sim, shooter, torso, 30);
    let events = shoot(&mut sim, shooter, torso, 1);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WeaponEvent::Fired { .. })),
        "{events:?}"
    );
    assert_eq!(rounds_left(&sim, gun), 2);
    assert!(affliction(&sim, dummy, "gunshotwound") > 0.0);
}

/// `inventory.md` §7.1, §7.3: picking the gun up from the floor uses its
/// `Holdable` first (component order), so it goes straight into both
/// hands; `hold_item` on a loose gun does the same, and a held one-handed
/// item does not stop it (§12.3: occupied hands are freed).
#[test]
fn loose_two_handed_gun_is_picked_into_both_hands() {
    let chars = characters();
    let mut sim = build("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let gun = sim.spawn_item_in_inventory(ch, "heavygun").expect("gun");
    assert!(sim.drop_item(gun, Some(ch)));
    assert!(slots_of(&sim, ch, gun).is_empty());
    assert!(sim.pick_item(ch, gun), "picked");
    assert_eq!(slots_of(&sim, ch, gun), vec![1, 2], "both hands");
    assert!(sim.drop_item(gun, Some(ch)));
    let lamp = sim.spawn_item_in_inventory(ch, "lamp").expect("lamp");
    assert!(sim.hold_item(ch, lamp));
    assert!(sim.hold_item(ch, gun), "the lamp makes room");
    assert_eq!(slots_of(&sim, ch, gun), vec![1, 2]);
    let lamp_slots = slots_of(&sim, ch, lamp);
    assert!(
        lamp_slots.iter().all(|&k| k == 3 || k == 4),
        "the lamp went to a general slot: {lamp_slots:?}"
    );
}

/// A torpedo flies faster and faster to where the line of its turret ends
/// (`docs/specs/home-harbor/08-devices.md` §1, §2).
#[test]
fn a_torpedo_follows_the_line_of_its_turret() {
    let chars = characters();
    // Far above the room, in the water.
    let mut sim = build(
        r#"<Item ID="10" name="" identifier="torpedoturret" rect="-100,3150,100,100" linked="11">
             <ConnectionPanel><input name="power_in"/><input name="position_in"/><input name="trigger_in"/></ConnectionPanel></Item>
           <Item ID="11" name="" identifier="loader" rect="-300,3000,60,60" linked="10"/>"#,
    );
    let gunner = walker(&mut sim, &chars, 0.0, true);
    let turret = item_id(&sim, "torpedoturret");
    let loader = item_id(&sim, "loader");
    let torpedo = { sim.spawn_item_in_container(loader, 0, "torpedo") }.expect("a torpedo");
    let ends = |sim: &Simulation| {
        let all = sim.turret_lines();
        all.iter().find(|l| l.item == turret).map(|l| l.ends)
    };
    sim.tick();
    assert_eq!(ends(&sim), None, "nobody is there");
    let cursor = [-2050.0, 3100.0];
    let aim = |sim: &mut Simulation| {
        assert!(sim.seat_gunner(turret, gunner));
        sim.set_character_cursor(gunner, Some(cursor));
        sim.tick();
    };
    aim(&mut sim);
    // To the left at first, as far as the cursor.
    let [from, to] = ends(&sim).expect("a line");
    assert!(
        (to[1] - from[1]).abs() < 1.0 && (to[0] - cursor[0]).abs() < 70.0,
        "{from:?} {to:?}"
    );
    assert!(sim.deliver_signal(turret, "trigger_in", "1"));
    let place = |sim: &Simulation| {
        let all = sim.projectiles();
        all.iter().find(|p| p.0 == torpedo).map(|p| p.2)
    };
    let mut last = place(&sim).expect("it flies");
    let mut speeds = Vec::new();
    let mut nearest = f32::MAX;
    for t in 0..240 {
        if t == 20 {
            // The turret turns up.
            assert!(sim.deliver_signal(turret, "position_in", "270"));
        }
        aim(&mut sim);
        let now = place(&sim).expect("it flies");
        speeds.push((now[0] - last[0]).hypot(now[1] - last[1]) * 60.0 / 100.0);
        let [_, to] = ends(&sim).expect("a line");
        let far = (to[0] - now[0]).hypot(to[1] - now[1]);
        nearest = nearest.min(far);
        last = now;
    }
    assert!(speeds[2] < 7.0 && speeds[60] > 10.0, "{speeds:?}");
    assert!(speeds.iter().all(|s| *s < 12.6), "{speeds:?}");
    assert!(
        nearest < 200.0,
        "it passes the end of the line at {nearest}"
    );
}
