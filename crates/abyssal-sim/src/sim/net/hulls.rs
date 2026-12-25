// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Rooms as the network tells them: air, water and fires.
//!
//! Rules: `docs/specs/net-entity-events.md` §7, `docs/specs/net-client-simulation.md` §5.

use crate::EntityId;
use crate::sim::components::EntityIndex;
use crate::sim::fire::{FireSource, HullFires};
use crate::sim::water::HullState;
use crate::sim::{Simulation, fire};

/// One fire: place and width as fractions of the room.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct NetFire {
    /// From the left.
    pub x: f32,
    /// From the bottom.
    pub y: f32,
    /// How wide.
    pub width: f32,
}

/// The state of a room.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NetHull {
    /// Oxygen in percent.
    pub oxygen: f32,
    /// The volume of the water.
    pub water: f32,
    /// The volume of the room.
    pub volume: f32,
    /// The fires.
    pub fires: Vec<NetFire>,
}

fn volume(h: &HullState) -> f32 {
    h.rect.w as f32 * h.rect.h as f32
}

impl Simulation {
    /// The ids of all rooms.
    #[must_use]
    pub fn hull_ids(&self) -> Vec<EntityId> {
        self.world()
            .resource::<crate::sim::EntityOrder>()
            .hulls
            .iter()
            .filter_map(|&e| Some(self.world().get::<crate::sim::GameId>(e)?.0))
            .collect()
    }

    /// The state of a room.
    #[must_use]
    pub fn net_hull(&self, id: EntityId) -> Option<NetHull> {
        let e = self.world().resource::<EntityIndex>().get(id)?;
        let h = self.world().get::<HullState>(e)?;
        let volume = volume(h);
        let (w, height) = (h.rect.w.max(1) as f32, h.rect.h.max(1) as f32);
        let bottom = h.rect.y as f32 - height;
        Some(NetHull {
            oxygen: (h.oxygen / volume.max(1.0) * 100.0).clamp(0.0, 100.0),
            water: h.water,
            volume,
            fires: self
                .world()
                .get::<HullFires>(e)
                .map(|f| {
                    f.real
                        .iter()
                        .map(|f| NetFire {
                            x: ((f.position[0] - h.rect.x as f32) / w).clamp(0.0, 1.0),
                            y: ((f.position[1] - bottom) / height).clamp(0.0, 1.0),
                            width: (f.size[0] / w).clamp(0.0, 1.0),
                        })
                        .collect()
                })
                .unwrap_or_default(),
        })
    }

    /// Makes a room what the server has told.
    pub fn net_set_hull(&mut self, id: EntityId, told: &NetHull) -> bool {
        let world = self.world_mut();
        let Some(e) = world.resource::<EntityIndex>().get(id) else {
            return false;
        };
        let Some(mut h) = world.get_mut::<HullState>(e) else {
            return false;
        };
        let volume = volume(&h);
        if told.water.is_finite() {
            h.water = told.water.max(0.0);
        }
        h.oxygen = told.oxygen.clamp(0.0, 100.0) / 100.0 * volume;
        h.update = true;
        let rect = h.rect;
        let new_ids: Vec<u64> = {
            let mut fires = world.resource_mut::<fire::Fires>();
            told.fires.iter().map(|_| fires.next_id()).collect()
        };
        let Some(mut lists) = world.get_mut::<HullFires>(e) else {
            return true;
        };
        lists.real.truncate(told.fires.len());
        for (i, f) in told.fires.iter().enumerate() {
            let position = [
                rect.x as f32 + f.x * rect.w as f32,
                (rect.y - rect.h) as f32 + f.y * rect.h as f32,
            ];
            let width = f.width * rect.w as f32;
            if lists.real.len() <= i {
                let new = FireSource::new(new_ids[i], position, None, None);
                lists.real.push(new);
            }
            let fire = &mut lists.real[i];
            fire.size[0] = width;
            fire.set_position(position);
        }
        true
    }
}
