// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Concrete objectives and the helpers they share.
//!
//! Rules: docs/specs/ai-human.md §13–§15 (idle, find safety, go-to),
//! docs/specs/ai-objectives.md (task objectives).

pub mod carry;
pub mod combat;
pub mod diving;
pub mod escape;
pub mod gardening;
pub mod get_item;
pub mod go_back;
pub mod goto;
pub mod gunnery;
pub mod idle;
pub mod loading;
pub mod loops;
pub mod operate;
pub mod prepare;
pub mod ranching;
pub mod rescue;
pub mod safety;
pub mod scrapping;
pub mod stowing;
pub mod swim;
pub mod tasks;
pub mod trip;
pub mod watch;

use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, World};

use super::body::origin;
use crate::sim::characters::Ragdoll;
use crate::sim::interaction::Interactor;
use crate::sim::water::{GapState, HullState};
use crate::sim::{LocalRect, SubIndex};

/// The distance factor helper (`ai-objectives.md` §1.3, `ai-human.md`
/// §9.3).
pub fn distance_factor(
    a: [f32; 2],
    b: [f32; 2],
    at_max: f32,
    v_mul: f32,
    max_dist: f32,
    at_min: f32,
) -> f32 {
    let dy = (a[1] - b[1]).abs();
    let dy = if dy > 100.0 { dy * v_mul } else { 0.0 };
    let d = (a[0] - b[0]).abs() + dy;
    let t = (d / max_dist).clamp(0.0, 1.0);
    let v = at_min + (at_max - at_min) * t;
    v.clamp(at_min.min(at_max), at_min.max(at_max))
}

/// Linear interpolation.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// World centre of a hull.
pub fn hull_world(world: &World, h: Entity) -> Option<[f32; 2]> {
    let s = world.get::<HullState>(h)?;
    let o = origin(world, Some(s.sub));
    Some([
        s.rect.x as f32 + s.rect.w as f32 / 2.0 + o[0],
        s.rect.y as f32 - s.rect.h as f32 / 2.0 + o[1],
    ])
}

/// World centre of a gap.
pub fn gap_world(world: &World, g: Entity) -> Option<[f32; 2]> {
    let s = world.get::<GapState>(g)?;
    let o = origin(world, Some(s.sub));
    Some([
        s.rect.x as f32 + s.rect.w as f32 / 2.0 + o[0],
        s.rect.y as f32 - s.rect.h as f32 / 2.0 + o[1],
    ])
}

/// The hull an item is in (by its world position).
pub fn item_hull(world: &World, item: Entity) -> Option<Entity> {
    let root = super::items::root_of(world, item);
    if let Some(c) = world.get::<crate::sim::characters::Character>(root) {
        return c.hull;
    }
    let sub = world.get::<SubIndex>(root)?.0;
    let r = world.get::<LocalRect>(root)?.0;
    let p = [r.x as f32 + r.w as f32 / 2.0, r.y as f32 - r.h as f32 / 2.0];
    // The same hulls in the same order, side by side in memory.
    if let Some(rects) = world.get_resource::<crate::sim::effects::target::HullRects>() {
        let found = crate::sim::machines::hulls::find_item_hull(&rects.0, sub, p);
        debug_assert_eq!(
            found,
            super::graph::hull_at(
                world,
                &world.resource::<crate::sim::EntityOrder>().hulls,
                sub,
                p
            )
        );
        return found;
    }
    super::graph::hull_at(
        world,
        &world.resource::<crate::sim::EntityOrder>().hulls,
        sub,
        p,
    )
}

/// A world point in the bot's host frame (m).
pub fn to_host_m(world: &World, p: [f32; 2], sub: Option<usize>) -> Vec2 {
    let o = origin(world, sub);
    Vec2::new((p[0] - o[0]) * 0.01, (p[1] - o[1]) * 0.01)
}

/// Faces a world x (`ai-core.md` §3.4 `FaceTarget`).
pub fn face(world: &mut World, e: Entity, my_x: f32, x: f32) {
    if let Some(mut rd) = world.get_mut::<Ragdoll>(e)
        && (x - my_x).abs() > 1.0
    {
        rd.anim.target_dir = (x - my_x).signum();
    }
}

/// Holds the aim (and optionally shoot) input with the cursor at a world
/// point; read by the next tick's control step (`ai-core.md` §2.5).
pub fn aim_at(world: &mut World, e: Entity, p: [f32; 2], shoot: bool) {
    if let Some(mut ch) = world.get_mut::<crate::sim::characters::Character>(e) {
        ch.cursor = Some(p);
    }
    if let Some(mut st) = world.get_mut::<Interactor>(e) {
        st.input.aim.held = true;
        if shoot {
            st.input.shoot.held = true;
        }
    }
}

/// Deselects the primary selected item.
pub fn deselect(world: &mut World, e: Entity) {
    let sel = world.get::<Interactor>(e).and_then(|s| s.selected);
    if sel.is_some() {
        crate::sim::interaction::act::set_selected(world, e, None);
    }
}
