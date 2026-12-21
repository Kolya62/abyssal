// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine view's side of weapons: particles of shots, tracers,
//! status effects and explosions, explosion flashes, and the debug weapon
//! kits. Flying projectiles are drawn as items (`items/`); the crosshair is
//! the character HUD's (`character-hud.md` §13.3).
//!
//! Rules: `docs/specs/handheld-weapons.md` §3.6 (crosshair, client hook),
//! `projectiles.md` §9.2 (tracer particles), `attacks-and-explosions.md`
//! §10 (explosion particles and flash), `status-effects.md` §12
//! (presentation: particle emitters of applied effects), `particles.md`
//! §3.2 (emitters), `turrets.md` §13 (Abyssal deviation: turret launch
//! particles are attached to the barrel and follow its drawn pose).
//!
//! Abyssal approximations (client visuals may differ, the specs allow it):
//! explosion particle counts follow the spec's summary ([`explosion_spawns`])
//! with the vanilla prefab names `shockwave`, `explosionfire`,
//! `explosionsmoke`, `risingbubbles`, `underwaterexplosion`, `spark`,
//! `explosiondebris` (UNVERIFIED counts).

use std::collections::HashMap;
use std::sync::Arc;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::particles::EmitterPrefab;
use abyssal_sim::sim::effects::HookKind;
use abyssal_sim::sim::weapons::WeaponEvent;
use abyssal_sim::{EntityId, Simulation};

use super::particles::emitter::{EmitCall, EmitterState, emit};
use super::particles::{AnchorPose, Attachment, Env, ParticleSystem, Spawn};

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
                    item,
                    prefab,
                    component,
                    position,
                    angle,
                } => {
                    let list = self.component(prefabs, *prefab, *component);
                    let attach = turret_attachment(sim, prefabs, *item, *prefab, particles);
                    for em in list.iter() {
                        let call = EmitCall {
                            angle: *angle,
                            particle_rotation: -*angle,
                            attach,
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
        // Attached launch particles follow their turrets' drawn poses.
        particles.refresh_anchors(|id| turret_pose(sim, id));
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
        // The hull the centre is in (flames and smoke stay inside it).
        let hull = env.find_hull_world(x.position, None).and_then(|i| {
            let h = env.hulls.get(i)?;
            let o = env.offset(h.sub);
            Some([
                h.rect[0] as f32 + o[0],
                h.rect[1] as f32 + o[1],
                h.rect[2] as f32,
                h.rect[3] as f32,
            ])
        });
        let spawns = explosion_spawns(x, hull, &mut || self.random());
        let mut made = 0;
        for s in &spawns {
            let Some(prefab) = particles.prefab_index(s.prefab) else {
                continue;
            };
            if let Some(i) = particles.create(env, Spawn::at(prefab, s.position, s.velocity)) {
                made += 1;
                if s.size != 1.0
                    && let Some(p) = particles.particle_mut(i)
                {
                    p.size = p.size.map(|v| v * s.size);
                }
            }
        }
        tracing::debug!("explosion particles: {made} of {} created", spawns.len());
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

/// The barrel pose of turret `item` after the tick: the pose its barrel is
/// drawn with (`turrets.md` §13), in simulation world coordinates.
fn turret_pose(sim: &Simulation, item: EntityId) -> Option<AnchorPose> {
    let v = sim.turret_view(item)?;
    Some(AnchorPose {
        origin: v.pivot,
        rotation: v.rotation,
    })
}

/// The attachment of a turret's launch particles (`turrets.md` §13,
/// Abyssal deviation): the barrel frame of the end-of-tick pose the shot
/// was moved to; no turn with a fixed firing position (§3.3). `None` for
/// handheld weapons. Registers the pose with the particle system.
fn turret_attachment(
    sim: &Simulation,
    prefabs: &MapPrefabs,
    item: EntityId,
    prefab: usize,
    particles: &mut ParticleSystem,
) -> Option<Attachment> {
    let def = prefabs.items.get(prefab)?.turret.as_ref()?;
    let pose = turret_pose(sim, item)?;
    particles.set_anchor(item, pose);
    Some(Attachment {
        anchor: item,
        origin: pose.origin,
        rotation: (!def.fixed_firing).then_some(pose.rotation),
    })
}

/// One particle of an explosion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExplosionSpawn {
    /// Particle prefab name.
    pub prefab: &'static str,
    /// World position.
    pub position: [f32; 2],
    /// Velocity (px/s).
    pub velocity: [f32; 2],
    /// Size multiplier.
    pub size: f32,
}

/// The particles of an explosion (`attacks-and-explosions.md` §10, plain
/// range): a shockwave; under water an underwater explosion sized
/// clamp(range ÷ 150, 0.5, 10); about range × 0.025 flame and smoke
/// particles within 0.3 × range, clamped into the hull (`hull`: left, top,
/// width, height, world) when the centre is in one; about range × 0.1
/// rising bubbles within 0.5 × range under water, with an extra underwater
/// explosion at each of the first range × 0.02; sparks at 800–1500 px/s and
/// debris at 800–2000 px/s. `random` gives values in [0, 1); counts and
/// prefabs beyond the spec's summary are Abyssal's (UNVERIFIED).
pub fn explosion_spawns(
    x: &abyssal_sim::sim::weapons::explosion::ExplosionEvent,
    hull: Option<[f32; 4]>,
    random: &mut dyn FnMut() -> f32,
) -> Vec<ExplosionSpawn> {
    let mut out = Vec::new();
    let range = x.range;
    if range <= 0.0 {
        return out;
    }
    let [sparks, shockwave, flames, bubble, smoke, debris] = x.particles;
    let at = |prefab, position, velocity, size| ExplosionSpawn {
        prefab,
        position,
        velocity,
        size,
    };
    let underwater = x.underwater && bubble;
    if shockwave {
        out.push(at("shockwave", x.position, [0.0; 2], 1.0));
    }
    if underwater {
        out.push(at(
            "underwaterexplosion",
            x.position,
            [0.0; 2],
            (range / 150.0).clamp(0.5, 10.0),
        ));
    }
    let around = |radius: f32, random: &mut dyn FnMut() -> f32| {
        let a = random() * std::f32::consts::TAU;
        let d = random() * radius;
        [x.position[0] + a.cos() * d, x.position[1] + a.sin() * d]
    };
    let inside = |p: [f32; 2]| match hull {
        Some([l, t, w, h]) => [p[0].clamp(l, l + w), p[1].clamp(t - h, t)],
        None => p,
    };
    let count = (range * 0.025).round().clamp(1.0, 40.0) as usize;
    if flames || smoke {
        for _ in 0..count {
            let p = inside(around(range * 0.3, random));
            if flames {
                out.push(at("explosionfire", p, [0.0; 2], 1.0));
            }
            if smoke {
                out.push(at("explosionsmoke", p, [0.0; 2], 1.0));
            }
        }
    }
    if underwater {
        let n = (range * 0.1).round().clamp(0.0, 60.0) as usize;
        let extra = (range * 0.02).round() as usize;
        for k in 0..n {
            let p = around(range * 0.5, random);
            out.push(at("risingbubbles", p, [0.0; 2], 1.0));
            if k < extra {
                out.push(at("underwaterexplosion", p, [0.0; 2], 1.0));
            }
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
            let a = random() * std::f32::consts::TAU;
            let speed = lo + (hi - lo) * random();
            out.push(at(
                name,
                x.position,
                [a.cos() * speed, a.sin() * speed],
                1.0,
            ));
        }
    }
    out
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
/// with spears; the gun is put in a hand. Console only (`abyssal.kit
/// <name>`): `flashlight` and `sonar` (with a battery cell, in a hand),
/// `scanner` and `goggles` (health scanner, electrician's goggles, worn).
pub fn give_kit(sim: &mut Simulation, id: EntityId, key: &str) {
    let worn = match key {
        "SCANNER" => Some("healthscanner"),
        "GOGGLES" => Some("electriciansgoggles"),
        _ => None,
    };
    if let Some(identifier) = worn {
        let ok = sim
            .spawn_item_in_inventory(id, identifier)
            .is_some_and(|i| sim.equip_item(id, i));
        tracing::info!("character {}: {identifier} worn = {ok}", id.0);
        return;
    }
    let (gun, ammo, count) = match key {
        "FLASHLIGHT" => ("flashlight", "batterycell", 1),
        "SONAR" => ("handheldsonar", "batterycell", 1),
        "U" => ("harpoongun", "spear", 4),
        // Repair tools (`repair-tool.md`): welder, plasma cutter,
        // extinguisher.
        "F9" => ("weldingtool", "weldingfueltank", 1),
        "F10" => ("plasmacutter", "oxygentank", 1),
        "F11" => ("extinguisher", "", 0),
        _ => ("revolver", "revolverround", 6),
    };
    let Some(g) = sim.spawn_item_in_inventory(id, gun) else {
        tracing::warn!("no room or no prefab for {gun}");
        return;
    };
    if !sim.hold_item(id, g) {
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
/// world point, with the frag grenade's hull decal (`decals.md` §7).
pub const DEBUG_EXPLOSION: &str = r#"<Explosion range="400" force="5" structuredamage="20" itemdamage="100" camerashake="20" decal="explosion" decalsize="0.5">
  <Affliction identifier="explosiondamage" strength="100"/>
  <Affliction identifier="bleeding" strength="40"/>
  <Affliction identifier="stun" strength="5"/>
</Explosion>"#;

#[cfg(test)]
mod tests {
    use super::*;
    use abyssal_sim::sim::weapons::explosion::ExplosionEvent;

    fn blast(range: f32, underwater: bool) -> ExplosionEvent {
        ExplosionEvent {
            position: [0.0, 0.0],
            range,
            underwater,
            flash: None,
            camera_shake: (0.0, 0.0),
            particles: [true; 6],
        }
    }

    #[test]
    fn explosion_particles_follow_the_range() {
        let mut k = 0u32;
        let mut random = || {
            k += 1;
            (k % 7) as f32 / 7.0
        };
        // Frag-grenade-like 400 px in air: shockwave, 10 flames + 10 smoke
        // (400 × 0.025), 10 sparks, 10 debris; no bubbles.
        let s = explosion_spawns(&blast(400.0, false), None, &mut random);
        let n = |name: &str| s.iter().filter(|x| x.prefab == name).count();
        assert_eq!(n("shockwave"), 1);
        assert_eq!((n("explosionfire"), n("explosionsmoke")), (10, 10));
        assert_eq!((n("spark"), n("explosiondebris")), (10, 10));
        assert_eq!((n("risingbubbles"), n("underwaterexplosion")), (0, 0));
        for f in s.iter().filter(|x| x.prefab == "explosionfire") {
            assert!(f.position[0].hypot(f.position[1]) <= 120.0 + 1e-3);
        }
        for f in s.iter().filter(|x| x.prefab == "spark") {
            let v = f.velocity[0].hypot(f.velocity[1]);
            assert!((800.0..=1500.0).contains(&v), "{v}");
        }
        // Under water: one sized explosion (400 ÷ 150 = 2.67), 40 bubbles
        // and 8 extra underwater explosions.
        let s = explosion_spawns(&blast(400.0, true), None, &mut random);
        let big: Vec<_> = s
            .iter()
            .filter(|x| x.prefab == "underwaterexplosion")
            .collect();
        assert_eq!(big.len(), 1 + 8);
        assert!((big[0].size - 400.0 / 150.0).abs() < 1e-5);
        assert_eq!(s.iter().filter(|x| x.prefab == "risingbubbles").count(), 40);
        // A tiny blast still makes one flame; the size clamp holds.
        let s = explosion_spawns(&blast(30.0, true), None, &mut random);
        assert_eq!(s.iter().filter(|x| x.prefab == "explosionfire").count(), 1);
        assert_eq!(s[1].size, 0.5);
        assert!(explosion_spawns(&blast(0.0, true), None, &mut random).is_empty());
    }

    #[test]
    fn explosion_flames_stay_in_the_hull() {
        let mut k = 0u32;
        let mut random = || {
            k += 1;
            (k % 5) as f32 / 5.0
        };
        // A 100 × 50 room around the centre: left −50, top 25.
        let hull = Some([-50.0, 25.0, 100.0, 50.0]);
        let s = explosion_spawns(&blast(1000.0, false), hull, &mut random);
        for f in s.iter().filter(|x| x.prefab == "explosionsmoke") {
            assert!((-50.0..=50.0).contains(&f.position[0]));
            assert!((-25.0..=25.0).contains(&f.position[1]));
        }
    }
}
