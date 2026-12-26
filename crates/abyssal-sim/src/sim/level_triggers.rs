// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Level objects during the round: their triggers (vents, currents, spore
//! clouds, crystals, sonar flora) react to what touches them, push it,
//! damage it, infect ballast pumps and set each other off.
//!
//! Rules: `docs/specs/level-objects.md` §3 (data and bodies), §5 (runtime).
//! Placement is `abyssal_world::level::objects` (§4); the client reads
//! [`Simulation::level_objects`] for what is bound to a trigger (§6).
//!
//! As with item triggers (`misc_items::trigger`), contacts are read from
//! the last physics step at the start of the level stage instead of in
//! callbacks. Not modelled: object bodies (none in vanilla). What the
//! network layer needs (§7) is in [`net`].

pub mod net;

use std::sync::Arc;

use abyssal_content::level_objects::{LevelObjectPrefabs, TriggerDef};
use abyssal_content::prefabs::weapons::AttackDef;
use abyssal_content::status_effects::conditional::{self, Comparison, LogicOp};
use abyssal_content::status_effects::{
    ActionType, StatusEffectDef, TargetFlags, parse_status_effect,
};
use abyssal_core::random::{range_f32, value};
use abyssal_physics::{
    BodyDef, BodyHandle, BodyType, Filter, FixtureDef, FixtureHandle, NoListener, Vec2,
};
use abyssal_xml::{Element, values};
use bevy_ecs::prelude::{Mut, Resource, World};

use super::characters::ragdoll::{apply_capped_force, apply_impulse};
use super::characters::{Character, Ragdoll};
use super::effects::target::{character_items, contained_items, nearby, property_objects};
use super::effects::{EffectRef, StateKey, Target, WorldEnv, apply_effect_list, species_group};
use super::misc_items::trigger::{
    TriggeredBy, Triggerer, body_extent, by, compile_effects, gone, owner_of, touching_fixtures,
};
use super::weapons::attack::{Hit, attack_character, attack_item, capped_impulse, shape_extent};
use super::weapons::{CompiledAttack, LibraryContext, WeaponLibrary};
use super::{Physics, Simulation, SubIndex, Unsynced};
use crate::level_bodies::{LEVEL_OBJECT_TAG, TAG_MASK};
use crate::physics::{DISPLAY_TO_SIM, SIM_TO_DISPLAY, body_shapes, category};

const DT: f32 = super::clock::STEP as f32;

// Matches original behaviour: `level-objects.md` §5.
/// The default velocity cap of forces (m/s), and the limit from which a
/// trigger's own limit does not count.
const VELOCITY_CAP: f32 = 64.0;
const NO_LIMIT: f32 = 1000.0;
/// Below this |F|² a trigger has no force.
const MIN_FORCE_SQ: f32 = 0.01;
/// The manager's timer starts over here (s).
const TIMER_LIMIT: f32 = 1_000_000.0;
/// Fluctuations this small count as zero.
const NEARLY_ZERO: f32 = 1e-4;

/// How a trigger's force works (§5.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ForceMode {
    Force,
    Acceleration,
    Impulse,
    LimitVelocity,
}

/// The data of a trigger element (§3.1).
#[derive(Debug, Clone)]
struct TriggerParams {
    /// Radius, width and height (px, unscaled) when it has a body.
    body: Option<[f32; 3]>,
    sensor: bool,
    triggered_by: TriggeredBy,
    force: [f32; 2],
    mode: ForceMode,
    falloff: bool,
    /// m/s.
    velocity_limit: f32,
    fluctuation_interval: f32,
    fluctuation_strength: f32,
    global_decrease: f32,
    stay_delay: f32,
    random_interval: f32,
    random_probability: f32,
    once: bool,
    /// The server tells its fluctuation and its stay timer.
    synced: bool,
    camera_shake: f32,
    infect: String,
    infect_chance: f32,
    others_distance: f32,
    tags: Vec<String>,
    allowed_tags: Vec<String>,
    conditionals: Vec<Comparison>,
    comparison: LogicOp,
    effects: Vec<Arc<StatusEffectDef>>,
    attacks: Arc<Vec<CompiledAttack>>,
    parent: Option<usize>,
}

fn number(el: &Element, name: &str, default: f32) -> f32 {
    el.attr(name)
        .and_then(|v| values::parse_f32(v.trim()).ok())
        .filter(|v| v.is_finite())
        .unwrap_or(default)
}

fn flag(el: &Element, name: &str, default: bool) -> bool {
    match el.attr(name).map(str::trim) {
        Some(v) if v.eq_ignore_ascii_case("true") => true,
        Some(v) if v.eq_ignore_ascii_case("false") => false,
        _ => default,
    }
}

fn list(el: &Element, name: &str) -> Vec<String> {
    el.attr(name)
        .unwrap_or("")
        .split(',')
        .map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty())
        .collect()
}

impl TriggerParams {
    fn parse(def: &TriggerDef, library: Option<&WeaponLibrary>) -> Self {
        let el = &def.element;
        let mut errors = Vec::new();
        let has_body = ["radius", "width", "height"]
            .iter()
            .any(|n| el.attr(n).is_some());
        let force = match el.attr("force") {
            Some(v) if v.contains(',') => {
                let mut it = v
                    .split(',')
                    .map(|p| values::parse_f32(p.trim()).unwrap_or(0.0));
                [it.next().unwrap_or(0.0), it.next().unwrap_or(0.0)]
            }
            _ => [number(el, "force", 0.0), 0.0],
        };
        let mode = match el.attr("forcemode").map(str::trim) {
            None | Some("Force") => ForceMode::Force,
            Some("Acceleration") => ForceMode::Acceleration,
            Some("Impulse") => ForceMode::Impulse,
            Some("LimitVelocity") => ForceMode::LimitVelocity,
            Some(other) => {
                errors.push(format!("unknown force mode \"{other}\""));
                ForceMode::Force
            }
        };
        let once = flag(el, "triggeronce", false);
        let mut conditionals = Vec::new();
        let mut effects = Vec::new();
        let mut attacks = Vec::new();
        for c in &el.children {
            if c.is("conditional") {
                conditionals.extend(conditional::parse_conditional(c, &mut errors));
            } else if c.is("statuseffect") {
                if let Some(lib) = library {
                    effects.push(Arc::new(
                        parse_status_effect(c, &LibraryContext(lib), false).0,
                    ));
                }
            } else if c.is("attack") || c.is("damage") {
                let mut a = AttackDef::parse(c, &mut errors);
                if !once {
                    // Per-tick application totals the strength per second.
                    for x in &mut a.afflictions {
                        x.strength *= DT;
                    }
                }
                attacks.push(CompiledAttack {
                    def: a,
                    effects: Vec::new(),
                    key_base: 0,
                });
            }
        }
        for e in errors {
            tracing::warn!("level trigger: {e}");
        }
        let triggered_by = TriggeredBy::parse(el.attr("triggeredby").unwrap_or("Character"));
        let chained = triggered_by.flags & by::OTHER_TRIGGER != 0;
        Self {
            body: has_body.then(|| {
                [
                    number(el, "radius", 0.0),
                    number(el, "width", 0.0),
                    number(el, "height", 0.0),
                ]
            }),
            sensor: flag(el, "sensor", true),
            triggered_by,
            force,
            mode,
            falloff: flag(el, "forcefalloff", true),
            velocity_limit: number(el, "forcevelocitylimit", f32::MAX) * DISPLAY_TO_SIM,
            fluctuation_interval: number(el, "forcefluctuationinterval", 0.01),
            fluctuation_strength: number(el, "forcefluctuationstrength", 0.0).max(0.0),
            global_decrease: number(el, "globalforcedecreaseinterval", 0.0),
            stay_delay: number(el, "staytriggereddelay", 0.0),
            random_interval: number(el, "randomtriggerinterval", 0.0),
            random_probability: number(el, "randomtriggerprobability", 0.0),
            once,
            synced: flag(el, "networksyncing", false),
            camera_shake: number(el, "camerashake", 0.0),
            infect: el.attr("infectidentifier").unwrap_or("").trim().to_owned(),
            infect_chance: number(el, "infectionchance", 0.05),
            others_distance: number(el, "triggerothersdistance", 0.0),
            tags: list(el, "tags"),
            allowed_tags: if chained {
                list(el, "allowedothertriggertags")
            } else {
                Vec::new()
            },
            conditionals,
            comparison: LogicOp::parse(el.attr("comparison").unwrap_or(""), LogicOp::And),
            effects,
            attacks: Arc::new(attacks),
            parent: def.parent,
        }
    }

    /// The collider radius (px, §3.3) at a scale.
    fn radius(&self, scale: f32) -> f32 {
        self.body
            .map_or(0.0, |[r, w, h]| r.max(w / 2.0).max(h / 2.0) * scale)
    }

    /// The force vector of a body turned by `angle` (§3.2).
    fn turned_force(&self, angle: f32) -> [f32; 2] {
        let (s, c) = (-f64::from(angle)).sin_cos();
        let (s, c) = (s as f32, c as f32);
        let [x, y] = self.force;
        [c * x + s * y, -s * x + c * y]
    }
}

/// A trigger of a placed object.
#[derive(Debug, Clone)]
struct Trigger {
    params: Arc<TriggerParams>,
    /// World position (px).
    at: [f32; 2],
    force: [f32; 2],
    radius: f32,
    body: Option<BodyHandle>,
    triggerers: Vec<Triggerer>,
    /// Where each triggerer was when it came in (world px).
    entered: Vec<(Triggerer, [f32; 2])>,
    touching: Vec<FixtureHandle>,
    stay: f32,
    fluctuation: f32,
    fluctuation_timer: f32,
    random_timer: f32,
    fired: bool,
}

/// What the timers of a trigger draw.
trait Draws {
    fn range(&mut self, a: f32, b: f32) -> f32;
    fn value(&mut self) -> f32;
}

impl<R: abyssal_core::random::GameRng> Draws for R {
    fn range(&mut self, a: f32, b: f32) -> f32 {
        range_f32(self, a, b)
    }
    fn value(&mut self) -> f32 {
        value(self)
    }
}

impl Trigger {
    /// Triggered, its parents aside (§5.3).
    fn on(&self) -> bool {
        !self.triggerers.is_empty() || self.stay > 0.0
    }

    /// [`Self::timers`] has something to do.
    fn has_timers(&self) -> bool {
        let p = &self.params;
        p.global_decrease > 0.0 || p.fluctuation_strength > 0.0 || p.random_probability > 0.0
    }

    /// §5.3 step 2: fluctuation and random triggering. Returns whether something has come of it
    /// that nobody else can work out.
    fn timers(&mut self, manager: f32, dt: f32, rng: &mut impl Draws) -> bool {
        let mut news = false;
        let p = &self.params;
        let i = p.global_decrease;
        if i > 0.0 && manager % (i * 2.0) < i {
            news = self.fluctuation > 0.0;
            self.fluctuation = 0.0;
        } else if p.fluctuation_strength > 0.0
            && (p.mode != ForceMode::LimitVelocity || !self.triggerers.is_empty())
        {
            self.fluctuation_timer += dt;
            if self.fluctuation_timer > p.fluctuation_interval {
                news = true;
                self.fluctuation = rng.range(1.0 - p.fluctuation_strength, 1.0);
                self.fluctuation_timer = 0.0;
            }
        }
        if p.random_probability > 0.0 {
            self.random_timer += dt;
            if self.random_timer > p.random_interval {
                if rng.value() < p.random_probability {
                    news = true;
                    self.stay = p.stay_delay;
                }
                self.random_timer = 0.0;
            }
        }
        news
    }

    /// §5.4 step 1: the distance factor for a body at `p` (px) with an
    /// extent (m); `None` = no force.
    fn distance_factor(&self, p: [f32; 2], extent: f32) -> Option<f32> {
        if !self.params.falloff {
            return Some(1.0);
        }
        let d = (p[0] - self.at[0]).hypot(p[1] - self.at[1]) * DISPLAY_TO_SIM;
        let f = 1.0 - SIM_TO_DISPLAY * (d - extent / 2.0) / self.radius;
        (f >= 0.0).then_some(f)
    }

    /// §5.6: the water flow at a point.
    fn water_flow(&self, p: [f32; 2]) -> [f32; 2] {
        let v = self.full_flow();
        let d = (p[0] - self.at[0]).hypot(p[1] - self.at[1]);
        if v[0] * v[0] + v[1] * v[1] < 0.1 || d > self.radius {
            return [0.0; 2];
        }
        v.map(|x| x * (1.0 - d / self.radius))
    }

    /// The water flow before it weakens with the distance.
    fn full_flow(&self) -> [f32; 2] {
        let k = match self.params.mode {
            ForceMode::LimitVelocity => return [0.0; 2],
            ForceMode::Force => 1.0,
            ForceMode::Acceleration => 1000.0,
            ForceMode::Impulse => 1.0 / DT,
        };
        let mut v = self.force.map(|f| f * k);
        let len = v[0].hypot(v[1]);
        if len <= 0.0 {
            return [0.0; 2];
        }
        let limit = self.params.velocity_limit * SIM_TO_DISPLAY;
        if len > limit {
            v = v.map(|x| x / len * limit);
        }
        v.map(|x| x * self.fluctuation)
    }
}

/// A placed object with triggers or health.
#[derive(Debug, Clone)]
struct Object {
    prefab: usize,
    position: [f32; 2],
    health: f32,
    triggers: Vec<Trigger>,
    /// The override slot in use (§5.1 step 2.3).
    active: Option<usize>,
    /// How often damage or chance has changed it (§7): the rest everybody works out alike.
    changes: u32,
}

impl Object {
    /// §5.3 "Triggered".
    fn triggered(&self, t: usize) -> bool {
        let mut k = Some(t);
        while let Some(i) = k {
            let Some(x) = self.triggers.get(i).filter(|x| x.on()) else {
                return false;
            };
            // Parents come earlier in the list.
            k = x.params.parent.filter(|&p| p < i);
        }
        true
    }
}

/// The level's objects (a resource while the level has any).
#[derive(Resource)]
pub(crate) struct LevelObjects {
    prefabs: Arc<LevelObjectPrefabs>,
    objects: Vec<Object>,
    /// Which of them have triggers or are gone when broken.
    changing: Vec<u32>,
    /// Seconds for the global force decrease.
    timer: f32,
    /// Shake of the controlled character's surroundings this tick.
    shake: f32,
}

/// A placed level object for the simulation.
#[derive(Debug, Clone, PartialEq)]
pub struct LevelObjectRecord {
    /// Index of its prefab.
    pub prefab: usize,
    /// World position (px).
    pub position: [f32; 2],
    /// Scale.
    pub scale: f32,
    /// Rotation θ (radians).
    pub rotation: f32,
    /// World positions of its triggers.
    pub triggers: Vec<[f32; 2]>,
}

/// What a sonar notices of a level object (`sonar-level-content.md` §2.3).
#[derive(Debug, Clone, PartialEq)]
pub struct SonarObject {
    /// World position (px).
    pub position: [f32; 2],
    /// Sonar disruption of its properties now.
    pub disruption: f32,
    /// How far it reaches beyond its position on the sonar (px).
    pub radius: f32,
    /// Its triggers that move water or spread ballast flora.
    pub currents: Vec<SonarCurrent>,
}

/// A trigger of a [`SonarObject`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SonarCurrent {
    /// World position (px).
    pub position: [f32; 2],
    /// Collider radius (px).
    pub radius: f32,
    /// Its water flow at the centre (px/s).
    pub flow: [f32; 2],
    /// The flow weakens towards the rim.
    pub falloff: bool,
    /// It spreads ballast flora.
    pub spores: bool,
}

/// Something in a trigger that moved since it came in (§6.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Push {
    /// The trigger's world position (px).
    pub at: [f32; 2],
    /// How far it moved since (px).
    pub moved: [f32; 2],
}

/// How a level object fares; the list index is the placement index.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LevelObjectView {
    /// Per trigger: triggered.
    pub triggered: Vec<bool>,
    /// Per trigger: its current fluctuation (water flow, §5.6).
    pub fluctuation: Vec<f32>,
    /// The override slot whose properties and sprites count.
    pub active: Option<usize>,
    /// Hidden for good (`hidewhenbroken`).
    pub hidden: bool,
    /// What moves through its triggers.
    pub pushes: Vec<Push>,
}

fn trigger_mut(world: &mut World, o: usize, t: usize) -> Option<Mut<'_, Trigger>> {
    world
        .get_resource_mut::<LevelObjects>()?
        .filter_map_unchanged(|l| l.objects.get_mut(o)?.triggers.get_mut(t))
}

fn trigger(world: &World, o: usize, t: usize) -> Option<&Trigger> {
    world
        .get_resource::<LevelObjects>()?
        .objects
        .get(o)?
        .triggers
        .get(t)
}

fn target_of(who: Triggerer) -> Option<Target> {
    match who {
        Triggerer::Character(c) => Some(Target::Character(c)),
        Triggerer::Item(i) => Some(Target::Item(i)),
        Triggerer::Submarine(_) => None,
    }
}

/// The acceptance test (§5.2): what may set the trigger off.
fn accepts(world: &World, p: &TriggerParams, who: Triggerer) -> bool {
    let flags = p.triggered_by.flags;
    let ok = match who {
        Triggerer::Character(c) => {
            let Some(ch) = world.get::<Character>(c) else {
                return false;
            };
            let human = ch.species.eq_ignore_ascii_case("human");
            let kind = if human { by::HUMAN } else { by::CREATURE };
            let species = p.triggered_by.species.as_ref().is_none_or(|s| {
                ch.species.eq_ignore_ascii_case(s)
                    || species_group(world, &ch.species).eq_ignore_ascii_case(s)
            });
            ch.hull.is_none() && species && flags & kind != 0
        }
        Triggerer::Item(i) => world.get::<SubIndex>(i).is_none() && flags & by::ITEM != 0,
        Triggerer::Submarine(_) => flags & by::SUBMARINE != 0,
    };
    ok && (p.conditionals.is_empty()
        || conditional::check_conditionals(
            &WorldEnv { world },
            target_of(who),
            &p.conditionals,
            p.comparison,
        ))
}

/// Contacts of the last physics step (§5.2).
fn collect(world: &mut World, o: usize, t: usize) {
    let Some(tr) = trigger(world, o, t) else {
        return;
    };
    let Some(touching) = tr.body.and_then(|b| touching_fixtures(world, b)) else {
        return;
    };
    if touching.is_empty() && tr.touching.is_empty() && tr.triggerers.is_empty() {
        return;
    }
    let (params, old, known) = (
        Arc::clone(&tr.params),
        tr.touching.clone(),
        tr.triggerers.clone(),
    );
    let mut touched: Vec<Triggerer> = Vec::new();
    let mut new: Vec<Triggerer> = Vec::new();
    for &f in &touching {
        let Some(who) = owner_of(world, f) else {
            continue;
        };
        if !touched.contains(&who) {
            touched.push(who);
        }
        if !old.contains(&f)
            && !known.contains(&who)
            && !new.contains(&who)
            && accepts(world, &params, who)
        {
            new.push(who);
        }
    }
    let left: Vec<Triggerer> = known
        .into_iter()
        .filter(|w| touched.contains(w) && !gone(world, *w))
        .collect();
    if let Some(mut tr) = trigger_mut(world, o, t) {
        tr.touching = touching;
        tr.entered.retain(|(w, _)| left.contains(w));
        tr.triggerers = left;
    }
    for who in new {
        enter(world, o, t, who);
    }
}

/// Adds a triggerer; the first one sets off other triggers (§5.2, §5.5).
fn enter(world: &mut World, o: usize, t: usize, who: Triggerer) {
    let was_on = world
        .get_resource::<LevelObjects>()
        .and_then(|l| l.objects.get(o))
        .is_some_and(|x| x.triggered(t));
    if !was_on {
        set_off_others(world, o, t, who);
    }
    let at = place_of(world, who);
    if let Some(mut tr) = trigger_mut(world, o, t)
        && !tr.triggerers.contains(&who)
    {
        tr.triggerers.push(who);
        tr.entered.extend(at.map(|at| (who, at)));
    }
}

/// The world position of a triggerer.
fn place_of(world: &World, who: Triggerer) -> Option<[f32; 2]> {
    use crate::sim::effects::target::{character_world_position, item_world_position};
    match who {
        Triggerer::Character(c) => character_world_position(world, c),
        Triggerer::Item(i) => Some(item_world_position(world, i)),
        Triggerer::Submarine(s) => world
            .get_resource::<Physics>()?
            .0
            .submarine_world_position(s),
    }
}

/// §5.5: trigger `t` of object `o` started.
fn set_off_others(world: &mut World, o: usize, t: usize, who: Triggerer) {
    let Some(a) = trigger(world, o, t) else {
        return;
    };
    let reach = a.params.others_distance;
    if reach <= 0.0 {
        return;
    }
    let (at, tags) = (a.at, a.params.tags.clone());
    let others = world.resource::<LevelObjects>();
    let mut found = Vec::new();
    for (i, x) in others.objects.iter().enumerate() {
        if i == o {
            continue;
        }
        for (k, b) in x.triggers.iter().enumerate() {
            let p = &b.params;
            let d = [b.at[0] - at[0], b.at[1] - at[1]];
            if p.triggered_by.flags & by::OTHER_TRIGGER != 0
                && p.stay_delay > 0.0
                && (p.allowed_tags.is_empty() || p.allowed_tags.iter().any(|t| tags.contains(t)))
                && d[0] * d[0] + d[1] * d[1] <= reach * reach
            {
                found.push((i, k));
            }
        }
    }
    for (i, k) in found {
        // Looked up again: an earlier one may have set it off already.
        let was_on = world.resource::<LevelObjects>().objects[i].triggered(k);
        let Some(mut b) = trigger_mut(world, i, k) else {
            continue;
        };
        b.stay = b.params.stay_delay;
        let (params, known) = (Arc::clone(&b.params), b.triggerers.contains(&who));
        if !was_on && !known && accepts(world, &params, who) {
            set_off_others(world, i, k, who);
            let at = place_of(world, who);
            if let Some(mut b) = trigger_mut(world, i, k) {
                b.triggerers.push(who);
                b.entered.extend(at.map(|at| (who, at)));
            }
        }
    }
}

fn enable_body(world: &mut World, body: BodyHandle, on: bool) {
    if let Some(mut physics) = world.get_resource_mut::<Physics>()
        && let Err(e) = physics
            .0
            .solver_mut()
            .set_enabled(body, on, &mut NoListener)
    {
        tracing::warn!("level trigger body: {e}");
    }
}

/// One tick of the level objects (`TickSet::Level`, §5.1).
pub(crate) fn update(world: &mut World) {
    let Some(mut objects) = world.get_resource_mut::<LevelObjects>() else {
        return;
    };
    objects.shake = 0.0;
    objects.timer += DT;
    if objects.timer > TIMER_LIMIT {
        objects.timer = 0.0;
    }
    let timer = objects.timer;
    let prefabs = Arc::clone(&objects.prefabs);
    let counts: Vec<usize> = objects.objects.iter().map(|o| o.triggers.len()).collect();
    for (o, &n) in counts.iter().enumerate() {
        for t in 0..n {
            collect(world, o, t);
        }
    }
    for (o, &n) in counts.iter().enumerate() {
        if n == 0 {
            continue;
        }
        let object = &world.resource::<LevelObjects>().objects[o];
        let prefab = &prefabs.prefabs[object.prefab];
        if prefab.hide_when_broken && object.health <= 0.0 {
            continue;
        }
        for t in 0..n {
            update_trigger(world, o, t, timer);
        }
        let mut objects = world.resource_mut::<LevelObjects>();
        let object = &mut objects.objects[o];
        object.active = (0..n)
            .rev()
            .find(|&t| prefab.overrides.get(t).is_some_and(Option::is_some) && object.triggered(t));
    }
}

/// §5.3.
fn update_trigger(world: &mut World, o: usize, t: usize, timer: f32) {
    {
        let object = &world.resource::<LevelObjects>().objects[o];
        let parent = object.triggers[t].params.parent;
        if parent.is_some_and(|p| p < t && !object.triggered(p)) {
            return;
        }
    }
    // 2. The timers draw from the unsynced stream.
    if !world.contains_resource::<Unsynced>() || trigger(world, o, t).is_none() {
        return;
    }
    let client = super::net::is_client(world);
    // A client hears from the server what comes of the timers.
    let own = |t: &Trigger| t.has_timers() && !(client && t.params.synced);
    if trigger(world, o, t).is_some_and(own) {
        world.resource_scope(|world, mut rng: Mut<Unsynced>| {
            let mut objects = world.resource_mut::<LevelObjects>();
            let object = &mut objects.objects[o];
            let news = object.triggers[t].timers(timer, DT, &mut rng.0);
            if news && object.triggers[t].params.synced {
                object.changes = object.changes.wrapping_add(1);
            }
        });
    }
    let Some(mut tr) = trigger_mut(world, o, t) else {
        return;
    };
    // 4.
    if tr.params.stay_delay > 0.0 {
        tr.stay = if tr.triggerers.is_empty() {
            tr.stay - DT
        } else {
            tr.params.stay_delay
        };
    }
    let (params, body, fired) = (Arc::clone(&tr.params), tr.body, tr.fired);
    let idle = tr.fluctuation <= 0.0 && params.effects.is_empty() && params.attacks.is_empty();
    // 5.
    if params.once && fired {
        return;
    }
    // 6.
    if let Some(b) = body {
        enable_body(world, b, !idle);
        if idle {
            return;
        }
    }
    // 7.
    let who = trigger(world, o, t).map_or_else(Vec::new, |t| t.triggerers.clone());
    if who.is_empty() {
        return;
    }
    for &w in &who {
        if !gone(world, w) {
            apply(world, o, t, &params, w);
        }
    }
    // 8.
    if params.once {
        if let Some(b) = body {
            enable_body(world, b, false);
        }
        if let Some(mut tr) = trigger_mut(world, o, t) {
            tr.fired = true;
        }
    }
}

/// The key of a trigger's effect states.
fn effect_key(o: usize, t: usize, i: usize) -> StateKey {
    StateKey::External((0x4C4F << 48) | ((o as u64) << 24) | ((t as u64) << 12) | i as u64)
}

/// §5.3 step 7 for one triggerer.
fn apply(world: &mut World, o: usize, t: usize, params: &TriggerParams, who: Triggerer) {
    let Some((at, force)) = trigger(world, o, t).map(|t| (t.at, t.force)) else {
        return;
    };
    effects_on(world, o, t, params, at, who);
    for a in params.attacks.iter() {
        let hit = Hit {
            attack: a,
            multiplier: 1.0,
            attacker: None,
            source: None,
            penetration: 0.0,
            dt: DT,
        };
        match who {
            Triggerer::Character(c) => {
                attack_character(world, &hit, c, at);
            }
            Triggerer::Item(i) => {
                attack_item(world, &hit, i, at);
            }
            Triggerer::Submarine(_) => {
                let damage = a.def.structure_damage * DT;
                if damage > 0.0 {
                    let r = super::walls::RangedDamage {
                        emit_particles: a.def.emit_structure_damage_particles,
                        ..super::walls::RangedDamage::new(at, a.def.damage_range, damage)
                    };
                    super::walls::ranged_damage(world, &r);
                }
            }
        }
    }
    if let Triggerer::Submarine(s) = who
        && !params.infect.is_empty()
    {
        super::ballast_flora::attempt_infection(world, s, &params.infect, params.infect_chance);
    }
    if force[0] * force[0] + force[1] * force[1] > MIN_FORCE_SQ {
        forces_on(world, o, t, who);
    }
    if params.camera_shake > 0.0
        && let Some(c) = super::events::world::controlled(world)
    {
        let near = match who {
            Triggerer::Character(x) => x == c,
            Triggerer::Submarine(s) => world.get::<Ragdoll>(c).and_then(|r| r.sub) == Some(s),
            Triggerer::Item(_) => false,
        };
        if near {
            let mut l = world.resource_mut::<LevelObjects>();
            l.shake = l.shake.max(params.camera_shake);
        }
    }
}

/// The status effects on one triggerer.
fn effects_on(
    world: &mut World,
    o: usize,
    t: usize,
    params: &TriggerParams,
    at: [f32; 2],
    who: Triggerer,
) {
    for (i, def) in params.effects.iter().enumerate() {
        if def.action == ActionType::OnBroken {
            return;
        }
        let eff = EffectRef {
            def: Arc::clone(def),
            key: effect_key(o, t, i),
        };
        let has = |f| def.targets.any(f);
        let position = has(TargetFlags::THIS).then_some(at);
        let mut targets = Vec::new();
        let entity = match who {
            Triggerer::Character(c) => {
                targets.push(Target::Character(c));
                Some(c)
            }
            Triggerer::Item(i) => {
                property_objects(world, i, &mut targets);
                Some(i)
            }
            Triggerer::Submarine(_) => None,
        };
        apply_effect_list(world, &eff, def.action, DT, entity, targets, position);
        if let Triggerer::Character(c) = who
            && has(TargetFlags::CONTAINED)
        {
            for item in character_items(world, c) {
                let mut inside = Vec::new();
                contained_items(world, item, false, &mut inside);
                for inner in inside {
                    let mut out = Vec::new();
                    property_objects(world, inner, &mut out);
                    apply_effect_list(world, &eff, def.action, DT, entity, out, position);
                }
            }
        }
        if has(TargetFlags::NEARBY_ITEMS) || has(TargetFlags::NEARBY_CHARACTERS) {
            let mut near = Vec::new();
            nearby(world, def, at, &mut near);
            apply_effect_list(world, &eff, def.action, DT, entity, near, None);
        }
    }
}

/// §5.4: the force on a character's or a submarine's bodies.
fn forces_on(world: &mut World, o: usize, t: usize, who: Triggerer) {
    let mut bodies: Vec<(BodyHandle, f32)> = Vec::new();
    match who {
        Triggerer::Character(c) => {
            let Some(rd) = world.get::<Ragdoll>(c) else {
                return;
            };
            if let Some(col) = rd.collider() {
                bodies.push((col.body, shape_extent(col.width, col.height, col.radius)));
            }
            for l in rd.limbs.iter().filter(|l| !l.severed) {
                bodies.push((l.body, shape_extent(l.width, l.height, l.radius)));
            }
        }
        Triggerer::Submarine(s) => {
            if let Some(b) = world
                .get_resource::<Physics>()
                .and_then(|p| p.0.submarine_body(s))
            {
                bodies.push((b, body_extent(world, b)));
            }
        }
        Triggerer::Item(_) => return,
    }
    let Some(tr) = trigger(world, o, t).cloned() else {
        return;
    };
    if tr.fluctuation.abs() < NEARLY_ZERO {
        return;
    }
    let Some(mut physics) = world.get_resource_mut::<Physics>() else {
        return;
    };
    let solver = physics.0.solver_mut();
    let limit = tr.params.velocity_limit;
    let cap = if limit < NO_LIMIT {
        limit
    } else {
        VELOCITY_CAP
    };
    for (b, extent) in bodies {
        let Some(body) = solver.body(b) else {
            continue;
        };
        if body.body_type() != BodyType::Dynamic || !body.is_enabled() {
            continue;
        }
        let (p, v, mass) = (body.position(), body.linear_velocity(), body.mass());
        let Some(f) = tr.distance_factor([p.x * SIM_TO_DISPLAY, p.y * SIM_TO_DISPLAY], extent)
        else {
            continue;
        };
        let k = tr.fluctuation * f;
        let force = Vec2::new(tr.force[0] * k, tr.force[1] * k);
        match tr.params.mode {
            ForceMode::Force => apply_capped_force(solver, b, force, cap),
            ForceMode::Acceleration => {
                apply_capped_force(solver, b, Vec2::new(force.x * mass, force.y * mass), cap);
            }
            ForceMode::Impulse => {
                if limit >= NO_LIMIT {
                    apply_impulse(solver, b, force, p);
                } else {
                    capped_impulse(solver, b, force, p, limit);
                }
            }
            ForceMode::LimitVelocity => {
                let most = limit * k;
                let speed = (v.x * v.x + v.y * v.y).sqrt();
                if speed > 0.0 && speed * speed > most * most {
                    let brake = tr.force[0].hypot(tr.force[1]) * mass * k / speed;
                    let force = Vec2::new(-v.x * brake, -v.y * brake);
                    apply_capped_force(solver, b, force, VELOCITY_CAP);
                }
            }
        }
    }
}

/// §5.7: damage from an explosion or an attack; the object breaks at 0. A client waits for the
/// server.
fn damage(world: &mut World, o: usize, amount: f32) {
    if super::net::must_wait(world) {
        return;
    }
    let Some(mut objects) = world.get_resource_mut::<LevelObjects>() else {
        return;
    };
    let Some(object) = objects.objects.get_mut(o) else {
        return;
    };
    if object.health <= 0.0 {
        return;
    }
    object.health -= amount;
    if amount.abs() > NEARLY_ZERO {
        object.changes = object.changes.wrapping_add(1);
    }
    if object.health > 0.0 {
        return;
    }
    let (position, n) = (object.position, object.triggers.len());
    for t in 0..n {
        let Some(tr) = trigger(world, o, t) else {
            continue;
        };
        let (body, params) = (tr.body, Arc::clone(&tr.params));
        if let Some(b) = body {
            enable_body(world, b, false);
        }
        for (i, def) in params.effects.iter().enumerate() {
            if def.action != ActionType::OnBroken {
                continue;
            }
            let eff = EffectRef {
                def: Arc::clone(def),
                key: effect_key(o, t, i),
            };
            apply_effect_list(
                world,
                &eff,
                ActionType::OnBroken,
                DT,
                None,
                Vec::new(),
                Some(position),
            );
        }
    }
}

/// An explosion damages the objects in its range that take level wall
/// damage (`attacks-and-explosions.md` §9.5).
pub(crate) fn explode(world: &mut World, at: [f32; 2], range: f32, amount: f32) {
    let Some(objects) = world.get_resource::<LevelObjects>() else {
        return;
    };
    if amount <= 0.0 || range <= 0.0 {
        return;
    }
    let hits: Vec<(usize, f32)> = objects
        .objects
        .iter()
        .enumerate()
        .filter(|(_, o)| o.health > 0.0 && objects.prefabs.prefabs[o.prefab].take_level_wall_damage)
        .filter_map(|(i, o)| {
            let d = (o.position[0] - at[0]).hypot(o.position[1] - at[1]);
            (d <= range).then_some((i, amount * (1.0 - d / range)))
        })
        .collect();
    for (i, d) in hits {
        damage(world, i, d);
    }
}

/// The level object a body belongs to, by the body's user data.
pub(crate) fn object_of(user_data: u64) -> Option<usize> {
    (user_data & TAG_MASK == LEVEL_OBJECT_TAG).then_some((user_data & !TAG_MASK) as usize)
}

/// Weapons and tools can break this level object.
pub(crate) fn breakable(world: &World, o: usize) -> bool {
    world.get_resource::<LevelObjects>().is_some_and(|l| {
        l.objects
            .get(o)
            .is_some_and(|x| x.health > 0.0 && l.prefabs.prefabs[x.prefab].take_level_wall_damage)
    })
}

/// A tool wears a level object down by `amount`; false when it cannot
/// (`repair-tool.md` §7.2).
pub(crate) fn hit(world: &mut World, o: usize, amount: f32) -> bool {
    let takes = breakable(world, o);
    if takes {
        damage(world, o, amount);
    }
    takes
}

/// A shot or a blow that reaches a level object breaks it at once
/// (`attacks-and-explosions.md` §6.4); returns the damage.
pub(crate) fn strike(world: &mut World, o: usize, level_damage: f32) -> f32 {
    let Some(health) = world
        .get_resource::<LevelObjects>()
        .and_then(|l| l.objects.get(o))
        .map(|x| x.health)
        .filter(|h| *h > 0.0)
    else {
        return 0.0;
    };
    // Matches original behaviour: the greater of its health and the damage.
    let amount = health.max(level_damage);
    damage(world, o, amount);
    amount
}

fn create_body(
    world: &mut World,
    index: usize,
    p: &TriggerParams,
    at: [f32; 2],
    angle: f32,
    scale: f32,
) -> Option<BodyHandle> {
    let [r, w, h] = p.body?.map(|v| v * scale * DISPLAY_TO_SIM);
    let mut mask = 0;
    if p.triggered_by.flags & by::CHARACTER != 0 {
        mask |= category::CHARACTER;
    }
    if p.triggered_by.flags & by::ITEM != 0 {
        mask |= category::ITEM | category::PROJECTILE;
    }
    if p.triggered_by.flags & by::SUBMARINE != 0 {
        mask |= category::WALL;
    }
    let shapes = match body_shapes(w, h, r, Vec2::ZERO) {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!("level trigger: {e}");
            return None;
        }
    };
    let mut physics = world.get_resource_mut::<Physics>()?;
    let solver = physics.0.solver_mut();
    let tag = LEVEL_OBJECT_TAG | index as u64;
    let body = solver
        .create_body(&BodyDef {
            body_type: BodyType::Static,
            position: Vec2::new(at[0] * DISPLAY_TO_SIM, at[1] * DISPLAY_TO_SIM),
            angle,
            user_data: tag,
            ..BodyDef::default()
        })
        .map_err(|e| tracing::warn!("level trigger body: {e}"))
        .ok()?;
    for shape in shapes {
        let mut def = FixtureDef::new(shape).sensor(p.sensor).filter(Filter {
            categories: category::LEVEL,
            mask,
            group: 0,
        });
        def.user_data = tag;
        if let Err(e) = solver.create_fixture(body, def) {
            tracing::warn!("level trigger body: {e}");
        }
    }
    Some(body)
}

/// What a kind of level object is called.
#[must_use]
pub fn object_name(world: &World, prefab: usize) -> Option<&str> {
    let objects = world.get_resource::<LevelObjects>()?;
    { objects.prefabs.prefabs.get(prefab) }.map(|p| p.identifier.as_str())
}

impl Simulation {
    /// Adds level objects in placement order after those there are (§3, §4.7
    /// step 4). The timers of their triggers draw from the unsynced stream.
    pub fn add_level_objects(
        &mut self,
        prefabs: &Arc<LevelObjectPrefabs>,
        records: &[LevelObjectRecord],
    ) {
        let world = self.world_mut();
        let library = world.get_resource::<WeaponLibrary>();
        let mut params: abyssal_core::collections::HashMap<usize, Vec<Arc<TriggerParams>>> =
            abyssal_core::collections::HashMap::default();
        for r in records {
            let Some(p) = prefabs.prefabs.get(r.prefab) else {
                continue;
            };
            params.entry(r.prefab).or_insert_with(|| {
                p.triggers
                    .iter()
                    .map(|t| Arc::new(TriggerParams::parse(t, library)))
                    .collect()
            });
        }
        // Attacks with their effects and keys.
        for (&prefab, list) in &mut params {
            for (k, p) in list.iter_mut().enumerate() {
                if p.attacks.is_empty() {
                    continue;
                }
                let base = (0x4C41 << 48) | ((prefab as u64) << 24) | ((k as u64) << 16);
                let attacks = p
                    .attacks
                    .iter()
                    .enumerate()
                    .map(|(i, a)| CompiledAttack {
                        def: a.def.clone(),
                        effects: compile_effects(world, &a.def),
                        key_base: base | ((i as u64) << 8),
                    })
                    .collect();
                Arc::make_mut(p).attacks = Arc::new(attacks);
            }
        }
        let first = world
            .get_resource::<LevelObjects>()
            .map_or(0, |l| l.objects.len());
        let mut objects = Vec::with_capacity(records.len());
        for (index, r) in (first..).zip(records) {
            let mut triggers = Vec::new();
            for (p, &at) in params.get(&r.prefab).into_iter().flatten().zip(&r.triggers) {
                let body = create_body(world, index, p, at, -r.rotation, r.scale);
                let angle = if body.is_some() { -r.rotation } else { 0.0 };
                let (fluctuation_timer, random_timer) = {
                    let rng = &mut world.resource_mut::<Unsynced>().0;
                    (
                        range_f32(rng, 0.0, p.fluctuation_interval),
                        range_f32(rng, 0.0, p.random_interval),
                    )
                };
                triggers.push(Trigger {
                    force: p.turned_force(angle),
                    radius: p.radius(r.scale),
                    params: Arc::clone(p),
                    at,
                    body,
                    triggerers: Vec::new(),
                    entered: Vec::new(),
                    touching: Vec::new(),
                    stay: 0.0,
                    fluctuation: 1.0,
                    fluctuation_timer,
                    random_timer,
                    fired: false,
                });
            }
            objects.push(Object {
                prefab: r.prefab,
                position: r.position,
                health: prefabs.prefabs.get(r.prefab).map_or(0.0, |p| p.health),
                triggers,
                active: None,
                changes: 0,
            });
        }
        let before = world
            .get_resource::<LevelObjects>()
            .map_or(0, |l| l.objects.len());
        let hides = |o: &Object| {
            let prefab = prefabs.prefabs.get(o.prefab);
            prefab.is_some_and(|p| p.hide_when_broken)
        };
        let changing = |o: &Object| !o.triggers.is_empty() || hides(o);
        let changing = objects.iter().enumerate().filter(|(_, o)| changing(o));
        let changing: Vec<u32> = changing.map(|(k, _)| (before + k) as u32).collect();
        match world.get_resource_mut::<LevelObjects>() {
            Some(mut l) => {
                l.objects.extend(objects);
                l.changing.extend(changing);
            }
            None => world.insert_resource(LevelObjects {
                prefabs: Arc::clone(prefabs),
                objects,
                changing,
                timer: 0.0,
                shake: 0.0,
            }),
        }
    }

    /// The state of every level object, in placement order.
    pub fn level_objects(&self) -> Vec<LevelObjectView> {
        let l = self.world().get_resource::<LevelObjects>();
        let mut out = vec![LevelObjectView::default(); l.map_or(0, |l| l.objects.len())];
        let mut changing = Vec::new();
        self.read_level_objects(&mut changing);
        for (k, v) in changing {
            out[k as usize] = v;
        }
        out
    }

    /// The states of the level objects that can change (those with triggers
    /// or that are gone when broken), each with its place in the order, into the list of
    /// the last tick: a level has thousands of others.
    pub fn read_level_objects(&self, out: &mut Vec<(u32, LevelObjectView)>) {
        let Some(l) = self.world().get_resource::<LevelObjects>() else {
            out.clear();
            return;
        };
        out.resize_with(l.changing.len(), Default::default);
        for ((place, v), &k) in out.iter_mut().zip(&l.changing) {
            let o = &l.objects[k as usize];
            *place = k;
            v.triggered.clear();
            v.triggered
                .extend((0..o.triggers.len()).map(|t| o.triggered(t)));
            v.fluctuation.clear();
            v.fluctuation
                .extend(o.triggers.iter().map(|t| t.fluctuation));
            v.active = o.active;
            v.hidden = o.health <= 0.0 && l.prefabs.prefabs[o.prefab].hide_when_broken;
            v.pushes.clear();
            let entered = o
                .triggers
                .iter()
                .flat_map(|t| t.entered.iter().map(move |e| (t.at, e)));
            v.pushes.extend(entered.filter_map(|(at, &(who, from))| {
                let p = place_of(self.world(), who)?;
                let moved = [p[0] - from[0], p[1] - from[1]];
                Some(Push { at, moved })
            }));
        }
    }

    /// The level objects a sonar at `centre` with range `range` notices, in
    /// placement order (`sonar-level-content.md` §3.3).
    pub fn sonar_objects(&self, centre: [f32; 2], range: f32) -> Vec<SonarObject> {
        let Some(l) = self.world().get_resource::<LevelObjects>() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for o in &l.objects {
            let prefab = &l.prefabs.prefabs[o.prefab];
            if o.health <= 0.0 && prefab.hide_when_broken {
                continue;
            }
            let moves = |t: &&Trigger| {
                let pushes =
                    t.params.force != [0.0; 2] && t.params.mode != ForceMode::LimitVelocity;
                pushes || !t.params.infect.is_empty()
            };
            let overrides = || prefab.overrides.iter().flatten();
            let visible = prefab.sonar_disruption > 0.0
                || overrides().any(|p| p.sonar_disruption > 0.0)
                || o.triggers.iter().any(|t| moves(&t));
            if !visible {
                continue;
            }
            let reach = o.triggers.iter().map(|t| t.radius).fold(0.0, f32::max) * 1.5;
            let d = (o.position[0] - centre[0]).hypot(o.position[1] - centre[1]);
            if d >= range + reach {
                continue;
            }
            let active = o.active.and_then(|k| prefab.overrides.get(k)?.as_deref());
            out.push(SonarObject {
                position: o.position,
                disruption: active.unwrap_or(prefab).sonar_disruption,
                radius: reach,
                currents: o
                    .triggers
                    .iter()
                    .filter(|t| moves(t))
                    .map(|t| SonarCurrent {
                        position: t.at,
                        radius: t.radius,
                        flow: t.full_flow(),
                        falloff: t.params.falloff,
                        spores: !t.params.infect.is_empty(),
                    })
                    .collect(),
            });
        }
        out
    }

    /// The strongest water flow of an object at a point (§5.6).
    pub fn level_object_flow(&self, object: usize, at: [f32; 2]) -> [f32; 2] {
        self.world()
            .get_resource::<LevelObjects>()
            .and_then(|l| l.objects.get(object))
            .into_iter()
            .flat_map(|o| &o.triggers)
            .map(|t| t.water_flow(at))
            .fold([0.0; 2], |a, b| {
                if b[0].hypot(b[1]) > a[0].hypot(a[1]) {
                    b
                } else {
                    a
                }
            })
    }

    /// The shake triggers give the camera this tick (§5.3 step 7).
    pub fn level_object_shake(&self) -> f32 {
        self.world()
            .get_resource::<LevelObjects>()
            .map_or(0.0, |l| l.shake)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed(Vec<f32>);

    impl Draws for Fixed {
        fn range(&mut self, a: f32, b: f32) -> f32 {
            a + (b - a) * self.0.remove(0)
        }
        fn value(&mut self) -> f32 {
            self.0.remove(0)
        }
    }

    fn made(xml: &str) -> Trigger {
        let def = TriggerDef {
            element: abyssal_xml::Document::parse(xml).expect("xml").root,
            position: [0.0; 2],
            parent: None,
        };
        let p = Arc::new(TriggerParams::parse(&def, None));
        Trigger {
            at: [0.0; 2],
            force: p.turned_force(0.0),
            radius: p.radius(2.0),
            params: p,
            body: None,
            triggerers: Vec::new(),
            entered: Vec::new(),
            touching: Vec::new(),
            stay: 0.0,
            fluctuation: 1.0,
            fluctuation_timer: 0.0,
            random_timer: 0.0,
            fired: false,
        }
    }

    #[test]
    fn trigger_data() {
        let t = made(
            r#"<Trigger radius="50" height="400" force="0,5" forcemode="Acceleration"
                 forcevelocitylimit="200" tags="Glow, b" allowedothertriggertags="Glow"
                 triggeredby="Submarine, OtherTrigger"/>"#,
        );
        let p = &t.params;
        assert_eq!((p.force, p.mode), ([0.0, 5.0], ForceMode::Acceleration));
        assert_eq!((p.velocity_limit, t.radius), (2.0, 400.0));
        assert_eq!(p.tags, ["glow", "b"]);
        assert_eq!(p.allowed_tags, ["glow"]);
        let t = made(r#"<Trigger force="30" allowedothertriggertags="a"/>"#);
        assert_eq!(t.params.force, [30.0, 0.0]);
        assert!(t.params.body.is_none() && t.params.allowed_tags.is_empty());
        assert_eq!(t.params.triggered_by.flags, by::CHARACTER);
        // A body turned by a quarter turns the force along.
        let f = t.params.turned_force(std::f32::consts::FRAC_PI_2);
        assert!(f[0].abs() < 1e-4 && (f[1] - 30.0).abs() < 1e-4, "{f:?}");
    }

    #[test]
    fn global_decrease_switches_the_force_off_and_on() {
        let mut t = made(
            r#"<Trigger radius="50" globalforcedecreaseinterval="60"
                 forcefluctuationstrength="2" forcefluctuationinterval="20"/>"#,
        );
        t.timers(10.0, 1.0, &mut Fixed(vec![]));
        assert_eq!(t.fluctuation, 0.0);
        // The second minute: after the interval a new value, down to −1.
        t.timers(61.0, 20.0, &mut Fixed(vec![]));
        assert_eq!(t.fluctuation, 0.0, "not before the interval is over");
        t.timers(62.0, 1.0, &mut Fixed(vec![0.25]));
        assert_eq!(t.fluctuation, -0.5);
        t.timers(121.0, 1.0, &mut Fixed(vec![]));
        assert_eq!(t.fluctuation, 0.0);
    }

    #[test]
    fn random_triggers_stay_on_for_their_delay() {
        let mut t = made(
            r#"<Trigger randomtriggerinterval="10" randomtriggerprobability="0.5"
                 staytriggereddelay="5"/>"#,
        );
        t.timers(0.0, 10.5, &mut Fixed(vec![0.6]));
        assert!(!t.on());
        t.timers(0.0, 10.5, &mut Fixed(vec![0.4]));
        assert!(t.on() && t.stay == 5.0);
    }

    #[test]
    fn falloff_and_flow() {
        let mut t = made(r#"<Trigger radius="500" force="0,0.5" forcemode="Acceleration"/>"#);
        // Radius 1000 px at scale 2.
        assert_eq!(t.distance_factor([0.0; 2], 0.0), Some(1.0));
        assert_eq!(t.distance_factor([0.0; 2], 2.0), Some(1.1), "not capped");
        assert_eq!(t.distance_factor([1200.0, 0.0], 0.0), None);
        assert_eq!(t.water_flow([0.0; 2]), [0.0, 500.0]);
        assert_eq!(t.water_flow([500.0, 0.0]), [0.0, 250.0]);
        assert_eq!(t.water_flow([1001.0, 0.0]), [0.0; 2]);
        t.fluctuation = 0.0;
        assert_eq!(t.water_flow([0.0; 2]), [0.0; 2]);
    }

    #[test]
    fn a_nested_trigger_needs_its_parent() {
        let mut object = Object {
            prefab: 0,
            position: [0.0; 2],
            health: 1.0,
            triggers: vec![made("<Trigger/>"), made("<Trigger/>")],
            active: None,
            changes: 0,
        };
        Arc::make_mut(&mut object.triggers[1].params).parent = Some(0);
        object.triggers[1].stay = 1.0;
        assert!(!object.triggered(1));
        object.triggers[0].stay = 1.0;
        assert!(object.triggered(1));
    }
}
