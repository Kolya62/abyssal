// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The `Scanner` component: it runs while its item hangs on a wall.
//!
//! Rules: `docs/specs/missions.md` §7.10 ("The scanner").

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::item::ItemPrefab;
use abyssal_xml::values;
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use super::ai::items::{entity_of, id_of};
use super::ai::targets::AiTarget;
use super::effects::{PropBags, Target, Value};
use super::hud::{ProgressKey, ProgressRequest, request_progress};
use super::interaction::{ItemInteract, reach};
use super::{EntityOrder, ItemRef, STEP, Simulation};
use crate::EntityId;

/// How fast a running scanner gets louder for creatures.
const NOISE_SPEED: f32 = 2.0;

/// A scanner of the round.
#[derive(Component, Debug, Clone, PartialEq)]
pub struct Scanner {
    component: usize,
    /// `scanduration` (s).
    pub duration: f32,
    /// `scanradius` (px).
    pub radius: f32,
    /// `alwaysdisplayprogressbar`, or a mission wants to see it.
    show: bool,
    always_show: bool,
    /// Seconds it ran.
    pub timer: f32,
}

impl Scanner {
    fn of(p: &ItemPrefab) -> Option<Self> {
        let (component, c) = p
            .components
            .iter()
            .enumerate()
            .find(|(_, c)| c.name.eq_ignore_ascii_case("scanner"))?;
        let number = |name: &str| {
            let v = c.element.attr(name)?;
            values::parse_f32(v.trim()).ok()
        };
        let always_show = c
            .element
            .attr("alwaysdisplayprogressbar")
            .and_then(|v| values::parse_bool(v).ok())
            .unwrap_or(true);
        Some(Self {
            component,
            duration: number("scanduration").unwrap_or(1.0),
            radius: number("scanradius").unwrap_or(1.0),
            show: always_show,
            always_show,
            timer: 0.0,
        })
    }
}

/// How a scanner stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScannerRun {
    /// It reaches this far (px).
    pub radius: f32,
    /// It runs.
    pub started: bool,
    /// It ran long enough.
    pub completed: bool,
}

#[derive(Resource, Default)]
struct Scanners {
    defs: Vec<Option<Scanner>>,
    items: Vec<Entity>,
}

/// Reads the components and prepares the loaded items.
pub(crate) fn build(world: &mut World, prefabs: &MapPrefabs) {
    world.insert_resource(Scanners {
        defs: prefabs.items.iter().map(|p| Scanner::of(p)).collect(),
        items: Vec::new(),
    });
    for e in world.resource::<EntityOrder>().items.clone() {
        if let Some(prefab) = world.get::<ItemRef>(e).map(|r| r.prefab) {
            item_loaded(world, e, prefab);
        }
    }
}

/// A new item may be a scanner.
pub(crate) fn item_loaded(world: &mut World, e: Entity, prefab: usize) {
    let Some(mut all) = world.get_resource_mut::<Scanners>() else {
        return;
    };
    let Some(def) = all.defs.get(prefab).cloned().flatten() else {
        return;
    };
    all.items.push(e);
    world.entity_mut(e).insert(def);
}

/// One tick of every scanner.
pub(crate) fn update(world: &mut World) {
    let Some(mut all) = world.get_resource_mut::<Scanners>() else {
        return;
    };
    let mut items = std::mem::take(&mut all.items);
    items.retain(|&e| step(world, e));
    if let Some(mut all) = world.get_resource_mut::<Scanners>() {
        all.items = items;
    }
}

/// False when the item is gone.
fn step(world: &mut World, e: Entity) -> bool {
    let Some(mut s) = world.get::<Scanner>(e).cloned() else {
        return false;
    };
    let hangs = world.get::<ItemInteract>(e).is_some_and(|i| i.attached)
        && reach::parent_inventory(world, e).is_none();
    if hangs {
        s.timer += STEP as f32;
        if let Some(mut t) = world.get_mut::<AiTarget>(e)
            && t.fade_out > 0.0
        {
            let louder = NOISE_SPEED * STEP as f32 * (t.max_sound / t.fade_out);
            let sound = t.sound + louder;
            t.set_sound(sound);
        }
        if s.show && s.timer < s.duration {
            show_progress(world, e, s.timer / s.duration);
        }
    } else {
        s.timer = 0.0;
        s.show = s.always_show;
    }
    // Its effects ask for the time (`scantimer`).
    if let Some(mut bags) = world.get_resource_mut::<PropBags>() {
        bags.0.insert(
            (
                Target::Component(e, s.component as u16),
                "scantimer".to_owned(),
            ),
            Value::Float(s.timer),
        );
    }
    if let Some(mut c) = world.get_mut::<Scanner>(e) {
        *c = s;
    }
    true
}

fn show_progress(world: &mut World, e: Entity, progress: f32) {
    let who = super::events::world::controlled(world).and_then(|c| id_of(world, c));
    let (Some(who), Some(id)) = (who, id_of(world, e)) else {
        return;
    };
    let at = super::weapons::item_world_position(world, e);
    let mut request = ProgressRequest::new(who, ProgressKey::Entity(id), at, progress);
    request.text = Some("progressbar.scanning".to_owned());
    request_progress(world, request);
}

impl Simulation {
    /// How a scanner stands; `None` for other items.
    pub fn scanner(&self, item: EntityId) -> Option<ScannerRun> {
        let s = self
            .world()
            .get::<Scanner>(entity_of(self.world(), item)?)?;
        Some(ScannerRun {
            radius: s.radius,
            started: s.timer > 0.0,
            completed: s.timer >= s.duration,
        })
    }

    /// Shows the progress of a running scanner until it is taken off its
    /// wall.
    pub fn show_scan(&mut self, item: EntityId) {
        let world = self.world_mut();
        if let Some(e) = entity_of(world, item)
            && let Some(mut s) = world.get_mut::<Scanner>(e)
        {
            s.show = true;
        }
    }
}
