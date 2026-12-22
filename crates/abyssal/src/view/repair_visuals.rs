// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine view's side of item repairs: the damage particles of
//! `Repairable` emitters, where the `repair` sound loops, and the broken-item
//! icons of the controlled character's HUD.
//! Rules: `docs/specs/repair.md` §2.2 (emitter ranges), §9 (client visuals
//! and sounds); `docs/specs/character-hud.md` §11.4 (icons).

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::particles::EmitterPrefab;
use abyssal_content::prefabs::repairable::parse_repairable;
use abyssal_sim::sim::repair::{BrokenItemMarker, RepairSnapshot};
use abyssal_sim::{EntityId, Simulation};

use super::particles::emitter::{EmitCall, EmitterState, emit};
use super::particles::{Env, ParticleSystem};

// Matches original behaviour: the broken-item list is rebuilt every second
// (character-hud.md §11.4, §26).
const BROKEN_SCAN_INTERVAL: f32 = 1.0;

/// A damage emitter with its condition range (percent of the default max).
#[derive(Debug, Clone)]
struct DamageEmitter {
    emitter: EmitterPrefab,
    min: f32,
    max: f32,
}

/// Is a percentage inside an emitter's range (`repair.md` §2.2, both ends
/// included)?
pub fn emits_at(percent: f32, min: f32, max: f32) -> bool {
    percent >= min && percent <= max
}

/// Is a point inside a view rectangle (left, top, width, height; Y up)?
pub fn in_view(view: [f32; 4], p: [f32; 2]) -> bool {
    p[0] >= view[0] && p[0] <= view[0] + view[2] && p[1] <= view[1] && p[1] >= view[1] - view[3]
}

/// The emit call of a damage emitter (`repair.md` §9): the item's world
/// position, its current hull as the hull guess, base angle 0 and neutral
/// multipliers.
pub fn damage_call(env: &Env, dt: f32, position: [f32; 2]) -> EmitCall {
    EmitCall {
        hull_guess: env.find_hull_world(position, None),
        ..EmitCall::new(dt, position)
    }
}

/// Repair visuals of the view.
#[derive(Debug, Default)]
pub struct RepairVisuals {
    /// Damage emitters by item prefab.
    emitters: HashMap<usize, Arc<Vec<DamageEmitter>>>,
    states: HashMap<(EntityId, usize), EmitterState>,
    /// Items someone is fixing this tick: (item, world position).
    loops: Vec<(EntityId, [f32; 2])>,
    /// Broken-item markers of the last scan.
    broken: Vec<BrokenItemMarker>,
    scan_timer: f32,
}

impl RepairVisuals {
    fn emitters(&mut self, prefabs: &MapPrefabs, prefab: usize) -> Arc<Vec<DamageEmitter>> {
        self.emitters
            .entry(prefab)
            .or_insert_with(|| {
                let mut out = Vec::new();
                let Some(p) = prefabs.items.get(prefab) else {
                    return Arc::new(out);
                };
                for (k, c) in p.components.iter().enumerate() {
                    let mut issues = Vec::new();
                    let Some(def) = parse_repairable(p, k, None, &mut issues) else {
                        continue;
                    };
                    let elements = c
                        .element
                        .children
                        .iter()
                        .filter(|el| el.is("particleemitter") || el.is("emitter"));
                    for (el, range) in elements.zip(&def.emitters) {
                        out.push(DamageEmitter {
                            emitter: EmitterPrefab::parse(el),
                            min: range.min,
                            max: range.max,
                        });
                    }
                }
                Arc::new(out)
            })
            .clone()
    }

    /// One tick after the simulation tick: damage particles of every item
    /// in an emitter's condition range, the items being fixed (repair
    /// sound), and the broken-item scan of `controlled` once a second.
    pub fn tick(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        controlled: Option<EntityId>,
        particles: &mut ParticleSystem,
        env: &Env,
        dt: f32,
    ) {
        let repairs = sim.repair_snapshots();
        self.loops.clear();
        for r in &repairs {
            self.item(sim, prefabs, r, particles, env, dt);
        }
        self.scan_timer -= dt;
        if self.scan_timer <= 0.0 {
            self.scan_timer = BROKEN_SCAN_INTERVAL;
            // Only items in view at the rebuild (render culling).
            self.broken = controlled
                .map(|c| sim.broken_item_markers(c))
                .unwrap_or_default()
                .into_iter()
                .filter(|b| in_view(env.view, b.position))
                .collect();
        }
    }

    fn item(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        r: &RepairSnapshot,
        particles: &mut ParticleSystem,
        env: &Env,
        dt: f32,
    ) {
        let emitters = self.emitters(prefabs, r.prefab);
        let in_range = emitters.iter().any(|e| emits_at(r.looks, e.min, e.max));
        if r.fixer.is_none() && !in_range {
            return;
        }
        let Some(position) = sim.item_audio(r.id).map(|a| a.position) else {
            return;
        };
        if r.fixer.is_some() {
            self.loops.push((r.id, position));
        }
        for (i, e) in emitters.iter().enumerate() {
            if !emits_at(r.looks, e.min, e.max) {
                continue;
            }
            let state = self.states.entry((r.id, i)).or_default();
            emit(
                particles,
                env,
                &e.emitter,
                state,
                &damage_call(env, dt, position),
            );
        }
    }

    /// Items being fixed this tick, with their world positions (the
    /// `repair` loop plays at each, `repair.md` §9).
    pub fn repair_loops(&self) -> &[(EntityId, [f32; 2])] {
        &self.loops
    }

    /// The broken-item markers of the last scan (simulation frame).
    pub fn broken_items(&self) -> &[BrokenItemMarker] {
        &self.broken
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_emits_with_the_items_hull() {
        use super::super::particles::EnvHull;
        let env = Env {
            hulls: vec![EnvHull {
                rect: [0, 100, 200, 100],
                sub: 0,
                surface: 0.0,
                water: 0.0,
                gaps: Vec::new(),
                linked: Vec::new(),
            }],
            gaps: Vec::new(),
            sub_offset: vec![[0.0; 2]],
            sub_velocity: vec![[0.0; 2]],
            view: [-1000.0, 1000.0, 2000.0, 2000.0],
        };
        let call = damage_call(&env, 1.0 / 60.0, [50.0, 50.0]);
        assert_eq!(call.hull_guess, Some(0));
        assert_eq!((call.position, call.angle), ([50.0, 50.0], 0.0));
        assert_eq!(
            damage_call(&env, 1.0 / 60.0, [500.0, 50.0]).hull_guess,
            None
        );
        assert!(in_view(env.view, [0.0, 0.0]));
        assert!(!in_view(env.view, [0.0, 1001.0]));
    }

    #[test]
    fn emitter_ranges_include_both_ends() {
        assert!(emits_at(0.0, 0.0, 50.0));
        assert!(emits_at(50.0, 0.0, 50.0));
        assert!(!emits_at(50.01, 0.0, 50.0));
        assert!(!emits_at(14.0, 15.0, 50.0));
    }
}
