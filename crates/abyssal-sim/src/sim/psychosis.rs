// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a psychosis makes the player see and hear: a film of water, blows
//! on the hull, fires, people who vanish and devices that look broken. None
//! of it is real; only the client asks for it, for the character it
//! controls.
//!
//! Rules: `docs/specs/afflictions.md` §7.3.

use abyssal_core::random::range_f32;
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use super::characters::health::{AfflictionRegistry, Healths};
use super::characters::{Character, Ragdoll};
use super::repair::ItemRepair;
use super::{EntityIndex, EntityOrder, GameId, HullState, STEP, Simulation, Unsynced};
use crate::EntityId;

// Matches original behaviour (§7.3). Intervals in seconds: with no and with
// full strength.
const FLOODS: [f32; 2] = [240.0, 60.0];
const BLOWS: [f32; 2] = [240.0, 60.0];
const FIRES: [f32; 2] = [240.0, 30.0];
const FLOOD_LASTS: [f32; 2] = [20.0, 100.0];
/// The water rises by this much (px/s).
const FLOOD_RISE: f32 = 1.5;
/// How fast it puts out imagined fires.
const FLOOD_PUTS_OUT: f32 = 50.0;
const MOST_FIRES: usize = 10;
/// Time between two looks at the people and the devices.
const LOOKS: f32 = 30.0;
/// A vanished person or a device that looks broken stays so.
const VISIONS_LAST: f32 = 60.0;
const PEOPLE_ODDS: f32 = 500.0;
const DEVICE_ODDS: f32 = 1000.0;
const BLOW_DAMAGE: [f32; 2] = [10.0, 1000.0];
/// How far from the character a blow sounds (px).
const BLOW_DISTANCE: f32 = 500.0;

/// An item that looks broken to the player: seconds left.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub(crate) struct LooksBroken(f32);

/// Whether an item only looks broken.
pub(crate) fn looks_broken(world: &World, item: Entity) -> bool {
    world.get::<LooksBroken>(item).is_some()
}

/// The player's visions.
#[derive(Resource, Debug, Clone, Default)]
struct Visions {
    /// Whose they are; another character starts anew.
    of: Option<EntityId>,
    flood_left: f32,
    flood_height: f32,
    flooding: bool,
    flood_timer: f32,
    blow_timer: f32,
    fire_timer: f32,
    fires: Vec<u64>,
    people_timer: f32,
    device_timer: f32,
}

/// A blow on the hull that nobody else hears.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Blow {
    /// Where it sounds (world px).
    pub position: [f32; 2],
    /// Damage it sounds like.
    pub damage: f32,
    /// Camera shake.
    pub shake: f32,
    /// Turn of the camera.
    pub spin: f32,
}

fn between([a, b]: [f32; 2], t: f32) -> f32 {
    a + (b - a) * t
}

fn draw(world: &mut World, [a, b]: [f32; 2]) -> f32 {
    range_f32(&mut world.resource_mut::<Unsynced>().0, a, b)
}

/// Lets the water of every hull look `height` px deep.
fn show_water(world: &mut World, height: f32) {
    for h in world.resource::<EntityOrder>().hulls.clone() {
        if let Some(mut h) = world.get_mut::<HullState>(h) {
            let floor = h.bottom();
            h.draw_surface = (floor + height).clamp(floor, h.rect.y as f32);
        }
    }
}

impl Visions {
    /// §7.3 item 1.
    fn floods(&mut self, world: &mut World, strength: f32, dt: f32) {
        if self.flood_left > 0.0 {
            self.flood_left -= dt;
            self.flood_height += FLOOD_RISE * dt;
            super::fire::extinguish_fake_fires(world, FLOOD_PUTS_OUT);
            show_water(world, self.flood_height);
        } else if self.flood_timer < between(FLOODS, strength / 100.0) {
            self.flooding = false;
            self.flood_timer += dt;
        } else {
            if draw(world, [0.0, 100.0]) < strength {
                // The original draws a kind here; both kinds are the same.
                draw(world, [0.0, 1.0]);
                self.flooding = true;
                self.flood_left = draw(world, FLOOD_LASTS);
            }
            self.flood_timer = 0.0;
        }
    }

    /// §7.3 item 2.
    fn blows(&mut self, world: &mut World, at: [f32; 2], strength: f32, dt: f32) -> Option<Blow> {
        if self.blow_timer < between(BLOWS, strength / 100.0) {
            self.blow_timer += dt;
            return None;
        }
        self.blow_timer = 0.0;
        let force = between([0.1, 1.0], strength / 100.0);
        let damage = draw(world, BLOW_DAMAGE);
        let (sin, cos) = draw(world, [0.0, std::f32::consts::TAU]).sin_cos();
        Some(Blow {
            position: [at[0] + cos * BLOW_DISTANCE, at[1] + sin * BLOW_DISTANCE],
            damage,
            shake: force * 10.0,
            spin: draw(world, [-force, force]),
        })
    }

    /// §7.3 item 3: where a new imagined fire starts.
    fn fire(
        &mut self,
        world: &mut World,
        sub: Option<usize>,
        strength: f32,
        dt: f32,
    ) -> Option<([f32; 2], Entity)> {
        self.fire_timer += dt;
        let due = self.fire_timer > between(FIRES, strength / 100.0);
        if self.fires.len() >= MOST_FIRES || !due {
            return None;
        }
        let sub = sub?;
        let rooms: Vec<Entity> = {
            let hulls = &world.resource::<EntityOrder>().hulls;
            let own = |e: &Entity| world.get::<HullState>(*e).is_some_and(|h| h.sub == sub);
            hulls.iter().copied().filter(own).collect()
        };
        if rooms.is_empty() {
            return None;
        }
        let pick = draw(world, [0.0, rooms.len() as f32]) as usize;
        let hull = rooms[pick.min(rooms.len() - 1)];
        let r = world.get::<HullState>(hull)?.rect;
        let o = super::weapons::sub_origin(world, sub);
        let x = draw(world, [r.x as f32, (r.x + r.w) as f32]);
        self.fire_timer = 0.0;
        let y = r.y as f32 - r.h as f32 / 2.0 + 1.0;
        Some(([o[0] + x, o[1] + y], hull))
    }

    /// §7.3 item 4; `view`: left, right, bottom and top of the picture.
    fn people(&mut self, world: &mut World, strength: f32, view: [f32; 4], dt: f32) {
        self.people_timer -= dt;
        if self.people_timer > 0.0 {
            return;
        }
        self.people_timer = LOOKS;
        for c in world.resource::<EntityOrder>().characters.clone() {
            let other = world
                .get::<Character>(c)
                .is_some_and(|x| x.alive && Some(x.id) != self.of);
            let seen = super::ai::items::world_pos(world, c).is_some_and(|p| {
                (view[0]..=view[1]).contains(&p[0]) && (view[2]..=view[3]).contains(&p[1])
            });
            if other && seen && draw(world, [0.0, PEOPLE_ODDS]) < strength {
                super::presentation::vanish(world, c, VISIONS_LAST);
            }
        }
    }

    /// §7.3 item 5.
    fn devices(&mut self, world: &mut World, strength: f32, dt: f32) {
        self.device_timer -= dt;
        if self.device_timer > 0.0 {
            return;
        }
        self.device_timer = LOOKS;
        for i in world.resource::<EntityOrder>().items.clone() {
            if world.get::<ItemRepair>(i).is_some() && draw(world, [0.0, DEVICE_ODDS]) < strength {
                world.entity_mut(i).insert(LooksBroken(VISIONS_LAST));
            }
        }
    }
}

/// Counts down the devices that look broken; without a psychosis they look
/// right at once.
fn recover_devices(world: &mut World, ill: bool, dt: f32) {
    let mut query = world.query::<(Entity, &mut LooksBroken)>();
    let over: Vec<Entity> = query
        .iter_mut(world)
        .filter_map(|(e, mut b)| {
            b.0 -= dt;
            (!ill || b.0 <= 0.0).then_some(e)
        })
        .collect();
    for e in over {
        world.entity_mut(e).remove::<LooksBroken>();
    }
}

impl Simulation {
    /// How strong the psychosis of a character is.
    pub fn psychosis(&self, id: EntityId) -> f32 {
        let world = self.world();
        let (Some(h), Some(reg)) = (
            world.get_resource::<Healths>(),
            world.get_resource::<AfflictionRegistry>(),
        ) else {
            return 0.0;
        };
        h.0.get(&id)
            .map_or(0.0, |h| h.strength_of(&reg.0, Some("psychosis"), false))
    }

    /// One tick of the visions of the character the player controls;
    /// `view`: left, right, bottom and top of the picture (world px).
    /// Returns a blow to play and feel.
    pub fn tick_psychosis(&mut self, controlled: Option<EntityId>, view: [f32; 4]) -> Option<Blow> {
        let dt = STEP as f32;
        let strength = controlled.map_or(0.0, |c| self.psychosis(c));
        self.set_local_psychosis(strength);
        let world = self.world_mut();
        recover_devices(world, strength > 0.0, dt);
        let mut v = world.remove_resource::<Visions>().unwrap_or_default();
        let me = controlled.and_then(|c| world.resource::<EntityIndex>().get(c));
        let alive = me.is_some_and(|e| world.get::<Character>(e).is_some_and(|c| c.alive));
        if v.of != controlled {
            v = Visions {
                of: controlled,
                ..Visions::default()
            };
        }
        let (true, Some(me)) = (strength > 0.0 && alive, me) else {
            // It is gone, and so is its film of water.
            return None;
        };
        v.floods(world, strength, dt);
        let at = super::ai::items::world_pos(world, me).unwrap_or_default();
        let blow = v.blows(world, at, strength, dt);
        let burning: Vec<u64> = super::fire::snapshot(world)
            .iter()
            .filter(|f| f.fake)
            .map(|f| f.id)
            .collect();
        v.fires.retain(|f| burning.contains(f));
        let sub = world.get::<Ragdoll>(me).and_then(|r| r.sub);
        let fire = v.fire(world, sub, strength, dt);
        v.people(world, strength, view, dt);
        v.devices(world, strength, dt);
        if let Some((point, hull)) = fire {
            let hull = world.get::<GameId>(hull).map(|g| g.0);
            v.fires.extend(self.start_fake_fire(point, hull));
        }
        self.world_mut().insert_resource(v);
        blow
    }

    /// The player hears water that is not there (§7.3 item 1).
    pub fn imagines_flood(&self) -> bool {
        self.world()
            .get_resource::<Visions>()
            .is_some_and(|v| v.flooding)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        let mut w = World::new();
        w.insert_resource(Unsynced(abyssal_core::random::MtRandom::from_u32(1)));
        w.insert_resource(EntityOrder::default());
        w
    }

    #[test]
    fn a_full_psychosis_floods_after_a_minute() {
        let mut w = world();
        let mut v = Visions::default();
        for _ in 0..59 {
            v.floods(&mut w, 100.0, 1.0);
            assert!(!v.flooding);
        }
        v.floods(&mut w, 100.0, 1.0);
        v.floods(&mut w, 100.0, 1.0);
        assert!(v.flooding && (20.0..=100.0).contains(&v.flood_left));
        v.floods(&mut w, 100.0, 1.0);
        assert_eq!(v.flood_height, FLOOD_RISE);
        // The next one goes on from the height of the last.
        while v.flood_left > 0.0 {
            v.floods(&mut w, 100.0, 1.0);
        }
        let reached = v.flood_height;
        v.floods(&mut w, 100.0, 1.0);
        assert!(!v.flooding && v.flood_height == reached);
    }

    #[test]
    fn blows_come_once_an_interval() {
        let mut w = world();
        let mut v = Visions::default();
        let blows: Vec<(u32, Blow)> = (0..240)
            .filter_map(|t| Some((t, v.blows(&mut w, [100.0, 50.0], 50.0, 1.0)?)))
            .collect();
        assert_eq!(blows[0].0, 150, "halfway between 240 and 60 s");
        assert_eq!(blows.len(), 1);
        let b = blows[0].1;
        assert!((b.shake - 5.5).abs() < 1e-4 && b.spin.abs() <= 0.55);
        let d = (b.position[0] - 100.0).hypot(b.position[1] - 50.0);
        assert!((d - 500.0).abs() < 0.1);
    }

    #[test]
    fn devices_look_right_again() {
        let mut w = world();
        let e = w.spawn(LooksBroken(1.0)).id();
        recover_devices(&mut w, true, 0.5);
        assert!(looks_broken(&w, e));
        recover_devices(&mut w, false, 0.1);
        assert!(!looks_broken(&w, e), "healed");
    }
}
