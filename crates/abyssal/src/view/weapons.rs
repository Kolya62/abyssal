// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine view's side of weapons: particles of shots, tracers,
//! status effects and explosions, explosion flashes, the flying
//! projectiles and a crosshair, and the debug weapon kits.
//!
//! Rules: `docs/specs/handheld-weapons.md` §3.6 (crosshair, client hook),
//! `projectiles.md` §9.2 (tracer particles), `attacks-and-explosions.md`
//! §10 (explosion particles and flash), `status-effects.md` §12
//! (presentation: particle emitters of applied effects), `particles.md`
//! §3.2 (emitters).
//!
//! Abyssal approximations (client visuals may differ, the specs allow it):
//! flying projectiles and the crosshair are drawn as small UI marks (the
//! static scene has no draw path for items created at runtime); explosion
//! particle counts follow the spec's summary (§10: shockwave, range × 0.025
//! flames and smoke within 0.3 × range, range × 0.1 bubbles under water,
//! sparks and debris) with the vanilla prefab names `shockwave`,
//! `explosionfire`, `explosionsmoke`, `risingbubbles`,
//! `underwaterexplosion`, `spark`, `explosiondebris` (UNVERIFIED counts).

use std::collections::HashMap;
use std::sync::Arc;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::particles::EmitterPrefab;
use abyssal_sim::sim::effects::HookKind;
use abyssal_sim::sim::weapons::WeaponEvent;
use abyssal_sim::{EntityId, Simulation};
use abyssal_ui::UiDrawList;

use super::particles::emitter::{EmitCall, EmitterState, emit};
use super::particles::{Env, ParticleSystem, Spawn};

/// An explosion flash light.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flash {
    /// World position.
    pub position: [f32; 2],
    /// Range.
    pub range: f32,
    /// Colour 0–1.
    pub color: [f32; 4],
    /// Seconds left.
    pub left: f32,
    /// Duration.
    pub duration: f32,
}

/// Weapon visuals of the view.
#[derive(Debug, Default)]
pub struct WeaponVisuals {
    /// Emitters of item components by (prefab, component).
    components: HashMap<(usize, usize), Arc<Vec<EmitterPrefab>>>,
    /// Emitters of status effects by effect address.
    effects: HashMap<usize, Arc<Vec<EmitterPrefab>>>,
    flashes: Vec<Flash>,
    rng: u32,
}

impl WeaponVisuals {
    fn component(
        &mut self,
        prefabs: &MapPrefabs,
        prefab: usize,
        k: usize,
    ) -> Arc<Vec<EmitterPrefab>> {
        self.components
            .entry((prefab, k))
            .or_insert_with(|| {
                Arc::new(
                    prefabs
                        .items
                        .get(prefab)
                        .and_then(|p| p.components.get(k))
                        .map(|c| {
                            c.element
                                .children_named("particleemitter")
                                .map(EmitterPrefab::parse)
                                .collect()
                        })
                        .unwrap_or_default(),
                )
            })
            .clone()
    }

    fn projectile_component(prefabs: &MapPrefabs, prefab: usize) -> Option<usize> {
        prefabs
            .items
            .get(prefab)?
            .components
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case("projectile"))
    }

    fn random(&mut self) -> f32 {
        // xorshift: client-only, unsynced visuals.
        let mut x = self.rng.wrapping_add(0x9E37_79B9);
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / (1u32 << 24) as f32
    }

    /// One tick: particles of this tick's weapon events and effect hooks.
    pub fn tick(
        &mut self,
        events: &[WeaponEvent],
        sim: &Simulation,
        prefabs: &MapPrefabs,
        particles: &mut ParticleSystem,
        env: &Env,
        dt: f32,
    ) {
        for e in events {
            match e {
                WeaponEvent::Fired {
                    prefab,
                    component,
                    position,
                    angle,
                    ..
                } => {
                    let list = self.component(prefabs, *prefab, *component);
                    for em in list.iter() {
                        let call = EmitCall {
                            angle: *angle,
                            particle_rotation: -*angle,
                            ..EmitCall::new(dt, *position)
                        };
                        emit(particles, env, em, &mut EmitterState::default(), &call);
                    }
                }
                WeaponEvent::Tracer {
                    prefab,
                    start,
                    end,
                    angle,
                } => {
                    let Some(k) = Self::projectile_component(prefabs, *prefab) else {
                        continue;
                    };
                    let list = self.component(prefabs, *prefab, k);
                    for em in list.iter() {
                        let call = EmitCall {
                            angle: *angle,
                            particle_rotation: -*angle,
                            tracer: Some([*start, *end]),
                            ..EmitCall::new(dt, *start)
                        };
                        emit(particles, env, em, &mut EmitterState::default(), &call);
                    }
                }
                WeaponEvent::Exploded(x) => self.explosion(x, particles, env),
                _ => {}
            }
        }
        // Status effect presentation (particle emitters).
        for hook in sim.effect_hooks() {
            let HookKind::Presentation { dt: edt, .. } = hook.kind else {
                continue;
            };
            if hook.effect.particle_emitters.is_empty() {
                continue;
            }
            let key = Arc::as_ptr(&hook.effect) as usize;
            let list = self
                .effects
                .entry(key)
                .or_insert_with(|| {
                    Arc::new(
                        hook.effect
                            .particle_emitters
                            .iter()
                            .map(EmitterPrefab::parse)
                            .collect(),
                    )
                })
                .clone();
            for em in list.iter() {
                emit(
                    particles,
                    env,
                    em,
                    &mut EmitterState::default(),
                    &EmitCall::new(edt.max(dt), hook.position),
                );
            }
        }
        for f in &mut self.flashes {
            f.left -= dt;
        }
        self.flashes.retain(|f| f.left > 0.0);
    }

    fn explosion(
        &mut self,
        x: &abyssal_sim::sim::weapons::explosion::ExplosionEvent,
        particles: &mut ParticleSystem,
        env: &Env,
    ) {
        if let Some((range, color, duration)) = x.flash {
            self.flashes.push(Flash {
                position: x.position,
                range,
                color: color.map(|c| f32::from(c) / 255.0),
                left: duration.max(0.05),
                duration: duration.max(0.05),
            });
        }
        let range = x.range;
        if range <= 0.0 {
            return;
        }
        let [sparks, shockwave, flames, bubble, smoke, debris] = x.particles;
        let mut made = (0u32, 0u32);
        let mut spawn = |name: &str, p: [f32; 2], v: [f32; 2], s: &mut Self| {
            let _ = s;
            made.0 += 1;
            if let Some(prefab) = particles.prefab_index(name)
                && particles.create(env, Spawn::at(prefab, p, v)).is_some()
            {
                made.1 += 1;
            }
        };
        if shockwave {
            spawn("shockwave", x.position, [0.0; 2], self);
        }
        if x.underwater && bubble {
            spawn("underwaterexplosion", x.position, [0.0; 2], self);
        }
        let count = (range * 0.025).round().clamp(1.0, 40.0) as usize;
        for _ in 0..count {
            let a = self.random() * std::f32::consts::TAU;
            let d = self.random() * range * 0.3;
            let p = [x.position[0] + a.cos() * d, x.position[1] + a.sin() * d];
            if flames {
                spawn("explosionfire", p, [0.0; 2], self);
            }
            if smoke {
                spawn("explosionsmoke", p, [0.0; 2], self);
            }
        }
        if x.underwater && bubble {
            let n = (range * 0.1).round().clamp(0.0, 60.0) as usize;
            for _ in 0..n {
                let a = self.random() * std::f32::consts::TAU;
                let d = self.random() * range * 0.5;
                let p = [x.position[0] + a.cos() * d, x.position[1] + a.sin() * d];
                spawn("risingbubbles", p, [0.0; 2], self);
            }
        }
        for (on, name, lo, hi) in [
            (sparks, "spark", 800.0, 1500.0),
            (debris, "explosiondebris", 800.0, 2000.0),
        ] {
            if !on {
                continue;
            }
            for _ in 0..count.min(20) {
                let a = self.random() * std::f32::consts::TAU;
                let speed = lo + (hi - lo) * self.random();
                spawn(name, x.position, [a.cos() * speed, a.sin() * speed], self);
            }
        }
        tracing::debug!("explosion particles: {} of {} created", made.1, made.0);
    }

    /// Explosion flashes, fading over their duration.
    pub fn flashes(&self) -> impl Iterator<Item = Flash> + '_ {
        self.flashes.iter().map(|f| {
            let k = (f.left / f.duration).clamp(0.0, 1.0);
            Flash {
                color: [f.color[0], f.color[1], f.color[2], f.color[3] * k],
                ..*f
            }
        })
    }
}

/// Draws flying projectiles as short marks along their direction (screen
/// px through `to_screen`).
pub fn draw_projectiles(
    ui: &mut UiDrawList,
    projectiles: &[(EntityId, usize, [f32; 2], f32)],
    to_screen: &dyn Fn([f32; 2]) -> [f32; 2],
) {
    for &(_, _, p, angle) in projectiles {
        let (s, c) = angle.sin_cos();
        for i in -3..=3 {
            let q = [p[0] + c * i as f32 * 6.0, p[1] + s * i as f32 * 6.0];
            let sp = to_screen(q);
            ui.rect([sp[0] - 1.5, sp[1] - 1.5, 3.0, 3.0], [0.85, 0.8, 0.6, 0.9]);
        }
    }
}

/// A crosshair at the cursor while the controlled character aims a ranged
/// weapon (§3.6, simplified: dimmed while reloading).
pub fn draw_crosshair(ui: &mut UiDrawList, cursor: [f32; 2], reloading: bool) {
    let a = if reloading { 0.2 } else { 0.9 };
    let color = [1.0, 1.0, 1.0, a];
    let (x, y) = (cursor[0], cursor[1]);
    for (dx, dy, w, h) in [
        (-14.0, -1.0, 9.0, 2.0),
        (5.0, -1.0, 9.0, 2.0),
        (-1.0, -14.0, 2.0, 9.0),
        (-1.0, 5.0, 2.0, 9.0),
    ] {
        ui.rect([x + dx, y + dy, w, h], color);
    }
}

/// The held ranged weapon of a character and whether it reloads.
pub fn held_ranged(sim: &Simulation, character: EntityId) -> Option<(EntityId, bool)> {
    let store = sim.inventories()?;
    store
        .held_items(character)
        .into_iter()
        .find_map(|i| sim.ranged_reload(i).map(|t| (i, t > 0.0)))
}

/// Debug kits (view keys): Y a revolver with 6 rounds, U a harpoon gun
/// with spears; the gun is put in a hand.
pub fn give_kit(sim: &mut Simulation, id: EntityId, key: &str) {
    let (gun, ammo, count) = match key {
        "U" => ("harpoongun", "spear", 4),
        _ => ("revolver", "revolverround", 6),
    };
    let Some(g) = sim.spawn_item_in_inventory(id, gun) else {
        tracing::warn!("no room or no prefab for {gun}");
        return;
    };
    if !sim.equip_item(id, g) {
        tracing::warn!("{gun} could not be put in a hand");
    }
    let mut loaded = 0;
    for _ in 0..count {
        if sim.spawn_item_in_container(g, 0, ammo).is_some() {
            loaded += 1;
        }
    }
    tracing::info!("character {}: {gun} {} with {loaded} × {ammo}", id.0, g.0);
}

/// The view's debug explosion (key X): a frag-grenade-like blast at a
/// world point.
pub const DEBUG_EXPLOSION: &str = r#"<Explosion range="400" force="5" structuredamage="20" itemdamage="100" camerashake="20">
  <Affliction identifier="explosiondamage" strength="100"/>
  <Affliction identifier="bleeding" strength="40"/>
  <Affliction identifier="stun" strength="5"/>
</Explosion>"#;
