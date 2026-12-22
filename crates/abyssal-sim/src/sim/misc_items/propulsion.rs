// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `Propulsion`: a held item that pushes its user while used (diving
//! scooters; the extinguisher's recoil).
//!
//! Rules: `docs/specs/misc-item-components.md` §5 (data §5.1, use §5.2,
//! update §5.3, signals §5.4). The use runs in the Characters stage
//! through the character's item use (`interaction.md` §10.2); a successful
//! use runs the component's OnUse effects and sounds there.

use abyssal_physics::Vec2;
use abyssal_xml::Element;
use bevy_ecs::prelude::{Entity, World};

use super::{MiscEvent, MiscKind, MiscParts, STEP, attr, bool_attr, f32_attr, vec2_attr};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::interaction::Interactor;
use crate::sim::{ItemRef, Physics};

/// Matches original behaviour: the aim distance of full strength (px) and
/// how long a use keeps the component active (s) (§5.2, §8).
pub const AIM_CLAMP: f32 = 200.0;
/// See [`AIM_CLAMP`].
pub const ACTIVE_TIME: f32 = 0.1;

/// `UsableIn`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UsableIn {
    /// Out of water only.
    Air,
    /// In water only.
    Water,
    /// Anywhere.
    Both,
    /// Never.
    None,
}

impl UsableIn {
    /// The enum value of a property text (case ignored); `None` when it is
    /// not a name.
    pub fn parse(value: &str) -> Option<Self> {
        Some(match value.trim().to_ascii_lowercase().as_str() {
            "air" => Self::Air,
            "water" => Self::Water,
            "both" => Self::Both,
            "none" => Self::None,
            _ => return None,
        })
    }
}

/// The propulsion component.
#[derive(Debug, Clone, PartialEq)]
pub struct Propulsion {
    /// `UsableIn`.
    pub usable_in: UsableIn,
    /// `Force` along the aim direction.
    pub force: f32,
    /// `FixedForce`.
    pub fixed_force: [f32; 2],
    /// `MaxVelocity` of the force helper.
    pub max_velocity: f32,
    /// `ApplyToHands`.
    pub apply_to_hands: bool,
    /// `Particles` (client).
    pub particles: String,
    /// Active flag.
    pub active: bool,
    /// Time left of the activity after the last use.
    pub use_timer: f32,
}

impl Propulsion {
    /// Instance attributes over the prefab's (§5.1).
    pub fn load(prefab: &Element, saved: Option<&Element>) -> Self {
        Self {
            usable_in: attr(prefab, saved, "usablein")
                .and_then(UsableIn::parse)
                .unwrap_or(UsableIn::Both),
            force: f32_attr(prefab, saved, "force", 0.0),
            fixed_force: vec2_attr(prefab, saved, "fixedforce", [0.0; 2]),
            max_velocity: f32_attr(prefab, saved, "maxvelocity", 64.0),
            apply_to_hands: bool_attr(prefab, saved, "applytohands", true),
            particles: attr(prefab, saved, "particles")
                .unwrap_or_default()
                .to_owned(),
            active: false,
            use_timer: 0.0,
        }
    }
}

/// The aim factor (§5.2 step 6): the cursor offset with its length clamped
/// to 200 px, ÷ 200; `None` for an invalid direction.
pub fn aim_factor(character: [f32; 2], cursor: [f32; 2]) -> Option<[f32; 2]> {
    let d = [cursor[0] - character[0], cursor[1] - character[1]];
    if !(d[0].is_finite() && d[1].is_finite()) {
        return None;
    }
    let len = d[0].hypot(d[1]);
    let k = if len > AIM_CLAMP {
        AIM_CLAMP / len
    } else {
        1.0
    };
    Some([d[0] * k / AIM_CLAMP, d[1] * k / AIM_CLAMP])
}

fn state(world: &World, item: Entity, index: usize) -> Option<Propulsion> {
    match &world.get::<MiscParts>(item)?.0.get(index)?.kind {
        MiscKind::Propulsion(p) => Some(p.clone()),
        _ => None,
    }
}

fn with_state(world: &mut World, item: Entity, index: usize, f: impl FnOnce(&mut Propulsion)) {
    if let Some(mut parts) = world.get_mut::<MiscParts>(item)
        && let Some(MiscKind::Propulsion(p)) = parts.0.get_mut(index).map(|s| &mut s.kind)
    {
        f(p);
    }
}

/// The component's use (§5.2): true on success (OnUse effects and sounds
/// follow), with or without a force.
pub(crate) fn use_propulsion(
    world: &mut World,
    item: Entity,
    index: usize,
    k: usize,
    user: Option<Entity>,
) -> bool {
    let Some(p) = state(world, item, index) else {
        return false;
    };
    // 1.
    let Some(user) = user else {
        return false;
    };
    let Some(ch) = world.get::<Character>(user) else {
        return false;
    };
    if ch.removed {
        return false;
    }
    // 2.
    let aiming = world
        .get::<Interactor>(user)
        .is_some_and(|i| i.input.aim.held);
    if !aiming || ch.stun > 0.0 {
        return false;
    }
    let cursor = ch.cursor;
    // 3.
    if p.usable_in == UsableIn::None {
        return false;
    }
    // 4.
    with_state(world, item, index, |s| {
        s.use_timer = ACTIVE_TIME;
    });
    super::set_active(world, item, k, true);
    // 5.
    let in_water = crate::sim::effects::triggers::item_in_water(world, item);
    if (in_water && p.usable_in == UsableIn::Air) || (!in_water && p.usable_in == UsableIn::Water) {
        return true;
    }
    // 6.
    let Some(position) = crate::sim::effects::target::character_world_position(world, user) else {
        return true;
    };
    let Some(dir) = cursor.and_then(|c| aim_factor(position, c)) else {
        return true;
    };
    // 7. The status-effect speed multiplier is 1: no vanilla effect sets
    // it (§5.2 step 7).
    let stat = crate::sim::info::skills::stat_value(world, user, "propulsionspeed");
    let push = Vec2::new(
        dir[0] * p.force * (1.0 + stat) + p.fixed_force[0],
        dir[1] * p.force * (1.0 + stat) + p.fixed_force[1],
    );
    // 8.
    if p.force > 0.0
        && let Some(mut rd) = world.get_mut::<Ragdoll>(user)
        && rd.in_water
    {
        crate::sim::characters::anim::write_target_movement(&mut rd, Vec2::new(dir[0], dir[1]));
    }
    // 9. The collider and the hands holding the item (worn propulsion
    // items do not exist in vanilla content).
    let (right, left) = crate::sim::weapons::hold::hand_slots(world, user, item);
    let bodies: Vec<_> = world.get::<Ragdoll>(user).map_or_else(Vec::new, |rd| {
        let mut out = Vec::new();
        if let Some(c) = rd.collider() {
            out.push(c.body);
        }
        if p.apply_to_hands {
            use abyssal_content::characters::LimbType;
            for (held, t) in [(right, LimbType::RightHand), (left, LimbType::LeftHand)] {
                if held && let Some(l) = rd.limb_of_type(t).and_then(|i| rd.limbs.get(i)) {
                    out.push(l.body);
                }
            }
        }
        out
    });
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        let solver = physics.0.solver_mut();
        for b in bodies {
            crate::sim::characters::ragdoll::apply_capped_force(solver, b, push, p.max_velocity);
        }
    }
    // 10.
    if !p.particles.is_empty()
        && let (Some(id), Some(prefab)) = (
            super::gid(world, item),
            world.get::<ItemRef>(item).map(|r| r.prefab),
        )
    {
        let at = crate::sim::weapons::item_world_position(world, item);
        let rotation = world
            .get::<crate::sim::weapons::Weapon>(item)
            .map_or(0.0, |w| w.hold.rotation);
        let facing = world.get::<Ragdoll>(user).map_or(1.0, |r| r.dir);
        let angle = if facing < 0.0 {
            rotation + std::f32::consts::PI
        } else {
            rotation
        };
        super::event(
            world,
            MiscEvent::PropulsionParticle {
                item: id,
                prefab,
                component: k,
                position: at,
                angle,
            },
        );
    }
    true
}

/// The update (§5.3): the activity runs out 0.1 s after the last use.
pub(crate) fn update(world: &mut World, item: Entity, index: usize) {
    let Some(k) = world
        .get::<MiscParts>(item)
        .and_then(|p| p.0.get(index))
        .map(|s| s.component)
    else {
        return;
    };
    let mut off = false;
    with_state(world, item, index, |s| {
        s.use_timer -= STEP;
        off = s.use_timer <= 0.0;
    });
    if off {
        super::set_active(world, item, k, false);
    } else {
        // Its noise draws monsters.
        crate::sim::ai::targets::full_noise(world, item);
    }
}
