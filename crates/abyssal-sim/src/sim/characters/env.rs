// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the ragdoll pass reads from the rest of the world: hulls, gaps,
//! submarine frames and the static structures characters stand on.
//!
//! Rules: docs/specs/ragdoll.md §6.2 (structures in the floor ray), §7.1
//! (hull surfaces and gaps), §7.4 (gap flow forces), §8.2 (structures in
//! the collision handlers), §12.1 (hull lookup in world space).
//!
//! The pass works on a copy taken at its start: nothing it does changes
//! hulls or gaps except the water-entry waves, which are queued and applied
//! after it (no ragdoll step reads wave velocities, so the result is the
//! same as applying them at once).

use abyssal_core::collections::{HashMap, HashSet};

use bevy_ecs::entity::{EntityHashMap, EntityHashSet};

use abyssal_content::prefabs::{MapPrefabs, StairDirection};
use abyssal_physics::{BodyHandle, Vec2};
use bevy_ecs::prelude::{Entity, Resource};

use crate::entities::{EntityKind, Rect};
use crate::sim::components::{EntityOrder, Physics};
use crate::sim::doors::DoorState;
use crate::sim::having::having;
use crate::sim::walls::{BreachGap, WallState};
use crate::sim::water::{GapState, HullState, SubFrames};
use crate::{EntityId, World as Records};

use super::DISPLAY_TO_SIM;

/// What a character can stand on or bump into among the structures.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StructureKind {
    /// A wall (or any non-platform structure with a body).
    Wall,
    /// A platform.
    Platform,
    /// Stairs rising to one side.
    Stairs(StairDirection),
}

/// A structure with a body, in its submarine's hidden space (sim units).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StructureInfo {
    /// Submarine index.
    pub sub: usize,
    /// What it is.
    pub kind: StructureKind,
    /// Top edge of the structure rect (sim, hidden space).
    pub top: f32,
    /// Bottom edge of the structure rect (sim, hidden space).
    pub bottom: f32,
}

/// Static data the character systems need from the loaded submarines.
#[derive(Resource, Debug, Clone, Default)]
pub struct CharacterStatics {
    /// Structures with a body, by game id.
    pub structures: HashMap<EntityId, StructureInfo>,
    /// Game ids of hulls (their fixtures on the submarine bodies carry them).
    pub hulls: HashSet<EntityId>,
}

impl CharacterStatics {
    /// Collects structures and hulls of the loaded submarines.
    pub fn build(records: &Records, prefabs: &MapPrefabs, hidden: &[[f32; 2]]) -> Self {
        let mut out = Self::default();
        for (sub, s) in records.submarines.iter().enumerate() {
            let h = hidden.get(sub).copied().unwrap_or([0.0; 2]);
            for e in &s.entities {
                match &e.kind {
                    EntityKind::Hull(_) => {
                        out.hulls.insert(e.id);
                    }
                    EntityKind::Structure(st) => {
                        let Some(p) = prefabs.structures.get(st.prefab) else {
                            continue;
                        };
                        let kind = if p.is_stairs() {
                            StructureKind::Stairs(p.stair_direction)
                        } else if p.body {
                            if p.platform {
                                StructureKind::Platform
                            } else {
                                StructureKind::Wall
                            }
                        } else {
                            continue;
                        };
                        out.structures.insert(
                            e.id,
                            StructureInfo {
                                sub,
                                kind,
                                top: (h[1] + e.rect.y as f32) * DISPLAY_TO_SIM,
                                bottom: (h[1] + e.rect.bottom() as f32) * DISPLAY_TO_SIM,
                            },
                        );
                    }
                    _ => {}
                }
            }
        }
        out
    }
}

/// One submarine's frames: where its local origin is in world and hidden
/// space, and how fast its body moves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SubSpace {
    /// World position of the local origin (px).
    pub world: [f32; 2],
    /// Hidden position H (px).
    pub hidden: [f32; 2],
    /// Body velocity (m/s).
    pub velocity: Vec2,
}

impl SubSpace {
    /// The submarine's `Position`: hidden → world offset in px
    /// (`physics.md` §6.5).
    pub fn position(&self) -> [f32; 2] {
        [
            self.world[0] - self.hidden[0],
            self.world[1] - self.hidden[1],
        ]
    }

    /// [`Self::position`] in sim units.
    pub fn position_sim(&self) -> Vec2 {
        let p = self.position();
        Vec2::new(p[0] * DISPLAY_TO_SIM, p[1] * DISPLAY_TO_SIM)
    }
}

/// A hull as the ragdoll pass sees it.
#[derive(Debug, Clone)]
pub struct HullInfo {
    /// The hull entity.
    pub entity: Entity,
    /// Submarine index.
    pub sub: usize,
    /// Rect in sub-local px.
    pub rect: Rect,
    /// Simulated surface (sub-local px).
    pub surface: f32,
    /// Water volume.
    pub water: f32,
    /// Volume.
    pub volume: f32,
    /// Water percentage (0…100+).
    pub water_percentage: f32,
    /// Connected gaps (indices into [`Env::gaps`]) in registration order.
    pub gaps: Vec<usize>,
}

/// A gap as the ragdoll pass sees it.
#[derive(Debug, Clone)]
pub struct GapInfo {
    /// Submarine index.
    pub sub: usize,
    /// Rect in sub-local px.
    pub rect: Rect,
    /// Opening in a vertical wall (flow is horizontal).
    pub horizontal: bool,
    /// Open amount as others read it (0 when disabled).
    pub open: f32,
    /// Linked hulls (indices into [`Env::hulls`]).
    pub links: Vec<usize>,
    /// Smoothed flow force (`hull-water.md` §5.3).
    pub smoothed_force: [f32; 2],
    /// A door owns this gap.
    pub has_door: bool,
    /// A breach gap whose wall section is not a hole.
    pub in_intact_wall: bool,
}

impl GapInfo {
    /// Room-to-room: exactly two linked hulls.
    pub fn room_to_room(&self) -> bool {
        self.links.len() == 2
    }
}

/// The world as the ragdoll pass reads it (one copy per pass).
#[derive(Debug, Clone, Default)]
pub struct Env {
    /// Hulls in list order.
    pub hulls: Vec<HullInfo>,
    /// Gaps in list order.
    pub gaps: Vec<GapInfo>,
    /// Submarine frames by load index.
    pub subs: Vec<SubSpace>,
    /// Submarine bodies by load index.
    pub sub_bodies: Vec<Option<BodyHandle>>,
    hull_index: EntityHashMap<usize>,
}

/// The surroundings of the characters outside during a physics step. Rooms
/// and walls are only looked at when somebody touches a submarine, which is
/// rare: most steps never need them.
pub(crate) struct Outside<'a> {
    world: &'a bevy_ecs::world::World,
    places: std::cell::RefCell<Env>,
    env: std::cell::OnceCell<Env>,
    all_holes: std::cell::OnceCell<HashSet<EntityId>>,
}

impl<'a> Outside<'a> {
    /// Before the step: where the submarines are now.
    pub fn new(world: &'a bevy_ecs::world::World, physics: &Physics) -> Self {
        Self {
            world,
            places: std::cell::RefCell::new(Env::submarines(world, physics)),
            env: std::cell::OnceCell::new(),
            all_holes: std::cell::OnceCell::new(),
        }
    }

    /// Everything, as it was before the step.
    pub fn env(&self) -> &Env {
        self.env
            .get_or_init(|| self.places.take().with_rooms(self.world))
    }

    /// The structure's wall sections are all holes.
    pub fn all_holes(&self, structure: EntityId) -> bool {
        let holes = self.all_holes.get_or_init(|| {
            let order = self.world.get_resource::<EntityOrder>();
            order
                .into_iter()
                .flat_map(|o| &o.structures)
                .filter_map(|&e| self.world.get::<WallState>(e))
                .filter(|w| w.all_holes())
                .map(|w| w.id)
                .collect()
        });
        holes.contains(&structure)
    }
}

impl Env {
    /// Only where the submarines are ([`Self::sub_position`]): what a
    /// snapshot needs, without the rooms and gaps.
    pub fn submarines(world: &bevy_ecs::world::World, physics: &Physics) -> Self {
        let frames = world
            .get_resource::<SubFrames>()
            .cloned()
            .unwrap_or_default();
        let count = physics.0.submarine_count().max(frames.world.len());
        let subs = (0..count)
            .map(|i| SubSpace {
                world: physics
                    .0
                    .submarine_world_position(i)
                    .or_else(|| frames.world.get(i).copied())
                    .unwrap_or([0.0; 2]),
                hidden: physics
                    .0
                    .hidden_position(i)
                    .or_else(|| frames.hidden.get(i).copied())
                    .unwrap_or([0.0; 2]),
                velocity: physics.0.submarine_velocity(i),
            })
            .collect();
        let sub_bodies = (0..count).map(|i| physics.0.submarine_body(i)).collect();
        Self {
            subs,
            sub_bodies,
            ..Self::default()
        }
    }

    /// Copies what the pass needs from the ECS world.
    pub fn capture(world: &bevy_ecs::world::World, physics: &Physics) -> Self {
        Self::submarines(world, physics).with_rooms(world)
    }

    /// Adds the rooms and gaps to [`Self::submarines`].
    fn with_rooms(self, world: &bevy_ecs::world::World) -> Self {
        let Some(order) = world.get_resource::<EntityOrder>() else {
            return self;
        };
        let mut hull_index = EntityHashMap::default();
        let mut hull_entities = Vec::new();
        for &e in &order.hulls {
            if world.get::<HullState>(e).is_some() {
                hull_index.insert(e, hull_entities.len());
                hull_entities.push(e);
            }
        }
        let doors: EntityHashSet = having::<DoorState>(world, &order.items)
            .filter_map(|e| world.get::<DoorState>(e)?.gap)
            .collect();
        let mut gap_index = EntityHashMap::default();
        let mut gaps = Vec::new();
        for &e in &order.gaps {
            let Some(g) = world.get::<GapState>(e) else {
                continue;
            };
            let in_intact_wall = world.get::<BreachGap>(e).is_some_and(|b| {
                world
                    .get::<WallState>(b.wall)
                    .is_some_and(|w| !w.is_hole(b.section))
            });
            gap_index.insert(e, gaps.len());
            gaps.push(GapInfo {
                sub: g.sub,
                rect: g.rect,
                horizontal: g.horizontal,
                open: g.open_value(),
                links: g
                    .links
                    .iter()
                    .filter_map(|h| hull_index.get(h).copied())
                    .collect(),
                smoothed_force: g.smoothed_force,
                has_door: doors.contains(&e),
                in_intact_wall,
            });
        }
        let hulls = hull_entities
            .iter()
            .filter_map(|&e| {
                let h = world.get::<HullState>(e)?;
                Some(HullInfo {
                    entity: e,
                    sub: h.sub,
                    rect: h.rect,
                    surface: h.surface,
                    water: h.water,
                    volume: h.volume(),
                    water_percentage: h.water_percentage(),
                    gaps: h
                        .gaps
                        .iter()
                        .filter_map(|g| gap_index.get(g).copied())
                        .collect(),
                })
            })
            .collect();
        Self {
            hulls,
            gaps,
            hull_index,
            ..self
        }
    }

    /// Rebuilds the hull index after `hulls` was filled by hand (tests).
    #[cfg(test)]
    pub(crate) fn rebuild_index(&mut self) {
        self.hull_index = self
            .hulls
            .iter()
            .enumerate()
            .map(|(i, h)| (h.entity, i))
            .collect();
    }

    /// Index of a hull entity.
    pub fn hull(&self, e: Entity) -> Option<usize> {
        self.hull_index.get(&e).copied()
    }

    /// Frames of a submarine (identity frames for unknown indices).
    pub fn sub(&self, sub: usize) -> SubSpace {
        self.subs.get(sub).copied().unwrap_or(SubSpace {
            world: [0.0; 2],
            hidden: [0.0; 2],
            velocity: Vec2::ZERO,
        })
    }

    /// `Position` of an optional submarine in px (zero outside).
    pub fn sub_position(&self, sub: Option<usize>) -> [f32; 2] {
        sub.map_or([0.0; 2], |s| self.sub(s).position())
    }

    /// The hull's rect in world px (left, top, right, bottom).
    pub fn hull_world_rect(&self, hull: usize) -> [f32; 4] {
        let h = &self.hulls[hull];
        let w = self.sub(h.sub).world;
        [
            w[0] + h.rect.x as f32,
            w[1] + h.rect.y as f32,
            w[0] + (h.rect.x + h.rect.w) as f32,
            w[1] + h.rect.bottom() as f32,
        ]
    }

    /// The hull's rect in its hidden space px (left, top, right, bottom).
    pub fn hull_hidden_rect(&self, hull: usize) -> [f32; 4] {
        let h = &self.hulls[hull];
        let o = self.sub(h.sub).hidden;
        [
            o[0] + h.rect.x as f32,
            o[1] + h.rect.y as f32,
            o[0] + (h.rect.x + h.rect.w) as f32,
            o[1] + h.rect.bottom() as f32,
        ]
    }

    /// Hull surface in hidden px.
    pub fn hull_surface_hidden(&self, hull: usize) -> f32 {
        let h = &self.hulls[hull];
        self.sub(h.sub).hidden[1] + h.surface
    }

    /// The hull containing a world point (edges inclusive), `current` tried
    /// first (§12.1 step 2, §7.3 step 1).
    pub fn find_hull(&self, p: [f32; 2], current: Option<usize>) -> Option<usize> {
        let inside = |i: usize| {
            let r = self.hull_world_rect(i);
            p[0] >= r[0] && p[0] <= r[2] && p[1] <= r[1] && p[1] >= r[3]
        };
        if let Some(c) = current.filter(|&c| c < self.hulls.len())
            && inside(c)
        {
            return Some(c);
        }
        (0..self.hulls.len()).find(|&i| inside(i))
    }

    /// The gap's rect in world px (left, top, right, bottom).
    pub fn gap_world_rect(&self, gap: usize) -> [f32; 4] {
        let g = &self.gaps[gap];
        let w = self.sub(g.sub).world;
        [
            w[0] + g.rect.x as f32,
            w[1] + g.rect.y as f32,
            w[0] + (g.rect.x + g.rect.w) as f32,
            w[1] + g.rect.bottom() as f32,
        ]
    }

    /// The gap's centre in world px.
    pub fn gap_world_center(&self, gap: usize) -> [f32; 2] {
        let r = self.gap_world_rect(gap);
        [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0]
    }
}
