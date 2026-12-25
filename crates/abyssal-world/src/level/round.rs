// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The round's level: the whole generation pipeline (stages 1–23) from a
//! level data record, a seed and content, deterministic, with everything a
//! round needs (geometry, physics body descriptions, render meshes, ruins,
//! outposts, waypoints with entity ids, positions of interest, start and
//! end positions, the main sub placed).
//!
//! **Public API for the round flow** (ADR 0021): [`build_level`] with a
//! [`RoundContent`] (content registries) and a [`RoundRequest`] (the level
//! data and the round's choices) on a [`World`] that already holds the main
//! submarine; it returns a [`BuiltLevel`]. The caller then builds the
//! simulation from `BuiltLevel::world` and creates the level bodies with
//! `PhysicsScene::add_level_body` for each `BuiltLevel::level.bodies`
//! entry (in order; disabled ones stay out of the world).
//!
//! Rules: `docs/specs/level-generation.md` §3.2 (stage order, resets,
//! check values), §21–§23; the stages themselves in their modules.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use abyssal_content::level_objects::LevelObjectPrefabs;
use abyssal_content::outposts::OutpostContent;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_core::random::SyncedStreams;
use abyssal_sim::outpost::dock::{Placement, docked_borders, find_spawn_pos, place_sub_at_outpost};
use abyssal_sim::outpost::{GeneratedOutpost, OutpostChoice};
use abyssal_sim::physics::category;
use abyssal_sim::{EntityId, World};

use super::data::LevelData;
use super::generate::{Gen, GenerationInput, LevelGenError, generate_geometry};
use super::math::{IPoint, Rect, Vec2};
use super::params::LevelGenContent;
use super::rays::{GenPhysics, SpawnView};
use super::rng::{CheckStage, LevelRng};
use super::{Level, OutpostQuery, TunnelType, WaypointId};

/// Content the round's level is built from.
#[derive(Clone, Copy)]
pub struct RoundContent<'a> {
    /// Biomes, level and cave generation parameters.
    pub level: &'a LevelGenContent,
    /// Map entity prefabs (subs, ruins, outposts).
    pub prefabs: &'a MapPrefabs,
    /// Outpost modules, outpost and ruin parameters, location types.
    pub outposts: &'a OutpostContent,
    /// The localized `UnspecifiedSubFileName` text (outposts, §14).
    pub unnamed_sub_name: &'a str,
    /// Level object prefabs (`None`: no objects are placed, reported).
    pub level_objects: Option<&'a LevelObjectPrefabs>,
}

impl std::fmt::Debug for RoundContent<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoundContent").finish_non_exhaustive()
    }
}

/// A campaign location at one end of the level.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LevelLocation {
    /// Location type identifier.
    pub location_type: String,
    /// Display name in the active language (the outpost's name).
    pub display_name: Option<String>,
    /// Primary faction.
    pub faction: Option<String>,
    /// Secondary faction.
    pub secondary_faction: Option<String>,
    /// The location's level difficulty.
    pub difficulty: Option<f32>,
    /// Critically irradiated.
    pub critically_irradiated: bool,
    /// The location type has an outpost.
    pub has_outpost: bool,
    /// The outpost as the player built it (Home & Harbor); it is loaded
    /// instead of generating one.
    pub built: Option<crate::home_harbor::building::Building>,
    /// What is changed about it at once.
    pub changes: abyssal_sim::outpost::extend::Changes,
}

/// How the main submarine is placed after generation
/// (`outpost-generation.md` §16.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MainSubPlacement {
    /// Leave it where it is (hidden position).
    None,
    /// At the start: docked to the start outpost when `dock` (forced, or an
    /// outpost level that does not refuse automatic docking — the caller
    /// decides from the location), else below it or at the spawn position
    /// near the start.
    Start {
        /// Dock to the outpost.
        dock: bool,
    },
    /// At the end, likewise.
    End {
        /// Dock to the outpost.
        dock: bool,
    },
}

/// The submarine of the second team (`net-pvp.md` §2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rival {
    /// The submarine in the world.
    pub sub: usize,
    /// It is mirrored once it is in its place.
    pub flip: bool,
}

/// The round's choices for the level.
#[derive(Debug, Clone)]
pub struct RoundRequest<'a> {
    /// The level data.
    pub data: &'a LevelData,
    /// Mirror the level (ignored for outpost levels).
    pub mirror: bool,
    /// Client build (the game): client batch form, meshes, client rules.
    pub client: bool,
    /// The main submarine in the world (loaded before generation).
    pub main_sub: Option<usize>,
    /// Start location (campaign).
    pub start_location: Option<LevelLocation>,
    /// End location (campaign).
    pub end_location: Option<LevelLocation>,
    /// Game mode preset identifier (outpost parameter filter), if any.
    pub game_mode: Option<String>,
    /// The game mode allows a start outpost on connection levels
    /// (campaign, tutorial, test mode on clients; campaign on servers).
    pub mode_start_outpost_compatible: bool,
    /// Forced start outpost file (name or file stem).
    pub forced_start_outpost: Option<String>,
    /// Forced end outpost file.
    pub forced_end_outpost: Option<String>,
    /// Forced outpost generation parameters (level data / missions).
    pub forced_outpost_params: Option<String>,
    /// Forced ruin generation parameters.
    pub forced_ruin_params: Option<String>,
    /// The level data's "allow invalid outpost" flag.
    pub allow_invalid_outpost: bool,
    /// A current mission requires a cave.
    pub mission_requires_cave: bool,
    /// A current mission requires a ruin.
    pub mission_requires_ruin: bool,
    /// What the missions want of the wrecks.
    pub wrecks: super::WreckRequest,
    /// What the missions want of the beacon station.
    pub beacon: super::BeaconRequest,
    /// A campaign round: real-world depths use the level data's initial
    /// depth (§25).
    pub campaign: bool,
    /// Where to put the main sub afterwards.
    pub place_main_sub: MainSubPlacement,
    /// The second team's submarine in a duel: it goes to the end.
    pub rival: Option<Rival>,
    /// Two teams fight: neither end of the level may be worse than the other.
    pub duel: bool,
    /// Which pre-built outposts the players can fight over.
    pub outpost_choice: Option<OutpostChoice>,
    /// Set by another thread to stop the build between stages
    /// ([`LevelGenError::Cancelled`]).
    pub cancel: Option<Arc<AtomicBool>>,
}

impl<'a> RoundRequest<'a> {
    /// A request with no campaign data: single-player style defaults
    /// (client, start outposts allowed, main sub placed at the start).
    pub fn new(data: &'a LevelData) -> Self {
        Self {
            data,
            mirror: false,
            client: true,
            main_sub: None,
            start_location: None,
            end_location: None,
            game_mode: None,
            mode_start_outpost_compatible: true,
            forced_start_outpost: None,
            forced_end_outpost: None,
            forced_outpost_params: None,
            forced_ruin_params: None,
            allow_invalid_outpost: false,
            mission_requires_cave: false,
            mission_requires_ruin: false,
            wrecks: super::WreckRequest::default(),
            beacon: super::BeaconRequest::default(),
            campaign: false,
            place_main_sub: MainSubPlacement::Start { dock: true },
            rival: None,
            duel: false,
            outpost_choice: None,
            cancel: None,
        }
    }
}

/// Everything a round needs from the generated level.
#[derive(Debug)]
pub struct BuiltLevel {
    /// The level (geometry, bodies, meshes, waypoints, positions).
    pub level: Level,
    /// The start outpost (index into `world.submarines`).
    pub start_outpost: Option<usize>,
    /// The end outpost.
    pub end_outpost: Option<usize>,
    /// How the main sub was placed.
    pub main_sub_placement: Option<Placement>,
    /// The outposts made by the outpost generator (modules, parameters,
    /// record entities for the docking-port extension, §16.3).
    pub generated_outposts: Vec<GeneratedOutpost>,
}

/// The later stages' state: the generator, the world and the content.
pub(super) struct Late<'c, 'w, 'g, 'r> {
    pub g: Gen<'g, 'r>,
    pub world: &'w mut World,
    pub content: &'c RoundContent<'c>,
    pub req: &'c RoundRequest<'c>,
    pub physics: Option<GenPhysics>,
    pub start_outpost: Option<usize>,
    pub end_outpost: Option<usize>,
    pub generated: Vec<(usize, GeneratedOutpost)>,
    /// Submarines generation placed in the level (ruins, outposts).
    pub placed: Vec<usize>,
}

/// Builds the round's level (stages 1–23 of `level-generation.md` §3.2).
/// `streams` are the session's synced streams (a session that keeps only
/// the server-and-client generator wraps it with `client_only: None`);
/// `world` holds the main sub and receives the ruins and outposts (their
/// entity ids follow §26). Deterministic: the same inputs give the same
/// level and world. A campaign map record converts with
/// `map::LevelData::to_generation_data`.
pub fn build_level(
    content: &RoundContent<'_>,
    req: &RoundRequest<'_>,
    world: &mut World,
    streams: &mut SyncedStreams,
) -> Result<BuiltLevel, LevelGenError> {
    let mut rng = LevelRng::new(streams, &req.data.seed, req.client);
    build_level_with(content, req, world, &mut rng)
}

/// [`build_level`] on an existing level stream (tests trace its draws).
pub fn build_level_with(
    content: &RoundContent<'_>,
    req: &RoundRequest<'_>,
    world: &mut World,
    rng: &mut LevelRng<'_>,
) -> Result<BuiltLevel, LevelGenError> {
    let data = req.data;
    let main_sub_borders = req.main_sub.and_then(|m| {
        (m < world.submarines.len()).then(|| {
            let b = docked_borders(world, content.prefabs, m);
            Rect::new(b.x, b.y - b.h, b.w, b.h)
        })
    });
    let query = OutpostQuery {
        preselected_start: req.forced_start_outpost.is_some(),
        preselected_end: req.forced_end_outpost.is_some(),
        mode_start_outpost_compatible: req.mode_start_outpost_compatible,
        start_location_has_outpost: req.start_location.as_ref().map(|l| l.has_outpost),
        end_location_has_outpost: req.end_location.as_ref().map(|l| l.has_outpost),
    };
    let input = GenerationInput {
        data,
        caves: &content.level.caves,
        mirror: req.mirror,
        main_sub_borders,
        has_start_outpost: query.has_start_outpost(data.level_type),
        has_end_outpost: query.has_end_outpost(data.level_type),
        mission_requires_cave: req.mission_requires_cave,
        mission_requires_ruin: req.mission_requires_ruin,
        client: req.client,
    };
    rng.set_seed(&data.seed);
    if req
        .cancel
        .as_ref()
        .is_some_and(|c| c.load(Ordering::Relaxed))
    {
        return Err(LevelGenError::Cancelled);
    }
    let level = generate_geometry(&input, rng)?;
    let mut late = Late {
        g: Gen {
            input: &input,
            rng,
            level,
        },
        world,
        content,
        req,
        physics: None,
        start_outpost: None,
        end_outpost: None,
        generated: Vec::new(),
        placed: Vec::new(),
    };
    late.run()?;
    let main_sub_placement = late.place_main_sub();
    late.place_rival();
    let generated_outposts = late.generated.iter().map(|(_, g)| g.clone()).collect();
    Ok(BuiltLevel {
        level: late.g.level,
        start_outpost: late.start_outpost,
        end_outpost: late.end_outpost,
        main_sub_placement,
        generated_outposts,
    })
}

impl Late<'_, '_, '_, '_> {
    /// `Err(Cancelled)` when the request's cancel flag is set.
    fn cancelled(&self) -> Result<(), LevelGenError> {
        match &self.req.cancel {
            Some(c) if c.load(Ordering::Relaxed) => Err(LevelGenError::Cancelled),
            _ => Ok(()),
        }
    }

    /// Stages 14–23.
    fn run(&mut self) -> Result<(), LevelGenError> {
        // Stage 14.
        self.flush_ids();
        self.ruins();
        self.g.check(CheckStage::Ruins);
        self.cancelled()?;
        // Stage 15.
        self.g.floating_ice();
        self.g.check(CheckStage::FloatingIce);
        self.cancelled()?;
        // Stage 16.
        self.g.solid_edges();
        self.g.round_cells();
        self.g.wall_bodies();
        self.g.batch_meshes();
        for i in 0..self.g.level.extra_walls.len() {
            if self.g.level.extra_walls[i].mesh.is_none() {
                self.g.extra_wall_mesh(i);
            }
        }
        self.g.check(CheckStage::LevelBodies);
        self.cancelled()?;
        // Stage 17.
        self.g.ice_spires()?;
        self.g.check(CheckStage::IceSpires);
        self.cancelled()?;
        // Stage 18.
        self.physics = Some(GenPhysics::new(
            self.world,
            self.content.prefabs,
            self.g.level.height as f32,
        ));
        self.physics_sync();
        self.ruin_waypoints();
        self.tunnels_to_parents();
        self.outposts()?;
        self.obstruction();
        self.g.check(CheckStage::Outposts);
        self.cancelled()?;
        // Stage 19.
        self.g.barriers();
        let sea_floor = self.g.level.sea_floor_wall;
        if let Some(i) = sea_floor {
            self.g.extra_wall_mesh(i);
        }
        self.physics_sync();
        self.cancelled()?;
        // Stage 20.
        self.finish_positions();
        self.wrecks()?;
        self.beacon_station()?;
        self.physics_sync();
        self.g.check(CheckStage::TopAndBottom);
        self.cancelled()?;
        // Stage 21.
        self.g.reset()?;
        self.level_objects();
        self.g.check(CheckStage::PlaceLevelObjects);
        self.cancelled()?;
        // Stage 22.
        self.g.reset()?;
        self.flush_ids();
        self.level_resources();
        self.g.check(CheckStage::GenerateItems);
        // Stage 23.
        self.flush_ids();
        let lvl = &mut self.g.level;
        for &c in &lvl.solid_cells {
            for k in 0..lvl.geometry.cells[c].edges.len() {
                let e = lvl.geometry.cells[c].edges[k];
                lvl.geometry.edges[e].site1 = None;
                lvl.geometry.edges[e].site2 = None;
            }
        }
        self.g.check(CheckStage::Finish);
        Ok(())
    }

    /// Records a problem the original logs.
    pub(super) fn warn(&mut self, message: String) {
        tracing::warn!("level: {message}");
        self.g.level.warnings.push(message);
    }

    pub(super) fn warn_once(&mut self, message: &str) {
        if !self.g.level.warnings.iter().any(|w| w == message) {
            self.warn(message.to_owned());
        }
    }

    /// Assigns entity ids to the level, the object manager and every
    /// waypoint without one, in creation order (§26). Called before any
    /// other entity is created or removed, so the lazily assigned ids equal
    /// the ids the original takes at creation.
    pub(super) fn flush_ids(&mut self) {
        let ids = &mut self.world.ids;
        let mut take = |what: &str| match ids.take_first_free(1) {
            Ok(id) => Some(id),
            Err(e) => {
                tracing::warn!("level: no entity id for {what}: {e}");
                None
            }
        };
        if self.g.level.entity_id.is_none() {
            self.g.level.entity_id = take("the level");
            self.g.level.object_manager_id = take("the level object manager");
        }
        for wp in &mut self.g.level.waypoints {
            if wp.entity_id.is_none() && !wp.removed {
                wp.entity_id = take("a waypoint");
            }
        }
    }

    /// Removes a waypoint (§2.3 step 5): its first two links are connected
    /// to each other when it has more than one; its id is freed.
    pub(super) fn remove_waypoint(&mut self, wp: WaypointId) {
        self.flush_ids();
        let links = self.g.level.waypoints[wp].links.clone();
        if links.len() > 1 {
            self.g.level.link(links[0], links[1]);
        }
        for l in links {
            self.g.level.waypoints[l].links.retain(|x| *x != wp);
        }
        let w = &mut self.g.level.waypoints[wp];
        w.links.clear();
        w.removed = true;
        if let Some(id) = w.entity_id.take() {
            self.world.ids.free(id);
        }
        for t in &mut self.g.level.tunnels {
            t.waypoints.retain(|x| *x != wp);
        }
    }

    /// Brings the physics world up to date with the world and the level.
    pub(super) fn physics_sync(&mut self) {
        if let Some(p) = &mut self.physics {
            p.sync_subs(self.world, self.content.prefabs);
            for &i in &self.placed {
                p.place_sub(self.world, i);
            }
            p.sync_level(&self.g.level);
        }
    }

    /// A clear Level/Wall ray (true without a physics world).
    pub(super) fn ray_clear(&self, from: Vec2, to: Vec2) -> bool {
        self.physics.as_ref().is_none_or(|p| p.clear(from, to))
    }

    /// §21.2: tunnels to their parents.
    fn tunnels_to_parents(&mut self) {
        for t in 0..self.g.level.tunnels.len() {
            let tunnel = &self.g.level.tunnels[t];
            let Some(parent) = tunnel.parent else {
                continue;
            };
            if tunnel.tunnel_type == TunnelType::Cave
                && self.g.level.tunnels[parent].tunnel_type == TunnelType::MainPath
            {
                continue;
            }
            let wps = tunnel.waypoints.clone();
            for wp in wps {
                let p = self.g.level.waypoints[wp].position();
                let Some(target) = self.g.closest_waypoint_of(parent, p) else {
                    continue;
                };
                let q = self.g.level.waypoints[target].position();
                if !self.ray_clear(p, q) {
                    continue;
                }
                for n in self.g.connect_with_points(wp, target, 3000.0 * 0.8) {
                    self.g.level.waypoints[n].tunnel = Some(t);
                }
            }
        }
    }

    /// §21.5: tunnel connections blocked by a Wall body are obstructed.
    fn obstruction(&mut self) {
        let Some(physics) = &self.physics else {
            return;
        };
        let mut blocked = Vec::new();
        for tunnel in &self.g.level.tunnels {
            for pair in tunnel.waypoints.windows(2) {
                let a = self.g.level.waypoints[pair[0]].position();
                let b = self.g.level.waypoints[pair[1]].position();
                if physics
                    .pick(a, b, category::WALL, true, &|_| true)
                    .is_some()
                {
                    blocked.push((pair[0], pair[1]));
                }
            }
        }
        for pair in blocked {
            if !self.g.level.obstructed.contains(&pair) {
                self.g.level.obstructed.push(pair);
            }
        }
    }

    /// §23 steps 1–2: the start/end swap of mirrored levels and the
    /// outpost positions.
    fn finish_positions(&mut self) {
        let lvl = &mut self.g.level;
        if lvl.mirrored {
            std::mem::swap(&mut lvl.start, &mut lvl.end);
            std::mem::swap(&mut lvl.start_exit, &mut lvl.end_exit);
        }
        if let Some(s) = self.start_outpost {
            let p = self.world.submarines[s].position;
            lvl.start = IPoint::new(p[0] as i32, p[1] as i32);
            lvl.start_exit = lvl.start;
        }
        if let Some(s) = self.end_outpost {
            let p = self.world.submarines[s].position;
            lvl.end = IPoint::new(p[0] as i32, p[1] as i32);
            lvl.end_exit = lvl.end;
        }
    }

    /// The second team's submarine at the end, looking the other way.
    fn place_rival(&mut self) {
        let Some(rival) = self.req.rival else { return };
        self.place_sub(rival.sub, MainSubPlacement::End { dock: false });
        if rival.flip {
            flip_group(self.world, self.content.prefabs, rival.sub);
        }
    }

    fn place_main_sub(&mut self) -> Option<Placement> {
        self.place_sub(self.req.main_sub?, self.req.place_main_sub)
    }

    /// `outpost-generation.md` §16.2: a submarine at the start or end.
    fn place_sub(&mut self, m: usize, place: MainSubPlacement) -> Option<Placement> {
        let (at_start, dock) = match place {
            MainSubPlacement::None => return None,
            MainSubPlacement::Start { dock } => (true, dock),
            MainSubPlacement::End { dock } => (false, dock),
        };
        let outpost = if at_start {
            self.start_outpost
        } else {
            self.end_outpost
        };
        if let Some(o) = outpost {
            let generated = self
                .generated
                .iter()
                .find(|(s, _)| *s == o)
                .map(|(_, g)| g.clone())
                .unwrap_or_else(|| GeneratedOutpost {
                    submarine: o,
                    ..GeneratedOutpost::default()
                });
            return Some(place_sub_at_outpost(
                self.world,
                self.content.prefabs,
                self.content.outposts,
                None,
                m,
                &generated,
                dock,
            ));
        }
        let physics = self.physics.as_ref()?;
        let view = SpawnView {
            level: &self.g.level,
            physics,
        };
        let target = if at_start {
            self.g.level.start
        } else {
            self.g.level.end
        };
        let p = find_spawn_pos(
            self.world,
            self.content.prefabs,
            &view,
            m,
            [target.x as f32, target.y as f32],
            None,
            0.0,
            0.0,
        );
        // Its shuttles and drones come along.
        abyssal_sim::outpost::dock::move_with_docked(self.world, m, p);
        None
    }
}

/// Mirrors a submarine and what is docked to it (`submarine-format.md` §7.2).
pub fn flip_group(world: &mut World, prefabs: &MapPrefabs, sub: usize) {
    let mut group = vec![(sub, sub)];
    let mut k = 0;
    while let Some(&(s, _)) = group.get(k) {
        for (i, other) in world.submarines.iter().enumerate() {
            if other.parent == Some(s) && !other.left_here && group.iter().all(|g| g.0 != i) {
                group.push((i, s));
            }
        }
        k += 1;
    }
    // Everyone moves to the other side of the one it hangs on, from the inside out; that is the
    // same as the other side of the first.
    let x = world.submarines[sub].position[0];
    for (s, _) in group {
        if s != sub {
            let p = &mut world.submarines[s].position;
            p[0] = -(p[0] - x) + x;
        }
        abyssal_sim::flip_x(&mut world.submarines[s], prefabs);
    }
}

/// Entity id of a waypoint, if assigned.
pub fn waypoint_entity(level: &Level, wp: WaypointId) -> Option<EntityId> {
    level.waypoints.get(wp).and_then(|w| w.entity_id)
}
