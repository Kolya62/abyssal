// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! AI targets: the sight and sound ranges monsters perceive, their fade,
//! sectors, and every writer of the ranges (characters, hulls, sonar pings,
//! engines, lights, weapons).
//!
//! Rules: docs/specs/ai-core.md §4 (owners, item data, clamping and the
//! update flag, fade, indetectable, sector, writers), docs/specs/sonar.md
//! §2.1 and §4 step 4–5 (the ping's sound range and sector).
//!
//! Design: an [`AiTarget`] component on characters, hulls and items with an
//! `<aitarget>`; walls keep their sight in [`crate::sim::walls::WallState`]
//! (sound is always 0 for walls). The global target list is walked as
//! hulls, walls, items, then characters, each in creation order (the
//! original keeps one list in creation order; only exact ties between
//! candidates of different kinds can differ).

use abyssal_core::collections::HashMap;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::ai_target::AiTargetDef;
use abyssal_content::talents::stats::StatType;
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use crate::sim::characters::{Character, Ragdoll, ragdoll::velocity};
use crate::sim::machines::sonar::SonarState;
use crate::sim::power::PowerNet;
use crate::sim::signals::logic::{Logic, LogicParts};
use crate::sim::water::HullState;
use crate::sim::{GameId, ItemCondition, ItemRef, Physics, STEP, SubIndex};

/// The chat speak range (px), used for the sound of talking characters.
pub const SPEAK_RANGE: f32 = 2200.0;
const TALK_VOLUME: f32 = 0.5;
const VOICE_VOLUME: f32 = 1.5;
// Matches original behaviour: hull sight range by sub speed (§4.7.2).
const HULL_SIGHT: [f32; 2] = [1000.0, 5000.0];
const HULL_SOUND_DECAY: f32 = 1000.0;
const CHARACTER_RANGE_CAP: f32 = 20_000.0;
const CHARACTER_MAX: f32 = 100_000.0;

/// One AI target (§4.1).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct AiTarget {
    /// Current sight range (px).
    pub sight: f32,
    /// Current sound range (px).
    pub sound: f32,
    /// Sight clamp.
    pub min_sight: f32,
    /// Sight clamp.
    pub max_sight: f32,
    /// Sound clamp.
    pub min_sound: f32,
    /// Sound clamp.
    pub max_sound: f32,
    /// Seconds of a full fade.
    pub fade_out: f32,
    /// Both ranges constant.
    pub static_target: bool,
    /// Sight constant at its maximum.
    pub static_sight: bool,
    /// Sound constant at its maximum.
    pub static_sound: bool,
    /// The item needs target updates (§4.3).
    pub needs_update: bool,
    /// Indetectable flag (§4.5).
    pub indetectable: bool,
    /// Characters: how long the flag lasts without being set again (s).
    hidden_for: f32,
    /// Sector width (rad); `TAU` = full circle (§4.6).
    pub sector: f32,
    /// Sector direction.
    pub sector_dir: [f32; 2],
    /// Monsters ignore it.
    pub human_only: bool,
    /// Characters: `visibility` and `noise` of the species.
    pub visibility: f32,
    /// Characters: `noise`.
    pub noise: f32,
    /// Smoothed light brightness of an item's light (§4.7.3 light writer).
    pub brightness: f32,
}

// Matches original behaviour: time a character stays indetectable after the
// flag was set (s).
const HIDDEN_FOR: f32 = 0.1;

impl AiTarget {
    fn base() -> Self {
        Self {
            sight: 0.0,
            sound: 0.0,
            min_sight: 0.0,
            max_sight: CHARACTER_MAX,
            min_sound: 0.0,
            max_sound: CHARACTER_MAX,
            fade_out: 2.0,
            static_target: false,
            static_sight: false,
            static_sound: false,
            needs_update: true,
            indetectable: false,
            hidden_for: 0.0,
            sector: std::f32::consts::TAU,
            sector_dir: [1.0, 0.0],
            human_only: false,
            visibility: 100.0,
            noise: 100.0,
            brightness: 0.0,
        }
    }

    /// A character's target (§4.1).
    pub fn character(visibility: f32, noise: f32) -> Self {
        Self {
            visibility,
            noise,
            ..Self::base()
        }
    }

    /// A hull's target (§4.1).
    pub fn hull() -> Self {
        Self {
            sight: HULL_SIGHT[0],
            min_sight: HULL_SIGHT[0],
            max_sight: HULL_SIGHT[1],
            ..Self::base()
        }
    }

    /// An item's target from its `<aitarget>`, reset to the start values
    /// (§4.2): static → maxima, otherwise the minima unless that range is
    /// static.
    pub fn item(def: &AiTargetDef) -> Self {
        let mut t = Self {
            min_sight: def.min_sight,
            max_sight: def.max_sight,
            min_sound: def.min_sound,
            max_sound: def.max_sound,
            fade_out: def.fade_out,
            static_target: def.static_target,
            static_sight: def.static_sight,
            static_sound: def.static_sound,
            human_only: def.human_only,
            ..Self::base()
        };
        t.sight = if t.static_sight {
            t.max_sight
        } else {
            t.min_sight
        };
        t.sound = if t.static_sound {
            t.max_sound
        } else {
            t.min_sound
        };
        t
    }

    fn flag(&mut self, value: f32) {
        if value > 0.0 && !self.static_target && self.fade_out > 0.0 {
            self.needs_update = true;
        }
    }

    /// The sight setter (§4.3): NaN rejected, clamped to [min, max].
    pub fn set_sight(&mut self, v: f32) {
        if v.is_nan() {
            return;
        }
        self.sight = clamp(v, self.min_sight, self.max_sight);
        self.flag(self.sight);
    }

    /// The sound setter (§4.3).
    pub fn set_sound(&mut self, v: f32) {
        if v.is_nan() {
            return;
        }
        self.sound = clamp(v, self.min_sound, self.max_sound);
        self.flag(self.sound);
    }

    /// The fade (§4.4).
    pub fn fade(&mut self, dt: f32) {
        self.indetectable = false;
        if !self.static_target && self.fade_out > 0.0 {
            if !self.static_sight && self.sight > 0.0 {
                self.set_sight(self.sight - self.max_sight / self.fade_out * dt);
            }
            if !self.static_sound && self.sound > 0.0 {
                self.set_sound(self.sound - self.max_sound / self.fade_out * dt);
            }
            if self.sight <= 0.0 && self.sound <= 0.0 {
                self.needs_update = false;
            }
        } else {
            self.needs_update = false;
        }
    }

    /// Sets the flag (§4.5): an effect that hides a character sets it anew
    /// all the time, and it lasts a little longer than that.
    pub fn set_indetectable(&mut self, on: bool) {
        self.indetectable = on;
        self.hidden_for = if on { HIDDEN_FOR } else { 0.0 };
    }

    /// Indetectable (§4.5): the flag or both ranges ≤ 0.
    pub fn is_indetectable(&self) -> bool {
        self.indetectable || (self.sight <= 0.0 && self.sound <= 0.0)
    }

    /// The observer at `observer` is within the sector of a target at
    /// `pos` (§4.6).
    pub fn in_sector(&self, pos: [f32; 2], observer: [f32; 2]) -> bool {
        if self.sector >= std::f32::consts::TAU {
            return true;
        }
        let d = [observer[0] - pos[0], observer[1] - pos[1]];
        let a = d[1].atan2(d[0]);
        let b = self.sector_dir[1].atan2(self.sector_dir[0]);
        let mut diff = (a - b).abs() % std::f32::consts::TAU;
        if diff > std::f32::consts::PI {
            diff = std::f32::consts::TAU - diff;
        }
        diff <= self.sector / 2.0
    }
}

fn clamp(v: f32, min: f32, max: f32) -> f32 {
    if v < min {
        min
    } else if v > max {
        max
    } else {
        v
    }
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Item `<aitarget>` data and light ranges, by item prefab index.
#[derive(Resource, Debug, Default)]
pub struct AiTargetDefs {
    /// `<aitarget>` per prefab.
    pub items: Vec<Option<AiTargetDef>>,
    /// Light components (component index, range) per prefab.
    pub lights: Vec<Vec<(usize, f32)>>,
    /// Sonar `Range` per prefab (for the `Range` rule, `sonar.md` §2.1).
    pub sonar_range: Vec<Option<f32>>,
}

/// Builds the item target data and the targets of loaded hulls and items.
pub(crate) fn build(world: &mut World, prefabs: &MapPrefabs) {
    let defs = AiTargetDefs {
        items: prefabs.items.iter().map(|p| p.ai_target.clone()).collect(),
        lights: prefabs
            .items
            .iter()
            .map(|p| p.lights.iter().map(|l| (l.component, l.range)).collect())
            .collect(),
        sonar_range: prefabs
            .items
            .iter()
            .map(|p| {
                p.components
                    .iter()
                    .find(|c| c.name.eq_ignore_ascii_case("sonar"))
                    .map(|c| {
                        c.element
                            .attr("range")
                            .and_then(|v| v.trim().parse::<f32>().ok())
                            .unwrap_or(10_000.0)
                            .clamp(0.0, 100_000.0)
                    })
            })
            .collect(),
    };
    world.insert_resource(defs);
    let hulls = world.resource::<crate::sim::EntityOrder>().hulls.clone();
    for h in hulls {
        world.entity_mut(h).insert(AiTarget::hull());
    }
    let items = world.resource::<crate::sim::EntityOrder>().items.clone();
    for i in items {
        ensure_item(world, i);
    }
}

/// Gives an item its target if its prefab has one (runtime spawns too).
pub fn ensure_item(world: &mut World, e: Entity) {
    if world.get::<AiTarget>(e).is_some() {
        return;
    }
    let Some(prefab) = world.get::<ItemRef>(e).map(|r| r.prefab) else {
        return;
    };
    let Some(defs) = world.get_resource::<AiTargetDefs>() else {
        return;
    };
    let Some(def) = defs.items.get(prefab).and_then(Option::as_ref) else {
        return;
    };
    let mut t = AiTarget::item(def);
    // sonar.md §2.1: the sonar's `Range` becomes the max sound range when
    // the target came first and gave none.
    if def.before_sonar
        && t.max_sound <= 0.0
        && let Some(r) = defs.sonar_range.get(prefab).copied().flatten()
    {
        t.max_sound = r;
    }
    world.entity_mut(e).insert(t);
}

/// The loudest an item can be: a running scooter (`misc-items.md` §5.3).
pub(crate) fn full_noise(world: &mut World, e: Entity) {
    ensure_item(world, e);
    if let Some(mut t) = world.get_mut::<AiTarget>(e) {
        let max = t.max_sound;
        t.set_sound(max);
    }
}

/// Which item prefabs have an AI target: the others need no
/// [`item_fade`].
pub(crate) fn prefabs_with_target(world: &World) -> Vec<bool> {
    world
        .get_resource::<AiTargetDefs>()
        .map(|d| d.items.iter().map(Option::is_some).collect())
        .unwrap_or_default()
}

/// Step 3 of the item update (§4.4): the fade while the flag is set.
pub fn item_fade(world: &mut World, e: Entity) {
    ensure_item(world, e);
    if let Some(mut t) = world.get_mut::<AiTarget>(e)
        && t.needs_update
    {
        t.fade(STEP as f32);
    }
}

/// The AI targets a sonar raises (`sonar.md` §4.1): the item's own, or with
/// transducers every connected transducer's.
fn sonar_targets(world: &World, e: Entity) -> Vec<Entity> {
    match world.get::<SonarState>(e) {
        Some(s) if s.use_transducers => s.transducers.iter().map(|t| t.item).collect(),
        Some(_) => vec![e],
        None => Vec::new(),
    }
}

/// The sonar's AI target writes of one update (`sonar.md` §4 steps 4b and
/// 5): the sector on a ping start, then the heard range of every live ping.
/// `started` = (sector rad, direction) of a ping started this update.
pub fn sonar_tick(world: &mut World, e: Entity, started: Option<(f32, [f32; 2])>) {
    let Some(heard) = world.get::<SonarState>(e).map(|s| s.heard_range) else {
        return;
    };
    for t in sonar_targets(world, e) {
        ensure_item(world, t);
        let Some(mut target) = world.get_mut::<AiTarget>(t) else {
            continue;
        };
        if let Some((sector, dir)) = started {
            target.sector = sector;
            target.sector_dir = dir;
        }
        if let Some(h) = heard {
            let (min, max) = (target.min_sound, target.max_sound);
            let x = if max > min {
                (h - min) / (max - min)
            } else {
                0.0
            };
            let v = target.sound.max(lerp(min, max, x));
            target.set_sound(v);
        }
    }
}

/// Raises a hull's sound range to at least `value` (§4.7.3: engines,
/// reactors).
fn raise_hull_sound(world: &mut World, item: Entity, value: f32) {
    let Some(hull) = super::objectives::item_hull(world, item) else {
        return;
    };
    if let Some(mut t) = world.get_mut::<AiTarget>(hull) {
        let v = t.sound.max(value);
        t.set_sound(v);
    }
}

/// The engine's noise writer (`engine-steering.md` §4.2): `noise` =
/// |f × v^(2/3)| × lerp(1.5, 1, c).
pub fn engine_noise(world: &mut World, e: Entity, noise: f32) {
    ensure_item(world, e);
    let Some(mut t) = world.get_mut::<AiTarget>(e) else {
        return;
    };
    let v = lerp(t.min_sound, t.max_sound, noise / 100.0);
    t.set_sound(v);
    let own = t.sound;
    raise_hull_sound(world, e, own);
}

/// The reactor's writer (`reactor.md` §4 step 8): `ratio` = |current
/// consumption| ÷ max output.
pub fn reactor_noise(world: &mut World, e: Entity, ratio: f32) {
    ensure_item(world, e);
    let Some(mut t) = world.get_mut::<AiTarget>(e) else {
        return;
    };
    let v = lerp(t.min_sound, t.max_sound, ratio);
    t.set_sound(v);
    let own = t.sound;
    raise_hull_sound(world, e, own);
}

/// Weapon use, melee swing and projectile launch: both ranges to their
/// maxima (§4.7.3). `sight` false = sound only (turret launch).
pub fn raise_to_max(world: &mut World, e: Entity, sight: bool) {
    ensure_item(world, e);
    if let Some(mut t) = world.get_mut::<AiTarget>(e) {
        let s = t.max_sound;
        t.set_sound(s);
        if sight {
            let m = t.max_sight;
            t.set_sight(m);
        }
    }
}

/// The light writer of an item (§4.7.3), after its components updated.
///
/// For every light component that is on (powered part active, item not
/// broken): max sight := range × 5 when it is ≤ 0 (permanent), then sight
/// := max(sight, max sight × brightness). The brightness eases toward the
/// voltage (at most one) by a factor 0.1 per update; lights without power
/// consumption have brightness one (`world-rendering.md` §4.1).
pub fn light_tick(world: &mut World, e: Entity) {
    if world.get::<AiTarget>(e).is_none() {
        return;
    }
    let Some(parts) = world.get::<LogicParts>(e) else {
        return;
    };
    let mut devices = parts
        .0
        .iter()
        .filter_map(|s| match &s.kind {
            Logic::Light(l) => Some((s.component, l.device)),
            _ => None,
        })
        .peekable();
    if devices.peek().is_none() {
        return;
    }
    let broken = world
        .get::<ItemCondition>(e)
        .is_some_and(|c| c.value <= 0.0);
    let prefab = world.get::<ItemRef>(e).map(|r| r.prefab);
    let ranges = prefab
        .and_then(|p| world.resource::<AiTargetDefs>().lights.get(p))
        .map_or(&[][..], Vec::as_slice);
    let net = world.resource::<PowerNet>();
    let mut lit: Option<(f32, f32, bool)> = None;
    for (component, device) in devices {
        let Some(dev) = device.and_then(|d| net.devices().get(d)) else {
            continue;
        };
        if !dev.is_active() || broken {
            continue;
        }
        let target = if dev.power_consumption <= 0.0 {
            1.0
        } else {
            net.voltage(dev).min(1.0)
        };
        let range = ranges
            .iter()
            .find(|(c, _)| *c == component)
            .map_or(100.0, |(_, r)| *r);
        lit = Some((range, target, dev.power_consumption > 0.0));
        break;
    }
    let Some(mut t) = world.get_mut::<AiTarget>(e) else {
        return;
    };
    let Some((range, target, consumes)) = lit else {
        t.brightness = 0.0;
        return;
    };
    t.brightness = if consumes {
        lerp(t.brightness, target, 0.1)
    } else {
        1.0
    };
    if t.max_sight <= 0.0 {
        t.max_sight = range * 5.0;
    }
    let v = t.sight.max(t.max_sight * t.brightness);
    t.set_sight(v);
}

/// Hull sight from the sub's speed and the sound decay (§4.7.2, hull
/// update step 6).
pub(crate) fn update_hulls(world: &mut World) {
    let dt = STEP as f32;
    let hulls = world.resource::<crate::sim::EntityOrder>().hulls.clone();
    let speeds: Vec<f32> = {
        let p = &world.resource::<Physics>().0;
        (0..p.submarine_count())
            .map(|i| p.submarine_velocity(i).length())
            .collect()
    };
    for h in hulls {
        let sub = world.get::<HullState>(h).map(|s| s.sub);
        let Some(mut t) = world.get_mut::<AiTarget>(h) else {
            continue;
        };
        let speed = sub.and_then(|s| speeds.get(s).copied());
        let v = speed.map_or(HULL_SIGHT[0], |s| {
            lerp(HULL_SIGHT[0], HULL_SIGHT[1], s / 10.0)
        });
        t.set_sight(v);
        let s = t.sound - HULL_SOUND_DECAY * dt;
        t.set_sound(s);
    }
}

/// The smoothing of §4.7.1: current + (target − current) × (3t² − 2t³),
/// t = clamp(dt × 5, 0, 1).
pub fn smooth(current: f32, target: f32, dt: f32) -> f32 {
    let t = (dt * 5.0).clamp(0.0, 1.0);
    let s = t * t * (3.0 - 2.0 * t);
    current + (target - current) * s
}

/// Sight and sound targets of a character (§4.7.1) with mass `m` (kg), speed
/// `v` (m/s), visibility `vis` and noise `noise`.
pub fn character_ranges(m: f32, v: f32, vis: f32, noise: f32, alive: bool) -> (f32, Option<f32>) {
    let base = (m.sqrt() * vis).clamp(250.0, 1000.0);
    let sight = (base + (m / 20.0).sqrt() * v * 2.0 * vis).min(CHARACTER_RANGE_CAP);
    let sound = alive.then(|| ((m / 10.0).sqrt() * v * 2.0 * noise).min(CHARACTER_RANGE_CAP));
    (sight, sound)
}

/// Every character's ranges (§4.7.1), once per tick before the AI decisions.
pub(crate) fn update_characters(world: &mut World) {
    let dt = STEP as f32;
    let chars = world
        .resource::<crate::sim::EntityOrder>()
        .characters
        .clone();
    for e in chars {
        let Some((alive, enabled)) = world.get::<Character>(e).map(|c| (c.alive, c.enabled)) else {
            continue;
        };
        if !enabled {
            continue;
        }
        if world.get::<AiTarget>(e).is_none() {
            world
                .entity_mut(e)
                .insert(AiTarget::character(100.0, 100.0));
        }
        if let Some(mut t) = world.get_mut::<AiTarget>(e)
            && t.indetectable
        {
            t.hidden_for -= dt;
            t.indetectable = t.hidden_for >= 0.0;
        }
        let (mass, speed) = {
            let Some(rd) = world.get::<Ragdoll>(e) else {
                continue;
            };
            let solver = world.resource::<Physics>().0.solver();
            let v = rd
                .collider()
                .map_or(0.0, |c| velocity(solver, c.body).length());
            (rd.mass, v)
        };
        // Talking draws monsters (§4.7.1).
        let talk = world
            .get::<crate::sim::crew::chat::Speech>(e)
            .map_or(0.0, |s| {
                (s.text_chat_volume * TALK_VOLUME).max(s.voice_loudness * VOICE_VOLUME)
            });
        let heard = if talk > 0.0 {
            let id = world.get::<Character>(e).map(|c| c.id);
            let clear = id.map_or(1.0, |id| {
                1.0 - crate::sim::crew::impediment_of(world, id) / 100.0
            });
            talk * SPEAK_RANGE * clear
        } else {
            0.0
        };
        let [seen, noisy] = [
            StatType::SightRangeMultiplier,
            StatType::SoundRangeMultiplier,
        ]
        .map(|s| 1.0 + crate::sim::talents::health_stat(world, e, s));
        let Some(mut t) = world.get_mut::<AiTarget>(e) else {
            continue;
        };
        let (sight, sound) = character_ranges(mass, speed, t.visibility, t.noise, alive);
        let sight = sight * seen;
        let s = smooth(t.sight, sight, dt);
        if !s.is_nan() {
            t.set_sight(s);
        }
        match sound {
            None => t.set_sound(0.0),
            Some(target) => {
                let s = smooth(t.sound, target.max(heard) * noisy, dt);
                if !s.is_nan() {
                    t.set_sound(s);
                }
            }
        }
    }
}

/// Target state for the client debug draw (`aitargets`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AiTargetView {
    /// The entity's game id (`None` for breach gaps and the like).
    pub id: Option<crate::EntityId>,
    /// Sight range.
    pub sight: f32,
    /// Sound range.
    pub sound: f32,
}

/// Sight and sound of every target by game id (tests, debug draw).
pub fn views(world: &mut World) -> Vec<AiTargetView> {
    let mut q = world.query::<(Option<&GameId>, &AiTarget)>();
    q.iter(world)
        .map(|(g, t)| AiTargetView {
            id: g.map(|g| g.0),
            sight: t.sight,
            sound: t.sound,
        })
        .collect()
}

impl crate::sim::Simulation {
    /// The AI target of an entity (item, hull or character).
    pub fn ai_target(&self, id: crate::EntityId) -> Option<AiTarget> {
        let world = self.world();
        let e = super::items::entity_of(world, id)?;
        world.get::<AiTarget>(e).cloned()
    }
}

/// Map of sub index → sub velocity (m/s).
pub fn sub_speeds(world: &World) -> HashMap<usize, f32> {
    let p = &world.resource::<Physics>().0;
    (0..p.submarine_count())
        .map(|i| (i, p.submarine_velocity(i).length()))
        .collect()
}

/// The submarine of an item (for perception "in a sub").
pub fn item_sub(world: &World, e: Entity) -> Option<usize> {
    world.get::<SubIndex>(e).map(|s| s.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_and_update_flag() {
        let def = AiTargetDef {
            min_sight: 0.0,
            max_sight: 200.0,
            min_sound: 0.0,
            max_sound: 8000.0,
            fade_out: 5.0,
            static_target: false,
            static_sight: true,
            static_sound: false,
            sound_on_sonar_multiplier: 1.0,
            sonar_disruption: 0.0,
            sonar_label: String::new(),
            human_only: false,
            before_sonar: false,
        };
        let mut t = AiTarget::item(&def);
        assert_eq!((t.sight, t.sound), (200.0, 0.0), "static sight at max");
        t.set_sound(12_000.0);
        assert_eq!(t.sound, 8000.0);
        assert!(t.needs_update);
        // Fade: 8000 / 5 per second.
        t.fade(1.0);
        assert_eq!(t.sound, 6400.0);
        assert_eq!(t.sight, 200.0, "static sight never fades");
        for _ in 0..5 {
            t.fade(1.0);
        }
        assert_eq!(t.sound, 0.0);
        assert!(!t.needs_update || t.sight > 0.0);
    }

    #[test]
    fn engine_minimum_keeps_the_flag() {
        let def = AiTargetDef {
            min_sight: 1000.0,
            max_sight: 4000.0,
            min_sound: 0.0,
            max_sound: 5000.0,
            fade_out: 5.0,
            static_target: false,
            static_sight: false,
            static_sound: false,
            sound_on_sonar_multiplier: 1.0,
            sonar_disruption: 0.0,
            sonar_label: String::new(),
            human_only: false,
            before_sonar: false,
        };
        let mut t = AiTarget::item(&def);
        assert_eq!(t.sight, 1000.0, "starts at the minimum");
        for _ in 0..100 {
            t.fade(0.1);
        }
        assert_eq!(t.sight, 1000.0);
        assert!(t.needs_update, "a non-zero minimum keeps updating");
    }

    #[test]
    fn walking_human_sight_example() {
        // ai-core.md §10.1 style: a standing human of 10.76 kg, V 150.
        let (sight, sound) = character_ranges(10.76, 0.0, 150.0, 150.0, true);
        assert!((sight - 492.0).abs() < 1.0, "{sight}");
        assert_eq!(sound, Some(0.0));
        let s = smooth(0.0, 100.0, 1.0 / 60.0);
        assert!((s - 1.967_59).abs() < 1e-3, "{s}");
        assert_eq!(character_ranges(10.0, 1.0, 100.0, 100.0, false).1, None);
    }

    #[test]
    fn sector_rule() {
        let mut t = AiTarget::hull();
        assert!(t.in_sector([0.0; 2], [-100.0, 0.0]));
        t.sector = 30f32.to_radians();
        t.sector_dir = [1.0, 0.0];
        assert!(t.in_sector([0.0; 2], [100.0, 10.0]));
        assert!(!t.in_sector([0.0; 2], [-100.0, 0.0]));
    }
}
