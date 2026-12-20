// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Turrets in the submarine view: recoil timers, the barrel poses the item
//! drawing turns the barrels to, the searchlights turned with the barrels
//! and the aim of the turret the controlled character operates.
//!
//! Rules: `docs/specs/turrets.md` §13 (rendering hooks: recoil, lights,
//! crosshair), §3 (geometry), `world-rendering.md` §4.4 (lights without
//! shadows at their texture origin, rotated).

use std::collections::HashMap;

use abyssal_content::prefabs::{MapPrefabs, SpriteDef};
use abyssal_render::world::{LightAnim, WorldLight};
use abyssal_sim::sim::item_view::TurretView;
use abyssal_sim::sim::weapons::WeaponEvent;
use abyssal_sim::{EntityId, EntityKind, Simulation, World};
use abyssal_xml::Element;

use super::hud::TurretAim;
use super::items::draw::rotate_ccw;
use super::items::turret::{Recoil, TurretPose};

/// One searchlight of a turret.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Searchlight {
    /// Index into the turret's light definitions.
    def: usize,
    /// Scene texture of the light.
    texture: u32,
    /// Texture origin (0–1).
    origin: [f32; 2],
}

/// A turret item as loaded.
#[derive(Debug, Clone, PartialEq)]
struct TurretItem {
    id: EntityId,
    prefab: usize,
    recoil: Recoil,
    max_charge: f32,
    max_projectiles: i32,
    /// Item centre in the drawn frame (submarine positions at load).
    centre: [f32; 2],
    scale: f32,
    /// Item rotation (rad, clockwise).
    rotation: f32,
    flipped: [bool; 2],
    lights: Vec<Searchlight>,
}

/// Turret state of the view.
#[derive(Debug, Default)]
pub struct TurretViews {
    items: Vec<TurretItem>,
    /// Recoil timers (s left) by turret.
    timers: HashMap<EntityId, f32>,
    /// Simulation state after the last tick.
    views: HashMap<EntityId, TurretView>,
    poses: HashMap<EntityId, TurretPose>,
}

fn instance_f32(el: Option<&Element>, name: &str, default: f32) -> f32 {
    el.and_then(|e| e.attr(name))
        .and_then(|v| abyssal_xml::values::parse_f32(v.trim()).ok())
        .unwrap_or(default)
}

impl TurretViews {
    /// The turrets of the loaded world; `texture` registers a light
    /// texture with the scene, `default_light` is the scene's default light
    /// texture.
    pub fn new(
        world: &World,
        prefabs: &MapPrefabs,
        texture: &mut dyn FnMut(&SpriteDef) -> Option<u32>,
        default_light: Option<u32>,
    ) -> Self {
        let mut items = Vec::new();
        for sub in &world.submarines {
            for e in &sub.entities {
                let EntityKind::Item(item) = &e.kind else {
                    continue;
                };
                if !e.visible() {
                    continue;
                }
                let Some(prefab) = prefabs.items.get(item.prefab) else {
                    continue;
                };
                let Some(def) = &prefab.turret else { continue };
                // Saved component values win (the `.sub` keeps them).
                let el = item.components.get(def.component).and_then(Option::as_ref);
                let base = Recoil::of(def);
                let recoil = Recoil {
                    reload: instance_f32(el, "reload", base.reload),
                    distance: instance_f32(el, "recoildistance", base.distance),
                    time: instance_f32(el, "recoiltime", base.time),
                    delay: instance_f32(el, "retractiondelay", base.delay),
                    duration_multiplier: instance_f32(
                        el,
                        "retractiondurationmultiplier",
                        base.duration_multiplier,
                    ),
                };
                let turret_el = prefab.components.get(def.component).map(|c| &c.element);
                let lights = def
                    .lights
                    .iter()
                    .enumerate()
                    .filter_map(|(k, l)| {
                        let (tex, origin) = match &l.texture {
                            Some(t) => (texture(t)?, t.origin),
                            None => (default_light?, WorldLight::CENTRED),
                        };
                        Some(Searchlight {
                            def: k,
                            texture: tex,
                            origin,
                        })
                    })
                    .collect();
                let c = e.rect.center();
                items.push(TurretItem {
                    id: e.id,
                    prefab: item.prefab,
                    recoil,
                    max_charge: instance_f32(el, "maxchargetime", def.max_charge_time),
                    max_projectiles: instance_f32(turret_el, "maxactiveprojectiles", -1.0) as i32,
                    centre: [sub.position[0] + c[0], sub.position[1] + c[1]],
                    scale: e.scale,
                    rotation: item.rotation.to_radians(),
                    flipped: item.flipped,
                    lights,
                });
            }
        }
        Self {
            items,
            ..Self::default()
        }
    }

    /// One tick: recoil timers count down (also for broken turrets) and
    /// restart on each launch; barrel states are read from the simulation.
    pub fn tick(&mut self, sim: &Simulation, events: &[WeaponEvent], dt: f32) {
        for t in self.timers.values_mut() {
            *t = (*t - dt).max(0.0);
        }
        for ev in events {
            if let WeaponEvent::Fired { item, .. } = ev
                && let Some(t) = self.items.iter().find(|t| t.id == *item)
            {
                self.timers.insert(t.id, t.recoil.retraction_time());
            }
        }
        self.views.clear();
        self.poses.clear();
        for t in &self.items {
            let Some(v) = sim.turret_view(t.id) else {
                continue;
            };
            let timer = self.timers.get(&t.id).copied().unwrap_or(0.0);
            self.poses.insert(
                t.id,
                TurretPose {
                    rotation: v.rotation,
                    recoil: t.recoil.offset(timer),
                    charge: if t.max_charge > 0.0 {
                        (v.charge / t.max_charge).clamp(0.0, 1.0)
                    } else {
                        0.0
                    },
                },
            );
            self.views.insert(t.id, v);
        }
    }

    /// Barrel poses for the item drawing.
    pub fn poses(&self) -> &HashMap<EntityId, TurretPose> {
        &self.poses
    }

    /// The searchlights of every turret this frame (`turrets.md` §13: the
    /// light turns with the barrel; drawn without shadows at its texture
    /// origin).
    pub fn lights(&self, prefabs: &MapPrefabs) -> Vec<WorldLight> {
        let mut out = Vec::new();
        for t in &self.items {
            let (Some(v), Some(def)) = (
                self.views.get(&t.id),
                prefabs.items.get(t.prefab).and_then(|p| p.turret.as_ref()),
            ) else {
                continue;
            };
            for s in &t.lights {
                let Some(l) = def.lights.get(s.def) else {
                    continue;
                };
                if !l.is_on || l.range < 1.0 || l.color[3] == 0 {
                    continue;
                }
                out.push(searchlight(t, l, s, v.rotation));
            }
        }
        out
    }

    /// The turret `character` operates (its user and actively used) and
    /// how its crosshair looks.
    pub fn aim_of(&self, character: Option<EntityId>) -> Option<TurretAim> {
        let c = character?;
        self.items.iter().find_map(|t| {
            let v = self.views.get(&t.id)?;
            (v.user == Some(c) && v.actively_used).then(|| TurretAim {
                prefab: t.prefab,
                pivot: v.pivot,
                rotation: v.rotation,
                dimmed: dimmed(v, t.max_charge, t.max_projectiles),
            })
        })
    }
}

/// The crosshair is dimmed while reloading, not fully charged or at the
/// projectile limit (`turrets.md` §13; the ammunition check is not made).
fn dimmed(v: &TurretView, max_charge: f32, max_projectiles: i32) -> bool {
    v.reload > 0.0
        || (max_charge > 0.0 && v.charge < max_charge)
        || (max_projectiles >= 0 && v.active_projectiles >= max_projectiles as usize)
}

/// One searchlight: at the item position plus its offset (flipped and
/// turned with the item), its texture turned by −barrel rotation so it
/// points along the barrel.
fn searchlight(
    t: &TurretItem,
    l: &abyssal_content::prefabs::LightDef,
    s: &Searchlight,
    barrel: f32,
) -> WorldLight {
    let mut off = [l.offset[0] * t.scale, l.offset[1] * t.scale];
    if t.flipped[0] {
        off[0] = -off[0];
    }
    if t.flipped[1] {
        off[1] = -off[1];
    }
    let off = rotate_ccw(off, -t.rotation);
    WorldLight {
        position: [t.centre[0] + off[0], t.centre[1] + off[1]],
        range: l.range,
        color: l.color.map(|c| f32::from(c) / 255.0),
        texture: s.texture,
        cast_shadows: l.cast_shadows && !l.draw_behind_subs,
        behind_subs: l.draw_behind_subs,
        anim: LightAnim {
            flicker: l.flicker,
            flicker_speed: l.flicker_speed,
            pulse_frequency: l.pulse_frequency,
            pulse_amount: l.pulse_amount,
            blink_frequency: l.blink_frequency,
        },
        origin: s.origin,
        rotation: -barrel,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view() -> TurretView {
        TurretView {
            rotation: 0.0,
            limits: [0.0, 1.0],
            charge: 0.0,
            reload: 0.0,
            user: None,
            actively_used: false,
            pivot: [0.0; 2],
            active_projectiles: 0,
        }
    }

    #[test]
    fn crosshair_dims_while_reloading_uncharged_or_at_the_limit() {
        assert!(!dimmed(&view(), 0.0, -1));
        assert!(dimmed(
            &TurretView {
                reload: 0.1,
                ..view()
            },
            0.0,
            -1
        ));
        assert!(dimmed(&view(), 1.0, -1));
        assert!(!dimmed(
            &TurretView {
                charge: 1.0,
                ..view()
            },
            1.0,
            -1
        ));
        assert!(dimmed(
            &TurretView {
                active_projectiles: 1,
                ..view()
            },
            0.0,
            1
        ));
    }

    #[test]
    fn searchlight_points_along_the_barrel() {
        let t = TurretItem {
            id: EntityId(1),
            prefab: 0,
            recoil: Recoil {
                reload: 1.0,
                distance: 0.0,
                time: 0.1,
                delay: 0.0,
                duration_multiplier: 1.0,
            },
            max_charge: 0.0,
            max_projectiles: -1,
            centre: [100.0, 50.0],
            scale: 0.5,
            rotation: 0.0,
            flipped: [false; 2],
            lights: Vec::new(),
        };
        let mut l = abyssal_content::prefabs::LightDef {
            component: 0,
            range: 2500.0,
            color: [255, 204, 204, 255],
            cast_shadows: true,
            draw_behind_subs: true,
            is_on: true,
            flicker: 0.0,
            flicker_speed: 1.0,
            pulse_frequency: 0.0,
            pulse_amount: 0.0,
            blink_frequency: 0.0,
            offset: [0.0; 2],
            sprite_scale: 1.0,
            alpha_blend: true,
            power_consumption: 0.0,
            has_conditionals: false,
            sprite: None,
            sprite_alpha: None,
            texture: None,
        };
        let s = Searchlight {
            def: 0,
            texture: 3,
            origin: [0.0, 0.5],
        };
        // Barrel up (270° clockwise): the light texture turns by −270°,
        // i.e. its +U axis points up.
        let w = searchlight(&t, &l, &s, 1.5 * std::f32::consts::PI);
        let dir = [w.rotation.cos(), w.rotation.sin()];
        assert!(
            dir[0].abs() < 1e-5 && (dir[1] - 1.0).abs() < 1e-5,
            "{dir:?}"
        );
        assert!(w.behind_subs && !w.cast_shadows);
        assert_eq!(w.position, [100.0, 50.0]);
        // An offset follows the flips and the item scale.
        l.offset = [10.0, 0.0];
        let flipped = TurretItem {
            flipped: [true, false],
            ..t
        };
        let w = searchlight(&flipped, &l, &s, 0.0);
        assert_eq!(w.position, [95.0, 50.0]);
    }
}
