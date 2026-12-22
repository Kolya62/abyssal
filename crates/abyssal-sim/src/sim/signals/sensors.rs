// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Sensors: motion, water, oxygen and smoke detectors.
//! Rules: `docs/specs/signal-components.md` §21–§24.
//!
//! The world queries a sensor needs (its hull's water and oxygen, nearby
//! fires, moving characters) are gathered by [`gather`] before the
//! sensor's state is borrowed, so the update itself is pure.

use abyssal_core::random::{MtRandom, range_f32};
use abyssal_xml::values::parse_serialized_bool;
use bevy_ecs::prelude::{Entity, World};

use super::Signal;
use super::logic::{BuildCx, DT, Logic, Out, Outs, fresh};
use crate::sim::characters::{self, Ragdoll, SIM_TO_DISPLAY};
use crate::sim::effects::target::{item_hull, item_local_position};
use crate::sim::effects::triggers::item_in_water;
use crate::sim::fire::HullFires;
use crate::sim::power::math::{nclamp, parse_serialized_f32};
use crate::sim::water::{GapState, HullState};
use crate::sim::{EntityIndex, EntityOrder, LocalRect};

// Matches original behaviour: sensor constants of §21–§24.
const WATER_SWITCH_DELAY: f32 = 1.0;
const HIGH_PRESSURE: f32 = 5.0;
const LOW_OXYGEN: i32 = 35;
const SMOKE_INTERVAL: f32 = 1.0;
const SMOKE_MIN_RANGE: f32 = 500.0;
const SMOKE_SEARCH_DEPTH: u32 = 10;
const MOTION_MAX_RANGE: f32 = 1000.0;
const MOTION_MIN_SEARCH: f32 = 500.0;
const MOTION_DEFAULT_INTERVAL: f32 = 0.1;

/// Motion sensor target flags (§21).
pub mod target {
    /// Humans.
    pub const HUMAN: u32 = 1;
    /// Monsters.
    pub const MONSTER: u32 = 2;
    /// Walls.
    pub const WALL: u32 = 4;
    /// Pets.
    pub const PET: u32 = 8;
    /// Submarines.
    pub const SUBMARINE: u32 = 16;
    /// Outposts.
    pub const OUTPOST: u32 = 32;
    /// `Any`.
    pub const ANY: u32 = HUMAN | MONSTER | WALL | PET;
}

/// A hull as the sensors read it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HullInfo {
    /// Water volume.
    pub water: f32,
    /// Hull volume.
    pub volume: f32,
    /// Hull width.
    pub width: f32,
    /// Water surface (sub-local Y).
    pub surface: f32,
    /// Oxygen volume.
    pub oxygen: f32,
    /// Lethal pressure.
    pub lethal: f32,
}

impl HullInfo {
    fn of(h: &HullState) -> Self {
        Self {
            water: h.water,
            volume: h.volume(),
            width: h.rect.w as f32,
            surface: h.surface,
            oxygen: h.oxygen,
            lethal: h.lethal,
        }
    }

    fn water_percentage(&self) -> f32 {
        self.water / self.volume * 100.0
    }

    /// The percentage a detector reports: 0 for less than one pixel.
    fn shown_percentage(&self) -> i32 {
        if self.water / self.width <= 1.0 {
            0
        } else {
            nclamp(self.water_percentage().ceil(), 0.0, 100.0) as i32
        }
    }

    fn oxygen_percentage(&self) -> f32 {
        if self.volume <= 0.0 {
            100.0
        } else {
            self.oxygen / self.volume * 100.0
        }
    }
}

/// World facts a sensor's update reads, gathered by [`gather`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Env {
    /// The hull the sensor is in now (`None` = outside any hull).
    pub hull: Option<HullInfo>,
    /// Water detector: the item's centre is in water, or it is outside.
    pub submerged: bool,
    /// Water detector: the bottom of the item's rect (sub-local Y).
    pub bottom: f32,
    /// Smoke detector: a fire is in range (only when it checks this tick).
    pub fire: Option<bool>,
    /// Motion sensor: motion detected (only when it checks this tick).
    pub motion: Option<bool>,
}

/// Water detector (§22).
#[derive(Debug, Clone, PartialEq)]
pub struct WaterDetector {
    /// `Output`.
    pub output: String,
    /// `FalseOutput`.
    pub false_output: String,
    /// In water.
    pub in_water: bool,
    /// Switch delay (s).
    pub switch_delay: f32,
}

impl WaterDetector {
    pub(crate) fn new() -> Self {
        Self {
            output: "1".into(),
            false_output: "0".into(),
            in_water: false,
            switch_delay: 0.0,
        }
    }

    pub(crate) fn apply(&mut self, name: &str, value: &str) {
        match name {
            "output" => self.output = value.to_owned(),
            "falseoutput" => self.false_output = value.to_owned(),
            _ => {}
        }
    }

    pub(crate) fn update(&mut self, dt: f32, env: &Env, outs: &mut Outs) {
        if self.switch_delay > 0.0 {
            self.switch_delay -= dt;
        } else {
            // A film of less than one pixel wets nothing but what it covers.
            let wet = env.submerged
                || env
                    .hull
                    .is_some_and(|h| h.shown_percentage() > 0 && h.surface > env.bottom);
            if wet != self.in_water {
                self.in_water = wet;
                self.switch_delay = WATER_SWITCH_DELAY;
            }
        }
        let text = if self.in_water {
            &self.output
        } else {
            &self.false_output
        };
        if !text.is_empty() {
            outs.push(fresh("signal_out", text.clone(), None));
        }
        if let Some(h) = env.hull {
            outs.push(fresh("water_%", h.shown_percentage().to_string(), None));
        }
        let high = env.hull.is_none_or(|h| h.lethal > HIGH_PRESSURE);
        outs.push(fresh("high_pressure", if high { "1" } else { "0" }, None));
    }
}

/// Oxygen detector (§23): nothing outside a hull.
pub(crate) fn oxygen_update(env: &Env, outs: &mut Outs) {
    let Some(h) = env.hull else {
        return;
    };
    let o = h.oxygen_percentage() as i32;
    outs.push(fresh("signal_out", o.to_string(), None));
    outs.push(fresh(
        "low_oxygen",
        if o <= LOW_OXYGEN { "1" } else { "0" },
        None,
    ));
}

/// Smoke detector (§24).
#[derive(Debug, Clone, PartialEq)]
pub struct SmokeDetector {
    /// `Output`.
    pub output: String,
    /// `FalseOutput`.
    pub false_output: String,
    /// Check timer (s).
    pub timer: f32,
    /// Fire in range at the last check.
    pub fire: bool,
}

impl SmokeDetector {
    pub(crate) fn new() -> Self {
        Self {
            output: "1".into(),
            false_output: "0".into(),
            timer: 0.0,
            fire: false,
        }
    }

    pub(crate) fn apply(&mut self, name: &str, value: &str) {
        match name {
            "output" => self.output = value.to_owned(),
            "falseoutput" => self.false_output = value.to_owned(),
            _ => {}
        }
    }

    fn checks_now(&self) -> bool {
        self.timer - DT <= 0.0
    }

    pub(crate) fn update(&mut self, dt: f32, env: &Env, outs: &mut Outs) {
        self.timer -= dt;
        if self.timer <= 0.0 {
            self.fire = env.fire.unwrap_or(false);
            self.timer = SMOKE_INTERVAL;
        }
        let text = if self.fire {
            &self.output
        } else {
            &self.false_output
        };
        if !text.is_empty() {
            outs.push(fresh("signal_out", text.clone(), None));
        }
    }
}

/// Motion sensor (§21).
#[derive(Debug, Clone, PartialEq)]
pub struct MotionSensor {
    /// Item flipped horizontally (mirrors the offset).
    pub flipped_x: bool,
    /// `Target` flags.
    pub target: u32,
    /// `TargetCharacters` (species, groups or tags).
    pub target_characters: Vec<String>,
    /// `IgnoreDead`.
    pub ignore_dead: bool,
    /// `RangeX`, `RangeY`.
    pub range: [f32; 2],
    /// `DetectOffset`.
    pub offset: [f32; 2],
    /// `UpdateInterval` (s).
    pub interval: f32,
    /// `Output`.
    pub output: String,
    /// `FalseOutput`.
    pub false_output: String,
    /// `MinimumVelocity` (m/s).
    pub min_velocity: f32,
    /// `DetectOwnMotion`.
    pub detect_own_motion: bool,
    /// Detected at the last check.
    pub detected: bool,
    /// Detection timer (s).
    pub timer: f32,
}

impl MotionSensor {
    pub(crate) fn new(cx: &BuildCx<'_>) -> Self {
        Self {
            flipped_x: cx.item.flipped[0],
            target: target::ANY,
            target_characters: Vec::new(),
            ignore_dead: false,
            range: [0.0; 2],
            offset: [0.0; 2],
            interval: MOTION_DEFAULT_INTERVAL,
            output: "1".into(),
            false_output: "0".into(),
            min_velocity: 0.0,
            detect_own_motion: true,
            detected: false,
            timer: 0.0,
        }
    }

    pub(crate) fn apply(&mut self, name: &str, value: &str) {
        let f = || parse_serialized_f32(value);
        match name {
            "target" => match parse_targets(value) {
                Some(t) => self.target = t,
                None => tracing::error!(value, "invalid motion sensor Target, value kept"),
            },
            "targetcharacters" => self.target_characters = split_target_characters(value),
            "ignoredead" => self.ignore_dead = parse_serialized_bool(value),
            "rangex" => {
                if let Some(v) = f() {
                    self.range[0] = nclamp(v, 0.0, MOTION_MAX_RANGE);
                }
            }
            "rangey" => {
                if let Some(v) = f() {
                    self.range[1] = nclamp(v, 0.0, MOTION_MAX_RANGE);
                }
            }
            // Legacy prefab attribute: both ranges.
            "range" => {
                if let Some(v) = f() {
                    let v = nclamp(v, 0.0, MOTION_MAX_RANGE);
                    self.range = [v, v];
                }
            }
            "detectoffset" => {
                if let Ok([x, y]) = abyssal_xml::values::parse_vec2(value) {
                    self.offset = [
                        nclamp(x, -self.range[0], self.range[0]),
                        nclamp(y, -self.range[1], self.range[1]),
                    ];
                }
            }
            "updateinterval" => {
                if let Some(v) = f() {
                    self.interval = v;
                }
            }
            "output" => self.output = value.to_owned(),
            "falseoutput" => self.false_output = value.to_owned(),
            "minimumvelocity" => {
                if let Some(v) = f() {
                    self.min_velocity = v;
                }
            }
            "detectownmotion" => self.detect_own_motion = parse_serialized_bool(value),
            "onlyhumans" if parse_serialized_bool(value) => self.target = target::HUMAN,
            _ => {}
        }
    }

    pub(crate) fn loaded(&mut self) {}

    /// The random start timer (unsynced stream, §21).
    pub(crate) fn init(&mut self, rng: &mut MtRandom) {
        self.timer = range_f32(rng, 0.0, self.interval);
    }

    fn checks_now(&self) -> bool {
        self.timer - DT <= 0.0
    }

    pub(crate) fn update(&mut self, dt: f32, env: &Env, outs: &mut Outs) {
        let text = if self.detected {
            &self.output
        } else {
            &self.false_output
        };
        if !text.is_empty() {
            let mut signal = Signal::new(text.clone());
            signal.step = 1;
            outs.push(Out {
                connection: "state_out".into(),
                signal,
            });
        }
        self.timer -= dt;
        if self.timer > 0.0 {
            return;
        }
        self.timer = self.interval;
        self.detected = env.motion.unwrap_or(false);
    }
}

/// `Target` text (§21): the enum parse ignoring case — comma-separated
/// flag names with white space around them, or decimal numbers (also
/// inside the list); the values are OR-ed. `None` for invalid text.
fn parse_targets(value: &str) -> Option<u32> {
    const NAMES: [(&str, u32); 7] = [
        ("human", target::HUMAN),
        ("monster", target::MONSTER),
        ("wall", target::WALL),
        ("pet", target::PET),
        ("submarine", target::SUBMARINE),
        ("outpost", target::OUTPOST),
        ("any", target::ANY),
    ];
    let mut flags = 0u32;
    for part in value.split(',') {
        let p = part.trim();
        let v = match NAMES.iter().find(|(n, _)| p.eq_ignore_ascii_case(n)) {
            Some((_, v)) => *v,
            // The flags' underlying type is a 32-bit signed integer.
            None => super::text::parse_int(p)? as u32,
        };
        flags |= v;
    }
    Some(flags)
}

/// `TargetCharacters` (§21): split on `,`, each entry trimmed; a blank
/// value lists nothing.
fn split_target_characters(value: &str) -> Vec<String> {
    if value.trim().is_empty() {
        return Vec::new();
    }
    value.split(',').map(|s| s.trim().to_owned()).collect()
}

/// Gathers the world facts the update of `kind` needs.
pub(crate) fn gather(world: &World, entity: Entity, kind: &Logic) -> Env {
    // Where the item is now: it may have been moved, or put up elsewhere.
    let hull_info = || {
        item_hull(world, entity)
            .and_then(|h| world.get::<HullState>(h))
            .map(HullInfo::of)
    };
    match kind {
        Logic::Water(_) => {
            let height = world.get::<LocalRect>(entity).map_or(0, |r| r.0.h);
            let y = item_local_position(world, entity).map_or(0.0, |p| p[1]);
            Env {
                hull: hull_info(),
                submerged: item_in_water(world, entity),
                bottom: y - height as f32 / 2.0,
                ..Env::default()
            }
        }
        Logic::Oxygen => Env {
            hull: hull_info(),
            ..Env::default()
        },
        Logic::Smoke(s) => Env {
            fire: s.checks_now().then(|| fire_in_range(world, entity)),
            ..Env::default()
        },
        Logic::Motion(m) => Env {
            motion: m.checks_now().then(|| motion_detected(world, entity, m)),
            ..Env::default()
        },
        _ => Env::default(),
    }
}

/// §24: a fire in the item's hull or the hulls connected to it through open
/// gaps (search depth 10) whose range box, widened to max(2 × damage range,
/// 500), contains the item; never while the item is in water.
fn fire_in_range(world: &World, item: Entity) -> bool {
    let (Some(hull), Some(position)) = (item_hull(world, item), item_local_position(world, item))
    else {
        return false;
    };
    if item_in_water(world, item) {
        return false;
    }
    let mut set = vec![hull];
    let mut counter = 0u32;
    visit_hulls(world, hull, &mut counter, &mut set);
    set.iter().any(|&hull| {
        let (Some(fires), Some(h)) = (world.get::<HullFires>(hull), world.get::<HullState>(hull))
        else {
            return false;
        };
        fires.real.iter().any(|f| {
            let margin = (2.0 * f.damage_range()).max(SMOKE_MIN_RANGE);
            f.in_range_box(position, margin, h.top())
        })
    })
}

fn visit_hulls(world: &World, hull: Entity, counter: &mut u32, set: &mut Vec<Entity>) {
    if *counter > SMOKE_SEARCH_DEPTH {
        return;
    }
    let Some(h) = world.get::<HullState>(hull) else {
        return;
    };
    for &g in &h.gaps {
        let Some(gap) = world.get::<GapState>(g) else {
            continue;
        };
        if gap.open_value() <= 0.0 {
            continue;
        }
        for &other in gap.links.iter().take(2) {
            if !set.contains(&other) {
                set.push(other);
                *counter += 1;
                visit_hulls(world, other, counter, set);
            }
        }
    }
}

/// The detection rectangle (§21 step 3.2): integer corner and size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DetectRect {
    /// Corner x.
    pub x: i32,
    /// Corner y.
    pub y: i32,
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
}

impl DetectRect {
    /// Overlaps another rectangle (corner and size, y up).
    fn meets(&self, x: i32, y: i32, w: i32, h: i32) -> bool {
        x < self.x + self.w && self.x < x + w && y < self.y + self.h && self.y < y + h
    }

    /// A line crosses one of its sides.
    fn crossed_by(&self, a: [f32; 2], b: [f32; 2]) -> bool {
        let (l, r) = (self.x as f32, (self.x + self.w) as f32);
        let (lo, hi) = (self.y as f32, (self.y + self.h) as f32);
        let side = |p: [f32; 2], q: [f32; 2], x: [f32; 2]| {
            (q[0] - p[0]) * (x[1] - p[1]) - (q[1] - p[1]) * (x[0] - p[0])
        };
        [
            ([l, lo], [r, lo]),
            ([l, hi], [r, hi]),
            ([l, lo], [l, hi]),
            ([r, lo], [r, hi]),
        ]
        .into_iter()
        .any(|(c, d)| side(a, b, c) * side(a, b, d) <= 0.0 && side(c, d, a) * side(c, d, b) <= 0.0)
    }

    /// The rectangle around `centre` with half sizes `range`.
    pub fn around(centre: [f32; 2], range: [f32; 2]) -> Self {
        Self {
            x: (centre[0] - range[0]) as i32,
            y: (centre[1] - range[1]) as i32,
            w: (2.0 * range[0]) as i32,
            h: (2.0 * range[1]) as i32,
        }
    }

    /// The circle–rectangle test of §21: half sizes by integer division,
    /// the centre from them, then the axis and corner checks.
    pub fn touches_circle(&self, p: [f32; 2], r: f32) -> bool {
        let (hw, hh) = (self.w / 2, self.h / 2);
        let cx = (self.x + hw) as f32;
        let cy = (self.y + hh) as f32;
        let (hw, hh) = (hw as f32, hh as f32);
        let dx = (p[0] - cx).abs();
        let dy = (p[1] - cy).abs();
        if dx > hw + r || dy > hh + r {
            return false;
        }
        if dx <= hw || dy <= hh {
            return true;
        }
        let (ex, ey) = (dx - hw, dy - hh);
        ex * ex + ey * ey <= r * r
    }
}

/// Maximum extent of a body shape in sim units (§21): circle radius,
/// (vertical) capsule half height plus radius, horizontal capsule half
/// width plus radius, rectangle half diagonal. Shapes are stored as
/// (width, height, radius) with the unused sizes 0.
pub fn max_extent(width: f32, height: f32, radius: f32) -> f32 {
    if radius > 0.0 {
        if width > 0.0 && height <= 0.0 {
            width / 2.0 + radius
        } else {
            height / 2.0 + radius
        }
    } else {
        ((width / 2.0) * (width / 2.0) + (height / 2.0) * (height / 2.0)).sqrt()
    }
}

/// §21 step 3: the detection tests in order, stopping at the first hit.
fn motion_detected(world: &World, item: Entity, m: &MotionSensor) -> bool {
    // Where the item is now: a sensor can fly (flak bolts) or be carried.
    let item_position = crate::sim::weapons::item_world_position(world, item);
    let offset_x = if m.flipped_x {
        -m.offset[0]
    } else {
        m.offset[0]
    };
    let centre = [item_position[0] + offset_x, item_position[1] + m.offset[1]];
    let rect = DetectRect::around(centre, m.range);
    own_motion(world, item, m)
        || something_solid(world, item, m, item_position, &rect)
        || characters_hit(world, m, centre, &rect)
}

/// §21 steps 3.3–3.4: a sensor on the outside of a submarine notices level
/// walls while the submarine moves, and submarines it moves against.
fn something_solid(
    world: &World,
    item: Entity,
    m: &MotionSensor,
    at: [f32; 2],
    rect: &DetectRect,
) -> bool {
    if m.target & (target::WALL | target::SUBMARINE | target::OUTPOST) == 0
        || item_hull(world, item).is_some()
    {
        return false;
    }
    let (Some(sub), Some(physics)) = (
        world.get::<crate::sim::SubIndex>(item).map(|s| s.0),
        world.get_resource::<crate::sim::Physics>(),
    ) else {
        return false;
    };
    let own = physics.0.submarine_velocity(sub);
    let runtime = world
        .get_resource::<crate::sim::level::LevelState>()
        .and_then(|l| l.runtime.as_ref());
    if (own.x.abs() > m.min_velocity || own.y.abs() > m.min_velocity)
        && let Some(runtime) = runtime
    {
        let near = runtime.cells_near(at, 1);
        let touched = near.cells.iter().any(|c| {
            let edges = &near.edges[c.edges.clone()];
            surrounds(edges, at) || edges.iter().any(|e| rect.crossed_by(e[0], e[1]))
        });
        if touched {
            return true;
        }
    }
    let kind = |s: usize| {
        crate::sim::events::world::submarine_type(world, s)
            .map_or_else(String::new, str::to_lowercase)
    };
    let walls = &world.resource::<EntityOrder>().structures;
    (0..physics.0.submarine_count()).any(|s| {
        if s == sub {
            return false;
        }
        if m.target & target::WALL == 0 {
            let kind = kind(s);
            let outpost = kind == "outpost" || kind == "outpostmodule";
            let vessel = kind == "player" || kind == "aicontrolled";
            if (outpost && m.target & target::OUTPOST == 0)
                || (vessel && m.target & target::SUBMARINE == 0)
            {
                return false;
            }
        }
        let v = own - physics.0.submarine_velocity(s);
        if v.x.abs() < m.min_velocity && v.y.abs() < m.min_velocity {
            return false;
        }
        let o = crate::sim::weapons::sub_origin(world, s);
        walls.iter().any(|&w| {
            world
                .get::<crate::sim::WallState>(w)
                .filter(|x| x.sub == s)
                .and_then(|_| world.get::<LocalRect>(w))
                // Matches original behaviour: the wall counts one height
                // above its place.
                .is_some_and(|r| {
                    let x = (r.0.x as f32 + o[0]) as i32;
                    let y = (r.0.y as f32 + o[1]) as i32;
                    rect.meets(x, y, r.0.w, r.0.h)
                })
        })
    })
}

/// A point lies inside a closed outline.
fn surrounds(edges: &[[[f32; 2]; 2]], p: [f32; 2]) -> bool {
    let mut inside = false;
    for [a, b] in edges {
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            inside = !inside;
        }
    }
    inside
}

/// §21 step 3.1: the item's own body moves.
fn own_motion(world: &World, item: Entity, m: &MotionSensor) -> bool {
    if !m.detect_own_motion {
        return false;
    }
    let Some(physics) = world.get_resource::<crate::sim::Physics>() else {
        return false;
    };
    let body = world
        .get::<crate::sim::weapons::Weapon>(item)
        .and_then(|w| w.body.map(|b| b.handle))
        .or_else(|| physics.0.body(world.get::<crate::sim::GameId>(item)?.0));
    body.and_then(|b| physics.0.solver().body(b))
        .is_some_and(|b| {
            let v = b.linear_velocity();
            b.is_enabled() && (v.x.abs() > m.min_velocity || v.y.abs() > m.min_velocity)
        })
}

/// §21 step 3.5: the sensor reacts to characters of this kind.
fn triggers_on(world: &World, m: &MotionSensor, e: Entity, species: &str, alive: bool) -> bool {
    if !alive && m.ignore_dead {
        return false;
    }
    let needed = if crate::sim::talents::is_pet(world, e) {
        target::PET
    } else if species.eq_ignore_ascii_case("human") {
        target::HUMAN
    } else {
        target::MONSTER
    };
    m.target & needed != 0
        && (m.target_characters.is_empty()
            || m.target_characters
                .iter()
                .any(|t| t.eq_ignore_ascii_case(species)))
}

/// A motion sensor wired straight to the door would react to the character
/// (`ai-pathfinding.md` §4.8).
pub(crate) fn door_sensor_triggers(world: &World, door: Entity, character: Entity) -> bool {
    let Some(ch) = world.get::<characters::Character>(character) else {
        return false;
    };
    let sensor = || {
        let net = world.get_resource::<crate::sim::power::PowerNet>()?;
        let item = net.item_index(world.get::<crate::sim::GameId>(door)?.0)?;
        for (i, _) in net
            .connections()
            .iter()
            .enumerate()
            .filter(|(_, c)| c.item == item)
        {
            for (_, other) in net.far_ends(crate::sim::power::ConnId(i as u32)) {
                let found = net
                    .items()
                    .get(other)
                    .and_then(|o| world.get::<super::logic::LogicParts>(o.entity))
                    .and_then(|l| {
                        l.0.iter().find_map(|s| match &s.kind {
                            Logic::Motion(m) => Some(m),
                            _ => None,
                        })
                    });
                if found.is_some() {
                    return found;
                }
            }
        }
        None
    };
    sensor().is_some_and(|m| triggers_on(world, m, character, &ch.species, ch.alive))
}

/// Room for the difference between a character's position and its collider
/// (px).
const NEARLY: f32 = 200.0;

/// §21 step 3.5: characters with a moving limb touching the detection
/// rectangle. Pets, groups, tags and the "spawned less than 1 s ago" rule
/// need character data that does not exist yet: a character is human when
/// its species is `human`, a monster otherwise, and `TargetCharacters`
/// matches the species name.
fn characters_hit(world: &World, m: &MotionSensor, centre: [f32; 2], rect: &DetectRect) -> bool {
    if m.target & (target::HUMAN | target::MONSTER | target::PET) == 0 {
        return false;
    }
    let window = [
        (2.0 * m.range[0]).max(MOTION_MIN_SEARCH),
        (2.0 * m.range[1]).max(MOTION_MIN_SEARCH),
    ];
    // Ruins are full of sensors far from everybody: measuring limbs is
    // only worth it when somebody is around.
    let somebody = world
        .resource::<EntityOrder>()
        .characters
        .iter()
        .filter_map(|&e| Some((e, world.get::<characters::Character>(e)?)))
        .filter(|(e, c)| triggers_on(world, m, *e, &c.species, c.alive))
        .any(|(e, _)| {
            crate::sim::ai::conduct::position(world, e)
                .is_none_or(|p| (0..2).all(|k| (p[k] - centre[k]).abs() <= window[k] + NEARLY))
        });
    if !somebody {
        return false;
    }
    let index = world.resource::<EntityIndex>();
    let now = characters::game_time(world);
    let physics = &world.resource::<crate::sim::Physics>().0;
    let min_v2 = m.min_velocity * m.min_velocity;
    for c in characters::snapshot(world) {
        let entity = index.get(c.id);
        if !entity.is_some_and(|e| triggers_on(world, m, e, &c.species, c.alive)) {
            continue;
        }
        // Somebody who has just appeared does not count yet.
        let fresh = entity
            .and_then(|e| world.get::<Ragdoll>(e))
            .is_some_and(|rd| rd.anim.created_at > now - 1.0);
        if fresh {
            continue;
        }
        let p = c.collider.position;
        if (p[0] - centre[0]).abs() > window[0] || (p[1] - centre[1]).abs() > window[1] {
            continue;
        }
        let ragdoll = entity.and_then(|e| world.get::<Ragdoll>(e));
        for limb in &c.limbs {
            if limb.severed {
                continue;
            }
            let body = ragdoll.and_then(|r| r.limbs.get(limb.index));
            let speed2 = body
                .and_then(|l| physics.solver().body(l.body))
                .map_or(0.0, |b| {
                    let v = b.linear_velocity();
                    v.x * v.x + v.y * v.y
                });
            if speed2 < min_v2 {
                continue;
            }
            let extent =
                body.map_or(0.0, |l| max_extent(l.width, l.height, l.radius)) * SIM_TO_DISPLAY;
            if rect.touches_circle(limb.body.position, extent) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sensor_finds_rock_and_walls_in_its_field() {
        let field = DetectRect::around([0.0, 0.0], [100.0, 50.0]);
        // An edge that passes through both sides, one inside, one beside it.
        assert!(field.crossed_by([-500.0, 0.0], [500.0, 10.0]));
        assert!(!field.crossed_by([-10.0, 0.0], [10.0, 0.0]));
        assert!(!field.crossed_by([-500.0, 80.0], [500.0, 80.0]));
        assert!(field.meets(90, 40, 50, 50) && !field.meets(100, 0, 50, 50));
        let rock = [
            [[-10.0, -10.0], [10.0, -10.0]],
            [[10.0, -10.0], [0.0, 10.0]],
            [[0.0, 10.0], [-10.0, -10.0]],
        ];
        assert!(surrounds(&rock, [0.0, 0.0]) && !surrounds(&rock, [9.0, 9.0]));
    }

    #[test]
    fn target_parse() {
        assert_eq!(parse_targets("Any"), Some(target::ANY));
        assert_eq!(
            parse_targets("human, Monster"),
            Some(target::HUMAN | target::MONSTER)
        );
        assert_eq!(parse_targets(" SUBMARINE "), Some(target::SUBMARINE));
        assert_eq!(parse_targets("17"), Some(target::HUMAN | target::SUBMARINE));
        assert_eq!(
            parse_targets("Human, 32"),
            Some(target::HUMAN | target::OUTPOST)
        );
        assert_eq!(parse_targets("Fish"), None);
        assert_eq!(parse_targets(""), None);
    }

    #[test]
    fn target_characters_split() {
        assert_eq!(split_target_characters(""), Vec::<String>::new());
        assert_eq!(split_target_characters("  "), Vec::<String>::new());
        assert_eq!(
            split_target_characters(" crawler , Mudraptor"),
            vec!["crawler".to_owned(), "Mudraptor".to_owned()]
        );
    }

    #[test]
    fn extents() {
        assert_eq!(max_extent(0.0, 0.0, 0.5), 0.5);
        assert_eq!(max_extent(0.0, 1.0, 0.25), 0.75);
        assert_eq!(max_extent(2.0, 0.0, 0.25), 1.25);
        assert_eq!(max_extent(6.0, 8.0, 0.0), 5.0);
    }

    #[test]
    fn circle_rectangle() {
        // Width 7 → half width 3 (integer division): centre x = 3.
        let r = DetectRect {
            x: 0,
            y: 0,
            w: 7,
            h: 10,
        };
        assert_eq!(
            DetectRect::around([5.5, 5.0], [3.6, 5.0]),
            DetectRect {
                x: 1,
                y: 0,
                w: 7,
                h: 10
            }
        );
        // Inside on one axis band.
        assert!(r.touches_circle([3.0, 14.0], 4.0));
        assert!(!r.touches_circle([3.0, 14.1], 4.0));
        assert!(r.touches_circle([10.0, 5.0], 4.0));
        assert!(!r.touches_circle([10.5, 5.0], 4.0));
        // Corner region: distance to (6, 10) is 5.
        assert!(r.touches_circle([9.0, 14.0], 5.0));
        assert!(!r.touches_circle([9.0, 14.0], 4.9));
    }
}
