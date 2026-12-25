// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Decals and paint on the walls of rooms, as the network layer sees them.
//!
//! Rules: `docs/specs/net-entity-events.md` §7.1.
//!
//! Decals come from the server. Paint comes from the machine of the player who sprays, for only
//! that knows exactly where they point; the server checks it and passes it on.

use bevy_ecs::prelude::{Entity, World};

use crate::EntityId;
use crate::sim::Simulation;
use crate::sim::components::EntityIndex;
use crate::sim::decals::{AddDecal, DecalRegistry, HullDecals, SECTION_SIZE};
use crate::sim::hull_paint::HullPaint;
use crate::sim::sprayer;
use crate::sim::water::HullState;
use crate::sim::weapons::sub_origin;

/// How much farther than a sprayer reaches a player may paint: their view of things is a little
/// older than the server's.
const LEEWAY: f32 = 1.1;

/// A decal, relative to its room (0–1, from the lower left corner).
#[derive(Debug, Clone, PartialEq)]
pub struct NetDecal {
    /// The number both sides know the prefab by.
    pub prefab: u32,
    /// The sprite.
    pub sprite: usize,
    /// Where its centre is.
    pub at: [f32; 2],
    /// Its scale.
    pub scale: f32,
    /// Its opacity without fading.
    pub alpha: f32,
}

/// The paint on a section of a room's wall.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct NetPaint {
    /// The colour.
    pub color: [u8; 4],
    /// How strong it is (0–1).
    pub strength: f32,
}

fn hull_of(world: &World, id: EntityId) -> Option<Entity> {
    let e = world.resource::<EntityIndex>().get(id)?;
    world.get::<HullState>(e).map(|_| e)
}

impl Simulation {
    /// The decals of a room.
    #[must_use]
    pub fn net_decals(&self, hull: EntityId) -> Vec<NetDecal> {
        let world = self.world();
        let list = || {
            let e = hull_of(world, hull)?;
            let rect = world.get::<HullState>(e)?.rect;
            let (w, h) = (rect.w.max(1) as f32, rect.h.max(1) as f32);
            let prefabs = &world.get_resource::<DecalRegistry>()?.prefabs;
            let decals = world.get::<HullDecals>(e)?;
            let all = decals.list.iter().filter_map(|d| {
                Some(NetDecal {
                    prefab: d.prefab(prefabs)?.uint_id,
                    sprite: d.sprite,
                    at: [
                        (d.center[0] / w).clamp(0.0, 1.0),
                        (d.center[1] / h + 1.0).clamp(0.0, 1.0),
                    ],
                    scale: d.scale,
                    alpha: d.base_alpha,
                })
            });
            Some(all.collect())
        };
        list().unwrap_or_default()
    }

    /// Makes the decals of a room those the server has told. The ones that are there already go on
    /// fading as they were.
    pub fn net_set_decals(&mut self, hull: EntityId, told: &[NetDecal]) {
        let world = self.world_mut();
        let Some(e) = hull_of(world, hull) else {
            return;
        };
        let Some((rect, sub)) = world.get::<HullState>(e).map(|h| (h.rect, h.sub)) else {
            return;
        };
        let Some(prefabs) = world
            .get_resource::<DecalRegistry>()
            .map(|r| r.prefabs.clone())
        else {
            return;
        };
        let old = match world.get_mut::<HullDecals>(e) {
            Some(mut d) => std::mem::take(&mut d.list),
            None => Vec::new(),
        };
        let origin = sub_origin(world, sub);
        let (w, h) = (rect.w as f32, rect.h as f32);
        for t in told {
            let center = [t.at[0] * w, (t.at[1] - 1.0) * h];
            let Some(prefab) = prefabs.index_by_uint(t.prefab) else {
                tracing::warn!("a decal of the unknown kind {:#x}", t.prefab);
                continue;
            };
            // A step of the wire is a 255th of the room.
            let same = old.iter().find(|d| {
                d.sprite == t.sprite
                    && d.prefab == prefab
                    && (d.center[0] - center[0]).abs() <= w / 200.0 + 1.0
                    && (d.center[1] - center[1]).abs() <= h / 200.0 + 1.0
            });
            let request = AddDecal {
                point: [
                    origin[0] + rect.x as f32 + center[0],
                    origin[1] + rect.y as f32 + center[1],
                ],
                scale: t.scale,
                multiply: false,
                sprite: Some(t.sprite),
                network: true,
            };
            let kept = same.cloned();
            if let Some(d) = kept {
                if let Some(mut decals) = world.get_mut::<HullDecals>(e) {
                    decals.list.push(d);
                }
            } else {
                let name = &prefabs.prefabs[prefab].identifier;
                crate::sim::decals::add_decal(world, e, name, &request);
            }
            if let Some(mut decals) = world.get_mut::<HullDecals>(e)
                && let Some(d) = decals.list.last_mut()
            {
                d.set_base_alpha(t.alpha);
            }
        }
    }

    /// Cleans a decal as a player with a sprayer does; `index` in the room's list.
    pub fn net_fade_decal(&mut self, who: EntityId, hull: EntityId, index: usize, alpha: f32) {
        if self.held_sprayer(who).is_none() {
            return;
        }
        let world = self.world_mut();
        let decal = hull_of(world, hull).and_then(|e| world.get_mut::<HullDecals>(e));
        if let Some(mut decals) = decal
            && let Some(d) = decals.list.get_mut(index)
        {
            d.set_base_alpha(alpha.min(d.base_alpha));
        }
    }

    /// The paint of some sections of a room's wall, starting with `first`.
    #[must_use]
    pub fn net_paint(&self, hull: EntityId, first: usize, count: usize) -> Vec<NetPaint> {
        let world = self.world();
        let paint = hull_of(world, hull).and_then(|e| world.get::<HullPaint>(e));
        (first..first + count)
            .map(|i| paint.and_then(|p| p.cell(i)).unwrap_or_default())
            .collect()
    }

    /// Puts paint where the server has it.
    pub fn net_set_paint(&mut self, hull: EntityId, first: usize, told: &[NetPaint]) {
        let world = self.world_mut();
        let Some(e) = hull_of(world, hull) else {
            return;
        };
        for (i, t) in told.iter().enumerate() {
            crate::sim::hull_paint::set(world, e, first + i, *t);
        }
    }

    /// Paint from the machine of a player who sprays. Refused is what their sprayer cannot do: too
    /// far away, another colour than the liquid's, or cleaning that leaves more than there was.
    pub fn net_spray(
        &mut self,
        who: EntityId,
        hull: EntityId,
        section: usize,
        wish: NetPaint,
    ) -> bool {
        let Some((color, reach)) = self
            .held_sprayer(who)
            .and_then(|item| sprayer::spray_of(self.world(), item))
        else {
            return false;
        };
        let now = self.net_paint(hull, section, 1)[0];
        let world = self.world();
        let near = || {
            let h = world.get::<HullState>(hull_of(world, hull)?)?;
            let columns = usize::try_from(h.rect.w / SECTION_SIZE).ok()?.max(1);
            let origin = sub_origin(world, h.sub);
            let size = SECTION_SIZE as f32;
            let at = [
                origin[0] + h.rect.x as f32 + (section % columns) as f32 * size + size / 2.0,
                origin[1] + h.rect.y as f32 - (section / columns) as f32 * size - size / 2.0,
            ];
            let from = self.npc_position(who)?;
            Some((at[0] - from[0]).hypot(at[1] - from[1]) <= reach * LEEWAY)
        };
        if near() != Some(true) {
            return false;
        }
        let cleaning = color[3] == 0;
        let right = if cleaning {
            wish.strength < now.strength
        } else {
            // Every part of the colour goes towards that of the paint.
            (0..3).all(|i| {
                let (a, b) = (
                    i32::from(wish.color[i]) - i32::from(now.color[i]),
                    i32::from(color[i]) - i32::from(now.color[i]),
                );
                a.signum() == b.signum() || a == 0
            })
        };
        if right {
            let color = if cleaning { now.color } else { wish.color };
            let paint = NetPaint { color, ..wish };
            self.net_set_paint(hull, section, &[paint]);
        }
        right
    }
}
