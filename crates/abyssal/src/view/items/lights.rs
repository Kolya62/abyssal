// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Item lights each frame: the per-frame light of every enabled light
//! component of an item drawn per frame (held, worn, thrown, loose,
//! spawned, on a shelf), placed at the item's drawn pose with its cone
//! turned the way the item faces; and the power brightness of the static
//! scene's lamps from the simulation.
//!
//! Lights also carry glow sprites: one added to the light map and one
//! drawn on the item (machine screens, buttons, warning lamps).
//!
//! Rules: `docs/specs/light-component.md` §7 (offset, position source,
//! rotation and mirroring, the per-tick rotation latch), §8 (colour ×
//! brightness, animation), §9.1 (culling and priority), §9.3–§9.4 (glow
//! sprites); `docs/specs/world-rendering.md` §4.4 (cone textures).

use abyssal_core::collections::{HashMap, HashSet};

use abyssal_content::prefabs::{ItemPrefab, MapPrefabs, SpriteDef};
use abyssal_render::world::{LightAnim, SceneSprite, WorldLight};
use abyssal_sim::sim::CharacterSnapshot;
use abyssal_sim::sim::lights::LightView;
use abyssal_sim::sim::weapons::hold::HeldDrawPose;
use abyssal_sim::{EntityId, Simulation};

use super::draw::{self, Part, Tex as PartTex};
use super::{ItemDrawState, ItemViews};
use crate::view::scene::{SceneLightItem, light_anim, light_brightness};

/// Everything below water lies behind this depth.
const GLOW_DEPTH_STEP: f32 = 0.0001;

/// A light's texture in the scene and its origin (0–1, V down).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Tex {
    texture: u32,
    origin: [f32; 2],
}

/// Per-frame item light state of the view.
#[derive(Debug, Default)]
pub(super) struct LightViews {
    /// Texture of each prefab light: (prefab, light index).
    textures: HashMap<(usize, usize), Tex>,
    /// Scene texture and source rect of each prefab light's glow sprite.
    glows: HashMap<(usize, usize), (u32, [f32; 4])>,
    /// The simulation's lights this frame, by item.
    now: HashMap<EntityId, Vec<LightView>>,
    /// The same in item order.
    all: Vec<LightView>,
    /// The item light behind each static scene light.
    scene: Vec<SceneLightItem>,
    /// Lights baked into the static scene: (item, component).
    baked: HashSet<(EntityId, usize)>,
    /// Light rotation latched at the last tick (§7.3): (item, component).
    latched: HashMap<(EntityId, usize), f32>,
    /// Each light-following body's draw rotation in the last frame drawn.
    last_draw: HashMap<EntityId, f32>,
    /// The tick the latch was last refreshed in.
    last_tick: Option<u64>,
    /// The tick whose zaps were last played.
    zap_tick: Option<u64>,
}

/// Where an item's lights are this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Anchor {
    /// Drawn position of the body or item (world, drawn frame).
    position: [f32; 2],
    /// Body draw rotation (rad, counter-clockwise), when the light
    /// follows a body.
    body: Option<(f32, f32)>,
    /// Item flips and rotation (rad, clockwise as saved) and scale.
    flipped: [bool; 2],
    rotation: f32,
    scale: f32,
}

impl Anchor {
    /// §7.1: a light offset, mirrored by the item's flips and turned by its
    /// visual rotation.
    fn offset(&self, offset: [f32; 2]) -> [f32; 2] {
        let mut o = offset.map(|v| v * self.scale);
        for (v, flipped) in o.iter_mut().zip(self.flipped) {
            if flipped {
                *v = -*v;
            }
        }
        rotate_ccw(o, -self.rotation)
    }

    /// §7.3: the light source's rotation R, from the followed body (− π
    /// facing left) or the item.
    fn angle(&self) -> f32 {
        match self.body {
            Some((angle, dir)) if dir < 0.0 => angle - std::f32::consts::PI,
            Some((angle, _)) => angle,
            None => -self.rotation,
        }
    }

    /// §7.3: how the glow sprite is mirrored: a body facing left turns it
    /// upside down, other items mirror it like their own sprite.
    fn sprite_flip(&self, prefab: &ItemPrefab) -> [bool; 2] {
        match self.body {
            Some((_, dir)) => [false, dir < 0.0],
            None => {
                let can = prefab.sprite.as_ref().map_or([true; 2], |s| s.can_flip);
                [self.flipped[0] && can[0], self.flipped[1] && can[1]]
            }
        }
    }
}

/// What the frame needs for one call.
pub struct LightInputs<'a> {
    /// Characters in the drawn frame (held and worn item poses).
    pub characters: &'a [CharacterSnapshot],
    /// Fixed-update accumulator fraction.
    pub alpha: f32,
    /// Light animation timer (s): the game time, still while paused.
    pub time: f32,
    /// Simulation tick count.
    pub tick: u64,
    /// The drawn view rect (left, top, width, height; Y up), for culling.
    pub view: [f32; 4],
}

/// Registers a sprite with the scene: its texture and source rectangle.
pub type RegisterSprite<'a> = dyn FnMut(&SpriteDef) -> Option<(u32, [f32; 4])> + 'a;

/// This frame's item lighting.
#[derive(Debug, Default)]
pub struct ItemLightFrame {
    /// Lights of items drawn per frame, most important first.
    pub lights: Vec<WorldLight>,
    /// Their glow sprites for the light map (`LightFrame::sprites`).
    pub sprites: Vec<SceneSprite>,
    /// Power brightness of every static scene light
    /// (`WorldFrame::light_power`).
    pub power: Vec<f32>,
    /// Current colour of every static scene light (`LightFrame::colors`);
    /// `None` = as built.
    pub colors: Vec<Option<[f32; 4]>>,
}

impl ItemViews {
    /// Registers the light textures and glow sprites of every item prefab
    /// with the scene (`texture` gives a scene texture id and source rect,
    /// `default` is the scene's default light texture) and remembers which item light each static
    /// scene light belongs to.
    pub fn set_lights(
        &mut self,
        prefabs: &MapPrefabs,
        scene: &[SceneLightItem],
        texture: &mut RegisterSprite<'_>,
        default: Option<u32>,
    ) {
        let l = &mut self.lights;
        l.scene = scene.to_vec();
        l.baked = scene.iter().map(|s| (s.item, s.component)).collect();
        for (p, prefab) in prefabs.items.iter().enumerate() {
            for (n, def) in prefab.lights.iter().enumerate() {
                let tex = match &def.texture {
                    Some(t) => texture(t).map(|(texture, _)| Tex {
                        texture,
                        origin: t.origin,
                    }),
                    None => default.map(|texture| Tex {
                        texture,
                        origin: WorldLight::CENTRED,
                    }),
                };
                if let Some(t) = tex {
                    l.textures.insert((p, n), t);
                }
                if let Some(g) = def.sprite.as_ref().and_then(&mut *texture) {
                    l.glows.insert((p, n), g);
                }
            }
        }
    }

    /// The zap sounds of the last tick (`light-component.md` §13): the
    /// light's `ZapSoundTag` (default `zap`) at the item, once per tick.
    pub fn light_zap_sounds(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
    ) -> Vec<(String, [f32; 2])> {
        let tick = sim.ticks();
        if self.lights.zap_tick == Some(tick) {
            return Vec::new();
        }
        self.lights.zap_tick = Some(tick);
        sim.light_zaps()
            .into_iter()
            .filter_map(|(item, k)| {
                let st = sim.item_draw_state(item)?;
                let tag = prefabs
                    .items
                    .get(st.prefab)
                    .and_then(|p| p.components.get(k))
                    .and_then(|c| c.element.attr("zapsoundtag"))
                    .unwrap_or("zap")
                    .to_owned();
                Some((tag, sim.item_world_position(item)?))
            })
            .collect()
    }

    /// Reads the simulation's lights for this frame.
    pub(super) fn refresh_lights(&mut self, sim: &Simulation) {
        self.lights.now.clear();
        self.lights.all = sim.item_lights();
        for v in &self.lights.all {
            self.lights.now.entry(v.item).or_default().push(*v);
        }
    }

    /// The glow sprites drawn on an item (§9.4) at depth `depth`, last
    /// component first. Only items drawn per frame: the static scene draws
    /// its lamps' itself.
    pub(super) fn glow_parts(
        &self,
        prefabs: &MapPrefabs,
        st: &ItemDrawState,
        depth: f32,
        out: &mut Vec<Part>,
    ) {
        let (Some(views), Some(prefab)) =
            (self.lights.now.get(&st.id), prefabs.items.get(st.prefab))
        else {
            return;
        };
        let Some(anchor) = self.free_anchor(st.id) else {
            return;
        };
        for v in views.iter().rev() {
            if !v.enabled || v.brightness <= 0.0 {
                continue;
            }
            let Some(def) = prefab.lights.get(v.light).filter(|d| d.alpha_blend) else {
                continue;
            };
            let Some(sprite) = &def.sprite else { continue };
            let (Some(path), Some(&(_, src))) = (
                sprite.texture.clone(),
                self.lights.glows.get(&(st.prefab, v.light)),
            ) else {
                continue;
            };
            // Matches original behaviour: a light on a body ignores its
            // offset here.
            let o = if anchor.body.is_some() {
                [0.0; 2]
            } else {
                anchor.offset(def.offset)
            };
            let mut color = v.color.map(|c| f32::from(c) / 255.0);
            color[3] = def.sprite_alpha.unwrap_or(color[3]) * v.brightness;
            out.push(draw::simple(
                PartTex::File(path),
                src,
                sprite.origin,
                [anchor.position[0] + o[0], anchor.position[1] + o[1]],
                [anchor.scale * def.sprite_scale; 2],
                -anchor.angle(),
                anchor.sprite_flip(prefab),
                color,
                depth - GLOW_DEPTH_STEP,
            ));
        }
    }

    /// This frame's item lights. Call after [`Self::frame`] (it reads the
    /// item and light states that call refreshed).
    pub fn light_frame(
        &mut self,
        sim: &Simulation,
        prefabs: &MapPrefabs,
        inputs: &LightInputs<'_>,
    ) -> ItemLightFrame {
        // As read for this tick's items.
        let views = match std::mem::take(&mut self.lights.all) {
            v if v.is_empty() => sim.item_lights(),
            v => v,
        };
        let by_key: HashMap<(EntityId, usize), &LightView> =
            views.iter().map(|v| ((v.item, v.component), v)).collect();
        // Static scene lamps follow the simulation (§4, §5): off → 0, and
        // their colour the last `set_color` (§10).
        let (power, colors) = self
            .lights
            .scene
            .iter()
            .map(|s| match by_key.get(&(s.item, s.component)) {
                Some(v) => (
                    if v.enabled { v.brightness } else { 0.0 },
                    Some(v.color.map(|c| f32::from(c) / 255.0)),
                ),
                None => (f32::from(u8::from(s.is_on)), None),
            })
            .unzip();
        let mut sprites = Vec::new();
        let mut anchors = self.anchors(inputs);
        let worn = worn_anchors(prefabs, inputs);
        let new_tick = self.lights.last_tick != Some(inputs.tick);
        self.lights.last_tick = Some(inputs.tick);
        let mut out: Vec<(f32, WorldLight)> = Vec::new();
        for v in &views {
            if !v.enabled
                || v.brightness <= 0.0
                || self.lights.baked.contains(&(v.item, v.component))
            {
                continue;
            }
            let on_limb = worn.get(&(v.item, v.light));
            let Some(item) = on_limb
                .map(|(p, _)| *p)
                .or_else(|| self.by_id.get(&v.item).map(|&i| self.draws[i].prefab))
            else {
                continue;
            };
            let Some((prefab, def)) = prefabs
                .items
                .get(item)
                .and_then(|p| Some((p, p.lights.get(v.light)?)))
            else {
                continue;
            };
            // Searchlights are drawn along the barrel by `view/turrets.rs`.
            // A second, unturned beam here lit the sea and the hull's edge
            // beside every turret.
            if prefab.is_turret_light(def) {
                continue;
            }
            let Some(tex) = self.lights.textures.get(&(item, v.light)).copied() else {
                continue;
            };
            let Some(anchor) = on_limb
                .map(|(_, a)| *a)
                .or_else(|| anchors.get(&v.item).copied())
                .or_else(|| self.free_anchor(v.item))
            else {
                continue;
            };
            let range = v.range;
            let shines = range >= 1.0 && v.color[3] > 0;
            if !shines && def.sprite.is_none() {
                continue;
            }
            let o = anchor.offset(def.offset);
            let position = [anchor.position[0] + o[0], anchor.position[1] + o[1]];
            // §7.3: R from the followed body (− π facing left), else from
            // the item; latched per tick from the last frame's rotation.
            let now = anchor.angle();
            let key = (v.item, v.component);
            if new_tick || !self.lights.latched.contains_key(&key) {
                let last = self
                    .lights
                    .last_draw
                    .get(&v.item)
                    .copied()
                    .filter(|_| anchor.body.is_some())
                    .unwrap_or(now);
                self.lights.latched.insert(key, last);
            }
            let r = self.lights.latched.get(&key).copied().unwrap_or(now);
            let glow = def.sprite.as_ref().and_then(|s| {
                let (texture, src) = self.lights.glows.get(&(item, v.light)).copied()?;
                Some((s, texture, src))
            });
            // §9.1 culling against the view with the texture's reach or the
            // glow sprite's.
            let glow_reach = glow.map_or(0.0, |(_, _, src)| {
                src[2].max(src[3]) * anchor.scale * def.sprite_scale
            });
            let reach = glow_reach.max(
                range * (1.0 + 2.0 * (tex.origin[0] - 0.5).abs().max((tex.origin[1] - 0.5).abs())),
            );
            let [vx, vy, vw, vh] = inputs.view;
            if position[0] + reach < vx
                || position[0] - reach > vx + vw
                || position[1] - reach > vy
                || position[1] + reach < vy - vh
            {
                continue;
            }
            // §8: colour bytes C × b; the animation factor is folded in
            // here because per-frame lights read brightness (1, 1).
            let bytes = v
                .color
                .map(|c| (f32::from(c) * v.brightness).clamp(0.0, 255.0).trunc());
            let a = light_brightness(&light_anim(def), inputs.time);
            // §9.3: the glow sprite in the light map.
            if let Some((sprite, texture, src)) = glow
                && a > 0.0
            {
                let alpha = def.sprite_alpha.unwrap_or(bytes[3] / 255.0);
                let part = draw::simple(
                    PartTex::White,
                    src,
                    sprite.origin,
                    position,
                    [anchor.scale * def.sprite_scale; 2],
                    -r + def.source_rotation,
                    anchor.sprite_flip(prefab),
                    [
                        bytes[0] / 255.0,
                        bytes[1] / 255.0,
                        bytes[2] / 255.0,
                        alpha * a,
                    ],
                    0.0,
                );
                sprites.push(SceneSprite {
                    texture,
                    sprite: part.sprite,
                });
            }
            if !shines {
                continue;
            }
            let shadows = v.cast_shadows && !v.draw_behind_subs;
            let mut color = bytes.map(|c| c / 255.0);
            if shadows {
                // Volumes: rgb × a once (`light-component.md` §8.3).
                for c in &mut color[..3] {
                    *c *= a;
                }
            } else {
                // Plain sprites: every channel × a (∝ a², §4.4).
                for c in &mut color {
                    *c *= a;
                }
            }
            let priority = range * if shadows { 10.0 } else { 1.0 } * color[3];
            out.push((
                priority,
                WorldLight {
                    position,
                    range,
                    color,
                    texture: tex.texture,
                    cast_shadows: shadows,
                    behind_subs: v.draw_behind_subs,
                    anim: LightAnim::default(),
                    origin: tex.origin,
                    rotation: r - def.source_rotation,
                },
            ));
        }
        // The draw rotation of this frame, read when the next tick
        // latches.
        anchors.extend(worn.into_iter().map(|((id, _), (_, a))| (id, a)));
        self.lights.last_draw = anchors
            .iter()
            .filter(|(_, a)| a.body.is_some())
            .map(|(id, a)| (*id, a.angle()))
            .collect();
        self.lights.all = views;
        out.sort_by(|a, b| b.0.total_cmp(&a.0));
        ItemLightFrame {
            lights: out.into_iter().map(|(_, l)| l).collect(),
            sprites,
            power,
            colors,
        }
    }

    /// Held and worn items: the drawn (interpolated) pose of their body.
    fn anchors(&self, inputs: &LightInputs<'_>) -> HashMap<EntityId, Anchor> {
        let mut out = HashMap::default();
        for c in inputs.characters {
            for h in &c.held {
                let Some(p) = h.pose else { continue };
                let pose = drawn(&p, inputs.alpha);
                let flipped = self
                    .by_id
                    .get(&h.id)
                    .map_or([false; 2], |&i| self.draws[i].flipped);
                out.insert(
                    h.id,
                    Anchor {
                        position: pose.0,
                        body: Some((pose.1, p.dir)),
                        flipped: [p.dir < 0.0, flipped[1]],
                        rotation: 0.0,
                        scale: h.scale,
                    },
                );
            }
        }
        out
    }

    /// An item outside a character: its body's drawn pose, or its own
    /// position without a body (§7.2 cases 3–4).
    fn free_anchor(&self, id: EntityId) -> Option<Anchor> {
        let st = self.by_id.get(&id).map(|&i| &self.draws[i])?;
        let pose = self.free_pose(st);
        Some(Anchor {
            position: pose.pos,
            body: st
                .body
                .as_ref()
                .map(|b| (b.rotation, if st.flipped[0] { -1.0 } else { 1.0 })),
            flipped: st.flipped,
            rotation: st.rotation,
            scale: st.scale,
        })
    }
}

/// The lights of worn items, by item and light: the item's prefab and the
/// limb each light shines from (§6.5, §7.2 case 1).
fn worn_anchors(
    prefabs: &MapPrefabs,
    inputs: &LightInputs<'_>,
) -> HashMap<(EntityId, usize), (usize, Anchor)> {
    let mut out = HashMap::default();
    for c in inputs.characters {
        for w in &c.worn {
            let Some(prefab) = prefabs.items.get(w.prefab) else {
                continue;
            };
            for light in 0..prefab.lights.len() {
                let Some(limb) = prefab.worn_light_limb(light) else {
                    continue;
                };
                let Some(l) = c.limbs.iter().find(|l| l.limb_type == limb) else {
                    continue;
                };
                let (b, t) = (&l.body, inputs.alpha);
                let lerp = |a: f32, b: f32| a + (b - a) * t;
                let anchor = Anchor {
                    position: [
                        lerp(b.prev_position[0], b.position[0]),
                        lerp(b.prev_position[1], b.position[1]),
                    ],
                    body: Some((lerp(b.prev_rotation, b.rotation), l.dir)),
                    flipped: [false; 2],
                    rotation: 0.0,
                    scale: prefab.scale,
                };
                out.insert((w.id, light), (w.prefab, anchor));
            }
        }
    }
    out
}

/// A held pose interpolated like the drawn item (`item-sprites.md` §6.10).
fn drawn(p: &HeldDrawPose, alpha: f32) -> ([f32; 2], f32) {
    use std::f32::consts::{PI, TAU};
    let lerp = |a: f32, b: f32| a + (b - a) * alpha;
    let d = (p.angle - p.prev_angle + PI).rem_euclid(TAU) - PI;
    (
        [
            lerp(p.prev_position[0], p.position[0]),
            lerp(p.prev_position[1], p.position[1]),
        ],
        p.angle - d * (1.0 - alpha),
    )
}

/// Rotates a Y-up vector counter-clockwise by `angle` radians.
fn rotate_ccw(v: [f32; 2], angle: f32) -> [f32; 2] {
    let (s, c) = angle.sin_cos();
    [v[0] * c - v[1] * s, v[0] * s + v[1] * c]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_pose_glides_between_placements() {
        let p = HeldDrawPose {
            position: [10.0, 0.0],
            angle: 0.2,
            dir: 1.0,
            prev_position: [0.0, 0.0],
            prev_angle: 0.0,
        };
        let (at, angle) = drawn(&p, 0.5);
        assert_eq!(at, [5.0, 0.0]);
        assert!((angle - 0.1).abs() < 1e-6);
        // The short way round across ±π.
        let p = HeldDrawPose {
            prev_angle: 3.1,
            angle: -3.1,
            ..p
        };
        let (_, angle) = drawn(&p, 0.5);
        assert!((angle.abs() - std::f32::consts::PI).abs() < 0.01, "{angle}");
    }

    #[test]
    fn offset_turns_with_the_visual_rotation() {
        // 90° clockwise item rotation turns +x to −y (Y up).
        let o = rotate_ccw([10.0, 0.0], -std::f32::consts::FRAC_PI_2);
        assert!(o[0].abs() < 1e-4 && (o[1] + 10.0).abs() < 1e-4);
    }
}
