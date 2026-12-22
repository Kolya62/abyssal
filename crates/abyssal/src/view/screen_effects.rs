// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Screen effects of the controlled character's health, computed on the
//! client once per tick: post-process strengths, grain, affliction
//! overlays, the damage overlay and its reaction to attacks.
//!
//! Rules: `docs/specs/character-hud.md` §8 (and §6.4 for the attack
//! reaction), `docs/specs/afflictions.md` §5.1–§5.3, §6.2; the renderer
//! side is `docs/specs/world-rendering.md` §3.2 steps 16–17, §7.

use abyssal_core::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::afflictions::{
    AfflictionEffect, AfflictionPrefab, AfflictionPrefabs, inverse_lerp, lerp, select_effect,
};
use abyssal_render::world::{ScreenEffects, ScreenOverlay};
use abyssal_sim::sim::characters::health::{HealthSnapshot, RecentAttack};
use abyssal_xml::Element;

/// Grain colour of the oxygen effect (§8.1).
// Matches original behaviour: dark grey grain while short of oxygen.
const OXYGEN_GRAIN: [f32; 4] = [0.1, 0.1, 0.1, 1.0];

/// Client state of one affliction instance (`afflictions.md` §5.1
/// "grain values, fluctuation timer").
#[derive(Debug, Clone, Copy, PartialEq)]
struct AfflictionFx {
    strength: f32,
    fluctuation: f32,
    grain: f32,
    /// Seconds of grain burst left; negative = none.
    pending: f32,
}

/// Screen-effect values one affliction instance contributes (§5.3
/// getters).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AfflictionScreen {
    /// Blur.
    pub blur: f32,
    /// Distortion.
    pub distort: f32,
    /// Radial distortion.
    pub radial: f32,
    /// Chromatic aberration.
    pub aberration: f32,
    /// Grain.
    pub grain: f32,
    /// Grain colour of the active effect (0..1).
    pub grain_color: [f32; 4],
}

/// Post-process strengths after a health HUD update (§8.1).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Strengths {
    /// Final blur.
    pub blur: f32,
    /// Final distortion.
    pub distort: f32,
    /// Radial distortion.
    pub radial: f32,
    /// Chromatic aberration.
    pub aberration: f32,
    /// Grain intensity.
    pub grain: f32,
    /// Grain colour.
    pub grain_color: [f32; 4],
}

/// The controlled character's health screen effects.
#[derive(Debug, Clone, Default)]
pub struct HealthFx {
    /// Blur/distortion timer (radians).
    timer: f32,
    afflictions: HashMap<(String, Option<usize>), AfflictionFx>,
    /// Instances were seen once (later new ones start a grain burst).
    primed: bool,
    /// Damage overlay timer and damage intensity (§8.3).
    overlay_timer: f32,
    intensity: f32,
    /// Health bar pulsation (§6.4): timer, phase and the last amount.
    pulse_timer: f32,
    pulse_phase: f32,
    pulse_amount: f32,
    /// Unpaused seconds (animated overlays).
    time: f32,
    strengths: Strengths,
}

fn unit(c: [u8; 4]) -> [f32; 4] {
    c.map(|v| f32::from(v) / 255.0)
}

fn lerp4(a: [f32; 4], b: [f32; 4], t: f32) -> [f32; 4] {
    [0, 1, 2, 3].map(|i| lerp(a[i], b[i], t))
}

/// `(sin(2π t) + 1) / 2`, or 1 without fluctuation (§5.3).
fn fluctuation(effect: &AfflictionEffect, timer: f32) -> f32 {
    if effect.screen.fluctuation_frequency <= 0.0 {
        1.0
    } else {
        ((TAU * timer).sin() + 1.0) / 2.0
    }
}

/// A min/max screen value at `factor`; 0 when max < min (§5.3).
fn ranged(pair: [f32; 2], factor: f32) -> f32 {
    if pair[1] - pair[0] < 0.0 {
        0.0
    } else {
        lerp(pair[0], pair[1], factor)
    }
}

/// The active effect of `prefab` at strength `s`, unless below the
/// activation threshold.
fn active(prefab: &AfflictionPrefab, s: f32) -> Option<&AfflictionEffect> {
    if s < prefab.activation_threshold {
        return None;
    }
    select_effect(&prefab.effects, s).map(|i| &prefab.effects[i])
}

/// The screen getters of one instance (`afflictions.md` §5.3).
fn affliction_screen(prefab: &AfflictionPrefab, s: f32, state: &AfflictionFx) -> AfflictionScreen {
    let Some(effect) = active(prefab, s) else {
        return AfflictionScreen::default();
    };
    let factor = effect.factor(s);
    let f = fluctuation(effect, state.fluctuation);
    let sc = &effect.screen;
    let grain = if sc.grain_strength[1].abs() < 1e-6 {
        0.0
    } else {
        let value = lerp(sc.grain_strength[0], sc.grain_strength[1], factor);
        if prefab.grain_burst > 0.0 && state.grain > value {
            state.grain.min(1.0)
        } else {
            value * f
        }
    };
    AfflictionScreen {
        blur: ranged(sc.blur, factor) * f,
        distort: ranged(sc.distort, factor) * f,
        radial: ranged(sc.radial_distort, factor) * f,
        aberration: ranged(sc.chromatic_aberration, factor) * f,
        grain,
        grain_color: unit(sc.grain_color),
    }
}

/// The overlay alpha multiplier of one instance (§5.3).
fn overlay_multiplier(prefab: &AfflictionPrefab, s: f32) -> f32 {
    if prefab.affliction_overlay_alpha_is_linear {
        return if prefab.max_strength > 0.0 {
            s / prefab.max_strength
        } else {
            0.0
        };
    }
    active(prefab, s).map_or(0.0, |e| {
        ranged(e.screen.overlay_alpha_multiplier, e.factor(s))
    })
}

impl HealthFx {
    /// Reaction to attacks on the character (`character-hud.md` §6.4):
    /// results of at least 0.01 damage from anyone but the character
    /// itself raise the damage overlay and start the pulsation.
    pub fn attacked(
        &mut self,
        attacks: &[RecentAttack],
        own: abyssal_sim::EntityId,
        max_vitality: f32,
    ) {
        for a in attacks {
            if a.damage.abs() < 0.01 || a.attacker == Some(own) {
                continue;
            }
            let ratio = if max_vitality > 0.0 {
                a.damage / max_vitality
            } else {
                0.0
            };
            self.overlay_timer = ratio.max(self.overlay_timer).min(1.0);
            self.intensity =
                (self.intensity + lerp(0.0, 1.0, inverse_lerp(0.0, 0.1, ratio))).clamp(0.0, 1.0);
            if self.pulse_timer <= 0.0 {
                self.pulse_phase = 0.0;
            }
            self.pulse_timer = 1.0;
        }
    }

    /// One tick of the own client part and the health HUD update
    /// (`character-hud.md` §4.1 step 2a, §8.1), then the afflictions'
    /// client updates (`afflictions.md` §5.2 steps 3 and 7).
    pub fn tick(&mut self, health: &HealthSnapshot, reg: &AfflictionPrefabs, dt: f32) {
        self.time += dt;
        // Damage overlay timers (§8.3).
        self.overlay_timer = (self.overlay_timer - dt).max(0.0);
        self.intensity = (self.intensity - 0.1 * dt).max(0.0);
        // Pulsation (§6.4), while alive.
        if health.alive && self.pulse_timer > 0.0 {
            self.pulse_amount = (self.pulse_phase.sin() + 1.0) / 2.0;
            self.pulse_phase += 5.0 * dt;
            self.pulse_timer = (self.pulse_timer - dt).max(0.0);
        }
        self.sync(health, reg);
        self.strengths = self.post_strengths(health, reg, dt);
        for a in &health.afflictions {
            let Some(prefab) = reg.get(&a.identifier) else {
                continue;
            };
            let key = (a.identifier.clone(), a.limb_health);
            let Some(state) = self.afflictions.get_mut(&key) else {
                continue;
            };
            let Some(effect) = select_effect(&prefab.effects, a.strength) else {
                continue;
            };
            let effect = &prefab.effects[effect];
            state.fluctuation =
                (state.fluctuation + dt * effect.screen.fluctuation_frequency).rem_euclid(1.0);
            let step = if prefab.grain_burst > 0.0 {
                dt / prefab.grain_burst
            } else {
                dt
            };
            if state.pending >= 0.0 {
                state.grain += step;
                state.pending -= dt;
            } else if state.grain > 0.0 {
                state.grain -= step;
            }
        }
    }

    /// Follows the snapshot's instances: new ones and strength increases
    /// start a grain burst (§5.1.1). The client sees no setter calls, so
    /// an increase within one tick of the effect's own growth
    /// (`strengthchange > 0`) is taken as that growth, not a burst.
    fn sync(&mut self, health: &HealthSnapshot, reg: &AfflictionPrefabs) {
        let dt = abyssal_sim::sim::STEP as f32;
        let mut seen: HashMap<(String, Option<usize>), AfflictionFx> = HashMap::default();
        for a in &health.afflictions {
            let key = (a.identifier.clone(), a.limb_health);
            let burst = reg.get(&a.identifier).map_or(0.0, |p| p.grain_burst);
            let state = match self.afflictions.remove(&key) {
                Some(mut s) => {
                    let growth = reg
                        .get(&a.identifier)
                        .and_then(|p| select_effect(&p.effects, s.strength).map(|i| &p.effects[i]))
                        .map_or(0.0, |e| e.strength_change.max(0.0) * dt);
                    if a.strength > s.strength + growth * 1.01 + 1e-4 {
                        s.pending = burst;
                    }
                    s.strength = a.strength;
                    s
                }
                None => AfflictionFx {
                    strength: a.strength,
                    fluctuation: 0.0,
                    grain: 0.0,
                    pending: if self.primed { burst } else { -1.0 },
                },
            };
            seen.insert(key, state);
        }
        self.afflictions = seen;
        self.primed = true;
    }

    /// The health HUD's post-process strengths (§8.1).
    fn post_strengths(
        &mut self,
        health: &HealthSnapshot,
        reg: &AfflictionPrefabs,
        dt: f32,
    ) -> Strengths {
        let mut blur = 0.0_f32;
        let mut distort = 0.0_f32;
        let mut speed = 0.0_f32;
        let mut radial = 0.0_f32;
        let mut aberration = 0.0_f32;
        let mut grain = 0.0_f32;
        let mut grain_color = OXYGEN_GRAIN;
        let mut o = 0.0_f32;
        if health.unconscious {
            blur = 1.0;
            speed = 1.0;
        } else if health.oxygen < 100.0 {
            o = (1.0 - (health.oxygen - 50.0) / 50.0).min(1.0);
            let v = if health.max_vitality > 0.0 {
                health.vitality / health.max_vitality
            } else {
                0.0
            };
            blur = lerp(0.5, 1.0, 1.0 - v) * o;
            distort = blur * o;
            speed = (blur + 1.0).powi(4);
            grain = lerp(0.5, 10.0, o);
        }
        for a in &health.afflictions {
            let (Some(prefab), Some(state)) = (
                reg.get(&a.identifier),
                self.afflictions.get(&(a.identifier.clone(), a.limb_health)),
            ) else {
                continue;
            };
            let s = affliction_screen(prefab, a.strength, state);
            distort = distort.max(s.distort);
            blur = blur.max(s.blur);
            radial = radial.max(s.radial);
            aberration = aberration.max(s.aberration);
            if s.grain > 0.0 {
                grain = grain.max(s.grain);
                grain_color = lerp4(grain_color, s.grain_color, (1.0 - o).powi(2));
            }
        }
        if blur > 0.0 {
            self.timer = (self.timer + dt * speed).rem_euclid(TAU);
            let sin = self.timer.sin();
            blur *= (sin + 1.5) * 0.25;
            distort *= (sin + 1.0) * 0.05;
        } else {
            blur = 0.0;
            distort = 0.0;
            self.timer = 0.0;
        }
        Strengths {
            blur,
            distort,
            radial,
            aberration,
            grain,
            grain_color,
        }
    }

    /// The last post-process strengths.
    pub fn strengths(&self) -> Strengths {
        self.strengths
    }

    /// Damage overlay timer (also the LOS red flash, `world-rendering.md`
    /// §5.4).
    pub fn overlay_timer(&self) -> f32 {
        self.overlay_timer
    }

    /// Alpha of the damage overlay (§8.3).
    pub fn damage_overlay_alpha(&self, health: &HealthSnapshot) -> f32 {
        let m = health.max_vitality;
        if m > 0.0 && health.vitality < 0.1 * m {
            (1.0 - health.vitality / m * 10.0).max(self.overlay_timer)
        } else {
            self.pulse_amount * self.pulse_timer * self.intensity
        }
    }

    /// Unpaused seconds since the effects started.
    pub fn time(&self) -> f32 {
        self.time
    }
}

/// An affliction overlay sprite (`<AfflictionOverlay>` or
/// `<AfflictionOverlayAnimated>`): texture, source rect and sheet layout.
#[derive(Debug, Clone, PartialEq)]
struct OverlaySprite {
    texture: Arc<Path>,
    source: Option<[f32; 4]>,
    columns: u32,
    rows: u32,
    frames: u32,
    anim_speed: f32,
}

fn attr<'a>(el: &'a Element, name: &str) -> Option<&'a str> {
    el.attr(name).map(str::trim).filter(|v| !v.is_empty())
}

fn rect_attr(el: &Element, name: &str) -> Option<[f32; 4]> {
    let parts: Vec<f32> = attr(el, name)?
        .split(',')
        .map(|p| p.trim().parse::<f32>())
        .collect::<Result<_, _>>()
        .ok()?;
    (parts.len() == 4).then(|| [parts[0], parts[1], parts[2], parts[3]])
}

/// Turns a content path into an install file.
pub type ContentResolve = dyn Fn(&str) -> Option<PathBuf> + Send;

/// Builds the per-frame [`ScreenEffects`] from the health state: textures
/// are resolved once through the case-insensitive resolver.
pub struct ScreenFxBuilder {
    resolve: Box<ContentResolve>,
    sprites: HashMap<String, Option<OverlaySprite>>,
    sizes: HashMap<Arc<Path>, Option<[f32; 2]>>,
    damage_overlay: Option<Arc<Path>>,
    distort_texture: Option<Arc<Path>>,
}

impl ScreenFxBuilder {
    /// `resolve` turns a content path into an install file;
    /// `damage_overlay` is the afflictions' `<DamageOverlay texture>`.
    pub fn new(resolve: Box<ContentResolve>, damage_overlay: Option<&str>) -> Self {
        let path = |raw: &str| resolve(raw).map(|p| Arc::from(p.as_path()));
        let damage_overlay = damage_overlay.and_then(path);
        // `world-rendering.md` §7: the distortion's normal map.
        let distort_texture = path("Content/Effects/distortnormals.png");
        Self {
            resolve,
            sprites: HashMap::default(),
            sizes: HashMap::default(),
            damage_overlay,
            distort_texture,
        }
    }

    fn sprite(&mut self, prefab: &AfflictionPrefab) -> Option<OverlaySprite> {
        if let Some(s) = self.sprites.get(&prefab.identifier) {
            return s.clone();
        }
        let sprite = prefab.overlay.as_ref().and_then(|el| {
            let texture = attr(el, "texture").and_then(|raw| (self.resolve)(raw));
            let Some(texture) = texture else {
                tracing::warn!("{}: overlay texture not found", prefab.identifier);
                return None;
            };
            let animated = el.is("afflictionoverlayanimated");
            let int = |name: &str| {
                attr(el, name)
                    .and_then(|v| v.parse::<i32>().ok())
                    .unwrap_or(1)
                    .max(1) as u32
            };
            let (columns, rows) = if animated {
                (int("columns"), int("rows"))
            } else {
                (1, 1)
            };
            let empty = if animated {
                attr(el, "emptyframes")
                    .and_then(|v| v.parse::<u32>().ok())
                    .unwrap_or(0)
            } else {
                0
            };
            Some(OverlaySprite {
                texture: Arc::from(texture.as_path()),
                source: rect_attr(el, "sourcerect"),
                columns,
                rows,
                frames: (columns * rows).saturating_sub(empty).max(1),
                anim_speed: attr(el, "animspeed")
                    .and_then(|v| v.parse::<f32>().ok())
                    .unwrap_or(1.0),
            })
        });
        self.sprites
            .insert(prefab.identifier.clone(), sprite.clone());
        sprite
    }

    fn size(&mut self, path: &Arc<Path>) -> Option<[f32; 2]> {
        *self.sizes.entry(Arc::clone(path)).or_insert_with(|| {
            image::image_dimensions(path.as_ref())
                .ok()
                .map(|(w, h)| [w as f32, h as f32])
        })
    }

    /// This frame's effects. `radial_setting` is the `radialdistortion`
    /// setting; `with_overlays` false skips the HUD overlays.
    pub fn build(
        &mut self,
        fx: &HealthFx,
        health: &HealthSnapshot,
        reg: &AfflictionPrefabs,
        radial_setting: bool,
    ) -> ScreenEffects {
        let s = fx.strengths();
        let mut overlays = Vec::new();
        // §8.2: every affliction with an overlay, white × its multiplier.
        for a in &health.afflictions {
            let Some(prefab) = reg.get(&a.identifier) else {
                continue;
            };
            if prefab.overlay.is_none() {
                continue;
            }
            let alpha = overlay_multiplier(prefab, a.strength);
            if alpha <= 0.0 {
                continue;
            }
            let Some(sprite) = self.sprite(prefab) else {
                continue;
            };
            let source = if sprite.columns * sprite.rows > 1 {
                let whole = sprite
                    .source
                    .or_else(|| self.size(&sprite.texture).map(|[w, h]| [0.0, 0.0, w, h]));
                whole.map(|r| sheet_frame(r, &sprite, fx.time()))
            } else {
                sprite.source
            };
            overlays.push(ScreenOverlay {
                texture: sprite.texture,
                source,
                alpha,
            });
        }
        // §8.3: the damage overlay.
        let alpha = fx.damage_overlay_alpha(health);
        if alpha > 0.0
            && let Some(texture) = &self.damage_overlay
        {
            overlays.push(ScreenOverlay {
                texture: Arc::clone(texture),
                source: None,
                alpha,
            });
        }
        ScreenEffects {
            blur: s.blur,
            distort: s.distort,
            distort_offset: [0.0; 2],
            distort_texture: self.distort_texture.clone(),
            chromatic_aberration: s.aberration,
            radial_distort: if radial_setting { s.radial } else { 0.0 },
            grain: s.grain,
            grain_color: s.grain_color,
            overlays,
        }
    }
}

/// The source rect of the current frame of a sprite sheet
/// (`particles.md` §2.4 sheet rules), at `animspeed` frames per second.
fn sheet_frame(r: [f32; 4], sprite: &OverlaySprite, time: f32) -> [f32; 4] {
    let cell_w = (r[2] as i32 / sprite.columns as i32) as f32;
    let cell_h = (r[3] as i32 / sprite.rows as i32) as f32;
    let frame = ((time * sprite.anim_speed).max(0.0) as u32) % sprite.frames;
    let (col, row) = (frame % sprite.columns, frame / sprite.columns);
    [
        (r[0] + col as f32 * cell_w).trunc(),
        (r[1] + row as f32 * cell_h).trunc(),
        cell_w,
        cell_h,
    ]
}

/// The LOS colour of the translucent mode (`world-rendering.md` §5.4):
/// the ambient colour blended toward red by `min(timer × 0.5, 0.5)`, then
/// given the ambient's HLS luminance.
pub fn los_color(ambient: [f32; 4], overlay_timer: f32) -> [f32; 4] {
    let r = (overlay_timer * 0.5).min(0.5);
    if r <= 0.0 {
        return ambient;
    }
    let mixed = lerp4(ambient, [1.0, 0.0, 0.0, 1.0], r);
    let (h, _, s) = to_hls(mixed);
    let (_, l, _) = to_hls(ambient);
    let [red, green, blue] = from_hls(h, l, s);
    [red, green, blue, mixed[3]]
}

fn to_hls(c: [f32; 4]) -> (f32, f32, f32) {
    let (r, g, b) = (c[0], c[1], c[2]);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d <= f32::EPSILON {
        return (0.0, l, 0.0);
    }
    let s = if l < 0.5 {
        d / (max + min)
    } else {
        d / (2.0 - max - min)
    };
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } * (PI / 3.0);
    (h, l, s)
}

fn from_hls(h: f32, l: f32, s: f32) -> [f32; 3] {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let hp = h / (PI / 3.0);
    let x = c * (1.0 - (hp.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = l - c / 2.0;
    [r + m, g + m, b + m]
}

/// The viewer's side: follows the controlled character, drains its
/// attacks after every tick and builds each frame's effects.
pub struct ViewerFx {
    fx: HealthFx,
    builder: ScreenFxBuilder,
    reg: Arc<AfflictionPrefabs>,
    /// The character the state belongs to.
    owner: Option<abyssal_sim::EntityId>,
    health: Option<HealthSnapshot>,
    /// Next affliction of the debug cycle (F6).
    debug_next: usize,
    /// The last tick brought an attack that counts (`character-hud.md`
    /// §6.4: the health bar's shadow delay and pulsation).
    attacked: bool,
}

/// Afflictions the debug key F6 applies in turn, with their strengths.
const DEBUG_AFFLICTIONS: [(&str, f32); 6] = [
    ("concussion", 8.0),
    ("drunk", 90.0),
    ("bloodloss", 60.0),
    ("radiationsickness", 60.0),
    ("nausea", 60.0),
    ("blind_hard", 15.0),
];

impl ViewerFx {
    /// `resolve` turns content paths into install files.
    pub fn new(reg: Arc<AfflictionPrefabs>, resolve: Box<ContentResolve>) -> Self {
        let builder = ScreenFxBuilder::new(resolve, reg.damage_overlay.as_deref());
        Self {
            fx: HealthFx::default(),
            builder,
            reg,
            owner: None,
            health: None,
            debug_next: 0,
            attacked: false,
        }
    }

    /// After a simulation tick: the controlled character's attacks and
    /// one health HUD update. A change of character starts afresh.
    pub fn tick(
        &mut self,
        sim: &mut abyssal_sim::Simulation,
        controlled: Option<abyssal_sim::EntityId>,
    ) {
        self.attacked = false;
        if self.owner != controlled {
            self.fx = HealthFx::default();
            self.owner = controlled;
        }
        let Some(id) = controlled else {
            self.health = None;
            return;
        };
        let attacks = sim.take_character_attacks(id);
        self.attacked = attacks
            .iter()
            .any(|a| a.damage.abs() >= 0.01 && a.attacker != Some(id));
        let health = abyssal_sim::sim::characters::snapshot(sim.world())
            .into_iter()
            .find(|c| c.id == id)
            .and_then(|c| c.health);
        let Some(health) = health else {
            self.health = None;
            return;
        };
        if health.alive {
            self.fx.attacked(&attacks, id, health.max_vitality);
            self.fx
                .tick(&health, &self.reg, abyssal_sim::sim::STEP as f32);
        }
        self.health = Some(health);
    }

    /// This frame's effects: none without a living controlled character.
    pub fn frame(&mut self, radial_setting: bool) -> ScreenEffects {
        match &self.health {
            Some(h) if h.alive => self.builder.build(&self.fx, h, &self.reg, radial_setting),
            _ => ScreenEffects::default(),
        }
    }

    /// The damage overlay timer (LOS red flash).
    pub fn overlay_timer(&self) -> f32 {
        self.fx.overlay_timer()
    }

    /// The last tick brought an attack of at least 0.01 damage from
    /// someone else (`character-hud.md` §6.4).
    pub fn attacked(&self) -> bool {
        self.attacked
    }

    /// Debug keys while controlling a character: F5 low oxygen, F6 the
    /// next debug affliction, F7 an attack of 15 blunt trauma, F8 heal
    /// (revive without injuries, full oxygen). True when `key` was one.
    pub fn debug_key(
        &mut self,
        sim: &mut abyssal_sim::Simulation,
        controlled: Option<abyssal_sim::EntityId>,
        key: &str,
    ) -> bool {
        let Some(id) = controlled else {
            return false;
        };
        match key {
            "F5" => {
                sim.set_character_oxygen(id, 20.0);
                tracing::info!("debug: oxygen of {} set to 20", id.0);
            }
            "F6" => {
                let (affliction, strength) = DEBUG_AFFLICTIONS[self.debug_next];
                self.debug_next = (self.debug_next + 1) % DEBUG_AFFLICTIONS.len();
                let ok = sim.apply_affliction(id, affliction, strength, None, true);
                tracing::info!("debug: {affliction} {strength} on {}: {ok}", id.0);
            }
            "F7" => {
                let Some(blunt) = self.reg.index("blunttrauma") else {
                    return true;
                };
                let hit = sim.damage_character(
                    id,
                    abyssal_sim::sim::characters::health::DamageTarget::Point(
                        abyssal_sim::sim::characters::snapshot(sim.world())
                            .iter()
                            .find(|c| c.id == id)
                            .map_or([0.0; 2], |c| c.collider.position),
                    ),
                    &[abyssal_sim::sim::characters::health::AttackAffliction::new(
                        blunt, 15.0,
                    )],
                    0.0,
                    1.0,
                    None,
                );
                tracing::info!("debug: attack on {}: {hit:?}", id.0);
            }
            "F8" => {
                sim.revive_character(id, true);
                sim.set_character_oxygen(id, 100.0);
                tracing::info!("debug: {} healed", id.0);
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests;
