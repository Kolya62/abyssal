// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine view's side of repair tools: barrel and hit particle
//! emitters and the light of an active tool. The use loop sound is played
//! by the world audio from the `Used` interaction event (`audio/`).
//!
//! Rules: `docs/specs/repair-tool.md` §10.1 (barrel emitters), §10.2 (hit
//! emitters), §10.3 (light while active), `particles.md` §3 (emitters).

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::particles::EmitterPrefab;
use abyssal_content::prefabs::repair_tool::RepairToolDefs;
use abyssal_sim::EntityId;
use abyssal_sim::sim::repair_tool::{ActiveRepairTool, HitTarget, RepairToolEvent};
use abyssal_xml::values;

use super::particles::emitter::{EmitCall, EmitterState, emit};
use super::particles::{Env, ParticleSystem};
use super::weapons::{AmmoColors, ammo_colors, color_of};

/// The emitters of one tool component.
#[derive(Debug, Default)]
struct ToolEmitters {
    barrel: Vec<EmitterPrefab>,
    structure: Vec<EmitterPrefab>,
    /// Where a sprayer's cloud meets the back wall.
    wall: Vec<EmitterPrefab>,
    character: Vec<EmitterPrefab>,
    /// Item emitters with their identifier/tag list and excluded list.
    item: Vec<(EmitterPrefab, Vec<String>, Vec<String>)>,
}

/// Which list an emitter state belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Slot {
    Barrel,
    Structure,
    Character,
    Item,
}

/// A light of an active tool (world position in the simulation frame).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToolLight {
    /// World position (simulation frame, px).
    pub position: [f32; 2],
    /// Range (px).
    pub range: f32,
    /// Colour 0–1 with the flicker applied to alpha.
    pub color: [f32; 4],
    /// Casts shadows.
    pub cast_shadows: bool,
}

/// Repair-tool visuals of the view.
#[derive(Debug, Default)]
pub struct RepairToolVisuals {
    emitters: HashMap<(usize, usize), Arc<ToolEmitters>>,
    tools: HashMap<usize, Option<Arc<RepairToolDefs>>>,
    states: HashMap<(EntityId, usize, Slot, usize), EmitterState>,
    /// Emitter colours of turret ammunition by prefab.
    ammo: HashMap<usize, Arc<AmmoColors>>,
}

fn list(value: Option<&str>) -> Vec<String> {
    value
        .map(|v| {
            values::identifier_list(v)
                .map(|s| s.trim().to_ascii_lowercase())
                .collect()
        })
        .unwrap_or_default()
}

/// Where a tool is drawn `alpha` of the way from its placement before to the
/// last one (`item-sprites.md` §6.10 step 3): position and rotation.
fn drawn_pose(a: &ActiveRepairTool, alpha: f32) -> ([f32; 2], f32) {
    use std::f32::consts::{PI, TAU};
    let mix = |from: f32, to: f32| from + (to - from) * alpha;
    let turn = (a.rotation - a.prev_rotation + PI).rem_euclid(TAU) - PI;
    (
        [
            mix(a.prev_position[0], a.position[0]),
            mix(a.prev_position[1], a.position[1]),
        ],
        a.prev_rotation + turn * alpha,
    )
}

impl RepairToolVisuals {
    fn colors(&mut self, prefabs: &MapPrefabs, ammo: Option<usize>) -> Arc<AmmoColors> {
        let of = |p| {
            Arc::clone(
                self.ammo
                    .entry(p)
                    .or_insert_with(|| Arc::new(ammo_colors(prefabs, p))),
            )
        };
        ammo.map(of).unwrap_or_default()
    }

    fn emitters(&mut self, prefabs: &MapPrefabs, prefab: usize, k: usize) -> Arc<ToolEmitters> {
        self.emitters
            .entry((prefab, k))
            .or_insert_with(|| {
                let mut out = ToolEmitters::default();
                if let Some(c) = prefabs.items.get(prefab).and_then(|p| p.components.get(k)) {
                    for el in &c.element.children {
                        if el.is("particleemitter") {
                            out.barrel.push(EmitterPrefab::parse(el));
                        } else if el.is("particleemitterhitposition") {
                            out.wall.push(EmitterPrefab::parse(el));
                        } else if el.is("particleemitterhitstructure") {
                            out.structure.push(EmitterPrefab::parse(el));
                        } else if el.is("particleemitterhitcharacter") {
                            out.character.push(EmitterPrefab::parse(el));
                        } else if el.is("particleemitterhititem") {
                            let ids =
                                list(el.attr("identifiers").or_else(|| el.attr("identifier")));
                            let excluded = list(
                                el.attr("excludedidentifiers")
                                    .or_else(|| el.attr("excludedidentifier")),
                            );
                            out.item.push((EmitterPrefab::parse(el), ids, excluded));
                        }
                    }
                }
                Arc::new(out)
            })
            .clone()
    }

    fn tool_defs(&mut self, prefabs: &MapPrefabs, prefab: usize) -> Option<Arc<RepairToolDefs>> {
        self.tools
            .entry(prefab)
            .or_insert_with(|| {
                let defs = RepairToolDefs::parse(prefabs.items.get(prefab)?);
                (!defs.tools.is_empty()).then(|| Arc::new(defs))
            })
            .clone()
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_list(
        &mut self,
        particles: &mut ParticleSystem,
        env: &Env,
        key: (EntityId, usize, Slot),
        index: usize,
        em: &EmitterPrefab,
        call: &EmitCall,
    ) {
        let state = self.states.entry((key.0, key.1, key.2, index)).or_default();
        emit(particles, env, em, state, call);
    }

    /// The cloud of a sprayer and what splashes off the wall (`decals.md`
    /// §8.3).
    fn spray(
        &mut self,
        e: &RepairToolEvent,
        prefabs: &MapPrefabs,
        particles: &mut ParticleSystem,
        env: &Env,
        dt: f32,
    ) {
        let &RepairToolEvent::Spray {
            item,
            prefab,
            component,
            position,
            angle,
            distance,
            hit,
            color: [r, g, b],
        } = e
        else {
            return;
        };
        let ems = self.emitters(prefabs, prefab, component);
        let tint = Some([r, g, b, 255].map(|c| f32::from(c) / 255.0));
        let turn = |em: &EmitterPrefab| if em.copy_entity_angle { -angle } else { 0.0 };
        for (i, em) in ems.barrel.iter().enumerate() {
            // Matches original behaviour: fast enough for one and a half
            // times the distance.
            let lifetime = particles
                .prefab_index(&em.particle)
                .and_then(|p| particles.prefabs().prefabs.get(p))
                .map_or(0.0, |p| p.lifetime);
            let reach = em.velocity[1] * lifetime;
            let call = EmitCall {
                angle,
                particle_rotation: turn(em),
                velocity_multiplier: if reach > 0.0 {
                    distance / reach * 1.5
                } else {
                    1.0
                },
                color_multiplier: tint,
                ..EmitCall::new(dt, position)
            };
            let key = (item, component, Slot::Barrel);
            self.emit_list(particles, env, key, i, em, &call);
        }
        let Some(at) = hit else {
            return;
        };
        for (i, em) in ems.wall.iter().enumerate() {
            let call = EmitCall {
                particle_rotation: turn(em),
                color_multiplier: tint,
                ..EmitCall::new(dt, at)
            };
            let key = (item, component, Slot::Structure);
            self.emit_list(particles, env, key, i, em, &call);
        }
    }

    /// One tick: particles of this tick's repair-tool events.
    pub fn tick(
        &mut self,
        events: &[RepairToolEvent],
        prefabs: &MapPrefabs,
        particles: &mut ParticleSystem,
        env: &Env,
        dt: f32,
    ) {
        for e in events {
            match e {
                RepairToolEvent::Spray { .. } => self.spray(e, prefabs, particles, env, dt),
                RepairToolEvent::Barrel {
                    item,
                    prefab,
                    component,
                    position,
                    angle,
                    tracer,
                    ammo,
                } => {
                    let ems = self.emitters(prefabs, *prefab, *component);
                    let colors = self.colors(prefabs, *ammo);
                    for (i, em) in ems.barrel.iter().enumerate() {
                        let call = EmitCall {
                            angle: *angle,
                            particle_rotation: if em.copy_entity_angle { -*angle } else { 0.0 },
                            tracer: Some(*tracer),
                            color_multiplier: color_of(&colors, em),
                            ..EmitCall::new(dt, *position)
                        };
                        self.emit_list(
                            particles,
                            env,
                            (*item, *component, Slot::Barrel),
                            i,
                            em,
                            &call,
                        );
                    }
                }
                RepairToolEvent::Hit {
                    item,
                    prefab,
                    component,
                    target,
                    position,
                    angle,
                    tracer,
                    ammo,
                } => {
                    let ems = self.emitters(prefabs, *prefab, *component);
                    let colors = self.colors(prefabs, *ammo);
                    let call = EmitCall {
                        angle: *angle,
                        particle_rotation: -*angle + std::f32::consts::PI,
                        tracer: Some(*tracer),
                        ..EmitCall::new(dt, *position)
                    };
                    let colored = |em: &EmitterPrefab| EmitCall {
                        color_multiplier: color_of(&colors, em),
                        ..call
                    };
                    let key = |slot| (*item, *component, slot);
                    match target {
                        HitTarget::Structure => {
                            for (i, em) in ems.structure.iter().enumerate() {
                                self.emit_list(
                                    particles,
                                    env,
                                    key(Slot::Structure),
                                    i,
                                    em,
                                    &colored(em),
                                );
                            }
                        }
                        HitTarget::Character => {
                            for (i, em) in ems.character.iter().enumerate() {
                                self.emit_list(
                                    particles,
                                    env,
                                    key(Slot::Character),
                                    i,
                                    em,
                                    &colored(em),
                                );
                            }
                        }
                        HitTarget::Item(hit) => {
                            let Some(p) = prefabs.items.get(*hit) else {
                                continue;
                            };
                            let matches = |names: &[String]| {
                                names.iter().any(|n| {
                                    p.identifier.eq_ignore_ascii_case(n)
                                        || p.tags.iter().any(|t| t.eq_ignore_ascii_case(n))
                                })
                            };
                            for (i, (em, ids, excluded)) in ems.item.iter().enumerate() {
                                if matches(ids) && !matches(excluded) {
                                    self.emit_list(
                                        particles,
                                        env,
                                        key(Slot::Item),
                                        i,
                                        em,
                                        &colored(em),
                                    );
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// The light child of every active tool (§10.3), flickering with the
    /// light's own animation at time `t` (s). It moves with the drawn tool:
    /// `alpha` between its last two placements.
    pub fn lights(
        &mut self,
        active: &[ActiveRepairTool],
        prefabs: &MapPrefabs,
        t: f32,
        alpha: f32,
    ) -> Vec<ToolLight> {
        let mut out = Vec::new();
        for a in active {
            let Some(defs) = self.tool_defs(prefabs, a.prefab) else {
                continue;
            };
            let Some(light) = defs.tool(a.component).and_then(|d| d.light) else {
                continue;
            };
            let scale = prefabs.items.get(a.prefab).map_or(1.0, |p| p.scale);
            let ox = light.offset[0] * scale * a.dir;
            let oy = light.offset[1] * scale;
            let (at, rotation) = drawn_pose(a, alpha);
            let (s, c) = rotation.sin_cos();
            let anim = abyssal_render::world::LightAnim {
                flicker: light.flicker,
                flicker_speed: light.flicker_speed,
                ..Default::default()
            };
            let b = super::scene::light_brightness(&anim, t);
            let col = light.color.map(|v| f32::from(v) / 255.0);
            out.push(ToolLight {
                position: [at[0] + ox * c - oy * s, at[1] + ox * s + oy * c],
                range: light.range,
                color: [col[0], col[1], col[2], col[3] * b],
                cast_shadows: light.cast_shadows,
            });
        }
        out
    }
}
