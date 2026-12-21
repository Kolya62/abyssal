// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Placing a linked sub at its docking port while the submarine records
//! load: which parent port, which own port, and where the child goes so
//! that the two ports sit exactly at the docked distance. The docking
//! itself happens when the simulation is built (`super::build`).
//!
//! Rules: `docs/specs/docking-port.md` §2.4 (with §2.2 and §4.1 on the
//! records); `docs/specs/submarine-format.md` §3.7 step 4.

use abyssal_content::prefabs::MapPrefabs;

use super::rules::{self, DirInput, DockingDef, DoorCandidate, ForceDir};
use crate::entities::{EntityKind, MapEntity};
use crate::{EntityId, Rect, Submarine, World};

/// The `DockingPort` data of an item record, with its component index.
pub fn port_def(e: &MapEntity, prefabs: &MapPrefabs) -> Option<(usize, DockingDef)> {
    let EntityKind::Item(item) = &e.kind else {
        return None;
    };
    let prefab = prefabs.items.get(item.prefab)?;
    let k = prefab
        .components
        .iter()
        .position(|c| c.name.eq_ignore_ascii_case("dockingport"))?;
    let saved = item.components.get(k).and_then(Option::as_ref);
    Some((k, DockingDef::parse(&prefab.components[k].element, saved)))
}

/// The prefab sprite size × prefab scale of an item (the door search box).
fn prefab_size(e: &MapEntity, prefabs: &MapPrefabs) -> [f32; 2] {
    match &e.kind {
        EntityKind::Item(i) => prefabs
            .items
            .get(i.prefab)
            .map_or([0.0; 2], |p| [p.size[0] * p.scale, p.size[1] * p.scale]),
        _ => [0.0; 2],
    }
}

/// The hulls a gap rect links in one submarine (`hull-water.md` §4.3: the
/// two probe points just outside the rect, first hull in list order).
fn gap_hulls<'a>(sub: &'a Submarine, gap: &Rect, horizontal: bool) -> Vec<&'a MapEntity> {
    let (a, b) = if horizontal {
        let y = (gap.y - gap.h / 2) as f32;
        ([(gap.x - 1) as f32, y], [(gap.x + gap.w + 1) as f32, y])
    } else {
        let x = (gap.x + gap.w / 2) as f32;
        ([x, (gap.y + 1) as f32], [x, (gap.y - gap.h - 1) as f32])
    };
    let at = |p: [f32; 2]| {
        sub.entities.iter().find(|e| {
            matches!(e.kind, EntityKind::Hull(_)) && {
                let r = e.rect;
                r.x as f32 <= p[0]
                    && p[0] <= (r.x + r.w) as f32
                    && r.bottom() as f32 <= p[1]
                    && p[1] <= r.y as f32
            }
        })
    };
    at(a).into_iter().chain(at(b)).collect()
}

/// §4.1 rule 4 on the records: sign(door − largest hull of the door's gap)
/// on the port's axis, when the port has a door whose gap has links.
fn door_sign(
    sub: &Submarine,
    port: &MapEntity,
    def: &DockingDef,
    prefabs: &MapPrefabs,
) -> Option<i32> {
    let doors: Vec<(&MapEntity, DoorCandidate)> = sub
        .entities
        .iter()
        .filter_map(|e| {
            let EntityKind::Item(i) = &e.kind else {
                return None;
            };
            let door = prefabs.items.get(i.prefab)?.door.as_ref()?;
            Some((
                e,
                DoorCandidate {
                    position: e.rect.center(),
                    hatch: door.horizontal,
                    linked: port.links.contains(&e.id),
                },
            ))
        })
        .collect();
    let list: Vec<DoorCandidate> = doors.iter().map(|(_, d)| *d).collect();
    let k = rules::find_door(
        port.rect.center(),
        def.horizontal,
        prefab_size(port, prefabs),
        &list,
    )?;
    let door = doors[k].0;
    let gap = door.links.iter().find_map(|id| {
        sub.entity(*id).and_then(|g| match &g.kind {
            EntityKind::Gap(gap) => Some((g.rect, gap.horizontal)),
            _ => None,
        })
    })?;
    let hulls = gap_hulls(sub, &gap.0, gap.1);
    let mut best: Option<&MapEntity> = None;
    for h in hulls {
        let v = h.rect.w as f32 * h.rect.h as f32;
        if best.is_none_or(|b| v > b.rect.w as f32 * b.rect.h as f32) {
            best = Some(h);
        }
    }
    let hull = best?;
    let d = door.rect.center();
    let c = hull.rect.center();
    Some(rules::sign(rules::axis(
        def.horizontal,
        [d[0] - c[0], d[1] - c[1]],
    )))
}

/// The direction inputs of a port record.
fn dir_input(
    sub: &Submarine,
    port: &MapEntity,
    def: &DockingDef,
    prefabs: &MapPrefabs,
) -> DirInput {
    let c = port.rect.center();
    DirInput {
        force: def.force,
        dir: 0,
        door_sign: door_sign(sub, port, def, prefabs),
        position: [sub.position[0] + c[0], sub.position[1] + c[1]],
        sub_position: Some(sub.position),
    }
}

/// Height of a sub's hull bounds (its "docked borders" without docked
/// subs, used by the fallback placement below the parent).
fn border_height(sub: &Submarine) -> f32 {
    crate::physics::hull_bounds(sub).map_or(0.0, |r| r.h as f32)
}

/// §2.4 for the linked sub `child` of `parent` whose placeholder links
/// `linked_to`: moves the child and records the two ports for docking.
pub fn place_linked(
    world: &mut World,
    parent: usize,
    child: usize,
    linked_to: &[EntityId],
    prefabs: &MapPrefabs,
) {
    let own_hint = world
        .submarines
        .get(child)
        .and_then(|s| s.docked_at_load)
        .map(|(_, p)| p);
    if let Some(s) = world.submarines.get_mut(child) {
        s.docked_at_load = None;
    }
    let Some(parent_sub) = world.submarines.get(parent) else {
        return;
    };
    // Step 1: the first linked entity of the placeholder that is a port.
    let Some((parent_port, parent_def)) = linked_to.iter().find_map(|id| {
        let e = parent_sub.entity(*id)?;
        port_def(e, prefabs).map(|(_, d)| (e, d))
    }) else {
        return;
    };
    let Some(child_sub) = world.submarines.get(child) else {
        return;
    };
    let parent_input = dir_input(parent_sub, parent_port, &parent_def, prefabs);
    // Step 2: the remapped own port, else the nearest port of the same
    // orientation with a compatible forced direction.
    let hinted = own_hint.and_then(|id| {
        let e = child_sub.entity(id)?;
        port_def(e, prefabs).map(|(_, d)| (e, d))
    });
    let chosen = hinted.or_else(|| {
        let mut best: Option<(f32, &MapEntity, DockingDef)> = None;
        for e in &child_sub.entities {
            let Some((_, d)) = port_def(e, prefabs) else {
                continue;
            };
            if d.horizontal != parent_def.horizontal {
                continue;
            }
            if d.force != ForceDir::None && d.force == parent_def.force {
                continue;
            }
            let c = e.rect.center();
            let w = [child_sub.position[0] + c[0], child_sub.position[1] + c[1]];
            let dist = (w[0] - parent_input.position[0]).hypot(w[1] - parent_input.position[1]);
            if best.as_ref().is_none_or(|(b, _, _)| dist < *b) {
                best = Some((dist, e, d));
            }
        }
        best.map(|(_, e, d)| (e, d))
    });
    let Some((child_port, child_def)) = chosen else {
        return;
    };
    let parent_port_id = parent_port.id;
    let child_port_id = child_port.id;
    // Step 4: the parent port already holds another linked sub.
    let taken = world
        .submarines
        .iter()
        .any(|s| s.docked_at_load.is_some_and(|(p, _)| p == parent_port_id));
    if taken {
        let below = border_height(parent_sub) / 2.0 + border_height(child_sub) / 2.0;
        let p = parent_sub.position;
        if let Some(s) = world.submarines.get_mut(child) {
            s.position = [p[0], p[1] - below];
        }
        return;
    }
    // Step 5: place at the docked offset (the child's dir is reset to 0
    // first, step 3).
    let child_input = dir_input(child_sub, child_port, &child_def, prefabs);
    let dir = rules::direction(&child_input, Some(&parent_input), child_def.horizontal);
    let offset = rules::offset_from(
        child_def.horizontal,
        dir,
        child_def.docked_distance,
        child_port.scale,
    );
    let local = child_port.rect.center();
    let position = [
        parent_input.position[0] - local[0] - offset[0],
        parent_input.position[1] - local[1] - offset[1],
    ];
    if let Some(s) = world.submarines.get_mut(child) {
        s.position = position;
        s.docked_at_load = Some((parent_port_id, child_port_id));
    }
}
