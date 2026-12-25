// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Level objects as the network layer sees them.
//!
//! Rules: `docs/specs/level-objects.md` §7.
//!
//! Server and client place the same objects and their triggers work the same way on both sides.
//! Only what chance has drawn and what damage has done is told.

use super::{LevelObjects, damage};
use crate::sim::Simulation;

/// A trigger whose state the server tells (`networksyncing`).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct NetTrigger {
    /// The strength of its force just now.
    pub fluctuation: f32,
    /// How long it still stays triggered, as a fraction of the whole time.
    pub stay: f32,
}

/// The state of a level object.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NetLevelObject {
    /// Health, as a fraction of its greatest.
    pub health: f32,
    /// The triggers whose state the server tells, in order.
    pub triggers: Vec<NetTrigger>,
}

impl Simulation {
    /// The objects that something has happened to that others cannot work out, and how often.
    #[must_use]
    pub fn net_changed_objects(&self) -> Vec<(usize, u32)> {
        let Some(l) = self.world().get_resource::<LevelObjects>() else {
            return Vec::new();
        };
        let changes = |&k: &u32| {
            let object = l.objects.get(k as usize)?;
            (object.changes > 0).then_some((k as usize, object.changes))
        };
        l.changing.iter().filter_map(changes).collect()
    }

    /// The state of a level object.
    #[must_use]
    pub fn net_level_object(&self, object: usize) -> Option<NetLevelObject> {
        let l = self.world().get_resource::<LevelObjects>()?;
        let o = l.objects.get(object)?;
        let most = l.prefabs.prefabs.get(o.prefab)?.health;
        let fraction = |v: f32, of: f32| if of > 0.0 { v / of } else { 0.0 };
        let synced = o.triggers.iter().filter(|t| t.params.synced);
        Some(NetLevelObject {
            health: fraction(o.health, most).clamp(0.0, 1.0),
            triggers: synced
                .map(|t| NetTrigger {
                    fluctuation: t.fluctuation.clamp(0.0, 1.0),
                    stay: fraction(t.stay, t.params.stay_delay).clamp(0.0, 1.0),
                })
                .collect(),
        })
    }

    /// The server tells the state of a level object. `None`: it says nothing about that.
    pub fn net_set_level_object(
        &mut self,
        object: usize,
        health: Option<f32>,
        triggers: &[(Option<f32>, Option<f32>)],
    ) {
        let Some(mut l) = self.world_mut().get_resource_mut::<LevelObjects>() else {
            return;
        };
        let l = &mut *l;
        let Some(o) = l.objects.get_mut(object) else {
            tracing::warn!("the server tells of the level object {object}, which is not here");
            return;
        };
        let most = l.prefabs.prefabs.get(o.prefab).map_or(0.0, |p| p.health);
        let lost = health.map_or(0.0, |h| o.health - h * most);
        let synced = o.triggers.iter_mut().filter(|t| t.params.synced);
        for (trigger, (fluctuation, stay)) in synced.zip(triggers) {
            if let Some(f) = fluctuation {
                trigger.fluctuation = *f;
            }
            if let Some(s) = stay {
                trigger.stay = s * trigger.params.stay_delay;
            }
        }
        if lost > 0.0 {
            self.as_told(|sim| damage(sim.world_mut(), object, lost));
        }
    }
}
