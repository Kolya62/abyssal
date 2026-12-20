// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Read-only facts the sonar display needs: each submarine's outline
//! polygon and the point blip sources outside the hulls.
//! Rules: `docs/specs/machine-interfaces.md` §7.4.1, §7.6.

use abyssal_content::prefabs::MapPrefabs;
use bevy_ecs::prelude::{Resource, World};

use super::characters::Ragdoll;
use super::effects::target::{character_world_position, item_hull, sub_origin};
use super::inventory::Inventories;
use super::{EntityIndex, EntityOrder, GameId, ItemRef, Physics, Simulation};
use crate::physics::SIM_TO_DISPLAY;
use crate::{EntityId, EntityKind};

/// Sonar facts built with the simulation.
#[derive(Resource, Debug, Clone, Default)]
pub struct SonarFacts {
    /// Outline per submarine (sim units, sub-relative, clockwise from the
    /// leftmost point); `None` for a sub without hulls.
    pub outlines: Vec<Option<Vec<[f32; 2]>>>,
    /// `sonarsize` per item prefab.
    pub sonar_size: Vec<f32>,
    /// Per item prefab: its first `ItemContainer` hides its items.
    pub hides_items: Vec<bool>,
}

/// Gift wrapping of §7.4.1: start at the first point with the smallest x,
/// clockwise (y up); collinear points never replace the candidate. Stops
/// after `points.len() + 1` steps (Abyssal guard, `Err`).
pub fn gift_wrap(points: &[[f32; 2]]) -> Result<Vec<[f32; 2]>, String> {
    let Some(&first) = points.first() else {
        return Ok(Vec::new());
    };
    let mut start = first;
    for &p in &points[1..] {
        if p[0] < start[0] {
            start = p;
        }
    }
    let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4;
    let mut out = Vec::new();
    let mut p = start;
    for _ in 0..=points.len() {
        let mut q = points[0];
        for &r in &points[1..] {
            if near(r, p) {
                continue;
            }
            let cross = (q[0] - p[0]) * (r[1] - p[1]) - (r[0] - p[0]) * (q[1] - p[1]);
            if q == p || cross > 0.0 {
                q = r;
            }
        }
        out.push(p);
        if q == start {
            return Ok(out);
        }
        p = q;
    }
    Err(format!(
        "sub outline: gift wrapping did not close after {} steps",
        points.len() + 1
    ))
}

/// The corners of a wall rect (x, top y, w, h) in §7.4.1 order, rotated by
/// +θ (radians) about the rect centre.
pub fn wall_corners(rect: [f32; 4], theta: f32) -> [[f32; 2]; 4] {
    let [x, y, w, h] = rect;
    let c = [x + w / 2.0, y - h / 2.0];
    let (s, k) = theta.sin_cos();
    [[x, y], [x + w, y], [x, y - h], [x + w, y - h]].map(|p| {
        let d = [p[0] - c[0], p[1] - c[1]];
        [c[0] + d[0] * k - d[1] * s, c[1] + d[0] * s + d[1] * k]
    })
}

/// Builds the outlines (§7.4.1) and the item facts.
pub fn build(world: &mut World, records: &crate::World, prefabs: &MapPrefabs) {
    let mut facts = SonarFacts {
        sonar_size: prefabs.items.iter().map(|p| p.sonar_size).collect(),
        hides_items: prefabs
            .items
            .iter()
            .map(|p| p.inventory.containers.first().is_none_or(|c| c.hide_items))
            .collect(),
        ..SonarFacts::default()
    };
    for sub in &records.submarines {
        let has_hulls = sub
            .entities
            .iter()
            .any(|e| matches!(e.kind, EntityKind::Hull(_)));
        if !has_hulls {
            facts.outlines.push(None);
            continue;
        }
        let mut points = Vec::new();
        for e in &sub.entities {
            let EntityKind::Structure(s) = &e.kind else {
                continue;
            };
            if !prefabs.structures.get(s.prefab).is_some_and(|p| p.body) {
                continue;
            }
            let r = e.rect;
            let theta = super::walls::rotation_from_degrees(s.rotation);
            points.extend(wall_corners(
                [r.x as f32, r.y as f32, r.w as f32, r.h as f32],
                theta,
            ));
        }
        if points.is_empty() {
            // Matches original behaviour: §7.4.1 fallback triangle.
            points = vec![[-1.0, 1.0], [1.0, 1.0], [0.0, -1.0]];
        }
        let outline = match gift_wrap(&points) {
            Ok(o) => o,
            Err(e) => {
                tracing::error!("{}: {e}", sub.name);
                Vec::new()
            }
        };
        facts.outlines.push(Some(
            outline
                .into_iter()
                .map(|p| [p[0] / SIM_TO_DISPLAY, p[1] / SIM_TO_DISPLAY])
                .collect(),
        ));
    }
    world.insert_resource(facts);
}

/// An explosion the client sonars react to (`sonar-level-content.md` §7).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SonarExplosion {
    /// Tick it happened on.
    pub tick: u64,
    /// Centre (world px).
    pub position: [f32; 2],
    /// Attack range.
    pub range: f32,
    /// Structure or item damage > 0.
    pub damaging: bool,
    /// EMP strength.
    pub emp: f32,
}

/// Recent explosions (the last 2 s) for the sonar display.
#[derive(Resource, Debug, Clone, Default)]
pub struct SonarExplosions(pub Vec<SonarExplosion>);

/// Records an explosion for the sonars (client display).
pub(crate) fn record_explosion(
    world: &mut World,
    position: [f32; 2],
    range: f32,
    damaging: bool,
    emp: f32,
) {
    let tick = world.get_resource::<super::TickCount>().map_or(0, |t| t.0);
    let mut list = world.get_resource_or_insert_with(SonarExplosions::default);
    list.0.retain(|e| e.tick + 120 > tick);
    list.0.push(SonarExplosion {
        tick,
        position,
        range,
        damaging,
        emp,
    });
}

/// A point blip source outside the hulls (§7.6), before the ping's
/// strength is applied.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SonarSource {
    /// World position (px, y up).
    pub position: [f32; 2],
    /// Exact length of the random offset (0 = none).
    pub offset: f32,
    /// Fade before the clamp to [0.1, ping strength].
    pub fade: f32,
    /// Blip scale (already clamped).
    pub scale: f32,
    /// The display-radius pre-check (characters and limbs).
    pub radius_check: bool,
}

impl Simulation {
    /// The outline of submarine `sub` (§7.4.1): sim units, sub-relative,
    /// clockwise from the leftmost point; `None` without hulls.
    pub fn submarine_outline(&self, sub: usize) -> Option<&[[f32; 2]]> {
        self.world()
            .get_resource::<SonarFacts>()?
            .outlines
            .get(sub)?
            .as_deref()
    }

    /// Explosions recorded after tick `since` (`sonar-level-content.md` §7).
    pub fn sonar_explosions_since(&self, since: u64) -> Vec<SonarExplosion> {
        self.world()
            .get_resource::<SonarExplosions>()
            .map(|l| l.0.iter().filter(|e| e.tick > since).copied().collect())
            .unwrap_or_default()
    }

    /// Point blip sources outside every hull (§7.6): characters (one per
    /// simplified body, else one per enabled limb) and sonar-visible
    /// items.
    pub fn sonar_sources(&self) -> Vec<SonarSource> {
        let world = self.world();
        let order = world.resource::<EntityOrder>();
        let mut out = Vec::new();
        let physics = world.get_resource::<Physics>();
        for &c in &order.characters {
            let Some(rd) = world.get::<Ragdoll>(c) else {
                continue;
            };
            if rd.hull.is_some() || world.get::<super::Disabled>(c).is_some() {
                continue;
            }
            if rd.simple_physics {
                let Some(p) = character_world_position(world, c) else {
                    continue;
                };
                let m = rd.mass;
                out.push(SonarSource {
                    position: p,
                    offset: 0.0,
                    fade: m,
                    scale: (m * 0.03).clamp(0.1, 2.0),
                    radius_check: true,
                });
                continue;
            }
            let Some(physics) = physics else { continue };
            let o = rd.sub.map_or([0.0; 2], |s| sub_origin(world, s));
            for l in &rd.limbs {
                let Some(b) = physics.0.solver().body(l.body) else {
                    continue;
                };
                let pos = b.position();
                if !b.is_enabled() || (pos.x == 0.0 && pos.y == 0.0) {
                    continue;
                }
                let mass = b.mass();
                out.push(SonarSource {
                    position: [pos.x * SIM_TO_DISPLAY + o[0], pos.y * SIM_TO_DISPLAY + o[1]],
                    offset: mass / 10.0,
                    fade: mass,
                    scale: (mass * 0.1).clamp(0.1, 2.0),
                    radius_check: true,
                });
            }
        }
        let Some(facts) = world.get_resource::<SonarFacts>() else {
            return out;
        };
        let store = world.get_resource::<Inventories>();
        let index = world.resource::<EntityIndex>();
        for &i in &order.items {
            let Some(prefab) = world.get::<ItemRef>(i).map(|r| r.prefab) else {
                continue;
            };
            let size = facts.sonar_size.get(prefab).copied().unwrap_or(0.0);
            if size <= 0.0 || item_hull(world, i).is_some() {
                continue;
            }
            let Some(id) = world.get::<GameId>(i).map(|g| g.0) else {
                continue;
            };
            // In no inventory, or held (equipped), or in a container whose
            // first ItemContainer shows its items.
            let in_inventory = store.is_some_and(|s| s.parent(id).is_some());
            let visible = match store.and_then(|s| s.container_of(id)) {
                _ if !in_inventory => true,
                None => held(store, id),
                Some(container) => index
                    .get(container)
                    .and_then(|ce| world.get::<ItemRef>(ce))
                    .is_some_and(|r| !facts.hides_items.get(r.prefab).copied().unwrap_or(true)),
            };
            if !visible {
                continue;
            }
            out.push(SonarSource {
                position: super::weapons::item_world_position(world, i),
                offset: size,
                fade: size,
                scale: (size * 0.1).clamp(0.1, 10.0),
                radius_check: false,
            });
        }
        out
    }
}

/// An item in a character's hand slots counts as an active `Holdable`
/// (equipped).
fn held(store: Option<&Inventories>, id: EntityId) -> bool {
    store.is_some_and(|s| s.in_hand_slot(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// §7.4.1 worked example: one wall gives (−1, 0.5), (1, 0.5), (1, −0.5),
    /// (−1, −0.5) in sim units; a second wall standing on it gives 6 or 5
    /// vertices depending on the input order.
    #[test]
    fn worked_example_outlines() {
        let a = wall_corners([-100.0, 50.0, 200.0, 100.0], 0.0);
        let hull = gift_wrap(&a).expect("closes");
        assert_eq!(
            hull,
            vec![
                [-100.0, 50.0],
                [100.0, 50.0],
                [100.0, -50.0],
                [-100.0, -50.0]
            ]
        );
        let b = wall_corners([-100.0, 150.0, 10.0, 100.0], 0.0);
        let after: Vec<[f32; 2]> = a.iter().chain(b.iter()).copied().collect();
        assert_eq!(
            gift_wrap(&after).expect("closes"),
            vec![
                [-100.0, 50.0],
                [-100.0, 150.0],
                [-90.0, 150.0],
                [100.0, 50.0],
                [100.0, -50.0],
                [-100.0, -50.0]
            ]
        );
        let before: Vec<[f32; 2]> = b.iter().chain(a.iter()).copied().collect();
        assert_eq!(
            gift_wrap(&before).expect("closes"),
            vec![
                [-100.0, 150.0],
                [-90.0, 150.0],
                [100.0, 50.0],
                [100.0, -50.0],
                [-100.0, -50.0]
            ]
        );
    }

    #[test]
    fn rotation_is_plus_theta_about_the_centre() {
        let c = wall_corners([0.0, 10.0, 20.0, 10.0], std::f32::consts::FRAC_PI_2);
        // The top-left corner (0, 10) about (10, 5) by +90°: (5, −5) → (5, −5)
        // rotated → (10 − 5, 5 − 10)…
        let d = [c[0][0] - 10.0, c[0][1] - 5.0];
        assert!(
            (d[0] + 5.0).abs() < 1e-4 && (d[1] + 10.0).abs() < 1e-4,
            "{d:?}"
        );
    }
}
