// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The sprayer: paints the back walls of hulls, or takes paint, dirt and
//! decals off them with a cleaning liquid.
//!
//! Rules: `docs/specs/decals.md` §8.1 (cleaning), §8.3 (the sprayer), §12.2
//! (painting).

use abyssal_content::prefabs::MapPrefabs;
use abyssal_xml::color::parse_color_or_white;
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use super::characters::{Character, Ragdoll};
use super::crew::CrewState;
use super::decals::{self, DecalRegistry, SECTION_SIZE};
use super::interaction::reach::{Spaces, ray};
use super::net::NetAction;
use super::repair_tool::RepairToolEvent;
use super::repair_tool::ray::{hull_at_world, tool_frame};
use super::weapons::{sub_origin, to_world};
use super::{EntityIndex, GameId, HullState, ItemRef, Simulation, hull_paint};
use crate::EntityId;

// Matches original behaviour: component defaults.
const CLEAN_STRENGTH: f32 = 10.0;
const SPRAY_STRENGTH: f32 = 1.0;
/// Time step (s).
const DT: f32 = super::STEP as f32;

/// One sprayer component.
#[derive(Debug, Clone, PartialEq)]
struct Sprayer {
    component: usize,
    range: f32,
    clean_strength: f32,
    spray_strength: f32,
    barrel: [f32; 2],
    /// Colours of the liquids, by lower-case identifier. A liquid whose
    /// colour is fully transparent, or that has none, cleans.
    paints: Vec<(String, [u8; 4])>,
}

/// How many sections a sprayer covers: 0 one, 1 two by two, 2 three by
/// three.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
struct Nozzle(u8);

const WIDEST: u8 = 2;

impl Default for Nozzle {
    fn default() -> Self {
        Self(WIDEST)
    }
}

/// The sprayer components by item prefab.
#[derive(Resource, Debug, Default)]
pub(crate) struct Sprayers(Vec<Option<Sprayer>>);

fn number(el: &abyssal_xml::Element, name: &str, or: f32) -> f32 {
    el.attr(name)
        .and_then(|v| v.trim().parse().ok())
        .filter(|v: &f32| v.is_finite())
        .unwrap_or(or)
}

fn parse(component: usize, el: &abyssal_xml::Element) -> Sprayer {
    let barrel = el.attr("barrelpos").unwrap_or_default();
    let mut barrel = barrel.split(',').map(|v| v.trim().parse().unwrap_or(0.0));
    let paints = el
        .children_named("paintcolors")
        .flat_map(|p| &p.children)
        .filter_map(|p| {
            let item = p.attr("paintitem")?.trim().to_lowercase();
            let color = p.attr("color").map_or([0; 4], parse_color_or_white);
            Some((item, color))
        })
        .collect();
    Sprayer {
        component,
        range: number(el, "range", 0.0),
        clean_strength: number(el, "cleanstrength", CLEAN_STRENGTH),
        spray_strength: number(el, "spraystrength", SPRAY_STRENGTH),
        barrel: [barrel.next().unwrap_or(0.0), barrel.next().unwrap_or(0.0)],
        paints,
    }
}

/// Finds the sprayers among the item prefabs.
pub(crate) fn build(world: &mut World, prefabs: &MapPrefabs) {
    let of = |p: &abyssal_content::prefabs::ItemPrefab| {
        let k = p
            .components
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case("sprayer"))?;
        Some(parse(k, &p.components[k].element))
    };
    world.insert_resource(Sprayers(prefabs.items.iter().map(|p| of(p)).collect()));
}

/// The sections around `(column, row)` a spray of this size reaches, the
/// aimed one first; none outside the hull.
fn pattern(size: u8, [column, row]: [i32; 2], [columns, rows]: [i32; 2]) -> Vec<usize> {
    const AROUND: [(i32, i32); 9] = [
        (0, 0),
        (1, 0),
        (0, 1),
        (1, 1),
        (-1, 0),
        (-1, 1),
        (-1, -1),
        (0, -1),
        (1, -1),
    ];
    let count = match size {
        0 => 1,
        1 => 4,
        _ => AROUND.len(),
    };
    AROUND[..count]
        .iter()
        .map(|&(dx, dy)| (column + dx, row + dy))
        .filter(|&(x, y)| (0..columns).contains(&x) && (0..rows).contains(&y))
        .map(|(x, y)| (y * columns + x) as usize)
        .collect()
}

/// The sprayer component `k` of an item.
fn sprayer(world: &World, item: Entity, k: Option<usize>) -> Option<Sprayer> {
    let prefab = world.get::<ItemRef>(item)?.prefab;
    let s = world.get_resource::<Sprayers>()?.0.get(prefab)?.clone();
    s.filter(|s| k.is_none_or(|k| s.component == k))
}

/// A character uses a sprayer for one tick (§8.3); `None` when the
/// component is none.
pub(crate) fn use_by_character(
    world: &mut World,
    user: Entity,
    item: Entity,
    k: usize,
) -> Option<bool> {
    let s = sprayer(world, item, Some(k))?;
    let mut inside = Vec::new();
    super::effects::contained_items(world, item, false, &mut inside);
    let Some(&liquid) = inside.first() else {
        return Some(true);
    };
    let liquid = super::events::world::item_identifier(world, liquid)
        .unwrap_or_default()
        .to_lowercase();
    let color = s
        .paints
        .iter()
        .find(|(i, _)| *i == liquid)
        .map_or([0; 4], |(_, c)| *c);
    // Only the player's sprayer marks walls; everybody's can be used.
    let own = world.get::<GameId>(user).map(|g| g.0);
    let player = world
        .get_resource::<CrewState>()
        .is_some_and(|c| c.controlled.is_some() && c.controlled == own);
    let aim = player.then(|| aim(world, user, item, &s)).flatten();
    if let Some(a) = &aim {
        mark(world, a, &s, color);
    }
    show(world, user, item, &s, color, aim.is_some());
    Some(true)
}

/// The colour of the liquid in a sprayer (alpha 0: it cleans) and how far it reaches (px); `None` if
/// it is empty.
pub(crate) fn spray_of(world: &World, item: EntityId) -> Option<([u8; 4], f32)> {
    let item = world.get_resource::<EntityIndex>()?.get(item)?;
    let s = sprayer(world, item, None)?;
    let mut inside = Vec::new();
    super::effects::contained_items(world, item, false, &mut inside);
    let liquid = super::events::world::item_identifier(world, *inside.first()?)?.to_lowercase();
    let paint = s.paints.iter().find(|(i, _)| *i == liquid);
    Some((paint.map_or([0; 4], |(_, c)| *c), s.range))
}

/// Paints or cleans the aimed sections for one tick.
fn mark(world: &mut World, a: &Aim, s: &Sprayer, color: [u8; 4]) {
    let share = DT / a.sections.len().max(1) as f32;
    if super::net::actions::asks(world)
        && let Some(hull) = world.get::<GameId>(a.hull).map(|g| g.0)
    {
        let decals = world.get::<decals::HullDecals>(a.hull);
        let under = |d: &decals::Decal| {
            let covers = |s: &usize| d.sections.is_some_and(|r| r.contains(*s));
            color[3] == 0 && a.sections.iter().any(covers)
        };
        let decals = decals.map_or_else(Vec::new, |d| {
            let found = d.list.iter().enumerate().filter(|(_, d)| under(d));
            found.map(|(i, _)| i).collect()
        });
        let stained = NetAction::Stained {
            hull,
            sections: a.sections.clone(),
            decals,
        };
        super::net::actions::note(world, stained);
    }
    if color[3] > 0 {
        hull_paint::paint(world, a.hull, &a.sections, color, s.spray_strength * share);
        return;
    }
    let Some(prefabs) = world
        .get_resource::<DecalRegistry>()
        .map(|r| r.prefabs.clone())
    else {
        return;
    };
    for &section in &a.sections {
        decals::clean_section(world, a.hull, &prefabs, section, -s.clean_strength * share);
    }
}

/// The barrel of a held sprayer: world position and direction.
fn muzzle(world: &World, user: Entity, item: Entity, s: &Sprayer) -> ([f32; 2], f32) {
    let frame = tool_frame(world, item, Some(user));
    let mut barrel = s.barrel;
    let mut angle = 0.0;
    if let Some(a) = frame.rotation {
        let (sin, cos) = a.sin_cos();
        let x = s.barrel[0] * frame.dir;
        barrel = [x * cos - s.barrel[1] * sin, x * sin + s.barrel[1] * cos];
        angle = a;
    }
    if frame.dir < 0.0 {
        angle += std::f32::consts::PI;
    }
    let p = to_world(world, frame.space, frame.position);
    ([p[0] + barrel[0], p[1] + barrel[1]], angle)
}

/// Tells the client what to draw.
fn show(world: &mut World, user: Entity, item: Entity, s: &Sprayer, color: [u8; 4], hits: bool) {
    let (Some(id), Some(prefab), Some(cursor)) = (
        world.get::<GameId>(item).map(|g| g.0),
        world.get::<ItemRef>(item).map(|r| r.prefab),
        world.get::<Character>(user).and_then(|c| c.cursor),
    ) else {
        return;
    };
    let (position, angle) = muzzle(world, user, item, s);
    let far = (cursor[0] - position[0]).hypot(cursor[1] - position[1]);
    super::repair_tool::event(
        world,
        RepairToolEvent::Spray {
            item: id,
            prefab,
            component: s.component,
            position,
            angle,
            // Matches original behaviour: half the range at most.
            distance: far.min(s.range * 0.5),
            hit: hits.then_some(cursor),
            color: [color[0], color[1], color[2]],
        },
    );
}

/// What a sprayer is aimed at.
struct Aim {
    hull: Entity,
    sections: Vec<usize>,
    /// Sections per row of the hull.
    columns: i32,
}

/// §8.3 steps 1 and 2; `None` when no section can be reached.
fn aim(world: &World, user: Entity, item: Entity, s: &Sprayer) -> Option<Aim> {
    let cursor = world.get::<Character>(user)?.cursor?;
    let (muzzle, _) = muzzle(world, user, item, s);
    if (cursor[0] - muzzle[0]).hypot(cursor[1] - muzzle[1]) > s.range {
        return None;
    }
    let shoulder = tool_frame(world, item, Some(user)).aim_source;
    let sub = world.get::<Ragdoll>(user).and_then(|r| r.sub);
    let spaces = Spaces::capture(world);
    let (from, to) = (spaces.to_solver(muzzle, sub), spaces.to_solver(cursor, sub));
    if ray(world, shoulder, from).is_some() || ray(world, from, to).is_some() {
        return None;
    }
    let hull = hull_at_world(world, cursor, None)?;
    let h = world.get::<HullState>(hull)?;
    let origin = sub_origin(world, h.sub);
    let at = [
        cursor[0] - origin[0] - h.rect.x as f32,
        h.rect.y as f32 - (cursor[1] - origin[1]),
    ];
    let cell = at.map(|v| (v / SECTION_SIZE as f32).floor() as i32);
    let size = [h.rect.w / SECTION_SIZE, h.rect.h / SECTION_SIZE];
    if !(0..size[0]).contains(&cell[0]) || !(0..size[1]).contains(&cell[1]) {
        return None;
    }
    let nozzle = world.get::<Nozzle>(item).copied().unwrap_or_default();
    Some(Aim {
        hull,
        sections: pattern(nozzle.0, cell, size),
        columns: size[0],
    })
}

/// The mark a sprayer shows on the wall (`character-hud.md` §13.4).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SprayMark {
    /// Mean centre of the aimed sections (world px).
    pub center: [f32; 2],
    /// Width of a section (px).
    pub section: f32,
    /// Sections across, 1 to 3.
    pub across: u8,
}

impl Simulation {
    /// The sprayer a character holds.
    pub fn held_sprayer(&self, character: EntityId) -> Option<EntityId> {
        let world = self.world();
        let index = world.get_resource::<EntityIndex>()?;
        let held = self.inventories()?.held_items(character);
        held.into_iter().find(|&i| {
            index
                .get(i)
                .is_some_and(|e| sprayer(world, e, None).is_some())
        })
    }

    /// Changes how many sections a sprayer covers (§8.3 step 2), one size
    /// up or down, around the ends.
    pub fn turn_nozzle(&mut self, item: EntityId, up: bool) {
        let world = self.world_mut();
        let Some(e) = world.resource::<EntityIndex>().get(item) else {
            return;
        };
        let now = world.get::<Nozzle>(e).copied().unwrap_or_default().0;
        let sizes = WIDEST + 1;
        let next = (now + if up { 1 } else { WIDEST }) % sizes;
        world.entity_mut(e).insert(Nozzle(next));
    }

    /// Where the sprayer a character holds would mark a wall.
    pub fn spray_mark(&self, character: EntityId) -> Option<SprayMark> {
        let item = self.held_sprayer(character)?;
        let world = self.world();
        let index = world.get_resource::<EntityIndex>()?;
        let (user, item) = (index.get(character)?, index.get(item)?);
        let a = aim(world, user, item, &sprayer(world, item, None)?)?;
        let h = world.get::<HullState>(a.hull)?;
        let origin = sub_origin(world, h.sub);
        let n = a.sections.len() as f32;
        let sum = a.sections.iter().fold([0.0; 2], |sum, &i| {
            let (x, y) = (i as i32 % a.columns, i as i32 / a.columns);
            [sum[0] + x as f32 + 0.5, sum[1] + y as f32 + 0.5]
        });
        let size = SECTION_SIZE as f32;
        Some(SprayMark {
            center: [
                origin[0] + h.rect.x as f32 + sum[0] / n * size,
                origin[1] + h.rect.y as f32 - sum[1] / n * size,
            ],
            section: size,
            across: world.get::<Nozzle>(item).copied().unwrap_or_default().0 + 1,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spray_covers_the_sections_of_its_size_inside_the_hull() {
        let hull = [5, 4];
        assert_eq!(pattern(0, [2, 1], hull), [7]);
        assert_eq!(pattern(1, [2, 1], hull), [7, 8, 12, 13]);
        assert_eq!(pattern(2, [2, 1], hull), [7, 8, 12, 13, 6, 11, 1, 2, 3]);
        assert_eq!(pattern(2, [0, 0], hull), [0, 1, 5, 6]);
        assert_eq!(pattern(2, [4, 3], hull), [19, 18, 13, 14]);
    }

    #[test]
    fn liquids_have_colours() {
        let doc = r#"<Sprayer range="300" cleanstrength="50" spraystrength="6" barrelpos="34,8">
            <PaintColors>
              <PaintColor paintitem="Solvent" color="200,200,200,0"/>
              <PaintColor paintitem="Blue" color="0,0,128,180"/>
            </PaintColors></Sprayer>"#;
        let el = abyssal_xml::Document::parse(doc).expect("xml").root;
        let s = parse(2, &el);
        let paints = [
            ("solvent".to_owned(), [200, 200, 200, 0]),
            ("blue".to_owned(), [0, 0, 128, 180]),
        ];
        assert_eq!(s.paints, paints);
        assert_eq!((s.range, s.clean_strength), (300.0, 50.0));
        assert_eq!((s.spray_strength, s.barrel), (6.0, [34.0, 8.0]));
    }
}
