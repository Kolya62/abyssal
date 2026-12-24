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
//! The explosion's particles are listed by [`explosion_spawns`]; charging
//! weapons glow at the muzzle ([`WeaponVisuals::charge`]), and turret
//! ammunition recolours its turret's particles.

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::particles::EmitterPrefab;
use abyssal_sim::sim::effects::HookKind;
use abyssal_sim::sim::weapons::WeaponEvent;
use abyssal_sim::{EntityId, Simulation};

use super::items::draw::rotate_ccw;
use super::items::turret::charge_placement;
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
    /// Charge emitters of weapon components by (prefab, component).
    charges: HashMap<(usize, usize), Arc<Vec<EmitterPrefab>>>,
    /// Running charge emitters by (weapon, emitter).
    charge_states: HashMap<(EntityId, usize), EmitterState>,
    /// Emitter colours of turret ammunition by prefab: (emitter id, colour).
    ammo_colors: HashMap<usize, Arc<AmmoColors>>,
    /// Emitters of status effects by effect address.
    effects: HashMap<usize, Arc<Vec<EmitterPrefab>>>,
    flashes: Vec<Flash>,
    rng: u32,
}

/// Emitter colours by emitter id (lower-case).
pub(super) type AmmoColors = Vec<(String, [f32; 4])>;

/// The `<ParticleEmitterColor>` children of an ammunition's `<TurretAmmo>`;
/// a later one with the same id wins.
pub(super) fn ammo_colors(prefabs: &MapPrefabs, prefab: usize) -> AmmoColors {
    let mut out = AmmoColors::new();
    let Some(ammo) = prefabs.items.get(prefab).and_then(|p| {
        p.components
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case("turretammo"))
    }) else {
        return out;
    };
    for c in ammo.element.children_named("particleemittercolor") {
        let id = c.attr("id").unwrap_or("").trim().to_lowercase();
        if id.is_empty() {
            continue;
        }
        let color = c
            .attr("color")
            .map(abyssal_xml::color::parse_color_or_white)
            .unwrap_or([255; 4]);
        out.retain(|(x, _)| *x != id);
        out.push((id, color.map(|v| f32::from(v) / 255.0)));
    }
    out
}

/// The colour an ammunition gives the emitter `em`.
pub(super) fn color_of(colors: &AmmoColors, em: &EmitterPrefab) -> Option<[f32; 4]> {
    colors
        .iter()
        .find(|(id, _)| em.id.eq_ignore_ascii_case(id))
        .map(|(_, c)| *c)
}

impl WeaponVisuals {
    fn colors(&mut self, prefabs: &MapPrefabs, ammo: Option<usize>) -> Arc<AmmoColors> {
        match ammo {
            Some(p) => self
                .ammo_colors
                .entry(p)
                .or_insert_with(|| Arc::new(ammo_colors(prefabs, p)))
                .clone(),
            None => Arc::default(),
        }
    }

    /// The glow of weapons that are charging (`turrets.md` §13,
    /// `handheld-weapons.md` §3.6): it grows with the charge.
    fn charge(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        particles: &mut ParticleSystem,
        env: &Env,
        dt: f32,
    ) {
        for c in sim.charging_weapons() {
            let list = self
                .charges
                .entry((c.prefab, c.component))
                .or_insert_with(|| {
                    Arc::new(
                        prefabs
                            .items
                            .get(c.prefab)
                            .and_then(|p| p.components.get(c.component))
                            .map(|c| {
                                c.element
                                    .children_named("particleemittercharge")
                                    .map(EmitterPrefab::parse)
                                    .collect()
                            })
                            .unwrap_or_default(),
                    )
                })
                .clone();
            if list.is_empty() {
                continue;
            }
            let ammo = c.pivot.and_then(|_| sim.turret_ammo(c.item)[0]);
            let colors = self.colors(prefabs, ammo);
            let position = charged_muzzle(sim, prefabs, &c);
            for (i, em) in list.iter().enumerate() {
                let own = em.color_multiplier.map(|v| f32::from(v) / 255.0);
                let call = EmitCall {
                    angle: c.angle,
                    particle_rotation: -c.angle,
                    size_multiplier: c.ratio.clamp(0.1, 1.0),
                    color_multiplier: Some(color_of(&colors, em).unwrap_or(own)),
                    ..EmitCall::new(dt, position)
                };
                let state = self.charge_states.entry((c.item, i)).or_default();
                emit(particles, env, em, state, &call);
            }
        }
    }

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
            .position(|c| abyssal_content::prefabs::weapons::is_projectile(&c.name))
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
    /// `envs`: the submarines before this tick moved them, where shots and
    /// effects report from, and after it, where the turrets' barrels are.
    pub fn tick(
        &mut self,
        events: &[WeaponEvent],
        sim: &Simulation,
        prefabs: &MapPrefabs,
        particles: &mut ParticleSystem,
        [before, env]: [&Env; 2],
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
                    let ammo = attach.and_then(|_| sim.turret_ammo(*item)[1]);
                    let colors = self.colors(prefabs, ammo);
                    for em in list.iter() {
                        let call = EmitCall {
                            angle: *angle,
                            particle_rotation: -*angle,
                            attach,
                            color_multiplier: color_of(&colors, em),
                            ..EmitCall::new(dt, *position)
                        };
                        let env = if attach.is_some() { env } else { before };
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
                        emit(particles, before, em, &mut EmitterState::default(), &call);
                    }
                }
                WeaponEvent::Exploded(x) => self.explosion(x, particles, before),
                _ => {}
            }
        }
        self.charge(sim, prefabs, particles, env, dt);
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
                    before,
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
        // The flames keep their collision radius away from the walls.
        let radius = particles
            .prefab_index("explosionfire")
            .and_then(|i| particles.prefabs().prefabs.get(i))
            .map_or(0.0, |p| p.collision_radius);
        let hull = hull.map(|h| shrunk(h, radius));
        let spawns = explosion_spawns(x, hull, &mut || self.random());
        let mut made = 0;
        for s in &spawns {
            let Some(prefab) = particles.prefab_index(s.prefab) else {
                continue;
            };
            if let Some(i) = particles.create(env, Spawn::at(prefab, s.position, s.velocity)) {
                made += 1;
                if let Some(p) = particles.particle_mut(i) {
                    p.size = p.size.map(|v| v * s.size);
                    if let Some(delay) = s.delay {
                        p.start_delay = delay;
                    }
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

/// The muzzle of a charging weapon: a barrel sprite that moves with the
/// charge takes it along (`turrets.md` §13).
fn charged_muzzle(
    sim: &Simulation,
    prefabs: &MapPrefabs,
    c: &abyssal_sim::sim::weapons::turret::ChargeView,
) -> [f32; 2] {
    let motion = prefabs
        .items
        .get(c.prefab)
        .and_then(|p| p.turret.as_ref()?.barrel_charge);
    let (Some(pivot), Some(m), Some(view)) = (c.pivot, motion, sim.turret_view(c.item)) else {
        return c.muzzle;
    };
    let scale = sim.item_draw_state(c.item).map_or(1.0, |s| s.scale);
    let turned = rotate_ccw(
        [c.muzzle[0] - pivot[0], c.muzzle[1] - pivot[1]],
        -m.rotation.to_radians() * c.ratio,
    );
    let (_, offset) = charge_placement(view.rotation, Some(m), c.ratio, scale);
    [
        pivot[0] + turned[0] - offset[0],
        pivot[1] + turned[1] - offset[1],
    ]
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
    /// Seconds until it appears; `None`: the prefab's.
    pub delay: Option<f32>,
}

/// A hull (left, top, width, height) without a margin of `radius`, which
/// never reaches beyond its centre.
fn shrunk([l, t, w, h]: [f32; 4], radius: f32) -> [f32; 4] {
    let (dx, dy) = (radius.min(w / 2.0), radius.min(h / 2.0));
    [l + dx, t - dy, w - 2.0 * dx, h - 2.0 * dy]
}

/// The particles of an explosion (`attacks-and-explosions.md` §10, plain
/// range R): a shockwave; under water (with bubbles) an underwater
/// explosion; in air a flame and a smoke particle for every 40 px of R, the
/// first at the centre, the others within 0.3 × R (`hull`: left, top,
/// width, height, world); for every 10 px of R a rising bubble under water,
/// a spark and a piece of debris. `random` gives values in [0, 1).
pub fn explosion_spawns(
    x: &abyssal_sim::sim::weapons::explosion::ExplosionEvent,
    hull: Option<[f32; 4]>,
    random: &mut dyn FnMut() -> f32,
) -> Vec<ExplosionSpawn> {
    let mut out = Vec::new();
    let range = x.range;
    let [sparks, shockwave, flames, bubble, smoke, debris] = x.particles;
    let at = |prefab, position, velocity, size| ExplosionSpawn {
        prefab,
        position,
        velocity,
        size,
        delay: None,
    };
    // A vector of the given length in a random direction.
    let vector = |length: f32, random: &mut dyn FnMut() -> f32| {
        let a = random() * std::f32::consts::TAU;
        [a.cos() * length, a.sin() * length]
    };
    let around = |v: [f32; 2]| [x.position[0] + v[0], x.position[1] + v[1]];
    // `for (i = 0; i < limit; i++)` with a fractional limit.
    let times = |limit: f32| limit.max(0.0).ceil() as usize;
    if shockwave {
        out.push(at("shockwave", x.position, [0.0; 2], 1.0));
    }
    let underwater = x.underwater && bubble;
    if underwater {
        let size = (range / 150.0).clamp(0.5, 10.0);
        out.push(ExplosionSpawn {
            delay: Some(0.0),
            ..at("underwaterexplosion", x.position, [0.0; 2], size)
        });
    }
    if !x.underwater && (flames || smoke) {
        let big = (range / 1000.0).clamp(0.0, 1.0);
        // Matches original behaviour: its upper size limit is 0 below a
        // range of 2000 px and the lower limit wins, so every flame of an
        // explosion has the same size.
        let size = 0.2 + 0.8 * big;
        for i in 0..times(range * 0.025) {
            // The square root puts more of them far out.
            let out_there = if i > 0 && range > 100.0 {
                random().sqrt()
            } else {
                0.0
            };
            let mut p = x.position;
            if i > 0 {
                p = around(vector(range * out_there * 0.3, random));
                if let Some([l, t, w, h]) = hull {
                    p = [p[0].clamp(l, l + w), p[1].clamp(t - h, t)];
                }
            }
            if flames {
                out.push(ExplosionSpawn {
                    delay: Some(out_there * big),
                    ..at("explosionfire", p, [0.0; 2], size)
                });
            }
            if smoke {
                let name = if random() < 0.5 {
                    "explosionsmoke"
                } else {
                    "smoke"
                };
                out.push(at(name, p, [0.0; 2], 1.0));
            }
        }
    }
    for i in 0..times(range * 0.1) {
        if underwater {
            let p = around(vector(random() * range * 0.5, random));
            out.push(at("risingbubbles", p, [0.0; 2], 1.0));
            if (i as f32) < range * 0.02 {
                let size = (range / 300.0).clamp(0.5, 2.0) * (0.8 + 0.4 * random());
                out.push(at("underwaterexplosion", p, [0.0; 2], size));
            }
        }
        for (on, name, lo, hi) in [
            (sparks, "spark", 800.0, 1500.0),
            (debris, "explosiondebris", 800.0, 2000.0),
        ] {
            if on {
                let speed = lo + (hi - lo) * random();
                out.push(at(name, x.position, vector(speed, random), 1.0));
            }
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
            screen: None,
        }
    }

    #[test]
    fn explosion_particles_follow_the_range() {
        let mut k = 0u32;
        let mut random = || {
            k += 1;
            (k % 7) as f32 / 7.0
        };
        // A frag grenade (750 px) in air: 19 flames and 19 smoke particles
        // of two kinds, 75 sparks, 75 pieces of debris, no bubbles.
        let s = explosion_spawns(&blast(750.0, false), None, &mut random);
        let n = |name: &str| s.iter().filter(|x| x.prefab == name).count();
        assert_eq!(n("shockwave"), 1);
        assert_eq!(n("explosionfire"), 19);
        assert_eq!(n("explosionsmoke") + n("smoke"), 19);
        assert!(n("explosionsmoke") > 0 && n("smoke") > 0);
        assert_eq!((n("spark"), n("explosiondebris")), (75, 75));
        assert_eq!((n("risingbubbles"), n("underwaterexplosion")), (0, 0));
        let flames: Vec<_> = s.iter().filter(|x| x.prefab == "explosionfire").collect();
        // The first at the centre and at once, the others later the
        // farther out they are; all of one size.
        assert_eq!((flames[0].position, flames[0].delay), ([0.0; 2], Some(0.0)));
        for f in &flames {
            let d = f.position[0].hypot(f.position[1]);
            assert!(d <= 225.0 + 1e-3);
            let delay = f.delay.expect("delay");
            assert!((delay - d / 225.0 * 0.75).abs() < 1e-3, "{d} px: {delay} s");
            assert!((f.size - 0.8).abs() < 1e-5);
        }
        for f in s.iter().filter(|x| x.prefab == "spark") {
            let v = f.velocity[0].hypot(f.velocity[1]);
            assert!((799.9..=1500.1).contains(&v), "{v}");
        }
        // Under water: one sized explosion (400 ÷ 150 = 2.67), 40 bubbles,
        // 8 smaller underwater explosions, no fire.
        let s = explosion_spawns(&blast(400.0, true), None, &mut random);
        let n = |name: &str| s.iter().filter(|x| x.prefab == name).count();
        let big: Vec<_> = s
            .iter()
            .filter(|x| x.prefab == "underwaterexplosion")
            .collect();
        assert_eq!(big.len(), 1 + 8);
        assert!((big[0].size - 400.0 / 150.0).abs() < 1e-5);
        assert!(big[1..].iter().all(|b| (1.06..1.61).contains(&b.size)));
        assert_eq!((n("risingbubbles"), n("explosionfire")), (40, 0));
        // Also none where the bubbles are switched off.
        let mut quiet = blast(400.0, true);
        quiet.particles[3] = false;
        let s = explosion_spawns(&quiet, None, &mut random);
        assert!(s.iter().all(|x| !x.prefab.contains("fire")
            && !x.prefab.contains("smoke")
            && !x.prefab.contains("bubble")));
        // A tiny blast makes one flame.
        let s = explosion_spawns(&blast(30.0, false), None, &mut random);
        assert_eq!(s.iter().filter(|x| x.prefab == "explosionfire").count(), 1);
    }

    #[test]
    fn flames_keep_off_the_walls() {
        assert_eq!(
            shrunk([0.0, 100.0, 200.0, 100.0], 20.0),
            [20.0, 80.0, 160.0, 60.0]
        );
        // A room smaller than the flame leaves its centre.
        assert_eq!(
            shrunk([0.0, 100.0, 20.0, 100.0], 20.0),
            [10.0, 80.0, 0.0, 60.0]
        );
    }

    #[test]
    fn ammunition_recolours_emitters_by_id() {
        let items = r#"<Items><Item identifier="box"><Sprite texture="b.png" sourcerect="0,0,8,8"/>
            <TurretAmmo><ParticleEmitterColor id="Laser_Mist" color="0,0,255,255"/>
              <ParticleEmitterColor id="laser_mist" color="255,0,0,255"/>
              <ParticleEmitterColor color="1,1,1,1"/></TurretAmmo></Item></Items>"#;
        let doc = abyssal_xml::Document::parse(items).expect("items");
        let none = |_: &str| -> Option<std::path::PathBuf> { None };
        let prefabs = MapPrefabs::build(&[abyssal_content::prefabs::PrefabFile {
            root: &doc.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: abyssal_content::prefabs::PrefabKind::Item,
        }]);
        let colors = ammo_colors(&prefabs, 0);
        let emitter = |xml: &str| {
            EmitterPrefab::parse(&abyssal_xml::Document::parse(xml).expect("emitter").root)
        };
        let mist = emitter(r#"<ParticleEmitter id="laser_mist" particle="mist"/>"#);
        assert_eq!(color_of(&colors, &mist), Some([1.0, 0.0, 0.0, 1.0]));
        let plain = emitter(r#"<ParticleEmitter particle="mist"/>"#);
        assert_eq!(color_of(&colors, &plain), None);
        assert_eq!(colors.len(), 1);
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
        for f in s.iter().filter(|x| x.prefab.contains("smoke")) {
            assert!((-50.0..=50.0).contains(&f.position[0]));
            assert!((-25.0..=25.0).contains(&f.position[1]));
        }
    }
}
