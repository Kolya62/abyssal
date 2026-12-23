// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `TriggerComponent`: a sensor body on an item that collects the bodies
//! touching it and, every update, applies status effects, attacks and
//! forces to them.
//!
//! Rules: `docs/specs/misc-item-components.md` §3 (data §3.1, body §3.2,
//! triggerers §3.3, update §3.4, force §3.5, fluctuation §3.6, signals
//! §3.7), §4 (the pipe weak points built from it).
//!
//! The original collects triggerers in physics callbacks. Here the update
//! reads the body's contact list from the last physics step: a fixture
//! that touches now and did not at the last update is a "contact begins"
//! (acceptance runs for its entity); an entity none of whose fixtures
//! touch any more leaves the set. Both happen before the update's other
//! steps, as the callbacks did before the item stage.

use std::sync::Arc;

use abyssal_content::prefabs::weapons::AttackDef;
use abyssal_content::status_effects::conditional::{self, Comparison, LogicOp};
use abyssal_content::status_effects::{ActionType, TargetFlags};
use abyssal_physics::{
    BodyDef, BodyHandle, BodyType, CircleShape, Filter, FixtureDef, FixtureHandle, PolygonShape,
    Shape, Vec2,
};
use abyssal_xml::Element;
use bevy_ecs::prelude::{Entity, World};

use super::{BuildCx, MiscEvent, MiscKind, MiscParts, STEP, bool_attr, f32_attr, vec2_attr};
use crate::physics::{DISPLAY_TO_SIM, SIM_TO_DISPLAY, category};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::effects::{EffectRef, ItemFx, StateKey, Target, WorldEnv};
use crate::sim::signals::Signal;
use crate::sim::weapons::CompiledAttack;
use crate::sim::{ItemRef, LocalRect, Physics, SubIndex};

/// Matches original behaviour: the trigger body's density and smallest
/// radius (m), the force thresholds (§3.2, §3.5, §8).
const BODY_DENSITY: f32 = 1.5;
const MIN_RADIUS: f32 = 0.01;
const MIN_FORCE: f32 = 0.01;
const MIN_DIRECTIONAL_SQ: f32 = 0.0001;
const MIN_RESULT_SQ: f32 = 0.01;

/// `triggeredby` flags (§3.1).
pub mod by {
    /// Humans.
    pub const HUMAN: u8 = 1;
    /// Non-human characters.
    pub const CREATURE: u8 = 2;
    /// Both.
    pub const CHARACTER: u8 = HUMAN | CREATURE;
    /// Submarines.
    pub const SUBMARINE: u8 = 4;
    /// Items.
    pub const ITEM: u8 = 8;
    /// Other triggers (level triggers only).
    pub const OTHER_TRIGGER: u8 = 16;
}

/// What sets a trigger off.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TriggeredBy {
    /// Flags of [`by`].
    pub flags: u8,
    /// A species name or group (lower case): characters of that species.
    pub species: Option<String>,
}

impl TriggeredBy {
    /// Parses `triggeredby` (§3.1): comma-joined flag names (case-sensitive,
    /// white space around commas allowed), else a species name or group.
    pub fn parse(value: &str) -> Self {
        let mut flags = 0u8;
        let mut ok = !value.trim().is_empty();
        for part in value.split(',') {
            flags |= match part.trim() {
                "Human" => by::HUMAN,
                "Creature" => by::CREATURE,
                "Character" => by::CHARACTER,
                "Submarine" => by::SUBMARINE,
                "Item" => by::ITEM,
                "OtherTrigger" => by::OTHER_TRIGGER,
                _ => {
                    ok = false;
                    0
                }
            };
        }
        if ok {
            Self {
                flags,
                species: None,
            }
        } else if value.trim().is_empty() {
            // Not a flag and no species: reacts to nothing.
            Self {
                flags: 0,
                species: None,
            }
        } else {
            Self {
                flags: by::CHARACTER,
                species: Some(value.trim().to_lowercase()),
            }
        }
    }
}

/// One entity in the triggerer set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Triggerer {
    /// A character.
    Character(Entity),
    /// An item.
    Item(Entity),
    /// A submarine (index).
    Submarine(usize),
}

/// The trigger component.
#[derive(Debug, Clone)]
pub struct Trigger {
    /// `Force`.
    pub force: f32,
    /// `DirectionalForce`.
    pub directional_force: [f32; 2],
    /// `RelativeDirectionalForce`.
    pub relative_directional: bool,
    /// `VerticalForce`.
    pub vertical_force: bool,
    /// `HorizontalForce`.
    pub horizontal_force: bool,
    /// `DistanceBasedForce`.
    pub distance_based: bool,
    /// `ForceFluctuation`.
    pub force_fluctuation: bool,
    /// `MaxVelocity`.
    pub max_velocity: f32,
    /// `ForceFluctuationStrength` (0…1).
    pub fluctuation_strength: f32,
    /// `ForceFluctuationFrequency` (≥ 0.01).
    pub fluctuation_frequency: f32,
    /// `ForceFluctuationInterval` (≥ 0.01).
    pub fluctuation_interval: f32,
    /// `Radius`, `Width`, `Height` (px before the item scale).
    pub size: [f32; 3],
    /// `BodyOffset`.
    pub body_offset: [f32; 2],
    /// `MoveOutsideSub`.
    pub move_outside_sub: bool,
    /// `triggeredby`.
    pub triggered_by: TriggeredBy,
    /// `triggeronce`.
    pub trigger_once: bool,
    /// `sensor`.
    pub sensor: bool,
    /// `<Conditional>` children and their combination.
    pub conditionals: Vec<Comparison>,
    /// `comparison`.
    pub comparison: LogicOp,
    /// Attack data (affliction strengths already × the step unless
    /// trigger-once).
    pub attack_defs: Vec<AttackDef>,
    /// Attacks with their effects compiled (on first use).
    pub attacks: Option<Arc<Vec<CompiledAttack>>>,
    /// Active flag.
    pub active: bool,
    /// The body (created on the first update).
    pub body: Option<BodyHandle>,
    /// The body has been built.
    pub built: bool,
    /// Trigger radius (px) of the distance factor (§3.2).
    pub radius_px: f32,
    /// The triggerer set in insertion order.
    pub triggerers: Vec<Triggerer>,
    /// Fixtures touching at the last update.
    pub touching: Vec<FixtureHandle>,
    /// Trigger-once fired.
    pub fired: bool,
    /// `TriggerActive`: the set was not empty at the last update.
    pub trigger_active: bool,
    /// Current force fluctuation.
    pub fluctuation: f32,
    /// Fluctuation timer.
    pub fluctuation_timer: f32,
}

impl Trigger {
    /// Instance attributes over the prefab's (§3.1).
    pub(crate) fn load(
        _world: &mut World,
        prefab: &Element,
        saved: Option<&Element>,
        _cx: &BuildCx<'_>,
        _k: usize,
    ) -> Self {
        let f = |n: &str, d: f32| f32_attr(prefab, saved, n, d);
        let b = |n: &str, d: bool| bool_attr(prefab, saved, n, d);
        let mut errors = Vec::new();
        let mut conditionals = Vec::new();
        for c in prefab.children_named("conditional") {
            conditionals.extend(conditional::parse_conditional(c, &mut errors));
        }
        let trigger_once = b("triggeronce", false);
        let attack_defs = prefab
            .children
            .iter()
            .filter(|c| c.is("attack") || c.is("damage"))
            .map(|c| {
                let mut a = AttackDef::parse(c, &mut errors);
                if !trigger_once {
                    // Per-tick application totals the stated strength
                    // per second (§3.1).
                    for x in &mut a.afflictions {
                        x.strength *= STEP;
                    }
                }
                a
            })
            .collect();
        for e in errors {
            tracing::debug!("trigger component: {e}");
        }
        Self {
            force: f("force", 0.0),
            directional_force: vec2_attr(prefab, saved, "directionalforce", [0.0; 2]),
            relative_directional: b("relativedirectionalforce", false),
            vertical_force: b("verticalforce", true),
            horizontal_force: b("horizontalforce", true),
            distance_based: b("distancebasedforce", false),
            force_fluctuation: b("forcefluctuation", false),
            max_velocity: f("maxvelocity", 64.0),
            fluctuation_strength: f("forcefluctuationstrength", 1.0).clamp(0.0, 1.0),
            fluctuation_frequency: f("forcefluctuationfrequency", 1.0).max(0.01),
            fluctuation_interval: f("forcefluctuationinterval", 0.01).max(0.01),
            size: [f("radius", 0.0), f("width", 0.0), f("height", 0.0)],
            body_offset: vec2_attr(prefab, saved, "bodyoffset", [0.0; 2]),
            move_outside_sub: b("moveoutsidesub", false),
            // Prefab-only attributes (§3.1).
            triggered_by: TriggeredBy::parse(prefab.attr("triggeredby").unwrap_or("Character")),
            trigger_once,
            sensor: bool_attr(prefab, None, "sensor", true),
            conditionals,
            comparison: LogicOp::parse(prefab.attr("comparison").unwrap_or(""), LogicOp::And),
            attack_defs,
            attacks: None,
            active: bool_attr(prefab, None, "isactive", true),
            body: None,
            built: false,
            radius_px: 1.0,
            triggerers: Vec::new(),
            touching: Vec::new(),
            fired: false,
            trigger_active: false,
            fluctuation: 1.0,
            fluctuation_timer: 0.0,
        }
    }

    /// Turning inactive clears the set; any change makes every touching
    /// contact a new one (re-collected when active again, §3.3).
    pub fn set_active(&mut self, on: bool) {
        if on == self.active {
            return;
        }
        self.active = on;
        self.touching.clear();
        if !on {
            self.triggerers.clear();
        }
    }

    /// Body shape (§3.2): a rectangle when width and height × scale are
    /// both > 0, else a circle of radius max(radius × scale, 1 px). Returns
    /// (half width, half height) for rectangles or (radius, 0) for circles,
    /// in metres, and whether it is a rectangle.
    pub fn shape(&self, scale: f32) -> ([f32; 2], bool) {
        let w = self.size[1] * scale * DISPLAY_TO_SIM;
        let h = self.size[2] * scale * DISPLAY_TO_SIM;
        if w > 0.0 && h > 0.0 {
            ([w / 2.0, h / 2.0], true)
        } else {
            (
                [(self.size[0] * scale * DISPLAY_TO_SIM).max(MIN_RADIUS), 0.0],
                false,
            )
        }
    }

    /// The trigger radius of the distance factor (px): the circle radius,
    /// or the smaller side of the rectangle.
    pub fn trigger_radius(&self, scale: f32) -> f32 {
        let (s, rect) = self.shape(scale);
        if rect {
            (s[0] * 2.0).min(s[1] * 2.0) * SIM_TO_DISPLAY
        } else {
            s[0] * SIM_TO_DISPLAY
        }
    }

    /// One fluctuation step (§3.6); returns the new value when it was
    /// resampled.
    pub fn fluctuate(&mut self, dt: f32, round_time: f32) -> Option<f32> {
        if !(self.trigger_active && self.force_fluctuation) {
            return None;
        }
        self.fluctuation_timer += dt;
        if self.fluctuation_timer < self.fluctuation_interval {
            return None;
        }
        let v = (std::f32::consts::TAU * self.fluctuation_frequency * round_time).sin();
        let t = (v + 1.0) / 2.0;
        let lo = 1.0 - self.fluctuation_strength;
        self.fluctuation = lo + (1.0 - lo) * t;
        self.fluctuation_timer = 0.0;
        Some(self.fluctuation)
    }

    /// The force on one body (§3.5) before the light-body scaling and the
    /// capped helper: `d` = item − body (px), `extent` = the body's max
    /// extent (m), `flips`/`rotation` of the item, `multiplier` of the
    /// body. `None` when nothing is applied.
    pub fn force_on(
        &self,
        d: [f32; 2],
        extent: f32,
        scale: f32,
        flips: [bool; 2],
        rotation: f32,
        multiplier: f32,
    ) -> Option<[f32; 2]> {
        let len_sq = d[0] * d[0] + d[1] * d[1];
        if len_sq < 0.0001 {
            return None;
        }
        let len = len_sq.sqrt();
        let factor = if self.distance_based {
            let radius = self.trigger_radius(scale);
            1.0 - (len * DISPLAY_TO_SIM - extent / 2.0) * SIM_TO_DISPLAY / radius
        } else {
            1.0
        };
        if factor <= 0.0 {
            return None;
        }
        let radial = [self.force * d[0] / len, self.force * d[1] / len];
        let directional = if self.relative_directional {
            [
                self.directional_force[0] * sign(d[0]),
                self.directional_force[1] * sign(d[1]),
            ]
        } else {
            let mut v = self.directional_force;
            if flips[0] {
                v[0] = -v[0];
            }
            if flips[1] {
                v[1] = -v[1];
            }
            let (s, c) = (-rotation).sin_cos();
            [v[0] * c - v[1] * s, v[0] * s + v[1] * c]
        };
        let k = self.fluctuation * factor * multiplier;
        let mut f = [
            (radial[0] + directional[0]) * k,
            (radial[1] + directional[1]) * k,
        ];
        if !self.horizontal_force {
            f[0] = 0.0;
        }
        if !self.vertical_force {
            f[1] = 0.0;
        }
        if f[0] * f[0] + f[1] * f[1] < MIN_RESULT_SQ {
            return None;
        }
        Some(f)
    }

    /// The forces are skipped entirely (§3.4 step 6).
    fn no_force(&self) -> bool {
        self.force.abs() < MIN_FORCE
            && self.directional_force[0] * self.directional_force[0]
                + self.directional_force[1] * self.directional_force[1]
                < MIN_DIRECTIONAL_SQ
    }
}

/// The sign with 0 for 0.
fn sign(v: f32) -> f32 {
    if v > 0.0 {
        1.0
    } else if v < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// Something triggers component `k` now (`TriggerActive`).
pub(crate) fn is_triggered(world: &World, e: Entity, k: usize) -> bool {
    world.get::<MiscParts>(e).is_some_and(|p| {
        p.0.iter().any(|part| {
            part.component == k
                && matches!(&part.kind, MiscKind::Trigger(t) if t.active && t.trigger_active)
        })
    })
}

fn get(world: &World, e: Entity, index: usize) -> Option<&Trigger> {
    match &world.get::<MiscParts>(e)?.0.get(index)?.kind {
        MiscKind::Trigger(t) => Some(t),
        _ => None,
    }
}

fn with<R>(
    world: &mut World,
    e: Entity,
    index: usize,
    f: impl FnOnce(&mut Trigger) -> R,
) -> Option<R> {
    let mut parts = world.get_mut::<MiscParts>(e)?;
    match &mut parts.0.get_mut(index)?.kind {
        MiscKind::Trigger(t) => Some(f(t)),
        _ => None,
    }
}

/// The item's placement: scale, flips, rotation (rad).
fn placement(world: &World, e: Entity) -> (f32, [bool; 2], f32) {
    let id = super::gid(world, e);
    let p = id.and_then(|id| {
        world
            .get_resource::<crate::sim::inventory::Placements>()?
            .0
            .get(&id)
            .cloned()
    });
    match p {
        Some(p) => (p.scale, p.flipped, p.rotation),
        None => (crate::sim::weapons::item_scale(world, e), [false; 2], 0.0),
    }
}

/// The item's position in its submarine's hidden space (px) and that
/// space.
fn item_space_position(world: &World, e: Entity) -> Option<(Option<usize>, [f32; 2])> {
    let sub = world.get::<SubIndex>(e).map(|s| s.0);
    let local = world.get::<LocalRect>(e)?.0.center();
    let physics = world.get_resource::<Physics>()?;
    match sub.and_then(|s| physics.0.hidden_position(s)) {
        Some(h) => Some((sub, [h[0] + local[0], h[1] + local[1]])),
        None => Some((None, local)),
    }
}

/// Creates the bodies of every trigger component of an item (§3.2: when
/// the item has finished loading).
pub(crate) fn build_bodies(world: &mut World, e: Entity) {
    let n = world.get::<MiscParts>(e).map_or(0, |p| p.0.len());
    for index in 0..n {
        if get(world, e, index).is_some_and(|t| !t.built) {
            build_body(world, e, index);
        }
    }
}

/// Creates the trigger body (§3.2).
fn build_body(world: &mut World, e: Entity, index: usize) {
    let Some(t) = get(world, e, index).cloned() else {
        return;
    };
    let (scale, flips, rotation) = placement(world, e);
    let Some((_, pos)) = item_space_position(world, e) else {
        with(world, e, index, |t| t.built = true);
        return;
    };
    let mut offset = [t.body_offset[0] * scale, t.body_offset[1] * scale];
    if flips[0] {
        offset[0] = -offset[0];
    }
    if flips[1] {
        offset[1] = -offset[1];
    }
    let (s, c) = (-rotation).sin_cos();
    let offset = [offset[0] * c - offset[1] * s, offset[0] * s + offset[1] * c];
    let centre = [pos[0] + offset[0], pos[1] + offset[1]];
    let (dims, rect) = t.shape(scale);
    let shape: Option<Shape> = if rect {
        PolygonShape::new_box(dims[0], dims[1]).ok().map(Into::into)
    } else {
        CircleShape::new(dims[0], Vec2::ZERO).ok().map(Into::into)
    };
    let mut mask = 0;
    if t.triggered_by.flags & by::CHARACTER != 0 {
        mask |= category::CHARACTER;
    }
    if t.triggered_by.flags & by::ITEM != 0 {
        mask |= category::ITEM | category::PROJECTILE;
    }
    if t.triggered_by.flags & by::SUBMARINE != 0 {
        mask |= category::WALL;
    }
    let id = super::gid(world, e).map_or(0, |g| u64::from(g.0));
    let body = shape.and_then(|shape| {
        let mut physics = world.get_resource_mut::<Physics>()?;
        let solver = physics.0.solver_mut();
        let body = solver
            .create_body(&BodyDef {
                body_type: BodyType::Static,
                position: Vec2::new(centre[0] * DISPLAY_TO_SIM, centre[1] * DISPLAY_TO_SIM),
                angle: -rotation,
                user_data: id,
                ..BodyDef::default()
            })
            .ok()?;
        let mut def = FixtureDef::new(shape)
            .density(BODY_DENSITY)
            .sensor(t.sensor)
            .filter(Filter {
                categories: category::WALL,
                mask,
                group: 0,
            });
        def.user_data = id;
        if let Err(err) = solver.create_fixture(body, def) {
            tracing::warn!("trigger body: {err}");
        }
        Some(body)
    });
    let radius = t.trigger_radius(scale);
    with(world, e, index, |t| {
        t.body = body;
        t.built = true;
        t.radius_px = radius;
    });
}

/// The entity behind a touching fixture: (triggerer, severed limb).
pub(crate) fn owner_of(world: &World, fixture: FixtureHandle) -> Option<Triggerer> {
    let physics = world.get_resource::<Physics>()?;
    let solver = physics.0.solver();
    let body_handle = solver.fixture(fixture)?.body();
    if let Some(s) = physics.0.submarine_of_body(body_handle) {
        return Some(Triggerer::Submarine(s));
    }
    let body = solver.body(body_handle)?;
    let id = crate::EntityId(u16::try_from(body.user_data).ok()?);
    let e = super::entity_of(world, id)?;
    if let Some(rd) = world.get::<Ragdoll>(e) {
        // Severed limbs are ignored.
        if rd.limbs.iter().any(|l| l.body == body_handle && l.severed) {
            return None;
        }
        return Some(Triggerer::Character(e));
    }
    world
        .get::<ItemRef>(e)
        .is_some()
        .then_some(Triggerer::Item(e))
}

/// "Contact begins" acceptance (§3.3).
fn accepts(world: &World, item: Entity, t: &Trigger, who: Triggerer) -> bool {
    let item_sub = world.get::<SubIndex>(item).map(|s| s.0);
    let flags = t.triggered_by.flags;
    let target = match who {
        Triggerer::Character(c) => {
            let Some(ch) = world.get::<Character>(c) else {
                return false;
            };
            let sub = world.get::<Ragdoll>(c).and_then(|r| r.sub);
            if !t.move_outside_sub && sub != item_sub {
                return false;
            }
            if let Some(species) = &t.triggered_by.species {
                let group = crate::sim::effects::species_group(world, &ch.species);
                if !ch.species.eq_ignore_ascii_case(species) && !group.eq_ignore_ascii_case(species)
                {
                    return false;
                }
            }
            let human = ch.species.eq_ignore_ascii_case("human");
            let flag = if human { by::HUMAN } else { by::CREATURE };
            if flags & flag == 0 {
                return false;
            }
            Some(Target::Character(c))
        }
        Triggerer::Item(i) => {
            let sub = world.get::<SubIndex>(i).map(|s| s.0);
            if (!t.move_outside_sub && sub != item_sub) || flags & by::ITEM == 0 {
                return false;
            }
            Some(Target::Item(i))
        }
        Triggerer::Submarine(_) => {
            if flags & by::SUBMARINE == 0 {
                return false;
            }
            None
        }
    };
    t.conditionals.is_empty()
        || conditional::check_conditionals(
            &WorldEnv { world },
            target,
            &t.conditionals,
            t.comparison,
        )
}

/// A triggerer passes the conditionals (§3.4 step 4).
fn passes(world: &World, t: &Trigger, who: Triggerer) -> bool {
    let target = match who {
        Triggerer::Character(c) => Some(Target::Character(c)),
        Triggerer::Item(i) => Some(Target::Item(i)),
        Triggerer::Submarine(_) => None,
    };
    conditional::check_conditionals(&WorldEnv { world }, target, &t.conditionals, t.comparison)
}

pub(crate) fn gone(world: &World, who: Triggerer) -> bool {
    match who {
        Triggerer::Character(c) => world
            .get::<Character>(c)
            .is_none_or(|ch| ch.removed || !ch.enabled),
        Triggerer::Item(i) => world.get_entity(i).is_err(),
        Triggerer::Submarine(_) => false,
    }
}

/// The fixtures that touch a trigger body, oldest contact first.
pub(crate) fn touching_fixtures(world: &World, body: BodyHandle) -> Option<Vec<FixtureHandle>> {
    let physics = world.get_resource::<Physics>()?;
    let solver = physics.0.solver();
    let b = solver.body(body)?;
    // Nothing near it: nearly every trigger of a level.
    if b.contacts().next().is_none() {
        return Some(Vec::new());
    }
    let own: Vec<FixtureHandle> = b.fixtures().to_vec();
    // A contact another handler vetoed stays "not touching" in the solver,
    // but the trigger's own handler saw it begin in the original: overlap
    // decides here.
    let overlaps = |c: &abyssal_physics::Contact| {
        if c.is_touching() {
            return true;
        }
        let (Some(fa), Some(fb)) = (solver.fixture(c.fixture_a()), solver.fixture(c.fixture_b()))
        else {
            return false;
        };
        let (Some(ba), Some(bb)) = (solver.body(c.body_a()), solver.body(c.body_b())) else {
            return false;
        };
        if !(ba.is_enabled() && bb.is_enabled()) {
            return false;
        }
        abyssal_physics::collision::test_overlap(
            fa.shape(),
            c.child_index_a(),
            fb.shape(),
            c.child_index_b(),
            ba.transform(),
            bb.transform(),
        )
    };
    let mut list: Vec<FixtureHandle> = b
        .contacts()
        .filter_map(|c| solver.contact(c))
        .filter(|c| overlaps(c))
        .map(|c| {
            if own.contains(&c.fixture_a()) {
                c.fixture_b()
            } else {
                c.fixture_a()
            }
        })
        .collect();
    // Oldest contact first, as the callbacks came.
    list.reverse();
    Some(list)
}

/// Steps 2 (and the physics callbacks before it): new contacts are
/// accepted, entities without a touching fixture leave.
fn collect(world: &mut World, item: Entity, index: usize) {
    let Some(t) = get(world, item, index).cloned() else {
        return;
    };
    let Some(body) = t.body else {
        return;
    };
    let Some(touching) = touching_fixtures(world, body) else {
        return;
    };
    let mut set = t.triggerers.clone();
    let mut touched: Vec<Triggerer> = Vec::new();
    for &f in &touching {
        let Some(who) = owner_of(world, f) else {
            continue;
        };
        if !touched.contains(&who) {
            touched.push(who);
        }
        if !t.touching.contains(&f) && !set.contains(&who) && accepts(world, item, &t, who) {
            set.push(who);
        }
    }
    set.retain(|w| touched.contains(w) && !gone(world, *w));
    with(world, item, index, |t| {
        t.triggerers = set;
        t.touching = touching;
    });
}

/// The update (§3.4), while active.
pub(crate) fn update(world: &mut World, e: Entity, power: Option<usize>, index: usize, k: usize) {
    if get(world, e, index).is_some_and(|t| !t.built) {
        build_body(world, e, index);
    }
    // 1. `MoveOutsideSub` and following a moving item are not modelled
    // (no vanilla submarine places such a trigger).
    // 2.
    collect(world, e, index);
    let Some(t) = get(world, e, index).cloned() else {
        return;
    };
    // 3.
    if t.trigger_once {
        if t.fired {
            return;
        }
        if !t.triggerers.is_empty() {
            with(world, e, index, |t| t.fired = true);
            super::set_active(world, e, k, false);
            return;
        }
    }
    // 4.
    let trigger_active = !t.triggerers.is_empty();
    with(world, e, index, |t| t.trigger_active = trigger_active);
    if trigger_active && !t.conditionals.is_empty() {
        let fails = t
            .triggerers
            .iter()
            .filter(|w| !passes(world, &t, **w))
            .count();
        let deactivate = match t.comparison {
            LogicOp::And => fails > 0,
            LogicOp::Or => fails == 0,
        };
        if deactivate {
            super::set_active(world, e, k, false);
        }
    }
    // 5.
    let round_time = world
        .get_resource::<super::RoundTime>()
        .map_or(0.0, |r| r.0);
    if let Some(Some(v)) = with(world, e, index, |t| t.fluctuate(STEP, round_time))
        && let Some(id) = super::gid(world, e)
    {
        super::event(
            world,
            MiscEvent::TriggerFluctuation {
                item: id,
                component: k,
                value: (v.clamp(0.0, 1.0) * 255.0).round() as u8,
            },
        );
    }
    // 6.
    let Some(t) = get(world, e, index).cloned() else {
        return;
    };
    if !t.triggerers.is_empty() {
        let attacks = compiled_attacks(world, e, index, k);
        for who in t.triggerers.clone() {
            effects_on(world, e, k, who);
            attacks_on(world, e, &attacks, who);
            if !t.no_force() {
                forces_on(world, e, &t, who);
            }
        }
    }
    // 7.
    if let Some(p) = power {
        let on = get(world, e, index).is_some_and(|t| t.active);
        crate::sim::signals::send_named(
            world,
            p,
            "state_out",
            Signal::new(if on { "1" } else { "0" }),
        );
    }
}

fn compiled_attacks(
    world: &mut World,
    e: Entity,
    index: usize,
    k: usize,
) -> Arc<Vec<CompiledAttack>> {
    if let Some(a) = get(world, e, index).and_then(|t| t.attacks.clone()) {
        return a;
    }
    let defs = get(world, e, index).map_or_else(Vec::new, |t| t.attack_defs.clone());
    let base = (0x5452_0000u64 << 32) ^ (e.to_bits() << 12) ^ ((k as u64) << 4);
    let compiled: Vec<CompiledAttack> = defs
        .into_iter()
        .enumerate()
        .map(|(i, def)| {
            let effects = compile_effects(world, &def);
            CompiledAttack {
                def,
                effects,
                key_base: base ^ ((i as u64) << 8),
            }
        })
        .collect();
    let arc = Arc::new(compiled);
    with(world, e, index, |t| t.attacks = Some(arc.clone()));
    arc
}

/// Compiles an attack's status effects with the weapon library's lookups.
pub(crate) fn compile_effects(
    world: &World,
    def: &AttackDef,
) -> Vec<Arc<abyssal_content::status_effects::StatusEffectDef>> {
    let Some(lib) = world.get_resource::<crate::sim::weapons::WeaponLibrary>() else {
        return Vec::new();
    };
    let ctx = crate::sim::weapons::LibraryContext(lib);
    def.status_effects
        .iter()
        .map(|el| Arc::new(abyssal_content::status_effects::parse_status_effect(el, &ctx, false).0))
        .collect()
}

/// The component's status effects on one triggerer (§3.4 step 6).
fn effects_on(world: &mut World, e: Entity, k: usize, who: Triggerer) {
    let Some(fx) = world.get::<ItemFx>(e).map(|f| f.effects.clone()) else {
        return;
    };
    let Some(comp) = fx.components.get(k) else {
        return;
    };
    let at = crate::sim::effects::item_world_position(world, e);
    for &i in &comp.effects {
        let def = fx.effects[i as usize].clone();
        if def.action == ActionType::OnBroken {
            break;
        }
        let eff = EffectRef {
            def: def.clone(),
            key: StateKey::Item(e, i),
        };
        let f = def.targets;
        if f.any(TargetFlags::THIS) {
            let mut out = Vec::new();
            crate::sim::effects::target::property_objects(world, e, &mut out);
            crate::sim::effects::apply_effect_list(
                world,
                &eff,
                def.action,
                STEP,
                Some(e),
                out,
                Some(at),
            );
        }
        let mut targets = Vec::new();
        match who {
            Triggerer::Character(c) => {
                targets.push(Target::Character(c));
                if f.any(TargetFlags::CONTAINED) {
                    for item in crate::sim::effects::character_items(world, c) {
                        targets.push(Target::Item(item));
                    }
                }
            }
            Triggerer::Item(i) => {
                crate::sim::effects::target::property_objects(world, i, &mut targets)
            }
            Triggerer::Submarine(_) => {}
        }
        if !targets.is_empty() {
            crate::sim::effects::apply_effect_list(
                world,
                &eff,
                def.action,
                STEP,
                Some(e),
                targets,
                Some(at),
            );
        }
        if f.any(TargetFlags::NEARBY_ITEMS) || f.any(TargetFlags::NEARBY_CHARACTERS) {
            let mut near = Vec::new();
            crate::sim::effects::target::nearby(world, &def, at, &mut near);
            if !near.is_empty() {
                crate::sim::effects::apply_effect_list(
                    world,
                    &eff,
                    def.action,
                    STEP,
                    Some(e),
                    near,
                    Some(at),
                );
            }
        }
    }
}

/// The attacks on one triggerer (§3.4 step 6): no attacker, at the item.
fn attacks_on(world: &mut World, e: Entity, attacks: &[CompiledAttack], who: Triggerer) {
    use crate::sim::weapons::attack::{Hit, attack_character, attack_item};
    let at = crate::sim::effects::item_world_position(world, e);
    for a in attacks {
        let hit = Hit {
            attack: a,
            multiplier: 1.0,
            attacker: None,
            source: Some(e),
            penetration: 0.0,
            dt: STEP,
        };
        match who {
            Triggerer::Character(c) => {
                attack_character(world, &hit, c, at);
            }
            Triggerer::Item(i) => {
                attack_item(world, &hit, i, at);
            }
            Triggerer::Submarine(s) => {
                let r = crate::sim::walls::RangedDamage {
                    position: at,
                    range: a.def.damage_range,
                    damage: a.def.structure_damage * STEP,
                    attacker: None,
                    ignored_subs: Vec::new(),
                    distance_falloff: true,
                    create_projectiles: false,
                    emit_particles: a.def.emit_structure_damage_particles,
                };
                crate::sim::walls::ranged_damage(world, &r);
                let chars = world
                    .resource::<crate::sim::EntityOrder>()
                    .characters
                    .clone();
                for c in chars {
                    if world.get::<Ragdoll>(c).and_then(|r| r.sub) == Some(s) {
                        attack_character(world, &hit, c, at);
                    }
                }
            }
        }
    }
}

/// The forces on one triggerer (§3.4 step 6, §3.5).
fn forces_on(world: &mut World, e: Entity, t: &Trigger, who: Triggerer) {
    let (scale, flips, rotation) = placement(world, e);
    let Some((_, item_pos)) = item_space_position(world, e) else {
        return;
    };
    // (body, max extent in m, multiplier)
    let mut bodies: Vec<(BodyHandle, f32, f32)> = Vec::new();
    match who {
        Triggerer::Character(c) => {
            let Some(rd) = world.get::<Ragdoll>(c) else {
                return;
            };
            let Some(physics) = world.get_resource::<Physics>() else {
                return;
            };
            let solver = physics.0.solver();
            let Some(col) = rd.collider() else {
                return;
            };
            let Some(cb) = solver.body(col.body) else {
                return;
            };
            if cb.body_type() != BodyType::Dynamic {
                return;
            }
            let collider_mass = cb.mass();
            if cb.is_enabled() {
                bodies.push((
                    col.body,
                    crate::sim::weapons::attack::shape_extent(col.width, col.height, col.radius),
                    1.0,
                ));
            }
            for l in &rd.limbs {
                let m = if rd.mass > 0.0 {
                    l.mass / rd.mass * collider_mass
                } else {
                    0.0
                };
                bodies.push((
                    l.body,
                    crate::sim::weapons::attack::shape_extent(l.width, l.height, l.radius),
                    m,
                ));
            }
        }
        Triggerer::Item(i) => {
            if let Some(b) = world
                .get::<crate::sim::weapons::Weapon>(i)
                .and_then(|w| w.body)
            {
                let extent = body_extent(world, b.handle);
                bodies.push((b.handle, extent, 1.0));
            }
        }
        Triggerer::Submarine(s) => {
            if let Some(b) = world
                .get_resource::<Physics>()
                .and_then(|p| p.0.submarine_body(s))
            {
                let extent = body_extent(world, b);
                bodies.push((b, extent, 1.0));
            }
        }
    }
    let Some(mut physics) = world.get_resource_mut::<Physics>() else {
        return;
    };
    let solver = physics.0.solver_mut();
    for (b, extent, multiplier) in bodies {
        let Some(body) = solver.body(b) else {
            continue;
        };
        let p = body.position();
        let mass = body.mass();
        let d = [
            item_pos[0] - p.x * SIM_TO_DISPLAY,
            item_pos[1] - p.y * SIM_TO_DISPLAY,
        ];
        let Some(mut f) = t.force_on(d, extent, scale, flips, rotation, multiplier) else {
            continue;
        };
        if mass < 1.0 {
            f = [f[0] * mass, f[1] * mass];
        }
        crate::sim::characters::ragdoll::apply_capped_force(
            solver,
            b,
            Vec2::new(f[0], f[1]),
            t.max_velocity,
        );
    }
}

/// The max extent (m) of a body's first fixture: circle radius, polygon
/// farthest vertex.
pub(crate) fn body_extent(world: &World, b: BodyHandle) -> f32 {
    let Some(physics) = world.get_resource::<Physics>() else {
        return 0.0;
    };
    let solver = physics.0.solver();
    let Some(f) = solver
        .body(b)
        .and_then(|b| b.fixtures().first().copied())
        .and_then(|f| solver.fixture(f))
    else {
        return 0.0;
    };
    match f.shape() {
        Shape::Circle(c) => c.radius,
        Shape::Polygon(p) => p.vertices().iter().map(|v| v.length()).fold(0.0, f32::max),
        _ => 0.0,
    }
}

/// The trigger's own inputs after the generic ones (§3.7).
pub(crate) fn signal(world: &mut World, e: Entity, index: usize, name: &str, value: &str) {
    let num = || crate::sim::power::math::parse_signal_f32(value);
    let flag = || match value.trim().to_ascii_lowercase().as_str() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    };
    match name {
        "set_force" => {
            if let Some(v) = num() {
                with(world, e, index, |t| t.force = v);
            }
        }
        "set_distancebasedforce" => {
            if let Some(v) = flag() {
                with(world, e, index, |t| t.distance_based = v);
            }
        }
        "set_forcefluctuation" => {
            if let Some(v) = flag() {
                with(world, e, index, |t| t.force_fluctuation = v);
            }
        }
        "set_forcefluctuationstrength" => {
            if let Some(v) = num() {
                with(world, e, index, |t| {
                    t.fluctuation_strength = v.clamp(0.0, 1.0)
                });
            }
        }
        "set_forcefluctuationfrequency" => {
            if let Some(v) = num() {
                with(world, e, index, |t| t.fluctuation_frequency = v.max(0.01));
            }
        }
        "set_forcefluctuationinterval" => {
            if let Some(v) = num() {
                with(world, e, index, |t| t.fluctuation_interval = v.max(0.01));
            }
        }
        _ => {}
    }
}

/// The trigger's state for debugging and tests.
#[derive(Debug, Clone, PartialEq)]
pub struct TriggerSnapshot {
    /// Component index.
    pub component: usize,
    /// Active flag.
    pub active: bool,
    /// `TriggerActive`.
    pub trigger_active: bool,
    /// Characters in the set (game ids).
    pub characters: Vec<crate::EntityId>,
    /// Current fluctuation.
    pub fluctuation: f32,
}

impl crate::sim::Simulation {
    /// The trigger components of an item in component order.
    pub fn trigger_states(&self, id: crate::EntityId) -> Vec<TriggerSnapshot> {
        let world = self.world();
        let Some(e) = super::entity_of(world, id) else {
            return Vec::new();
        };
        let Some(parts) = world.get::<MiscParts>(e) else {
            return Vec::new();
        };
        parts
            .0
            .iter()
            .filter_map(|s| match &s.kind {
                MiscKind::Trigger(t) => Some(TriggerSnapshot {
                    component: s.component,
                    active: t.active,
                    trigger_active: t.trigger_active,
                    characters: t
                        .triggerers
                        .iter()
                        .filter_map(|w| match w {
                            Triggerer::Character(c) => super::gid(world, *c),
                            _ => None,
                        })
                        .collect(),
                    fluctuation: t.fluctuation,
                }),
                _ => None,
            })
            .collect()
    }
}
