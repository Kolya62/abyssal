// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Things that keep appearing around an item (`EntitySpawnerComponent`):
//! the toxin clouds of a ruin's gas vent, creatures in mods.
//!
//! Rules: `docs/specs/misc-item-components.md` §13.

use std::f32::consts::TAU;

use abyssal_core::random;
use abyssal_xml::Element;
use bevy_ecs::prelude::{Entity, World};

use super::{MiscKind, MiscParts, STEP, attr, bool_attr, f32_attr, vec2_attr};
use crate::sim::ai::{conduct, items};
use crate::sim::characters::Character;
use crate::sim::info::team_of;
use crate::sim::items::RuntimePrefabs;
use crate::sim::signals::{Signal, send_named};
use crate::sim::weapons::SpawnQueue;
use crate::sim::weapons::spawn::{Condition, Place, SpawnRequest};
use crate::sim::{EntityOrder, Unsynced};
use abyssal_content::jobs::Team;

/// An area around the item (§13.1): offset from its centre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Area {
    /// Width and height.
    Rectangle([f32; 2], [f32; 2]),
    /// Radius.
    Circle(f32, [f32; 2]),
}

impl Area {
    fn load(prefab: &Element, saved: Option<&Element>, name: &str) -> Self {
        let of = |part: &str| format!("{name}area{part}");
        let offset = vec2_attr(prefab, saved, &of("offset"), [0.0; 2]);
        let round =
            attr(prefab, saved, &of("shape")).is_some_and(|s| s.eq_ignore_ascii_case("circle"));
        if round {
            Self::Circle(f32_attr(prefab, saved, &of("radius"), 500.0), offset)
        } else {
            Self::Rectangle(vec2_attr(prefab, saved, &of("bounds"), [500.0; 2]), offset)
        }
    }

    /// Is `p` in the area around `item`, made larger by `padding`?
    pub fn contains(&self, item: [f32; 2], p: [f32; 2], padding: f32) -> bool {
        match *self {
            Self::Circle(radius, o) => {
                let d = (p[0] - item[0] - o[0]).hypot(p[1] - item[1] - o[1]);
                d < radius + padding
            }
            Self::Rectangle(size, o) => (0..2).all(|k| {
                let low = item[k] + o[k] - size[k] / 2.0 - padding;
                let high = item[k] + o[k] + size[k] / 2.0 + padding;
                p[k] >= low && p[k] < high
            }),
        }
    }

    /// A random point of the area around `item`.
    // Matches original behaviour: angle and distance are drawn evenly, so
    // points of a circle crowd at its centre.
    fn point(&self, rng: &mut impl random::GameRng, item: [f32; 2]) -> [f32; 2] {
        match *self {
            Self::Circle(radius, o) => {
                let angle = random::range_f32(rng, -TAU, TAU);
                let d = random::range_f32(rng, 0.0, radius);
                [
                    item[0] + o[0] + d * angle.cos(),
                    item[1] + o[1] + d * angle.sin(),
                ]
            }
            Self::Rectangle(size, o) => [0, 1].map(|k| {
                let c = item[k] + o[k];
                random::range_f32(rng, c - size[k] / 2.0, c + size[k] / 2.0)
            }),
        }
    }
}

/// An `EntitySpawnerComponent`.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaSpawner {
    /// Items to choose from (used without species).
    pub items: String,
    /// Species to choose from.
    pub species: String,
    /// Only with the living crew in [`Self::crew_area`].
    pub needs_crew: bool,
    /// Where the crew has to be.
    pub crew_area: Area,
    /// Where things appear.
    pub area: Area,
    /// Seconds between two attempts; both negative: only on a signal.
    pub interval: [f32; 2],
    /// How many at once.
    pub amount: [i32; 2],
    /// How many in all (0: no limit).
    pub maximum: i32,
    /// How many there may be in the area (0: no limit).
    pub maximum_in_area: i32,
    /// Added to the area when they are counted.
    pub padding: f32,
    /// Makes no creatures in a duel without monsters.
    pub fair: bool,
    /// Switched on.
    pub on: bool,
    /// Made so far (not saved).
    pub made: i32,
    timer: f32,
    goal: Option<f32>,
}

impl AreaSpawner {
    /// Reads the component; the saved element wins.
    pub fn load(prefab: &Element, saved: Option<&Element>) -> Self {
        let text = |n: &str| attr(prefab, saved, n).unwrap_or_default().trim().to_owned();
        let whole = |n: &str, d: i32| f32_attr(prefab, saved, n, d as f32) as i32;
        Self {
            items: text("itemidentifier"),
            species: text("speciesname"),
            needs_crew: bool_attr(prefab, saved, "onlyspawnwhencrewinrange", true),
            crew_area: Area::load(prefab, saved, "crew"),
            area: Area::load(prefab, saved, "spawn"),
            interval: vec2_attr(prefab, saved, "spawntimerrange", [10.0, 40.0]),
            amount: vec2_attr(prefab, saved, "spawnamountrange", [1.0, 3.0]).map(|v| v as i32),
            maximum: whole("maximumamount", 8),
            maximum_in_area: whole("maximumamountinarea", 8),
            padding: f32_attr(prefab, saved, "maximumamountrangepadding", 500.0),
            fair: bool_attr(prefab, saved, "affectedbypvpspawnmonsterssetting", false),
            on: bool_attr(prefab, saved, "canspawn", true),
            made: 0,
            timer: 0.0,
            goal: None,
        }
    }
}

fn read(world: &World, e: Entity, index: usize) -> Option<&AreaSpawner> {
    match &world.get::<MiscParts>(e)?.0.get(index)?.kind {
        MiscKind::Spawner(s) => Some(s),
        _ => None,
    }
}

fn with(world: &mut World, e: Entity, index: usize, f: impl FnOnce(&mut AreaSpawner)) {
    if let Some(mut parts) = world.get_mut::<MiscParts>(e)
        && let Some(slot) = parts.0.get_mut(index)
        && let MiscKind::Spawner(s) = &mut slot.kind
    {
        f(s);
    }
}

/// One tick (§13.2).
pub(crate) fn update(world: &mut World, e: Entity, power: Option<usize>, index: usize) {
    let Some(s) = read(world, e, index) else {
        return;
    };
    if s.fair && s.on && !s.species.trim().is_empty() && crate::sim::pvp::no_monsters(world) {
        with(world, e, index, |s| s.on = false);
    }
    let Some(s) = read(world, e, index) else {
        return;
    };
    let (on, interval, goal) = (s.on, s.interval, s.goal);
    if let Some(p) = power {
        send_named(
            world,
            p,
            "state_out",
            Signal::new(if on { "1" } else { "0" }),
        );
    }
    let (low, high) = (interval[0].min(interval[1]), interval[0].max(interval[1]));
    if high < 0.0 {
        return;
    }
    let goal = goal
        .unwrap_or_else(|| random::range_f32(&mut world.resource_mut::<Unsynced>().0, low, high));
    let mut due = false;
    with(world, e, index, |s| {
        s.goal = Some(goal);
        s.timer += STEP;
        due = s.timer > goal;
        if due {
            s.goal = None;
            s.timer = 0.0;
        }
    });
    if due {
        attempt(world, e, index);
    }
}

/// The inputs (§13.3).
pub(crate) fn signal(world: &mut World, e: Entity, index: usize, name: &str, value: &str) {
    let on = value != "0";
    match name {
        "set_state" => with(world, e, index, |s| s.on = on),
        "toggle" if on => with(world, e, index, |s| s.on = !s.on),
        "trigger_in" if on => attempt(world, e, index),
        _ => {}
    }
}

/// May more appear (§13.4)?
fn allowed(world: &World, e: Entity, s: &AreaSpawner, at: [f32; 2]) -> bool {
    let unwanted = s.fair && !s.species.trim().is_empty() && crate::sim::pvp::no_monsters(world);
    if !s.on || unwanted || (s.maximum > 0 && s.made >= s.maximum) {
        return false;
    }
    let order = world.resource::<EntityOrder>();
    let characters = || {
        order.characters.iter().copied().filter(|&c| {
            world
                .get::<Character>(c)
                .is_some_and(|c| c.alive && !c.removed)
        })
    };
    let within = |c: Entity, area: &Area, padding: f32| {
        items::world_pos(world, c).is_some_and(|p| area.contains(at, p, padding))
    };
    if s.needs_crew
        && !characters().any(|c| {
            matches!(team_of(world, c), Team::Team1 | Team::Team2) && within(c, &s.crew_area, 0.0)
        })
    {
        return false;
    }
    if s.maximum_in_area <= 0 {
        return true;
    }
    // Matches original behaviour: the whole attribute is compared, so with
    // a list of several kinds nothing is ever counted.
    let there = if !s.species.is_empty() {
        characters()
            .filter(|&c| {
                world
                    .get::<Character>(c)
                    .is_some_and(|c| c.species.eq_ignore_ascii_case(&s.species))
                    && within(c, &s.area, s.padding)
            })
            .count()
    } else if !s.items.is_empty() {
        let sub = conduct::sub_of(world, e);
        order
            .items
            .iter()
            .filter(|&&i| {
                items::identifier(world, i).is_some_and(|k| k.eq_ignore_ascii_case(&s.items))
                    && conduct::sub_of(world, i) == sub
                    && within(i, &s.area, s.padding)
            })
            .count()
    } else {
        return false;
    };
    there < s.maximum_in_area as usize
}

/// One attempt to make things appear (§13.4).
fn attempt(world: &mut World, e: Entity, index: usize) {
    let (Some(s), Some(at)) = (read(world, e, index).cloned(), items::world_pos(world, e)) else {
        return;
    };
    if !allowed(world, e, &s, at) {
        return;
    }
    let (least, most) = (s.amount[0].min(s.amount[1]), s.amount[0].max(s.amount[1]));
    let creatures = !s.species.is_empty();
    let kinds: Vec<&str> = if creatures { &s.species } else { &s.items }
        .split(',')
        .map(str::trim)
        .filter(|k| !k.is_empty())
        .collect();
    let mut plan = Vec::new();
    {
        let mut unsynced = world.resource_mut::<Unsynced>();
        let rng = &mut unsynced.0;
        let count = random::range_i32(rng, least, most).max(1);
        for _ in 0..count {
            let p = s.area.point(rng, at);
            if let Some(k) = random::random_index(rng, kinds.len()) {
                plan.push((kinds[k], p));
            }
        }
    }
    let sub = conduct::sub_of(world, e);
    for (kind, position) in plan {
        let queued = if creatures {
            crate::sim::spawner::queue_creature(world, kind, position);
            true
        } else {
            queue_item(world, kind, position, sub)
        };
        if queued {
            with(world, e, index, |s| s.made += 1);
        }
    }
}

fn queue_item(world: &mut World, kind: &str, position: [f32; 2], sub: Option<usize>) -> bool {
    let Some(prefab) = world.get_resource::<RuntimePrefabs>().and_then(|l| {
        l.0.iter()
            .position(|p| p.identifier.eq_ignore_ascii_case(kind))
    }) else {
        crate::sim::effects::report(world, format!("item spawner: no item \"{kind}\""));
        return false;
    };
    if let Some(mut queue) = world.get_resource_mut::<SpawnQueue>() {
        queue.spawns.push(SpawnRequest {
            prefab,
            place: Place::World { position, sub },
            condition: Condition::Fraction(1.0),
            user: None,
            launch: None,
            if_full: true,
        });
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(xml: &str) -> AreaSpawner {
        let doc = abyssal_xml::Document::parse(xml).expect("xml");
        AreaSpawner::load(&doc.root, None)
    }

    #[test]
    fn areas_and_defaults() {
        let s = load("<EntitySpawnerComponent/>");
        assert_eq!(s.area, Area::Rectangle([500.0; 2], [0.0; 2]));
        assert_eq!((s.interval, s.amount), ([10.0, 40.0], [1, 3]));
        assert!(s.needs_crew && s.on);
        let s = load(
            r#"<EntitySpawnerComponent spawnareashape="Circle" spawnarearadius="150" spawnareaoffset="10,0" crewareabounds="100,20"/>"#,
        );
        assert_eq!(s.area, Area::Circle(150.0, [10.0, 0.0]));
        assert!(s.area.contains([0.0; 2], [159.0, 0.0], 0.0));
        assert!(!s.area.contains([0.0; 2], [-141.0, 0.0], 0.0));
        assert!(s.area.contains([0.0; 2], [-141.0, 0.0], 5.0));
        assert!(s.crew_area.contains([5.0, 5.0], [54.0, 14.0], 0.0));
        assert!(!s.crew_area.contains([5.0, 5.0], [56.0, 5.0], 0.0));
        let mut rng = random::MtRandom::from_u32(7);
        for _ in 0..200 {
            let p = s.area.point(&mut rng, [100.0, 50.0]);
            assert!(s.area.contains([100.0, 50.0], p, 0.01), "{p:?}");
        }
    }
}
