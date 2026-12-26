// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Read-only facts the sonar display needs: each submarine's outline
//! polygon, the lines and points a ping meets, the noises a passive sonar
//! hears and what jams it.
//! Rules: `docs/specs/machine-interfaces.md` §7.4.1, §7.5, §7.6,
//! `docs/specs/sonar-level-content.md` §3.7, §3.8, §5.

use abyssal_core::collections::{HashMap, HashSet};

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::prefabs::MapPrefabs;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::ai::targets::{AiTarget, AiTargetDefs};
use super::characters::{Character, Ragdoll};
use super::doors::DoorState;
use super::effects::target::{
    character_world_position, entity_position, item_hull, item_world_position, sub_origin,
};
use super::inventory::Inventories;
use super::machines::SonarState;
use super::walls::WallState;
use super::{EntityIndex, EntityOrder, GameId, ItemRef, LocalRect, Physics, Simulation, SubIndex};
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

/// What sonars know of a species.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct SonarSpecies {
    /// No sonar shows it while it is conscious.
    pub hidden: bool,
    /// Sonars notice it from this far (px; 0: not from afar).
    pub distant_range: f32,
    /// Its jamming.
    pub disruption: f32,
}

/// Species by lower-case name; the missing ones are plain.
#[derive(Resource, Debug, Clone, Default)]
struct SonarSpeciesList(HashMap<String, SonarSpecies>);

/// What a ping's echo comes from (`sonar-level-content.md` §5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EchoKind {
    /// The outline of a submarine.
    #[default]
    Outline,
    /// A wall, or an edge of the room the sonar is in.
    Wall,
    /// A closed door.
    Door,
}

/// A line that echoes (world px).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StructureEcho {
    /// First end.
    pub a: [f32; 2],
    /// Second end.
    pub b: [f32; 2],
    /// What it belongs to.
    pub kind: EchoKind,
    /// It is the outline of the submarine the sonar itself is in, which
    /// echoes blurred.
    pub own: bool,
}

/// What a sonar centres on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SonarFrame {
    /// The middle of the display (world px).
    pub centre: [f32; 2],
    /// The submarines it belongs to: its own or its transducers', each with
    /// all that is docked to it. They echo no ping and are drawn as
    /// outlines.
    pub group: Vec<usize>,
}

/// Something heard (`machine-interfaces.md` §7.5): a passive sonar shows
/// what is around it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SonarNoise {
    /// Where it is (world px).
    pub position: [f32; 2],
    /// How far it reaches on a sonar (px).
    pub range: f32,
    /// The sector it goes to: direction (y up) and width (rad); `None`: all
    /// round.
    pub sector: Option<([f32; 2], f32)>,
}

/// Something that jams sonars (`sonar-level-content.md` §3.7).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SonarJammer {
    /// Where it is (world px).
    pub position: [f32; 2],
    /// Strength of the noise around it.
    pub strength: f32,
    /// How much it blanks its direction (creatures: nothing).
    pub mask: f32,
}

/// A creature noticed from afar (`sonar-level-content.md` §3.8).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DistantCreature {
    /// Where it is (world px).
    pub position: [f32; 2],
    /// Its mass.
    pub mass: f32,
    /// It is noticed from this far (px).
    pub range: f32,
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

    /// Tells the sonars about the species.
    pub fn set_sonar_species(&mut self, prefabs: &CharacterPrefabs) {
        let traits = prefabs.species.iter().map(|p| {
            let species = SonarSpecies {
                hidden: p.params.hide_in_sonar,
                distant_range: p.params.distant_sonar_range,
                disruption: p.params.sonar_disruption,
            };
            (p.identifier.to_lowercase(), species)
        });
        let list = SonarSpeciesList(traits.collect());
        self.world_mut().insert_resource(list);
    }

    /// The middle of a sonar's display and the submarines it belongs to
    /// (`machine-interfaces.md` §7.1, §7.4 step 6).
    pub fn sonar_frame(&self, item: EntityId) -> Option<SonarFrame> {
        let world = self.world();
        let e = world.resource::<EntityIndex>().get(item)?;
        let sonar = world.get::<SonarState>(e)?;
        let sub_of = |e: Entity| world.get::<SubIndex>(e).map(|s| s.0);
        let position = |s: usize| self.physics().submarine_world_position(s);
        let connected = |s: usize| {
            world
                .get_resource::<super::docking::DockedSubs>()
                .map_or_else(|| vec![s], |d| d.connected(s))
        };
        if sonar.use_transducers && !sonar.transducers.is_empty() {
            let mut group = Vec::new();
            for t in &sonar.transducers {
                if let Some(s) = sub_of(t.item).filter(|s| !group.contains(s)) {
                    group.extend(connected(s));
                }
            }
            let first = sonar.transducers.iter().find_map(|t| sub_of(t.item));
            let centre = match first.filter(|_| !sonar.center_on_transducers) {
                Some(s) => position(s)?,
                None => {
                    let sum = sonar.transducers.iter().fold([0.0; 2], |sum, t| {
                        let p = item_world_position(world, t.item);
                        [sum[0] + p[0], sum[1] + p[1]]
                    });
                    sum.map(|v| v / sonar.transducers.len() as f32)
                }
            };
            return Some(SonarFrame { centre, group });
        }
        let own = sub_of(e);
        let carried = self.item_draw_state(item).is_some_and(|s| s.has_body);
        let centre = match own.filter(|_| !carried) {
            Some(s) => position(s)?,
            None => item_world_position(world, e),
        };
        let group = own.filter(|_| !sonar.use_transducers).map(connected);
        Some(SonarFrame {
            centre,
            group: group.unwrap_or_default(),
        })
    }

    /// The lines of submarines a ping from `source` can meet within `range`
    /// (`sonar-level-content.md` §4.1 steps 1 and 2, §5): the edges of the
    /// room for a sonar that feels walls and is in one; else every other
    /// submarine's outline, or its walls and closed doors when the ping
    /// starts within its borders or `structures` names it.
    pub fn structure_echoes(
        &self,
        item: EntityId,
        source: [f32; 2],
        range: f32,
        structures: &HashSet<usize>,
    ) -> Vec<StructureEcho> {
        let world = self.world();
        let Some(e) = world.resource::<EntityIndex>().get(item) else {
            return Vec::new();
        };
        let Some(sonar) = world.get::<SonarState>(e) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        let mut add = |a: [f32; 2], b: [f32; 2], kind: EchoKind, own: bool| {
            // The blur of the own outline reaches a little farther.
            if segment_distance(source, a, b) <= range + if own { OWN_BLUR } else { 0.0 } {
                out.push(StructureEcho { a, b, kind, own });
            }
        };
        if sonar.detect_submarine_walls
            && let Some([x, y, w, h]) = self.item_hull_rect(item)
        {
            let c = [[x, y], [x + w, y], [x + w, y - h], [x, y - h]];
            for (a, b) in [(0, 1), (3, 2), (0, 3), (1, 2)] {
                add(c[a], c[b], EchoKind::Wall, false);
            }
            return out;
        }
        let group = match self.sonar_frame(item) {
            Some(f) if !sonar.detect_submarine_walls => f.group,
            _ => Vec::new(),
        };
        let own = world.get::<SubIndex>(e).map(|s| s.0);
        for sub in 0..self.physics().submarine_count() {
            let Some(outline) = self.submarine_outline(sub) else {
                continue;
            };
            if group.contains(&sub) {
                continue;
            }
            let o = sub_origin(world, sub);
            if structures.contains(&sub) || self.within_docked_borders(sub, source) {
                for (a, b, door) in structure_lines(world, sub) {
                    let kind = if door { EchoKind::Door } else { EchoKind::Wall };
                    let at = |p: [f32; 2]| [p[0] + o[0], p[1] + o[1]];
                    add(at(a), at(b), kind, false);
                }
                continue;
            }
            let at = |p: [f32; 2]| p.map(|v| v * SIM_TO_DISPLAY);
            for (i, &p) in outline.iter().enumerate() {
                let (a, b) = (at(p), at(outline[(i + 1) % outline.len()]));
                let a = [a[0] + o[0], a[1] + o[1]];
                let b = [b[0] + o[0], b[1] + o[1]];
                add(a, b, EchoKind::Outline, own == Some(sub));
            }
        }
        out
    }

    /// The point lies in the borders of the submarine or of one docked to
    /// it, outposts left out.
    fn within_docked_borders(&self, sub: usize, p: [f32; 2]) -> bool {
        let world = self.world();
        let outpost = |s: usize| {
            world
                .get_resource::<super::docking::SubTypes>()
                .and_then(|t| t.0.get(s))
                .is_some_and(|t| t.eq_ignore_ascii_case("outpost"))
        };
        let mut group = vec![sub];
        let mut i = 0;
        while i < group.len() {
            for s in self.docked_to(group[i]) {
                if !outpost(s) && !group.contains(&s) {
                    group.push(s);
                }
            }
            i += 1;
        }
        // One rectangle around them all.
        let mut all: Option<[f32; 4]> = None;
        for s in group {
            let Some(b) = self.physics().submarine_borders(s) else {
                continue;
            };
            let o = sub_origin(world, s);
            let (l, t) = (b.x as f32 + o[0], b.y as f32 + o[1]);
            let r = [l, t - b.h as f32, l + b.w as f32, t];
            all = Some(all.map_or(r, |a| {
                [
                    a[0].min(r[0]),
                    a[1].min(r[1]),
                    a[2].max(r[2]),
                    a[3].max(r[3]),
                ]
            }));
        }
        all.is_some_and(|[l, b, r, t]| p[0] >= l && p[0] <= r && p[1] >= b && p[1] <= t)
    }

    /// Everything that makes a noise a sonar hears.
    pub fn sonar_noises(&self) -> Vec<SonarNoise> {
        let world = self.world();
        let order = world.resource::<EntityOrder>();
        let defs = world.get_resource::<AiTargetDefs>();
        let mut out = Vec::new();
        for &e in order.characters.iter().chain(&order.items) {
            let Some(t) = world.get::<AiTarget>(e) else {
                continue;
            };
            if t.sound <= 0.0 || !t.sound.is_finite() || species(world, e).hidden {
                continue;
            }
            let multiplier = world
                .get::<ItemRef>(e)
                .and_then(|r| defs?.items.get(r.prefab)?.as_ref())
                .map_or(1.0, |d| d.sound_on_sonar_multiplier);
            let Some(position) = entity_position(world, e) else {
                continue;
            };
            out.push(SonarNoise {
                position,
                range: t.sound * multiplier,
                sector: (t.sector < std::f32::consts::TAU).then_some((t.sector_dir, t.sector)),
            });
        }
        out
    }

    /// The creatures and items within `radius` that jam a sonar at
    /// `centre`. Level objects are in [`Simulation::sonar_objects`].
    pub fn sonar_jammers(&self, centre: [f32; 2], radius: f32) -> Vec<SonarJammer> {
        let world = self.world();
        let order = world.resource::<EntityOrder>();
        let defs = world.get_resource::<AiTargetDefs>();
        let mut out = Vec::new();
        for &e in order.characters.iter().chain(&order.items) {
            let Some(t) = world.get::<AiTarget>(e) else {
                continue;
            };
            let mask = world
                .get::<ItemRef>(e)
                .and_then(|r| defs?.items.get(r.prefab)?.as_ref())
                .map_or(0.0, |d| d.sonar_disruption);
            let strength = if conscious(world, e) {
                species(world, e).disruption
            } else {
                mask
            };
            if strength <= 0.0 || t.is_indetectable() {
                continue;
            }
            let Some(p) = entity_position(world, e) else {
                continue;
            };
            if (p[0] - centre[0]).hypot(p[1] - centre[1]) <= radius {
                out.push(SonarJammer {
                    position: p,
                    strength,
                    mask,
                });
            }
        }
        out
    }

    /// The creatures a sonar notices from afar.
    pub fn distant_creatures(&self) -> Vec<DistantCreature> {
        let world = self.world();
        let characters = &world.resource::<EntityOrder>().characters;
        characters
            .iter()
            .filter_map(|&e| {
                let s = plain_species(world, e)?;
                let rd = world.get::<Ragdoll>(e)?;
                let enabled = world.get::<Character>(e)?.enabled;
                let shown = enabled && !s.hidden && rd.hull.is_none() && conscious(world, e);
                (shown && s.distant_range > 0.0).then_some(DistantCreature {
                    position: character_world_position(world, e)?,
                    mass: rd.mass,
                    range: s.distant_range,
                })
            })
            .collect()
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
            if rd.hull.is_some()
                || world.get::<super::Disabled>(c).is_some()
                || species(world, c).hidden
                || world
                    .get::<AiTarget>(c)
                    .is_some_and(AiTarget::is_indetectable)
            {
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

/// How far the outline of the sonar's own submarine is blurred (px).
const OWN_BLUR: f32 = 500.0;

/// The character is there and neither dead nor unconscious.
fn conscious(world: &World, e: Entity) -> bool {
    world
        .get::<Character>(e)
        .is_some_and(|c| c.alive && !c.incapacitated)
}

/// The sonar traits of a character's species, whatever its state.
fn plain_species(world: &World, e: Entity) -> Option<SonarSpecies> {
    let name = world.get::<Character>(e)?.species.to_lowercase();
    world
        .get_resource::<SonarSpeciesList>()?
        .0
        .get(&name)
        .copied()
}

/// The sonar traits that count now: the hiding ones show once they are out
/// cold.
pub(crate) fn species(world: &World, e: Entity) -> SonarSpecies {
    let s = plain_species(world, e).unwrap_or_default();
    let own = world.get::<super::scripting::Concealment>(e);
    let hidden = own.and_then(|c| c.in_sonar).unwrap_or(s.hidden);
    SonarSpecies {
        hidden: hidden && conscious(world, e),
        ..s
    }
}

/// The lines of a submarine's walls and closed doors (sub-local px): first
/// end, second end, door (`sonar-level-content.md` §5.2).
fn structure_lines(world: &World, sub: usize) -> Vec<([f32; 2], [f32; 2], bool)> {
    let order = world.resource::<EntityOrder>();
    let line = |r: crate::Rect, horizontal: bool| {
        let c = r.center();
        if horizontal {
            ([r.x as f32, c[1]], [(r.x + r.w) as f32, c[1]])
        } else {
            ([c[0], r.y as f32], [c[0], (r.y - r.h) as f32])
        }
    };
    let mut out = Vec::new();
    for &s in &order.structures {
        let Some(w) = world.get::<WallState>(s).filter(|w| w.sub == sub) else {
            continue;
        };
        let g = &w.geometry;
        let (a, b) = line(g.rect, g.horizontal);
        let turn = if g.flipped[0] == g.flipped[1] {
            -g.rotation
        } else {
            g.rotation
        };
        let c = g.rect.center();
        let (sin, cos) = turn.sin_cos();
        let turned = |p: [f32; 2]| {
            let d = [p[0] - c[0], p[1] - c[1]];
            [
                c[0] + d[0] * cos - d[1] * sin,
                c[1] + d[0] * sin + d[1] * cos,
            ]
        };
        out.push((turned(a), turned(b), false));
    }
    for &i in &order.items {
        if world.get::<SubIndex>(i).map(|s| s.0) != Some(sub) {
            continue;
        }
        let (Some(d), Some(r)) = (world.get::<DoorState>(i), world.get::<LocalRect>(i)) else {
            continue;
        };
        if !d.open {
            let (a, b) = line(r.0, d.horizontal);
            out.push((a, b, true));
        }
    }
    out
}

/// Distance from a point to a segment.
fn segment_distance(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let d = [b[0] - a[0], b[1] - a[1]];
    let len = d[0] * d[0] + d[1] * d[1];
    let t = if len > 0.0 {
        (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (a[0] + d[0] * t - p[0]).hypot(a[1] + d[1] * t - p[1])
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
