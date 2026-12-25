// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Level outposts (stage 18): which outpost, its generation with the
//! existing outpost generator, its position in the level, the outpost
//! waypoint ring and its positions of interest.
//!
//! Rules: `docs/specs/outpost-generation.md` §3.1–§3.3, §16.1, §16.5
//! (`abyssal_sim::outpost::dock::find_spawn_pos`), §16.6, §16.7;
//! `docs/specs/level-generation.md` §21.4.

use std::sync::Arc;

use abyssal_content::outposts::modules::id_eq;
use abyssal_content::outposts::params::{
    LevelType as OLevelType, LocationType, OutpostGenerationParams,
};
use abyssal_core::random::random_index;
use abyssal_sim::outpost::dock::{
    Borders, Port, docked_borders, find_spawn_pos, own_borders, vertical_ports,
};
use abyssal_sim::outpost::extend::Changes;
use abyssal_sim::outpost::{
    self, GeneratedOutpost, OutpostLocation, OutpostRequest, choose_params, suitable_params,
};
use abyssal_sim::physics::{hidden_positions, placed_at, point_in_level};
use abyssal_sim::{EntityKind, draw_wearables};

use super::generate::LevelGenError;
use super::math::Vec2;
use super::params::LevelType;
use super::rays::SpawnView;
use super::round::{Late, LevelLocation};
use super::{PositionOfInterest, PositionType, WaypointId};
use crate::home_harbor::building::Building;

/// Ring distance (§16.6).
const RING_DISTANCE: Vec2 = Vec2::new(3500.0, 2000.0);
/// Interval of the ring connections (§16.6 steps 3–4).
const RING_INTERVAL: f32 = 150.0;

impl Late<'_, '_, '_, '_> {
    /// `CreateOutposts` (`outpost-generation.md` §3.1): `Reset`, then the
    /// two passes.
    pub(super) fn outposts(&mut self) -> Result<(), LevelGenError> {
        self.g.reset()?;
        let content = self.content.outposts;
        let forced = self.req.forced_outpost_params.is_some();
        if content.outposts.is_empty() && content.params.is_empty() && !forced {
            self.warn("no outpost files and no outpost generation parameters".to_owned());
            return Ok(());
        }
        let mirrored = self.g.level.mirrored;
        for pass in 0..2 {
            let is_start = (pass == 0) != mirrored;
            let exists = if is_start {
                self.g.level.has_start_outpost
            } else {
                self.g.level.has_end_outpost
            };
            if !exists {
                continue;
            }
            let Some(s) = self.build_outpost(is_start) else {
                continue;
            };
            self.place_outpost(s, pass, is_start);
            if is_start {
                self.start_outpost = Some(s);
            } else {
                self.end_outpost = Some(s);
            }
        }
        Ok(())
    }

    fn location(&self, is_start: bool) -> Option<&LevelLocation> {
        if is_start {
            self.req.start_location.as_ref()
        } else {
            self.req.end_location.as_ref()
        }
    }

    fn location_type_of(&self, loc: Option<&LevelLocation>) -> Option<Arc<LocationType>> {
        let loc = loc?;
        self.content
            .outposts
            .location_types
            .iter()
            .find(|t| id_eq(&t.identifier, &loc.location_type))
            .cloned()
    }

    fn params_by_id(&self, id: &str) -> Option<Arc<OutpostGenerationParams>> {
        self.content.outposts.params_by_id(id).cloned()
    }

    /// Steps 3–8 for one pass: the outpost submarine's index.
    fn build_outpost(&mut self, is_start: bool) -> Option<usize> {
        let content = self.content.outposts;
        let level_type = self.g.level.level_type;
        let only_entrance = level_type != LevelType::Outpost;
        let loc = self.location(is_start).cloned();
        let loc_type = self.location_type_of(loc.as_ref());
        // Pre-selected outposts: the request's forced file, else a forced
        // parameter set of the location type naming an outpost file.
        let forced_file = if is_start {
            self.req.forced_start_outpost.clone()
        } else {
            self.req.forced_end_outpost.clone()
        };
        let mut preselected: Option<(usize, Option<Arc<OutpostGenerationParams>>)> = forced_file
            .and_then(|f| {
                content
                    .outposts
                    .iter()
                    .position(|o| id_eq(&o.stem, &f) || id_eq(&o.name, &f))
            })
            .map(|i| (i, None));
        if preselected.is_none()
            && (is_start || level_type != LevelType::Outpost)
            && let Some(t) = &loc_type
            && let Some(pid) = &t.force_outpost_generation_params
            && let Some(p) = self.params_by_id(pid)
            && !p.outpost_file_path.is_empty()
        {
            let path = p.outpost_file_path.replace('\\', "/").to_lowercase();
            if let Some(i) = content.outposts.iter().position(|o| {
                o.path
                    .to_string_lossy()
                    .replace('\\', "/")
                    .to_lowercase()
                    .ends_with(&path)
            }) {
                preselected = Some((i, Some(p)));
            }
        }
        self.flush_ids();
        // Step 5.
        if let Some((file, params)) = &preselected
            && !(only_entrance && params.as_ref().is_some_and(|p| !p.entrance_tag.is_empty()))
        {
            let s = self.load_outpost_file(*file)?;
            // A pre-selected outpost from forced parameters carries them
            // (its NPCs, crew points; `outpost-generation.md` §3.1, §18.1).
            if let Some(p) = params {
                self.record_prebuilt(s, p, *file);
            }
            return Some(s);
        }
        // Step 6: legacy path.
        if content.params.is_empty() && self.req.forced_outpost_params.is_none() {
            let k = random_index(&mut *self.g.rng, content.outposts.len())?;
            return self.load_outpost_file(k);
        }
        // Step 7: parameters (§3.2), then the location type.
        let params = self
            .req
            .forced_outpost_params
            .as_deref()
            .and_then(|id| self.params_by_id(id))
            .or_else(|| {
                let t = loc_type.as_ref()?;
                let p = self.params_by_id(t.force_outpost_generation_params.as_deref()?)?;
                (!(only_entrance && !p.outpost_file_path.is_empty())).then_some(p)
            });
        let params = match params {
            Some(p) => p,
            None => {
                let o_type = match level_type {
                    LevelType::Outpost => OLevelType::Outpost,
                    LevelType::LocationConnection => OLevelType::LocationConnection,
                };
                let suitable = suitable_params(
                    content,
                    self.req.game_mode.as_deref(),
                    Some(o_type),
                    loc_type.as_deref(),
                );
                choose_params(&mut *self.g.rng, &suitable)?
            }
        };
        let loc_type = match (&loc, loc_type) {
            (Some(_), t) => t,
            (None, _) => {
                let mut sorted: Vec<Arc<LocationType>> = content.location_types.clone();
                sorted.sort_by_key(|t| t.numeric_id);
                let mut t =
                    random_index(&mut *self.g.rng, sorted.len()).map(|k| Arc::clone(&sorted[k]));
                if !params.allowed_location_types.is_empty() {
                    let any = params
                        .allowed_location_types
                        .iter()
                        .any(|a| a.eq_ignore_ascii_case("any"));
                    let m: Vec<Arc<LocationType>> = sorted
                        .iter()
                        .filter(|x| {
                            any || params
                                .allowed_location_types
                                .iter()
                                .any(|a| id_eq(a, &x.identifier))
                        })
                        .cloned()
                        .collect();
                    t = random_index(&mut *self.g.rng, m.len()).map(|k| Arc::clone(&m[k]));
                }
                t
            }
        };
        // Step 8.
        if only_entrance && !params.generate_full_outpost_instead_of_entrance {
            let tag = if params.entrance_tag.is_empty() {
                "OutpostEntrance".to_owned()
            } else {
                params.entrance_tag.clone()
            };
            let tagged: Vec<usize> = (0..content.outposts.len())
                .filter(|&i| content.outposts[i].has_tag(&tag))
                .collect();
            let Some(k) = random_index(&mut *self.g.rng, tagged.len()) else {
                self.warn(format!("no outpost with the entrance tag \"{tag}\""));
                return None;
            };
            let s = self.load_outpost_file(tagged[k])?;
            self.record_prebuilt(s, &params, tagged[k]);
            return Some(s);
        }
        let built = { loc.as_ref() }.and_then(|l| Some((l.built.clone()?, l.changes.clone())));
        let location = loc.map(|l| OutpostLocation {
            display_name: l.display_name.clone(),
            primary_faction: l.faction.clone(),
            secondary_faction: l.secondary_faction.clone(),
            difficulty: l.difficulty,
            critically_irradiated: l.critically_irradiated,
        });
        let request = OutpostRequest {
            content,
            prefabs: self.content.prefabs,
            params,
            location_type: loc_type,
            location,
            only_entrance,
            allow_invalid: self.req.allow_invalid_outpost,
            level_height: Some(self.g.level.height as f32),
            unnamed_sub_name: self.content.unnamed_sub_name.to_owned(),
            factions: content.factions.clone(),
            choice: self.req.outpost_choice.clone(),
        };
        if let Some(s) = built.and_then(|(b, changes)| self.load_built(&b, &changes, &request)) {
            return Some(s);
        }
        match outpost::generate(self.world, &mut *self.g.rng, &request) {
            Ok(g) => {
                for issue in &g.issues {
                    self.warn(issue.clone());
                }
                let s = g.submarine;
                self.generated.push((s, g));
                Some(s)
            }
            Err(e) => {
                self.warn(format!("outpost generation failed: {e}"));
                None
            }
        }
    }

    /// The outpost as the player built it; `None`: another one is generated.
    fn load_built(
        &mut self,
        building: &Building,
        changes: &Changes,
        request: &OutpostRequest<'_>,
    ) -> Option<usize> {
        let of_modules =
            request.params.outpost_tag.is_empty() && request.params.outpost_file_path.is_empty();
        if !of_modules {
            return None;
        }
        let el = building.element()?.to_element();
        match outpost::saved::load(self.world, &mut *self.g.rng, &el, request, changes) {
            Ok(g) => {
                for issue in &g.issues {
                    self.warn(issue.clone());
                }
                let s = g.submarine;
                self.generated.push((s, g));
                Some(s)
            }
            Err(e) => {
                self.warn(format!("the player's outpost: {e}"));
                None
            }
        }
    }

    /// Records the parameters a loaded outpost file carries.
    fn record_prebuilt(&mut self, sub: usize, params: &OutpostGenerationParams, file: usize) {
        self.generated.push((
            sub,
            GeneratedOutpost {
                submarine: sub,
                params: params.identifier.clone(),
                prebuilt: Some(self.content.outposts.outposts[file].name.clone()),
                ..GeneratedOutpost::default()
            },
        ));
    }

    fn load_outpost_file(&mut self, file: usize) -> Option<usize> {
        let f = &self.content.outposts.outposts[file];
        let hidden = [0.0, self.g.level.height as f32 + 100_000.0];
        let first = self.world.submarines.len();
        match self
            .world
            .load_submarine(&f.root(), self.content.prefabs, hidden)
        {
            Ok(i) => {
                draw_wearables(self.world, first, self.content.prefabs, &mut *self.g.rng);
                self.world.submarines[i].sub_type = "Outpost".to_owned();
                Some(i)
            }
            Err(e) => {
                self.warn(format!("loading outpost {}: {e}", f.name));
                None
            }
        }
    }

    /// `outpost-generation.md` §16.1 steps 1–11 for outpost `o`.
    fn place_outpost(&mut self, o: usize, pass: usize, is_start: bool) {
        let prefabs = self.content.prefabs;
        let (w_level, h_level) = (self.g.level.width, self.g.level.height);
        self.physics_sync();
        let main = self.req.main_sub;
        let ports = vertical_ports(self.world, prefabs);
        // Step 1.
        let mut sizes: Option<(Borders, Borders)> = None;
        let mut sub_port: Option<Port> = None;
        if let Some(m) = main {
            sizes = Some((
                docked_borders(self.world, prefabs, m),
                docked_borders(self.world, prefabs, o),
            ));
            let mpos = self.world.submarines[m].position;
            for p in ports.iter().filter(|p| p.sub == m && p.pos[1] >= mpos[1]) {
                let d = (p.pos[0] - mpos[0]).abs();
                let take = match sub_port {
                    None => true,
                    Some(c) if c.main => false,
                    Some(c) => d < (c.pos[0] - mpos[0]).abs() || p.main,
                };
                if take {
                    sub_port = Some(*p);
                }
            }
        }
        let b = own_borders(&self.world.submarines[o], prefabs);
        let force = self.g.level.params.force_outpost_position;
        let mut outpost_port: Option<Port> = None;
        let position: [f32; 2] = if force != Vec2::ZERO {
            // Step 2.
            let p = [w_level as f32 * force.x, h_level as f32 * (1.0 - force.y)];
            let x = p[0]
                .max((-b.x + 100) as f32)
                .min((w_level - (b.x + b.w) - 100) as f32);
            let y = p[1]
                .max((b.y - b.h + 100) as f32)
                .min((h_level - b.y - 100) as f32);
            [x, y]
        } else {
            // Step 3.
            let opos = self.world.submarines[o].position;
            for p in ports.iter().filter(|p| p.sub == o && p.pos[1] <= opos[1]) {
                let d = (p.pos[0] - opos[0]).abs();
                if outpost_port.is_none_or(|c| d < (c.pos[0] - opos[0]).abs()) {
                    outpost_port = Some(*p);
                }
            }
            // Step 4.
            let clamp5 = |v: f32, me: &mut Self| {
                if v.abs() > 5000.0 {
                    me.warn(format!("docking port offset {v} clamped to ±5000"));
                    v.clamp(-5000.0, 5000.0)
                } else {
                    v
                }
            };
            let s = match (main, sub_port) {
                (Some(m), Some(p)) => clamp5(p.pos[0] - self.world.submarines[m].position[0], self),
                _ => 0.0,
            };
            let t = outpost_port.map(|p| {
                if sub_port.is_none() {
                    0.0
                } else {
                    clamp5(p.pos[0] - opos[0], self)
                }
            });
            // Step 5.
            let lvl = &self.g.level;
            let mut pref = if pass == 0 { lvl.start } else { lvl.end }.to_vec2();
            if pass == 1
                && lvl.params.create_hole_next_to_end
                && pref.x > 0.75 * w_level as f32
                && pref.y < 0.25 * h_level as f32
            {
                pref.x = (pref.x + w_level as f32) / 2.0;
            }
            // Step 6.
            let mut c = s - t.unwrap_or(0.0);
            let mut size: Option<[i32; 2]> = None;
            if let Some((sd, od)) = sizes {
                let hs = sd.w as f32 / 2.0;
                let ho = od.w as f32 / 2.0;
                let left = (-hs).min(c - ho);
                let right = hs.max(c + ho);
                let k = (left + right) / 2.0;
                size = Some([(right - left).ceil() as i32, sd.h + od.h]);
                pref.x += k;
                c -= k;
            }
            // Step 7.
            let mut p = match self.physics.as_ref() {
                Some(physics) => {
                    let view = SpawnView {
                        level: &self.g.level,
                        physics,
                    };
                    find_spawn_pos(
                        self.world,
                        prefabs,
                        &view,
                        o,
                        [pref.x, pref.y],
                        size,
                        c,
                        1.0,
                    )
                }
                None => [pref.x, pref.y],
            };
            if self.g.level.level_type == LevelType::Outpost {
                p[1] = (h_level as f32 - 0.6 * b.h as f32).min(p[1] + (b.h / 2) as f32);
            }
            p
        };
        // Step 8.
        self.world.submarines[o].position = position;
        self.placed.push(o);
        let body_slot = self.g.level.bodies.len();
        self.g.level.submarine_body_slots.push((o, body_slot));
        self.physics_sync();
        // Step 9: the ring, with the predicted docked bounds of the main sub
        // for the start outpost.
        let predicted = match (is_start, main, sub_port, outpost_port) {
            (true, Some(m), Some(sp), Some(op)) => {
                let mpos = self.world.submarines[m].position;
                // The port has moved with the outpost.
                let port = self.world.submarines[o].entity(op.id);
                let center = port.map_or([0.0; 2], |e| e.rect.center());
                let op_now = self.point_in_level(o, center);
                let dp = [
                    op_now.x - (sp.pos[0] - mpos[0]),
                    op_now.y - (sp.pos[1] - mpos[1]) - op.docked_distance,
                ];
                let d = docked_borders(self.world, prefabs, m);
                Some((
                    Vec2::new(dp[0] + d.x as f32, dp[1] + (d.y - d.h) as f32),
                    Vec2::new(dp[0] + (d.x + d.w) as f32, dp[1] + d.y as f32),
                ))
            }
            _ => None,
        };
        self.outpost_ring(o, predicted);
        // Step 11: positions of interest of the outpost's non-path
        // waypoints.
        let sub = &self.world.submarines[o];
        let pois: Vec<_> = sub
            .entities
            .iter()
            .filter_map(|e| match &e.kind {
                EntityKind::WayPoint(w) if !w.is_path() => {
                    Some(self.point_in_level(o, e.rect.center()).trunc())
                }
                _ => None,
            })
            .collect();
        for p in pois {
            self.g.level.positions_of_interest.push(PositionOfInterest {
                position: p,
                position_type: PositionType::Outpost,
                cave: None,
                ruin: None,
                submarine: Some(o),
                is_valid: true,
            });
        }
        // Step 12: name (teams are the simulation's, §16.4).
        if let Some(name) = self.location(is_start).and_then(|l| l.display_name.clone()) {
            self.world.submarines[o].name = name;
        }
    }

    /// Where a point of submarine `s` is in the level; what is made of it is cut off to whole pixels,
    /// so the last bit counts.
    pub(super) fn point_in_level(&self, s: usize, local: [f32; 2]) -> Vec2 {
        let position = self.world.submarines[s].position;
        let [x, y] = point_in_level(position, self.hidden_position(s), local);
        Vec2::new(x, y)
    }

    /// The hidden position of submarine `s`, also before there is a physics world.
    pub(super) fn hidden_position(&self, s: usize) -> [f32; 2] {
        let hidden = match &self.physics {
            Some(p) => p.scene().hidden_position(s),
            None => {
                let height = self.g.level.height as f32;
                let all = hidden_positions(self.world, self.content.prefabs, height);
                all.get(s).copied()
            }
        };
        hidden.unwrap_or_default()
    }

    /// §16.6: the outpost waypoint ring.
    fn outpost_ring(&mut self, o: usize, predicted: Option<(Vec2, Vec2)>) {
        let b = own_borders(&self.world.submarines[o], self.content.prefabs);
        let pos = placed_at(self.world.submarines[o].position);
        let half = Vec2::new(b.w as f32 / 2.0, b.h as f32 / 2.0);
        let mut lo = Vec2::new(pos[0] - half.x, pos[1] - half.y);
        let mut hi = Vec2::new(pos[0] + half.x, pos[1] + half.y);
        if let Some((a, z)) = predicted {
            lo = Vec2::new(lo.x.min(a.x), lo.y.min(a.y));
            hi = Vec2::new(hi.x.max(z.x), hi.y.max(z.y));
        }
        let c = (lo + hi) * 0.5;
        let h = (hi - lo) * 0.5;
        let (w_level, h_level) = (self.g.level.width as f32, self.g.level.height as f32);
        let mut list: Vec<WaypointId> = Vec::new();
        let mut prev: Option<WaypointId> = None;
        for i in 0..20 {
            let angle = i as f32 / 20.0 * std::f32::consts::TAU;
            let dir = Vec2::new(angle.cos(), angle.sin());
            let p = c
                + Vec2::new(dir.x * h.x, dir.y * h.y)
                + Vec2::new(dir.x * RING_DISTANCE.x, dir.y * RING_DISTANCE.y);
            if p.x < 0.0 || p.x > w_level || p.y < 0.0 || p.y > h_level {
                continue;
            }
            if self.g.level.is_inside_wall(p) {
                continue;
            }
            let wp = self.g.point_waypoint(p, None);
            if let Some(pr) = prev {
                self.g.level.link(pr, wp);
            }
            prev = Some(wp);
            list.push(wp);
        }
        if list.len() > 2 {
            let (f, l) = (list[0], list[list.len() - 1]);
            self.g.level.link(f, l);
        }
        // Step 3.
        let tunnel_wps: Vec<WaypointId> = self
            .g
            .level
            .tunnels
            .iter()
            .flat_map(|t| t.waypoints.iter().copied())
            .collect();
        for wp in list.clone() {
            let p = self.g.level.waypoints[wp].position();
            if p.y > c.y {
                continue;
            }
            let target = self.closest_waypoint(&tunnel_wps, p, None, &|l, t| {
                // The direction counts: a ray does not hit what it starts in.
                l.ray_clear(l.g.level.waypoints[t].position(), p)
            });
            if let Some(t) = target {
                list.extend(self.g.connect_with_points(t, wp, RING_INTERVAL));
            }
        }
        // Step 4.
        let dirs = [
            Vec2::new(-1.0, 0.0),
            Vec2::new(-0.5, -0.5),
            Vec2::new(0.0, -1.0),
            Vec2::new(0.5, -0.5),
            Vec2::new(1.0, 0.0),
        ];
        let ring = list.clone();
        list.extend(self.entrance_waypoints(o, &ring, RING_INTERVAL, &dirs));
        // Step 5.
        for wp in list {
            self.g.level.waypoints[wp].submarine = Some(o);
        }
    }
}
