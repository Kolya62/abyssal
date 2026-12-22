// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the AI reads of a character's body each decision, and the frame
//! helpers (sub-local "host frame", world, solver space).
//!
//! Rules: docs/specs/ai-core.md §2.2 (collider sizes, look-ahead, minimum
//! gap), docs/specs/ai-pathfinding.md §1 (frames).

use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use crate::EntityId;
use crate::sim::characters::{Character, Ragdoll, ragdoll::velocity};
use crate::sim::interaction::Interactor;
use crate::sim::interaction::reach::{Spaces, hands_disabled};
use crate::sim::{Physics, SubFrames};

/// Collider dimensions (§2.2): width and length (m) and the max extent.
pub fn collider_size(width: f32, height: f32, radius: f32) -> ([f32; 2], f32) {
    if width <= 0.0 && height > 0.0 {
        // Vertical capsule.
        ([2.0 * radius, height + 2.0 * radius], height / 2.0 + radius)
    } else if height <= 0.0 && width > 0.0 {
        ([width + 2.0 * radius, 2.0 * radius], width / 2.0 + radius)
    } else if width <= 0.0 && height <= 0.0 {
        ([2.0 * radius, 2.0 * radius], radius)
    } else {
        ([width, height], 0.5 * width.hypot(height))
    }
}

/// The avoid look-ahead (m) of a collider with `max_extent` (§2.2 step 4).
// Matches original behaviour: max(1.5 × max extent + 1, 3).
pub fn look_ahead(max_extent: f32) -> f32 {
    (1.5 * max_extent + 1.0).max(3.0)
}

/// The facts of one character for this decision.
#[derive(Debug, Clone)]
pub struct Body {
    /// Entity.
    pub e: Entity,
    /// Game id.
    pub id: EntityId,
    /// Body space (submarine) = the host frame.
    pub sub: Option<usize>,
    /// Character-level hull.
    pub hull: Option<Entity>,
    /// Collider centre, host frame (px).
    pub pos: [f32; 2],
    /// Collider centre, world (px).
    pub world: [f32; 2],
    /// Collider velocity (m/s).
    pub velocity: Vec2,
    /// In water.
    pub in_water: bool,
    /// Head in water.
    pub head_in_water: bool,
    /// Climbing.
    pub climbing: bool,
    /// On the ground.
    pub on_ground: bool,
    /// Collider width and length (px).
    pub size: [f32; 2],
    /// Height of the collider as it stands (px): walking monsters may turn
    /// it by their stand angle (`ai-pathfinding.md` §7.2 step 5).
    pub stand_height: f32,
    /// Collider bottom y (host frame px, the floor height included while
    /// upright).
    pub bottom: f32,
    /// `ColliderHeightFromFloor` (px).
    pub height_from_floor: f32,
    /// Floor height under the character (host frame px).
    pub floor: f32,
    /// Can climb (species and hands).
    pub can_climb: bool,
    /// Can interact (input, species, hands).
    pub can_interact: bool,
    /// Both hands disabled.
    pub hands_disabled: bool,
    /// Selected item.
    pub selected: Option<Entity>,
    /// Secondary item (ladder).
    pub secondary: Option<Entity>,
    /// Current stairs.
    pub stairs: Option<EntityId>,
    /// Facing.
    pub dir: f32,
    /// Impact tolerance (m/s).
    pub impact_tolerance: f32,
    /// Walking speed (m/s) and running speed.
    pub speeds: [f32; 2],
    /// Humanoid.
    pub humanoid: bool,
    /// Alive and not incapacitated.
    pub active: bool,
    /// Arm length (upper arm + forearm, m).
    pub arm: f32,
    /// Aim source, world (px) (`animation.md` §12.2); the collider centre
    /// when it cannot be computed.
    pub aim: [f32; 2],
    /// Steered by the human AI (rules about closing doors).
    pub humanoid_ai: bool,
    /// The character breaks doors it cannot open (enemy AI,
    /// `ai-pathfinding.md` §7.3 "should break").
    pub break_doors: bool,
}

impl Body {
    /// Reads the body of `e`; `None` without a ragdoll or collider.
    pub fn read(world: &World, e: Entity) -> Option<Self> {
        let ch = world.get::<Character>(e)?;
        let rd = world.get::<Ragdoll>(e)?;
        let physics = world.get_resource::<Physics>()?;
        let solver = physics.0.solver();
        let pose = rd.collider_pose(solver)?;
        let spaces = Spaces::capture(world);
        let wpos = spaces.to_world(pose.position, rd.sub);
        let origin = rd.sub.map_or([0.0; 2], |s| spaces.origin(s));
        let pos = [wpos[0] - origin[0], wpos[1] - origin[1]];
        let c = rd.collider()?;
        let (size, _) = collider_size(c.width, c.height, c.radius);
        let bottom = rd.collider_bottom(solver, ch.upright());
        let bottom = spaces.to_world(bottom, rd.sub)[1] - origin[1];
        let st = world.get::<Interactor>(e);
        let can_interact_param = st.is_some_and(|s| s.can_interact_param);
        let can_climb_param = st.is_some_and(|s| s.can_climb_param);
        let hands = hands_disabled(rd);
        let can_interact = ch.input_allowed() && can_interact_param && !hands;
        let speeds = [
            rd.anim.current_speed(ch.humanoid, rd, false),
            rd.anim.current_speed(ch.humanoid, rd, true),
        ];
        Some(Self {
            e,
            id: ch.id,
            sub: rd.sub,
            hull: ch.hull,
            pos,
            world: wpos,
            velocity: velocity(solver, c.body),
            in_water: rd.in_water,
            head_in_water: rd.head_in_water,
            climbing: rd.anim.state.climbing(),
            on_ground: rd.on_ground,
            size: [size[0] * 100.0, size[1] * 100.0],
            stand_height: stand_height(rd, size) * 100.0,
            bottom,
            height_from_floor: rd.params.collider_height_from_floor_sim() * 100.0,
            floor: spaces.to_world(Vec2::new(0.0, rd.floor_y), rd.sub)[1] - origin[1],
            can_climb: can_climb_param && can_interact,
            can_interact,
            hands_disabled: hands,
            selected: st.and_then(|s| s.selected),
            secondary: st.and_then(|s| s.secondary),
            stairs: rd.stairs,
            dir: rd.dir,
            impact_tolerance: ch.impact_tolerance,
            speeds,
            humanoid: ch.humanoid,
            active: ch.alive && !ch.incapacitated && !ch.removed,
            arm: rd.anim.lengths.upper_arm + rd.anim.lengths.forearm,
            aim: crate::sim::weapons::hold::aim_source_in(rd, solver)
                .map_or(wpos, |(sub, p, _)| spaces.to_world(p, sub)),
            humanoid_ai: true,
            break_doors: false,
        })
    }

    /// The longest collider side (px).
    pub fn longest(&self) -> f32 {
        self.size[0].max(self.size[1])
    }

    /// From the collider's centre to its front end (m).
    pub fn front(&self) -> f32 {
        self.longest() * 0.005
    }

    /// Minimum gap size (px, §2.2 step 5).
    pub fn min_gap(&self) -> f32 {
        self.size[0].min(self.size[1])
    }
}

/// The height of a collider of `size` after the ground animation's stand
/// angle.
fn stand_height(rd: &Ragdoll, size: [f32; 2]) -> f32 {
    use abyssal_content::characters::animation::AnimationDetail;
    let angle = (!rd.in_water)
        .then(|| rd.anim.current(false, rd))
        .flatten()
        .and_then(|p| match &p.detail {
            AnimationDetail::FishGrounded(_, g) => Some(g.collider_stand_angle * rd.dir),
            _ => None,
        });
    match angle {
        Some(a) => (size[1] * a.cos() - size[0] * a.sin()).abs(),
        None => size[1],
    }
}

/// World position of a sub's origin this tick.
pub fn origin(world: &World, sub: Option<usize>) -> [f32; 2] {
    let Some(s) = sub else {
        return [0.0; 2];
    };
    Spaces::capture(world).origin(s)
}

/// A sub-local point of `from` expressed in the frame `to` (px).
pub fn to_frame(world: &World, p: [f32; 2], from: Option<usize>, to: Option<usize>) -> [f32; 2] {
    if from == to {
        return p;
    }
    let a = origin(world, from);
    let b = origin(world, to);
    [p[0] + a[0] - b[0], p[1] + a[1] - b[1]]
}

/// Load-time frames (for code that runs before physics moves).
pub fn load_origin(world: &World, sub: usize) -> [f32; 2] {
    world
        .get_resource::<SubFrames>()
        .and_then(|f| f.world.get(sub).copied())
        .unwrap_or([0.0; 2])
}
