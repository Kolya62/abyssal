// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The reactor that lives off a singularity (`SingularityReactor`, Home &
//! Harbor): it is fed and held in, and it is held in better by who keeps the
//! field like the wanted one.
//!
//! Rules: `docs/specs/home-harbor/10-singularity.md` §1. Power switch,
//! automatic control, fuel, bots and the grid are those of every reactor
//! ([`super::reactor`]): the fission rate is the feeding rate here, and the
//! turbine output is what the containment leaves (100 − containment rate).

use std::collections::VecDeque;

use abyssal_core::perlin::noise_map;
use abyssal_core::random;
use abyssal_xml::Element;
use bevy_ecs::prelude::{Entity, Mut, World};

use super::power_up::ItemLoopOnly;
use super::reactor::{ReactorState, approach};
use super::{PumpState, devices};
use crate::EntityId;
use crate::sim::ai::items;
use crate::sim::effects::target::item_local_position;
use crate::sim::effects::{ApplyArgs, apply_component_effects};
use crate::sim::inventory::Placements;
use crate::sim::items::RuntimePrefabs;
use crate::sim::lights::ItemLights;
use crate::sim::misc_items::{link_tool, singularity};
use crate::sim::power::PowerNet;
use crate::sim::power::math::lerp;
use crate::sim::repair::set_condition;
use crate::sim::weapons::spawn::{self, Place};
use crate::sim::{EntityIndex, GameId, ItemCondition, Physics, Simulation, SubIndex, Unsynced};
use abyssal_content::status_effects::ActionType;

/// Linked pumps with this tag hold the singularity in.
const STABILIZER: &str = "singularityreactorstabilizer";

// Matches original behaviour: the numbers of the singularity reactor.
/// Strength of a new singularity.
const NEWBORN: f32 = 5.0;
/// Waiting time before the next one (s): after one was asked for, and after
/// one got away.
const NEXT: f32 = 1.0;
const AFTER_A_LOSS: f32 = 5.0;
/// Below this condition (%) it cannot be turned off any more.
const CRITICAL: f32 = 20.0;
/// What one stabilizer can hold (%), broken and whole.
const HOLDS: [f32; 2] = [5.0, 50.0];
/// Strength follows the feeding so fast (per s), at no and at full feeding.
const FOLLOWS: [f32; 2] = [10.0, 100.0];
/// Holding it in costs this part of the output.
const COST: f32 = 0.2;
/// How far the output may be off (part of it).
const TOLERANCE: f32 = 0.1;
/// The error of the field that counts follows the real one so fast (per s).
const SETTLES: f32 = 0.25;
/// The error of who leaves the field to itself, and of the best bot.
const CARELESS: f32 = 0.4;
const CAREFUL: f32 = 0.05;
/// Bots better than this keep the field, too.
const KEEPS_THE_FIELD: f32 = 0.25;
/// The curves: time between two points (s), points of the wanted one and of
/// the own one, and how fast the wave runs (per point and second).
pub const POINT: f32 = 0.125;
/// See [`POINT`].
pub const WANTED_POINTS: usize = 100;
/// See [`POINT`].
pub const OWN_POINTS: usize = WANTED_POINTS / 2;
const WAVE: f32 = 20.0;

/// Amplitude (0–1) and offset (−1–1) of the field.
pub type Shape = [f32; 2];

/// The containment field: how it should be and how it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// The wanted shape.
    pub wanted: Shape,
    /// The shape that is set.
    pub own: Shape,
    /// How badly the curves match (0–1).
    pub error: f32,
    /// The slower one that counts.
    settled: f32,
    /// Time since the wanted shape changed (s).
    age: f32,
    /// Time since the last point (s).
    pub since: f32,
    phase: f32,
    /// The points of the wanted curve (0–200), the newest first; the own one
    /// is compared with its older half.
    pub wanted_curve: VecDeque<f32>,
    /// The shapes behind them.
    shapes: VecDeque<Shape>,
    /// The points of the own curve.
    pub own_curve: VecDeque<f32>,
}

impl Default for Field {
    fn default() -> Self {
        Self {
            wanted: [0.0; 2],
            own: [0.5, 0.0],
            error: 0.0,
            settled: 0.0,
            age: 0.0,
            since: 0.0,
            phase: 0.0,
            wanted_curve: vec![0.0; WANTED_POINTS].into(),
            shapes: vec![[0.0; 2]; WANTED_POINTS].into(),
            own_curve: vec![0.0; OWN_POINTS].into(),
        }
    }
}

fn push<T>(list: &mut VecDeque<T>, v: T) {
    list.pop_back();
    list.push_front(v);
}

/// A point of a curve of this shape.
fn point([amplitude, offset]: Shape, phase: f32) -> f32 {
    100.0 + phase.sin() * amplitude * 50.0 + offset * 50.0
}

impl Field {
    /// The curves run on. `automatic`: somebody else tells the error.
    fn run(&mut self, dt: f32, automatic: bool) {
        self.since += dt;
        if self.since <= POINT {
            return;
        }
        self.since = 0.0;
        let step = WAVE * dt;
        self.phase += step;
        push(&mut self.wanted_curve, point(self.wanted, self.phase));
        push(&mut self.shapes, self.wanted);
        // The own curve starts in the middle, where the wanted one has come
        // after that many points.
        let behind = (OWN_POINTS as f32 - 1.0) * step;
        push(&mut self.own_curve, point(self.own, self.phase - behind));
        if !automatic {
            let old = self.wanted_curve.iter().skip(WANTED_POINTS - OWN_POINTS);
            let off: f32 = old.zip(&self.own_curve).map(|(a, b)| (a - b).abs()).sum();
            self.error = (off / OWN_POINTS as f32 / 100.0).clamp(0.0, 1.0);
        }
    }

    /// The wanted shape where the own curve starts.
    fn wanted_there(&self) -> Shape {
        let i = WANTED_POINTS - OWN_POINTS - 1;
        self.shapes.get(i).copied().unwrap_or(self.wanted)
    }

    /// It should be different every now and then, more often and more so the
    /// more unstable (`unrest`) it is; `wild`: both parts of it. `draw`
    /// gives a random number between two.
    fn vary(&mut self, dt: f32, unrest: f32, wild: bool, draw: &mut dyn FnMut(f32, f32) -> f32) {
        self.age += dt;
        let every = lerp(50.0, 1.0, unrest).max(1.0).sqrt();
        if self.age <= every {
            return;
        }
        let moves = wild || draw(0.0, 1.0) < 0.5;
        if moves {
            let far = lerp(0.0, 2.0, unrest);
            self.wanted[1] = (self.wanted[1] + draw(-far, far)).clamp(-1.0, 1.0);
        }
        if wild || !moves {
            self.wanted[0] = draw(unrest / 2.0, lerp(unrest, 1.0, unrest));
        }
        self.wanted[0] = self.wanted[0].max(unrest / 2.0);
        self.age = 0.0;
    }
}

/// What a singularity reactor has besides what every reactor has.
#[derive(Debug, Clone, PartialEq)]
pub struct Singular {
    /// So long it must be unstable until the singularity gets away (s).
    escape_delay: f32,
    /// From this instability on (%).
    escape_from: f32,
    /// A stronger one damages the reactor.
    too_strong: f32,
    /// What a dry stabilizer loses (per s), at no and at full containment.
    dry: [f32; 2],
    /// Where the singularity is, from the centre (px at scale 1).
    offset: [f32; 2],
    /// The item it makes.
    kind: String,
    /// The singularity.
    pub held: Option<Entity>,
    /// Its strength (0–100); `None`: there is none. While an outpost is
    /// powered up before the round there is one without an item.
    pub strength: Option<f32>,
    /// Time until it can make one (s).
    wait: f32,
    /// How long it has been getting away (s).
    escaping: f32,
    /// How unstable it is (1: the whole).
    pub instability: f32,
    /// The most containment the stabilizers allow (%).
    pub most: f32,
    /// The containment field.
    pub field: Field,
    /// The stabilizers.
    pub stabilizers: Vec<Entity>,
}

impl Singular {
    /// From the prefab's and the saved element.
    pub(super) fn load(prefab: &Element, saved: Option<&Element>) -> Self {
        let f = |name: &str, d: f32| crate::sim::misc_items::f32_attr(prefab, saved, name, d);
        let at = |name: &str| crate::sim::misc_items::attr(prefab, saved, name);
        Self {
            escape_delay: f("escapecontainmentdelay", 20.0),
            escape_from: f("singularityescapemininstability", 80.0),
            too_strong: f("singularitystrengthdamagethreshold", 80.0),
            dry: [
                f("minstabilizerdamage", 1.0),
                f("maxstabilizerdamage", 10.0),
            ],
            offset: crate::sim::misc_items::vec2_attr(prefab, saved, "singularityoffset", [0.0; 2]),
            kind: at("singularityprefab").unwrap_or("singularity").to_owned(),
            held: None,
            strength: None,
            wait: 0.0,
            escaping: 0.0,
            instability: 0.0,
            most: 100.0,
            field: Field::default(),
            stabilizers: Vec::new(),
        }
    }

    /// Strength as a part of the most; 0 without one.
    fn part(&self) -> f32 {
        self.strength.unwrap_or(0.0) / 100.0
    }

    /// It is about to get away.
    pub fn is_escaping(&self) -> bool {
        self.strength.is_some() && self.unstable()
    }

    /// The instability is above the limit.
    pub fn unstable(&self) -> bool {
        self.instability > self.escape_from / 100.0
    }

    /// How unstable it is at this containment rate (%).
    pub fn instability_at(&self, rate: f32) -> f32 {
        if self.strength.is_none() {
            return 0.0;
        }
        let (part, held) = (self.part(), rate / 100.0);
        let mut base = 0.1 + (part * part * 1.5).max(0.0);
        // Matches original behaviour: hardly held in it is much less
        // stable, held in to the utmost much more.
        if rate < 20.0 {
            base += lerp(0.5, 0.0, rate / 20.0);
        } else if rate > 90.0 {
            base += lerp(0.0, -0.5, ((rate - 90.0) / 10.0).clamp(0.0, 1.0));
        }
        base += lerp(0.5, 0.15, held * held);
        let all = base + self.escaping / self.escape_delay;
        let error = self.field.settled;
        (all * lerp(0.05, 2.5, error * error)).max(0.0)
    }

    /// The strength that this feeding and containment (%) lead to.
    fn aim(feeding: f32, held: f32) -> f32 {
        feeding * lerp(2.0, 0.5, (held / 100.0).sqrt())
    }

    /// The change of its strength by itself in `dt` at `time`.
    fn restless(&self, held: f32, time: f32, dt: f32) -> f32 {
        let noise = noise_map().sample(time * 0.25, time * 0.5) - 0.5;
        let i = self.instability;
        let by = noise * i * i * self.part() * 5000.0 * (100.0 - held) / 100.0;
        let by = by.clamp(-50.0, 50.0);
        if self.strength.unwrap_or(0.0) + by * dt < 1.0 {
            0.0
        } else {
            by * dt
        }
    }

    fn forget(&mut self) {
        (self.held, self.strength) = (None, None);
        self.wait = AFTER_A_LOSS;
        self.escaping = 0.0;
        self.field.wanted = [0.0; 2];
    }
}

impl ReactorState {
    /// Containment rate (0–100).
    pub fn containment(&self) -> f32 {
        100.0 - self.turbine_output()
    }

    /// The containment rate it goes to (0–100).
    pub fn target_containment(&self) -> f32 {
        100.0 - self.target_turbine_output
    }

    /// Sets the containment rate to go to.
    pub fn set_target_containment(&mut self, to: f32) {
        if to.is_finite() {
            self.target_turbine_output = 100.0 - to.clamp(0.0, 100.0);
        }
    }

    /// Power a singularity gives now (kW); `None`: another kind of reactor.
    pub fn generated(&self) -> Option<f32> {
        let s = self.singular.as_deref()?;
        let part = match s.strength {
            Some(_) => s.part() - self.containment() / 100.0 * COST,
            None => 0.0,
        };
        Some((part * self.effective_max_output()).max(0.0))
    }

    /// The least and the most power it gives now (kW).
    pub(super) fn generated_range(&self) -> Option<[f32; 2]> {
        let p = self.generated()?;
        let low = (p * (1.0 - TOLERANCE)).max(0.0);
        Some([low, (p * (1.0 + TOLERANCE)).max(low)])
    }

    /// The automatic control of a singularity reactor: `speed` as in
    /// [`ReactorState::auto_control`].
    pub(super) fn singular_control(&mut self, speed: f32, dt: f32, operator: bool, load: f32) {
        let output = self.generated().unwrap_or(0.0);
        let (skill, most) = (self.skill, self.effective_max_output());
        let feeding = self.fission_rate();
        let Some(s) = self.singular.as_deref_mut() else {
            return;
        };
        let mut feed = self.target_fission_rate;
        let mut hold = 70.0;
        let close = s.instability > s.escape_from / 100.0 - 0.05
            || s.strength.unwrap_or(0.0) > s.too_strong - 1.0
            || s.escaping > s.escape_delay / 2.0;
        if close {
            feed = (feed - speed * 10.0 * dt).clamp(0.0, 100.0);
        } else if (load - output).abs() > 1.0 {
            if s.strength.is_none() {
                // Nothing to feed yet: more would only be too much later.
                feed = 5.0;
            } else {
                let missing = load - output;
                feed = (feed + missing * 0.1 * speed * dt).clamp(0.0, 100.0);
                hold = lerp(70.0, 25.0, (missing / most).clamp(0.0, 1.0));
            }
            feed = feed.clamp(feeding - 5.0, feeding + 5.0).clamp(0.0, 100.0);
        }
        let mut rate = 100.0 - self.target_turbine_output;
        rate = (rate + (hold - rate) * 0.1 * speed * dt).clamp(0.0, 100.0);
        rate = if close {
            (rate + speed * 10.0 * dt).min(100.0)
        } else {
            (rate - speed * 5.0 * dt).max(20.0)
        };
        if operator && skill > KEEPS_THE_FIELD {
            s.field.error = lerp(CARELESS, CAREFUL, skill.clamp(0.0, 1.0));
            let to = s.field.wanted_there();
            for k in 0..2 {
                s.field.own[k] = approach(s.field.own[k], to[k], speed * skill * dt);
            }
        } else {
            s.field.error = CARELESS;
        }
        self.target_fission_rate = feed;
        self.target_turbine_output = 100.0 - rate;
    }
}

impl Simulation {
    /// The stabilizers of a singularity reactor: each whole, and in water.
    pub fn stabilizers(&self, reactor: EntityId) -> Vec<(bool, bool)> {
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(reactor);
        let Some((_, s)) = e.and_then(|e| state(world, e)) else {
            return Vec::new();
        };
        let one = |&p: &Entity| {
            let wet = crate::sim::effects::triggers::item_in_water(world, p);
            (condition(world, p) > 0.0, wet)
        };
        s.stabilizers.iter().map(one).collect()
    }

    /// The reactor is in so bad a condition that it cannot be turned off.
    pub fn reactor_is_critical(&self, reactor: EntityId) -> bool {
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(reactor);
        e.is_some_and(|e| is_critical(world, e))
    }
}

fn state(world: &World, e: Entity) -> Option<(&ReactorState, &Singular)> {
    let r = world.get::<ReactorState>(e)?;
    Some((r, r.singular.as_deref()?))
}

fn with<R>(
    world: &mut World,
    e: Entity,
    f: impl FnOnce(&mut ReactorState, &mut Singular) -> R,
) -> Option<R> {
    let mut r = world.get_mut::<ReactorState>(e)?;
    let mut s = r.singular.take()?;
    let out = f(&mut r, &mut s);
    r.singular = Some(s);
    Some(out)
}

fn condition(world: &World, e: Entity) -> f32 {
    world.get::<ItemCondition>(e).map_or(0.0, |c| c.value)
}

/// The reactors find what they are linked with, once every item is there.
pub(crate) fn build(world: &mut World, records: &crate::World) {
    let all = records.submarines.iter().flat_map(|s| s.entities.iter());
    for e in all.filter(|e| !e.links.is_empty()) {
        let index = world.resource::<EntityIndex>();
        let Some(entity) = index.get(e.id) else {
            continue;
        };
        if state(world, entity).is_none() {
            continue;
        }
        let index = world.resource::<EntityIndex>();
        let links = e.links.iter().filter_map(|l| index.get(*l));
        let links: Vec<Entity> = links.collect();
        linked(world, entity, &links);
    }
}

/// Its linked pumps, and the singularity it had when it was saved.
fn linked(world: &mut World, e: Entity, links: &[Entity]) {
    let mut held = None;
    let mut pumps = Vec::new();
    for &l in links {
        if items::has_tag(world, l, STABILIZER) && world.get::<PumpState>(l).is_some() {
            pumps.push(l);
        } else if let Some(s) = singularity::strength(world, l) {
            held = Some((l, s));
        }
    }
    with(world, e, |_, s| {
        s.stabilizers = pumps;
        if let Some((l, strength)) = held {
            (s.held, s.strength) = (Some(l), Some(strength));
        }
    });
    if let Some((l, _)) = held {
        singularity::hold(world, l, true);
    }
}

/// The part of the update after what every reactor does (`item`: as in
/// [`devices`], `None` while an outpost is powered up).
pub(super) fn update(world: &mut World, e: Entity, item: Option<usize>, dt: f32, now: f64) {
    glow(world, e);
    stabilize(world, e, dt);
    if let Some(mut r) = world.get_mut::<ReactorState>(e) {
        r.signal_targets(dt, now);
    }
    curves(world, e, dt);
    hold(world, e, dt, item.is_none());
    let (broken, away) = state(world, e).map_or((false, false), |(_, s)| {
        (is_critical(world, e), s.is_escaping())
    });
    for (name, on) in [("collapse_warning", broken), ("escape_warning", away)] {
        devices::send(
            world,
            item,
            name,
            if on { "1" } else { "0" }.to_owned(),
            None,
        );
    }
    if let Some(mut r) = world.get_mut::<ReactorState>(e) {
        r.available_fuel = 0.0;
    }
}

/// One tick of a broken one: the singularity gets away.
pub(super) fn update_broken(world: &mut World, e: Entity, dt: f32) {
    curves(world, e, dt);
    if state(world, e).is_some_and(|(_, s)| s.strength.is_some()) {
        let others = state(world, e).map(|(r, _)| (r.component, r.explosion_damages_other_subs));
        if let Some((k, false)) = others {
            crate::sim::weapons::explosion::ignore_other_subs(world, e, k);
        }
        escape(world, e);
    }
}

/// Its condition is so bad that it cannot be turned off.
pub(crate) fn is_critical(world: &World, e: Entity) -> bool {
    let c = world.get::<ItemCondition>(e);
    c.is_some_and(|c| c.ratio() * 100.0 < CRITICAL)
}

fn curves(world: &mut World, e: Entity, dt: f32) {
    with(world, e, |r, s| s.field.run(dt, r.power_on && r.auto_temp));
}

/// The two lights in it are as bright as it is fed and held in.
fn glow(world: &mut World, e: Entity) {
    let Some(r) = world.get::<ReactorState>(e) else {
        return;
    };
    let (own, parts) = (r.component, [r.fission_rate(), r.containment()]);
    let Some(lights) = world.get::<ItemLights>(e) else {
        return;
    };
    let inner = lights.0.iter().filter(|l| l.parent == Some(own));
    let inner: Vec<usize> = inner.map(|l| l.component).take(2).collect();
    for (k, rate) in inner.into_iter().zip(parts) {
        crate::sim::lights::dim(world, e, k, rate / 100.0);
    }
}

/// Turns a pump on or off.
fn switch(world: &mut World, pump: Entity, k: usize, on: bool) {
    let id = world.get::<GameId>(pump).map(|g| g.0);
    if let Some(mut net) = world.get_resource_mut::<PowerNet>()
        && let Some(d) = id.and_then(|id| net.device_of_mut(id, k))
    {
        d.apply_attribute("ison", if on { "True" } else { "False" });
    }
}

/// The stabilizers share the containment; those that work dry break.
fn stabilize(world: &mut World, e: Entity, dt: f32) {
    let Some((r, s)) = state(world, e) else {
        return;
    };
    let (rate, on, dry) = (r.target_containment(), r.power_on, s.dry);
    let whole = |p: &Entity| condition(world, *p) > 0.0;
    let whole: Vec<Entity> = s.stabilizers.iter().copied().filter(whole).collect();
    let flow = -rate / whole.len().max(1) as f32;
    let mut most = 0.0;
    for &p in &whole {
        let Some(mut pump) = world.get_mut::<PumpState>(p) else {
            continue;
        };
        pump.set_flow(flow);
        let k = pump.component;
        switch(world, p, k, on);
        let c = world.get::<ItemCondition>(p).copied();
        let ratio = c.map_or(0.0, |c| c.ratio());
        most += lerp(HOLDS[0], HOLDS[1], ratio);
        let wet = crate::sim::effects::triggers::item_in_water(world, p);
        if !wet && on && flow < 0.0 {
            let loss = lerp(dry[0], dry[1], rate / 100.0) * dt;
            set_condition(world, p, condition(world, p) - loss);
        }
    }
    with(world, e, |r, s| {
        s.most = most;
        r.set_target_containment(rate.min(most));
    });
}

/// Where the singularity belongs (px in the reactor's submarine).
fn place(world: &World, e: Entity) -> Option<[f32; 2]> {
    let at = item_local_position(world, e)?;
    let (_, s) = state(world, e)?;
    let id = world.get::<GameId>(e)?.0;
    let p = world.get_resource::<Placements>()?.0.get(&id);
    let (scale, flipped) = p.map_or((1.0, [false; 2]), |p| (p.scale, p.flipped));
    let by = |k: usize| s.offset[k] * scale * if flipped[k] { -1.0 } else { 1.0 };
    Some([at[0] + by(0), at[1] + by(1)])
}

/// Makes a singularity, feeds it, holds it in or loses it. `helper`: this is
/// no real time.
fn hold(world: &mut World, e: Entity, dt: f32, helper: bool) {
    let pretended = helper || world.contains_resource::<ItemLoopOnly>();
    // What it holds may have changed or be gone.
    let held = state(world, e).and_then(|(_, s)| s.held);
    if let Some(h) = held {
        let now = singularity::strength(world, h);
        with(world, e, |r, s| match now {
            Some(x) => s.strength = Some(x),
            None => {
                s.forget();
                r.set_target_containment(0.0);
                r.target_fission_rate = 0.0;
                r.power_on = false;
            }
        });
        if now.is_none() {
            link_tool::relink(world, e, None);
        }
    }
    let gets_away = with(world, e, |_, s| {
        s.strength?;
        if s.unstable() {
            s.escaping += dt;
        } else {
            s.escaping = (s.escaping - dt).max(0.0);
        }
        Some(s.escaping > s.escape_delay)
    });
    if gets_away.flatten() == Some(true) {
        escape(world, e);
        set_condition(world, e, 0.0);
    }
    let Some((r, s)) = state(world, e) else {
        return;
    };
    let (strength, too_strong) = (s.strength, s.too_strong);
    let (on, feeding) = (r.power_on, r.fission_rate());
    if let Some(x) = strength.filter(|x| *x > too_strong) {
        let c = condition(world, e) - x / 100.0 * dt;
        set_condition(world, e, c);
    }
    if !on {
        if strength.is_some() && is_critical(world, e) {
            with(world, e, |r, _| r.power_on = true);
        }
        return;
    }
    // The one of the time before the round is gone with it.
    let strength = strength.filter(|_| pretended || held.is_some());
    if strength.is_none() {
        let due = with(world, e, |_, s| {
            s.strength = None;
            if feeding <= 1.0 {
                return false;
            }
            s.wait -= dt;
            let due = s.wait <= 0.0;
            if due {
                s.wait = NEXT;
            }
            due
        });
        if due == Some(true) {
            if pretended {
                with(world, e, |_, s| s.strength = Some(NEWBORN));
            } else {
                make(world, e);
            }
        }
        return;
    }
    let time = world.get_resource::<crate::sim::misc_items::RoundTime>();
    let time = time.map_or(0.0, |t| t.0);
    let now = with(world, e, |r, s| {
        let containment = r.containment();
        let speed = lerp(FOLLOWS[0], FOLLOWS[1], feeding / 100.0) * dt;
        let x = approach(
            s.strength.unwrap_or(0.0),
            Singular::aim(feeding, containment),
            speed,
        );
        s.strength = Some(x.clamp(0.0, 100.0));
        let x = x + s.restless(containment, time, dt);
        s.strength = Some(x.clamp(0.0, 100.0));
        // The field.
        s.field.settled = approach(s.field.settled, s.field.error, SETTLES * dt);
        s.instability = s.instability_at(containment);
        x
    });
    let Some(now) = now else {
        return;
    };
    if let Some(h) = held {
        singularity::hold(world, h, true);
        singularity::set_strength(world, h, now);
        keep_in_place(world, e, h);
    }
    vary(world, e, dt);
}

/// The wanted field changes now and then.
fn vary(world: &mut World, e: Entity, dt: f32) {
    if !world.contains_resource::<Unsynced>() {
        return;
    }
    world.resource_scope(|world, mut rng: Mut<Unsynced>| {
        with(world, e, |_, s| {
            let unrest = s.instability + s.part();
            let wild = s.unstable();
            let mut draw = |a: f32, b: f32| random::range_f32(&mut rng.0, a, b);
            s.field.vary(dt, unrest, wild, &mut draw);
        });
    });
}

/// A new singularity in the reactor.
fn make(world: &mut World, e: Entity) {
    let Some(kind) = state(world, e).map(|(_, s)| s.kind.clone()) else {
        return;
    };
    let prefabs = world.get_resource::<RuntimePrefabs>();
    let prefab = prefabs.and_then(|p| {
        let mut all = p.0.iter();
        all.position(|p| p.identifier.eq_ignore_ascii_case(&kind))
    });
    let Some(prefab) = prefab else {
        tracing::error!("a singularity reactor makes {kind:?}, which does not exist");
        return;
    };
    let sub = world.get::<SubIndex>(e).map(|s| s.0);
    let Some(at) = place(world, e) else {
        return;
    };
    let origin = sub.map_or([0.0; 2], |s| crate::sim::weapons::sub_origin(world, s));
    let position = [at[0] + origin[0], at[1] + origin[1]];
    let Some(new) = spawn::spawn_item(world, prefab, Place::World { position, sub }) else {
        return;
    };
    singularity::set_strength(world, new, NEWBORN);
    singularity::hold(world, new, true);
    link_tool::relink(world, e, Some(new));
    with(world, e, |_, s| {
        (s.held, s.strength) = (Some(new), Some(NEWBORN));
    });
}

/// The singularity goes where its reactor is.
fn keep_in_place(world: &mut World, e: Entity, held: Entity) {
    let (Some(to), Some(id)) = (place(world, e), world.get::<GameId>(held).map(|g| g.0)) else {
        return;
    };
    let sub = world.get::<SubIndex>(e).map(|s| s.0);
    let with_it = world.get::<SubIndex>(held).map(|s| s.0) == sub;
    let physics = world.get_resource::<Physics>();
    let at = physics.and_then(|p| p.0.item_transform(id));
    let near = at.is_some_and(|at| {
        let d = [to[0] - at.position[0], to[1] - at.position[1]];
        d[0] * d[0] + d[1] * d[1] < 0.01
    });
    if near && with_it {
        return;
    }
    crate::sim::item_bodies::change_space(world, held, id, sub);
    if let Some(mut p) = world.get_resource_mut::<Physics>() {
        p.0.place_item(id, to);
    }
    singularity::set_velocity(world, held, [0.0; 2]);
    crate::sim::item_bodies::center_rect(world, held, to);
}

/// The singularity gets away: what the reactor holds breaks.
fn escape(world: &mut World, e: Entity) {
    let held = with(world, e, |r, s| {
        r.power_on = false;
        s.instability = 0.0;
        let held = s.held;
        s.forget();
        (held, r.component)
    });
    let Some((held, k)) = held else {
        return;
    };
    link_tool::relink(world, e, None);
    if let Some(h) = held {
        singularity::hold(world, h, false);
    }
    for i in items::contained(world, e) {
        set_condition(world, i, 0.0);
    }
    apply_component_effects(world, e, k, ActionType::OnFailure, &ApplyArgs::new(1.0));
}
