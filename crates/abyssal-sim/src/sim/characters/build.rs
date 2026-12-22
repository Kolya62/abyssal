// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Building a ragdoll from its parameters.
//!
//! Rules: docs/specs/ragdoll.md §2.1 (order), §2.2 (limb bodies, pull
//! joints), §2.3 (colliders), §2.5 (limb joints), §2.7 (rest pose), §2.8
//! (mass), §2.9 (categories); `physics.md` §3.1 (shapes), §3.7 (character
//! bodies).
//!
//! Everything is built facing right at the world origin; the caller then
//! places the ragdoll (§12.5).

use abyssal_content::characters::{
    BodyType as ParamBodyType, JointParams, LimbParams, RagdollParams, Shape,
};
use abyssal_physics::{
    BodyDef, BodyType, Filter, FixtureDef, JointDef, JointKindDef, MouseJointDef, NoListener,
    RevoluteJointDef, Vec2, WeldJointDef, World as Solver,
};

use crate::EntityId;
use crate::physics::{DISPLAY_TO_SIM, body_shapes, category};

use super::ragdoll::{Collider, Limb, LimbJoint, Pose, Ragdoll, warn_err};

// Matches original behaviour: character body constants (ragdoll.md §14).
const COLLIDER_DENSITY: f32 = 10.0;
const COLLIDER_FRICTION: f32 = 0.05;
const COLLIDER_RESTITUTION: f32 = 0.05;
const COLLIDER_ANGULAR_DAMPING: f32 = 5.0;
const PULL_FREQUENCY: f32 = 5.0;
const PULL_DAMPING: f32 = 0.7;
const PULL_FORCE_PER_KG: f32 = 1000.0;

/// Why a ragdoll could not be built.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum BuildError {
    /// A limb id outside [0, 255] or not below the limb count (§2.2).
    #[error("limb id {0} is out of range; the character cannot be created")]
    LimbId(i32),
    /// The solver refused a body or joint.
    #[error("physics: {0}")]
    Physics(String),
}

fn physics_err(e: abyssal_physics::PhysicsError) -> BuildError {
    BuildError::Physics(e.to_string())
}

/// Width, height and radius in metres of a shape in px scaled by `k`.
fn dims(shape: Shape, k: f32) -> (f32, f32, f32) {
    match shape.scaled(k * DISPLAY_TO_SIM) {
        Shape::Circle { radius } => (0.0, 0.0, radius),
        Shape::Capsule { radius, height } => (0.0, height, radius),
        Shape::HorizontalCapsule { radius, width } => (width, 0.0, radius),
        Shape::Rectangle { width, height } => (width, height, 0.0),
    }
}

/// The filter of a limb body that collides (§2.2, §3.1).
pub(crate) fn limb_filter(ignore: bool) -> Filter {
    if ignore {
        Filter {
            categories: category::NONE,
            mask: category::NONE,
            group: 0,
        }
    } else {
        Filter {
            categories: category::CHARACTER,
            mask: category::ALL & !(category::CHARACTER | category::ITEM | category::ITEM_BLOCKING),
            group: 0,
        }
    }
}

/// The body, fixtures and pull joint of one limb (§2.2), at the origin.
pub(crate) fn create_limb(
    solver: &mut Solver,
    p: &LimbParams,
    limb_scale: f32,
    user_data: u64,
    issues: &mut Vec<String>,
) -> Result<Limb, BuildError> {
    let shape = p.shape().unwrap_or_else(|| {
        issues.push(format!(
            "limb {} has no valid size; radius {} px is used",
            p.id,
            abyssal_content::characters::ragdoll::REPAIR_RADIUS
        ));
        Shape::repaired(p.radius, p.width, p.height)
    });
    let scale = p.scale * limb_scale;
    let (width, height, radius) = dims(shape, scale);
    let body = solver
        .create_body(&BodyDef {
            body_type: BodyType::Dynamic,
            angular_damping: p.angular_damping,
            events: true,
            user_data,
            find_new_contacts: false,
            ..BodyDef::default()
        })
        .map_err(physics_err)?;
    let filter = limb_filter(p.ignore_collisions);
    let shapes = body_shapes(width, height, radius, Vec2::ZERO).map_err(BuildError::Physics)?;
    for s in shapes {
        solver
            .create_fixture(
                body,
                FixtureDef::new(s)
                    .density(p.body_density())
                    .friction(p.friction)
                    .restitution(p.restitution)
                    .filter(filter),
            )
            .map_err(physics_err)?;
    }
    let mass = solver.body(body).map_or(0.0, |b| b.mass());
    let pull_anchor = Vec2::new(
        p.pull_pos[0] * DISPLAY_TO_SIM * scale,
        p.pull_pos[1] * DISPLAY_TO_SIM * scale,
    );
    // The body is at the origin, so the target is the anchor (§2.2).
    let mut def = JointDef::mouse(
        body,
        MouseJointDef {
            target: pull_anchor,
            max_force: PULL_FORCE_PER_KG * mass,
            frequency_hz: PULL_FREQUENCY,
            damping_ratio: PULL_DAMPING,
        },
    );
    def.enabled = false;
    let pull_joint = Some(solver.create_joint(&def).map_err(physics_err)?);
    Ok(Limb {
        id: p.id as usize,
        limb_type: p.limb_type,
        body,
        pull_joint,
        mass,
        width,
        height,
        radius,
        scale,
        pull_anchor,
        dir: 1.0,
        mirrors: p.limb_type.is_leg_part() || p.flip,
        flips: p.flip,
        secondary_type: p.secondary_type,
        severed: false,
        own_fade_time: p.severed_fade_out_time,
        fade_time: p.severed_fade_out_time,
        fade_timer: 0.0,
        hidden: p.hide,
        concealed: None,
        ignore_collisions: p.ignore_collisions,
        can_enter_submarine: p.can_enter_submarine,
        in_water: false,
        hull: None,
        prev: Pose::default(),
        glide: Default::default(),
        blink: Default::default(),
    })
}

/// One limb joint (§2.5); its limbs exist.
pub(crate) fn create_joint(
    solver: &mut Solver,
    p: &JointParams,
    limbs: &[Limb],
    joint_scale: f32,
) -> Result<LimbJoint, BuildError> {
    let (a, b) = (p.limb1 as usize, p.limb2 as usize);
    let k = p.scale * joint_scale * DISPLAY_TO_SIM;
    let anchor_a = Vec2::new(p.limb1_anchor[0] * k, p.limb1_anchor[1] * k);
    let anchor_b = Vec2::new(p.limb2_anchor[0] * k, p.limb2_anchor[1] * k);
    let (lower, upper) = p.limits_radians();
    let kind = if p.weld_joint {
        JointKindDef::Weld(WeldJointDef {
            local_anchor_a: anchor_a,
            local_anchor_b: anchor_b,
            ..WeldJointDef::default()
        })
    } else {
        JointKindDef::Revolute(RevoluteJointDef {
            local_anchor_a: anchor_a,
            local_anchor_b: anchor_b,
            reference_angle: 0.0,
            enable_limit: p.limit_enabled,
            lower_angle: lower,
            upper_angle: upper,
            enable_motor: true,
            motor_speed: 0.0,
            max_motor_torque: p.stiffness,
        })
    };
    let handle = solver
        .create_joint(&JointDef::new(limbs[a].body, limbs[b].body, kind))
        .map_err(physics_err)?;
    Ok(LimbJoint {
        handle,
        limb_a: a,
        limb_b: b,
        weld: p.weld_joint,
        severed: false,
        can_be_severed: p.can_be_severed,
        dir: 1.0,
        lower,
        upper,
        anchor_a,
        anchor_b,
    })
}

/// Builds the ragdoll's bodies and joints in the solver (§2.1 step 5).
/// `user` becomes the bodies' user value (the character id). Problems that
/// the original repairs are logged and pushed to `issues`.
pub fn build(
    solver: &mut Solver,
    params: RagdollParams,
    user: EntityId,
    issues: &mut Vec<String>,
) -> Result<Ragdoll, BuildError> {
    let count = params.limbs.len();
    for l in &params.limbs {
        if l.id < 0 || l.id > 255 || l.id as usize >= count {
            return Err(BuildError::LimbId(l.id));
        }
    }
    let user_data = u64::from(user.0);

    // §2.3 colliders.
    let mut colliders = Vec::new();
    for (i, c) in params.colliders.iter().enumerate() {
        let Some(shape) = c.shape() else {
            issues.push(format!(
                "collider {i} has no valid size; no further colliders are created"
            ));
            break;
        };
        let (width, height, radius) = dims(shape, params.limb_scale);
        let body = solver
            .create_body(&BodyDef {
                body_type: match c.body_type {
                    ParamBodyType::Static => BodyType::Static,
                    ParamBodyType::Kinematic => BodyType::Kinematic,
                    ParamBodyType::Dynamic => BodyType::Dynamic,
                },
                angular_damping: COLLIDER_ANGULAR_DAMPING,
                fixed_rotation: true,
                enabled: colliders.is_empty(),
                events: true,
                user_data,
                find_new_contacts: false,
                ..BodyDef::default()
            })
            .map_err(physics_err)?;
        let filter = Filter {
            categories: category::CHARACTER,
            mask: category::WALL | category::LEVEL,
            group: 0,
        };
        let shapes = body_shapes(width, height, radius, Vec2::ZERO).map_err(BuildError::Physics)?;
        for s in shapes {
            solver
                .create_fixture(
                    body,
                    FixtureDef::new(s)
                        .density(COLLIDER_DENSITY)
                        .friction(COLLIDER_FRICTION)
                        .restitution(COLLIDER_RESTITUTION)
                        .filter(filter),
                )
                .map_err(physics_err)?;
        }
        colliders.push(Collider {
            body,
            width,
            height,
            radius,
            prev: Pose::default(),
        });
    }

    // §2.2 limbs, by id (the params are sorted by id).
    let mut slots: Vec<Option<Limb>> = (0..count).map(|_| None).collect();
    let mut mass = 0.0f32;
    for p in &params.limbs {
        let limb = create_limb(solver, p, params.limb_scale, user_data, issues)?;
        mass += limb.mass;
        let id = limb.id;
        slots[id] = Some(limb);
    }
    // An empty slot (missing id) stops the setup: later limbs are dropped.
    let mut limbs = Vec::new();
    let mut stopped = false;
    for (i, slot) in slots.into_iter().enumerate() {
        match slot {
            Some(l) if !stopped => limbs.push(l),
            Some(l) => {
                mass -= l.mass;
                if let Some(j) = l.pull_joint {
                    warn_err("pull joint", solver.destroy_joint(j));
                }
                warn_err("limb", solver.destroy_body(l.body, &mut NoListener));
            }
            None => {
                if !stopped {
                    issues.push(format!(
                        "limb id {i} is missing; later limbs are not set up"
                    ));
                }
                stopped = true;
            }
        }
    }

    // §2.5 joints.
    let mut joints = Vec::with_capacity(params.joints.len());
    for (i, p) in params.joints.iter().enumerate() {
        let in_range = |id: i32| id >= 0 && (id as usize) < limbs.len();
        if !in_range(p.limb1) || !in_range(p.limb2) {
            issues.push(format!(
                "joint {i} connects limbs {} and {}, out of range; the joint is skipped",
                p.limb1, p.limb2
            ));
            joints.push(None);
            continue;
        }
        joints.push(Some(create_joint(solver, p, &limbs, params.joint_scale)?));
    }

    let mut ragdoll = Ragdoll {
        params: std::sync::Arc::new(params),
        limbs,
        joints,
        colliders,
        active_collider: 0,
        mass,
        dir: 1.0,
        flipped: false,
        hull: None,
        sub: None,
        on_ground: false,
        in_water: false,
        head_in_water: false,
        surface_y: 0.0,
        floor_y: 0.0,
        stand_on_floor_y: 0.0,
        floor_normal: Vec2::new(0.0, 1.0),
        floor_fixture: None,
        stairs: None,
        ignore_platforms: false,
        force_standing: false,
        force_not_standing: false,
        levitating: true,
        frozen: false,
        invalid: false,
        simple_physics: false,
        target_movement: Vec2::ZERO,
        movement: Vec2::ZERO,
        impacts: Vec::new(),
        flow_tolerance: 0.0,
        stun_tolerance: 0.0,
        categories: category::NONE,
        collisions_off: false,
        last_obstacle_hit: f64::NEG_INFINITY,
        invalid_ticks: 0,
        rest_timer: 0.0,
        skip_contacts: false,
        floor_timer: 0.0,
        floor_check_position: Vec2::ZERO,
        floor_check_ignore_stairs: false,
        floor_check_ignore_platforms: false,
        head_height: None,
        torso_height: None,
        anim: super::anim::Animator::default(),
        dragged: false,
        lock_hands: 0.0,
    };
    // Joint creation refreshes the categories and places the rest pose; the
    // categories are refreshed once more afterwards (§2.1 step 5). Not in a
    // submarine yet: the wall set includes Level.
    ragdoll.refresh_categories(solver, false);
    place_rest_pose(&mut ragdoll, solver);
    ragdoll.refresh_categories(solver, false);
    Ok(ragdoll)
}

/// The rest pose (§2.7): each joint in array order places limb B relative
/// to limb A; the main limb is never moved.
pub(crate) fn place_rest_pose(ragdoll: &mut Ragdoll, solver: &mut Solver) {
    let main = ragdoll.main_limb();
    for i in 0..ragdoll.joints.len() {
        let Some(Some(j)) = ragdoll.joints.get(i) else {
            continue;
        };
        if Some(j.limb_b) == main {
            continue;
        }
        ragdoll.rest_pose_joint(solver, i);
    }
}

/// Total limb mass of a ragdoll built from `params` (for checks).
pub fn limb_mass(params: &RagdollParams) -> f32 {
    params.limbs.iter().map(|l| l.mass(params.limb_scale)).sum()
}

#[cfg(test)]
mod tests {
    use abyssal_physics::WorldDef;
    use abyssal_xml::Document;

    use super::*;

    fn params(xml: &str) -> RagdollParams {
        let doc = Document::parse(xml).expect("xml");
        let mut errors = Vec::new();
        let p = RagdollParams::read(&doc.root, &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
        p
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    const SCALED: &str = r#"<Ragdoll limbscale="1.5" jointscale="1.5" mainlimb="Tail">
      <collider radius="20" height="40"/>
      <collider width="10"/>
      <collider radius="10"/>
      <limb id="0" type="Torso" radius="10" height="20" scale="2"/>
      <limb id="1" type="Head" radius="8" pullpos="4,0"/>
      <limb id="2" type="LeftHand"/>
      <joint limb1="0" limb2="1" limb1anchor="0,20" limb2anchor="0,-8" lowerlimit="-10" upperlimit="40"/>
      <joint limb1="0" limb2="7"/>
      <joint limb1="1" limb2="2" weldjoint="true" limb1anchor="2,0" limb2anchor="-2,0"/>
    </Ragdoll>"#;

    #[test]
    fn sizes_anchors_and_repairs() {
        let mut solver = Solver::new(WorldDef::default());
        let mut issues = Vec::new();
        let rd = build(&mut solver, params(SCALED), EntityId(9), &mut issues).expect("builds");
        // Limb sizes use scale × limbscale; colliders only limbscale.
        assert!(close(rd.limbs[0].radius, 0.10 * 2.0 * 1.5));
        assert!(close(rd.limbs[0].height, 0.20 * 2.0 * 1.5));
        assert!(close(rd.colliders[0].radius, 0.20 * 1.5));
        // The invalid second collider stops the colliders (§2.3).
        assert_eq!(rd.colliders.len(), 1);
        // A limb without a size gets radius 10 px (§2.1 step 4).
        assert!(close(rd.limbs[2].radius, 0.10 * 1.5));
        // Anchors use jointscale; the bad joint is skipped (§2.5).
        let j = rd.joints[0].as_ref().expect("joint");
        assert!(close(j.anchor_a.y, 0.20 * 1.5) && close(j.anchor_b.y, -0.08 * 1.5));
        assert!(close(j.lower, (-10f32).to_radians()) && close(j.upper, 40f32.to_radians()));
        assert!(rd.joints[1].is_none());
        assert!(rd.joints[2].as_ref().is_some_and(|j| j.weld));
        // Pull anchor × limb scale (§2.2).
        assert!(close(rd.limbs[1].pull_anchor.x, 0.04 * 1.5));
        // Mass is the library's for the shape (capsule overlap twice).
        let r = 0.3f32;
        let h = 0.6f32;
        let area = 2.0 * r * h + 2.0 * std::f32::consts::PI * r * r;
        assert!((rd.limbs[0].mass - 10.0 * area).abs() < 1e-3);
        assert!((rd.mass - rd.limbs.iter().map(|l| l.mass).sum::<f32>()).abs() < 1e-5);
        assert_eq!(issues.len(), 3, "{issues:?}");
        // Main limb: no Tail → the torso (§2.6).
        assert_eq!(rd.main_limb(), Some(0));
        // Categories outside a sub (§2.9).
        let set = category::WALL
            | category::LEVEL
            | category::PROJECTILE
            | category::STAIRS
            | category::PLATFORM;
        let mask = |b| {
            let body = solver.body(b).expect("body");
            solver.fixture(body.fixtures()[0]).expect("f").filter().mask
        };
        assert_eq!(mask(rd.limbs[0].body), set);
        assert_eq!(mask(rd.colliders[0].body), set | category::ITEM_BLOCKING);
        // Rest pose (§2.7): θ = 15°, anchors coincide.
        let head = solver.body(rd.limbs[1].body).expect("b");
        assert!(close(head.angle(), 15f32.to_radians()));
        let torso = solver.body(rd.limbs[0].body).expect("b");
        let a = torso.world_point(j.anchor_a);
        let b = head.world_point(j.anchor_b);
        assert!((a - b).length() < 1e-5);
    }

    #[test]
    fn bad_limb_ids_refuse_the_character() {
        let mut solver = Solver::new(WorldDef::default());
        let p = params(r#"<Ragdoll><limb id="0" radius="5"/><limb id="3" radius="5"/></Ragdoll>"#);
        let r = build(&mut solver, p, EntityId(1), &mut Vec::new());
        assert_eq!(r.err(), Some(BuildError::LimbId(3)));
        assert_eq!(solver.body_count(), 0, "nothing was created");
    }

    #[test]
    fn main_limb_fallbacks() {
        let mut solver = Solver::new(WorldDef::default());
        let p = params(
            r#"<Ragdoll mainlimb="Torso">
              <collider radius="5"/>
              <limb id="0" type="LeftHand" radius="5" hide="true"/>
              <limb id="1" type="Head" radius="5" ignorecollisions="true"/>
              <limb id="2" type="Tail" radius="5"/>
            </Ragdoll>"#,
        );
        let mut rd = build(&mut solver, p, EntityId(1), &mut Vec::new()).expect("builds");
        // No torso, the head ignores collisions, limb 0 is hidden → limb 2.
        assert_eq!(rd.main_limb(), Some(2));
        rd.limbs[2].severed = true;
        assert_eq!(rd.main_limb(), Some(0), "none valid → limb 0");
    }
}
