// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Generating a new campaign map from its seed, and the campaign start.
//!
//! Rules: `docs/specs/campaign-map.md` §4 and §6.1. The synced stream is
//! the server-and-client stream of `random.md` §3.1; random factions and
//! mission unlocks inside type changes use the caller's unsynced stream
//! (§17 decision 1 (a)). Crack-line draws are made only in client mode
//! (§6.2, §17 decision 2).

use abyssal_core::collections::HashSet;

use abyssal_core::random::{GameRng, MtRandom, random_index, range_f32, shuffle, string_to_int};
use abyssal_core::voronoi::{Bounds, Point, Voronoi};

use super::MapError;
use super::content::{AreaSetting, BiomeGate, FactionSpec, MapContent, id_eq};
use super::drawing::{CrackLine, crack_line};
use super::level_data::{self, ConnectionLevelInput, lerp, reseed};
use super::model::{CampaignMap, Connection, LevelData, Location, Radiation};
use super::names::{MapTexts, display_name, random_name};
use super::rules::{
    ChangeTypeOptions, apply_fixed_factions, change_type, crack_line_draws, difficulty_at,
    initial_missions, random_faction, random_location_type,
};

/// Who generates the map (§6.2): a client build makes the crack-line draws,
/// a dedicated server does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GenerationMode {
    /// Single player or any client build.
    Client,
    /// Dedicated server.
    DedicatedServer,
}

/// Campaign `WorldHostility` (`campaign-setup.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorldHostility {
    /// `Low`.
    Low,
    /// `Medium`.
    Medium,
    /// `High`.
    High,
    /// `Hellish`.
    Hellish,
}

/// The campaign inputs of generation (§2.6).
#[derive(Debug, Clone)]
pub struct GenerationOptions {
    /// Map seed (may be empty).
    pub seed: String,
    /// Level difficulty multiplier `m` of the world hostility.
    pub level_difficulty_multiplier: f32,
    /// World hostility.
    pub world_hostility: WorldHostility,
    /// Tutorial enabled.
    pub tutorial_enabled: bool,
    /// Radiation enabled.
    pub radiation_enabled: bool,
    /// Campaign metadata `campaign.endings`.
    pub campaign_endings: i32,
    /// Single-player campaign.
    pub single_player: bool,
    /// Client or dedicated server.
    pub mode: GenerationMode,
}

impl GenerationOptions {
    /// Single-player defaults: medium hostility (`m` = 1), no tutorial,
    /// radiation on, no finished campaigns, client mode.
    pub fn single_player(seed: &str) -> Self {
        Self {
            seed: seed.to_owned(),
            level_difficulty_multiplier: 1.0,
            world_hostility: WorldHostility::Medium,
            tutorial_enabled: false,
            radiation_enabled: true,
            campaign_endings: 0,
            single_player: true,
            mode: GenerationMode::Client,
        }
    }
}

/// A generated map and the synced stream as generation left it.
#[derive(Debug, Clone)]
pub struct Generated {
    /// The map, started (§6.1).
    pub map: CampaignMap,
    /// The synced stream after generation.
    pub synced: MtRandom,
    /// The connections' crack lines (client mode; empty otherwise).
    pub crack_lines: Vec<CrackLine>,
}

/// A connection while the graph is built.
#[derive(Debug, Clone)]
struct GConn {
    ends: [usize; 2],
    length: f32,
    biome: Option<String>,
    difficulty: f32,
    level: Option<LevelData>,
    locked: bool,
}

/// A count record of a counted location type (§4.4).
#[derive(Debug, Clone)]
struct CountRecord {
    zone: Option<i32>,
    biome: Option<String>,
    amount: i32,
}

/// Generation state. Locations and connections live in arenas that never
/// shrink; `list` and `clist` are the map's location and connection lists
/// (arena ids in list order). A location's `connections` hold arena
/// connection ids until the final model is built.
struct Gen<'a> {
    content: &'a MapContent,
    texts: &'a dyn MapTexts,
    opts: &'a GenerationOptions,
    synced: MtRandom,
    unsynced: &'a mut MtRandom,
    locs: Vec<Location>,
    list: Vec<usize>,
    conns: Vec<GConn>,
    clist: Vec<usize>,
    counts: Vec<(usize, Vec<CountRecord>)>,
    filled: Vec<bool>,
    retype: Vec<usize>,
    gate_count: Vec<i32>,
}

fn dist_sq(a: [f32; 2], b: [f32; 2]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    dx * dx + dy * dy
}

fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    dist_sq(a, b).sqrt()
}

fn same_biome(a: Option<&str>, b: Option<&str>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => id_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

/// Result of the end-of-map step (§4.23 steps 2–6).
struct EndResult {
    end_locations: Vec<usize>,
    /// False when step 2 found no end or no before-end location ("stop here").
    complete: bool,
}

/// Generates a new map and starts the campaign on it (§4, §6.1).
pub fn generate(
    content: &MapContent,
    texts: &dyn MapTexts,
    opts: &GenerationOptions,
    unsynced: &mut MtRandom,
) -> Result<Generated, MapError> {
    let (mut map, mut synced, complete) = build_graph(content, texts, opts, unsynced)?;
    if complete {
        end_location_setup(&mut map, content, texts, &mut synced, unsynced)?;
    }
    start_campaign(&mut map, content, texts, opts, &mut synced, unsynced)?;
    // §6.1 step 11.
    let crack_lines = match opts.mode {
        GenerationMode::Client => crack_lines(&map, content, &mut synced),
        _ => Vec::new(),
    };
    // The picks were made on their streams (§3.8); unlocking draws from the
    // unsynced one only.
    super::missions::settle(&mut map, content, unsynced);
    crate::home_harbor::outpost::settle(&mut map, content);
    Ok(Generated {
        map,
        synced,
        crack_lines,
    })
}

/// §4.1–§4.23 step 6: the graph, types, names, factions and level data.
/// Returns the map (not started), the synced stream and whether §4.23 ran
/// to its end.
fn build_graph(
    content: &MapContent,
    texts: &dyn MapTexts,
    opts: &GenerationOptions,
    unsynced: &mut MtRandom,
) -> Result<(CampaignMap, MtRandom, bool), MapError> {
    let mut synced = MtRandom::from_u32(0);
    reseed(&mut synced, &opts.seed)?;
    let p = &content.params;
    let gate_count = (0..=p.difficulty_zones.max(0))
        .map(|z| {
            usize::try_from(z)
                .ok()
                .and_then(|z| p.gate_count.get(z))
                .copied()
                .unwrap_or_else(|| {
                    if z > 0 && z < p.difficulty_zones {
                        tracing::error!("map: GateCount has no entry for zone {z}; using 1");
                    }
                    1
                })
        })
        .collect();
    let mut g = Gen {
        content,
        texts,
        opts,
        synced,
        unsynced,
        locs: Vec::new(),
        list: Vec::new(),
        conns: Vec::new(),
        clist: Vec::new(),
        counts: Vec::new(),
        filled: Vec::new(),
        retype: Vec::new(),
        gate_count,
    };
    let sites = g.sites()?;
    g.count_types();
    g.graph(&sites)?;
    g.remove_short_connections();
    g.register();
    g.merge_close_locations();
    g.sort_connection_lists();
    g.remove_duplicates();
    let gates = g.choose_gates();
    g.remove_crossings(&gates);
    g.fix_dead_ends()?;
    g.remove_orphans_and_assign_biomes()?;
    g.retype_gates();
    g.force_gate_types();
    g.connection_difficulties();
    g.start_outpost();
    g.positioned_types();
    g.location_levels_and_factions()?;
    g.counted_types();
    let ends = g.connection_levels_and_end()?;
    let complete = ends.complete;
    let (map, synced) = g.into_model(ends)?;
    Ok((map, synced, complete))
}

impl Gen<'_> {
    fn x(&self, l: usize) -> f32 {
        self.locs[l].position[0]
    }

    fn zone(&self, l: usize) -> i32 {
        self.content.params.zone(self.x(l))
    }

    fn other(&self, c: usize, l: usize) -> usize {
        let e = self.conns[c].ends;
        if e[0] == l { e[1] } else { e[0] }
    }

    fn type_index(&self, l: usize) -> Option<usize> {
        self.content
            .location_type_index(&self.locs[l].location_type)
    }

    fn is_end_biome(&self, l: usize) -> bool {
        self.locs[l]
            .biome
            .as_deref()
            .and_then(|b| self.content.biome(b))
            .is_some_and(|b| b.is_end_biome)
    }

    fn used_names(&self) -> (Vec<String>, Vec<String>) {
        let ids = self
            .list
            .iter()
            .map(|l| self.locs[*l].name_identifier.clone())
            .collect();
        let names = self
            .list
            .iter()
            .map(|l| self.locs[*l].display_name.clone())
            .collect();
        (ids, names)
    }

    /// §4.2–§4.3.
    fn sites(&mut self) -> Result<Vec<[f32; 2]>, MapError> {
        let p = &self.content.params;
        let [ix, iy] = p.voronoi_site_interval;
        let [vx, vy] = p.voronoi_site_variance;
        if ix <= 0 || iy <= 0 {
            return Err(MapError::Generation(
                "VoronoiSiteInterval must be positive".to_owned(),
            ));
        }
        let mut sites = Vec::new();
        let mut x = 10;
        while x < p.width - 10 {
            let mut y = 10;
            while y < p.height - 10 {
                let r1 = range_f32(&mut self.synced, -0.5, 0.5);
                let r2 = range_f32(&mut self.synced, -0.5, 0.5);
                sites.push([x as f32 + vx as f32 * r1, y as f32 + vy as f32 * r2]);
                y += iy;
            }
            x += ix;
        }
        let zw = p.zone_width();
        let zones = if p.border_sites {
            p.difficulty_zones
        } else {
            0
        };
        for k in 1..=zones {
            let mut y = 10;
            while y < p.height - 10 {
                sites.push([k as f32 * zw, y as f32]);
                y += 2 * iy;
            }
        }
        Ok(sites)
    }

    /// §4.4.
    fn count_types(&mut self) {
        let content = self.content;
        for ti in content.types_by_identifier() {
            let ty = &content.location_types[ti];
            for s in &ty.area_settings {
                let (Some(min), Some(max)) = (s.min_count, s.max_count) else {
                    continue;
                };
                if !s.has_counts() {
                    continue;
                }
                if let Some(b) = &s.biome
                    && content.biome(b).is_none()
                {
                    tracing::warn!(
                        "map: location type \"{}\" counts biome \"{b}\", which does not exist",
                        ty.identifier
                    );
                    continue;
                }
                let amount = self.synced.next_range(min, max);
                if amount <= 0 {
                    continue;
                }
                let k = match self.counts.iter().position(|(t, _)| *t == ti) {
                    Some(k) => k,
                    None => {
                        self.counts.push((ti, Vec::new()));
                        self.counts.len() - 1
                    }
                };
                let records = &mut self.counts[k].1;
                let existing = records.iter_mut().find(|r| match &s.biome {
                    Some(b) => r.biome.as_deref().is_some_and(|rb| id_eq(rb, b)),
                    None => r.biome.is_none() && r.zone == s.zone,
                });
                match existing {
                    Some(r) => r.amount += amount,
                    None => records.push(CountRecord {
                        zone: if s.biome.is_some() { None } else { s.zone },
                        biome: s.biome.clone(),
                        amount,
                    }),
                }
            }
        }
    }

    /// §4.6.1: a new location at `p` (not yet in the list).
    fn create_location(&mut self, p: [f32; 2]) -> Result<usize, MapError> {
        let content = self.content;
        let zone = content.params.zone(p[0]);
        let hint = content
            .biome_at(p[0])
            .map(|i| content.level.biomes[i].identifier.clone());
        let ti = random_location_type(content, &mut self.synced, zone, hint.as_deref())?;
        let ty = &content.location_types[ti];
        let (ids, names) = self.used_names();
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let pick = random_name(ty, &mut self.synced, &ids, &names, self.texts);
        let mut loc = Location::new(&ty.identifier, p);
        loc.name_identifier = pick.name_identifier;
        loc.raw_name = pick.raw_name;
        if let Some(f) = pick.format_index {
            loc.name_format_index = f;
        }
        loc.display_name = display_name(
            Some(ty),
            &loc.name_identifier,
            loc.raw_name.as_deref(),
            loc.name_format_index,
            self.texts,
        );
        loc.portrait_id = string_to_int(&loc.name_identifier);
        self.locs.push(loc);
        self.filled.push(false);
        Ok(self.locs.len() - 1)
    }

    fn new_conn(&mut self, a: usize, b: usize) -> usize {
        let length = dist(self.locs[a].position, self.locs[b].position);
        self.conns.push(GConn {
            ends: [a, b],
            length,
            biome: None,
            difficulty: 0.0,
            level: None,
            locked: false,
        });
        self.conns.len() - 1
    }

    /// §4.5–§4.6.
    fn graph(&mut self, sites: &[[f32; 2]]) -> Result<(), MapError> {
        let p = &self.content.params;
        let (w, h) = (p.width as f32, p.height as f32);
        let points: Vec<Point> = sites
            .iter()
            .map(|s| Point::new(f64::from(s[0]), f64::from(s[1])))
            .collect();
        let bounds = Bounds {
            min_x: 0.0,
            max_x: f64::from(p.width),
            min_y: 0.0,
            max_y: f64::from(p.height),
        };
        let edges = Voronoi::new(0.5)
            .generate(&points, bounds)
            .map_err(|e| MapError::Generation(format!("Voronoi graph: {e}")))?;
        if edges.is_empty() {
            return Err(MapError::Generation(
                "the Voronoi graph has no edges".to_owned(),
            ));
        }
        let margin = [10f32.min(0.1 * w), 10f32.min(0.2 * h)];
        let inside = |q: [f32; 2]| {
            q[0] >= margin[0] && q[0] <= w - margin[0] && q[1] >= margin[1] && q[1] <= h - margin[1]
        };
        for e in edges {
            let p1 = [e.p1.x as f32, e.p1.y as f32];
            let p2 = [e.p2.x as f32, e.p2.y as f32];
            if p1 == p2 || !inside(p1) || !inside(p2) {
                continue;
            }
            let at = |l: &usize| self.locs[*l].position == p1 || self.locs[*l].position == p2;
            let mut first = self.list.iter().copied().find(at);
            let mut second = self
                .list
                .iter()
                .copied()
                .find(|l| Some(*l) != first && at(l));
            if first.is_none() {
                self.synced.next_below(1);
                let pos = if second.is_some_and(|s| self.locs[s].position == p1) {
                    p2
                } else {
                    p1
                };
                let l = self.create_location(pos)?;
                self.list.push(l);
                first = Some(l);
            }
            let first = first.unwrap_or_default();
            if second.is_none() {
                self.synced.next_below(1);
                let pos = if self.locs[first].position == p1 {
                    p2
                } else {
                    p1
                };
                let l = self.create_location(pos)?;
                self.list.push(l);
                second = Some(l);
            }
            let c = self.new_conn(first, second.unwrap_or_default());
            self.clist.push(c);
        }
        Ok(())
    }

    /// §4.7.
    fn remove_short_connections(&mut self) {
        let d = self.content.params.min_connection_distance;
        let min2 = d * d;
        let mut i = self.clist.len();
        while i > 0 {
            i -= 1;
            let c = self.clist[i];
            let [a, b] = self.conns[c].ends;
            if dist_sq(self.locs[a].position, self.locs[b].position) > min2 {
                continue;
            }
            self.clist.remove(i);
            for &o in &self.clist {
                for end in &mut self.conns[o].ends {
                    if *end == a {
                        *end = b;
                    }
                }
            }
        }
    }

    /// §4.8.
    fn register(&mut self) {
        for &c in &self.clist {
            let [a, b] = self.conns[c].ends;
            self.locs[a].connections.push(c);
            self.locs[b].connections.push(c);
        }
    }

    /// §4.9.
    fn merge_close_locations(&mut self) {
        let d = self.content.params.min_location_distance;
        let min2 = d * d;
        let mut i = self.list.len();
        while i > 0 {
            i -= 1;
            let mut j = self.list.len();
            while j > i + 1 {
                j -= 1;
                let (li, lj) = (self.list[i], self.list[j]);
                if dist_sq(self.locs[li].position, self.locs[lj].position) > min2 {
                    continue;
                }
                for c in self.locs[lj].connections.clone() {
                    let ends = &mut self.conns[c].ends;
                    if ends[0] == lj {
                        ends[0] = li;
                    } else {
                        ends[1] = li;
                    }
                    if ends[0] != ends[1] {
                        self.locs[li].connections.push(c);
                    } else if let Some(k) = self.clist.iter().position(|x| *x == c) {
                        self.clist.remove(k);
                    }
                }
                let keep: Vec<usize> = self.locs[li]
                    .connections
                    .iter()
                    .copied()
                    .filter(|c| self.other(*c, li) != lj)
                    .collect();
                self.locs[li].connections = keep;
                self.list.remove(j);
            }
        }
    }

    /// §4.10.
    fn sort_connection_lists(&mut self) {
        let index: abyssal_core::collections::HashMap<usize, i64> = self
            .clist
            .iter()
            .enumerate()
            .map(|(i, c)| (*c, i as i64))
            .collect();
        for &l in &self.list {
            self.locs[l]
                .connections
                .sort_by_key(|c| index.get(c).copied().unwrap_or(-1));
        }
    }

    /// §4.11.
    fn remove_duplicates(&mut self) {
        let n = self.clist.len();
        let ends: Vec<[usize; 2]> = self.clist.iter().map(|c| self.conns[*c].ends).collect();
        let keep: Vec<bool> = (0..n)
            .map(|i| {
                let [a, b] = ends[i];
                !ends[i + 1..]
                    .iter()
                    .any(|[c, d]| (a == *c || a == *d) && (b == *c || b == *d))
            })
            .collect();
        let mut k = 0;
        self.clist.retain(|_| {
            k += 1;
            keep[k - 1]
        });
    }

    fn centre(&self, c: usize) -> [f32; 2] {
        let [a, b] = self.conns[c].ends;
        let (pa, pb) = (self.locs[a].position, self.locs[b].position);
        [(pa[0] + pb[0]) / 2.0, (pa[1] + pb[1]) / 2.0]
    }

    fn gate_count(&self, zone: i32) -> i32 {
        usize::try_from(zone)
            .ok()
            .and_then(|z| self.gate_count.get(z))
            .copied()
            .unwrap_or(1)
    }

    fn left_right(&self, c: usize) -> (usize, usize) {
        let [a, b] = self.conns[c].ends;
        if self.x(a) < self.x(b) {
            (a, b)
        } else {
            (b, a)
        }
    }

    /// §4.12: chosen gates per border (indexed by the left zone).
    fn choose_gates(&mut self) -> Vec<Vec<usize>> {
        let zones = self.content.params.difficulty_zones.max(0);
        let mut order = self.clist.clone();
        shuffle(&mut self.synced, &mut order);
        let half = (self.content.params.height / 2) as f32;
        let mut gates: Vec<Vec<usize>> = vec![Vec::new(); usize::try_from(zones).unwrap_or(0) + 1];
        for c in order {
            let [a, b] = self.conns[c].ends;
            let (za, zb) = (self.zone(a), self.zone(b));
            if za == zb {
                continue;
            }
            let z1 = za.min(zb);
            let gc = self.gate_count(z1);
            if gc == 0 {
                continue;
            }
            let (l, r) = self.left_right(c);
            let xl = self.x(l);
            let xr = self.x(r);
            if !self.locs[l]
                .connections
                .iter()
                .any(|cc| self.x(self.other(*cc, l)) < xl)
            {
                continue;
            }
            if !self.locs[r]
                .connections
                .iter()
                .any(|cc| self.x(self.other(*cc, r)) > xr)
            {
                continue;
            }
            let Some(chosen) = usize::try_from(z1).ok().and_then(|z| gates.get(z)) else {
                continue;
            };
            let shares = |g: &usize| {
                let ge = self.conns[*g].ends;
                ge.contains(&a) || ge.contains(&b)
            };
            let new = if chosen.is_empty() {
                Some(None)
            } else if gc == 1 {
                let mine = (self.centre(c)[1] - half).abs();
                let theirs = (self.centre(chosen[0])[1] - half).abs();
                (mine < theirs).then_some(Some(0))
            } else if (chosen.len() as i32) < gc && !chosen.iter().any(shares) {
                Some(None)
            } else {
                None
            };
            let chosen = &mut gates[usize::try_from(z1).unwrap_or(0)];
            match new {
                Some(Some(k)) => chosen[k] = c,
                Some(None) => chosen.push(c),
                None => {}
            }
        }
        for z in 1..zones {
            if self.gate_count(z) > 0 && gates[usize::try_from(z).unwrap_or(0)].is_empty() {
                tracing::error!("map: no connections between zones {z} and {}", z + 1);
            }
        }
        gates
    }

    /// §4.13.
    fn remove_crossings(&mut self, gates: &[Vec<usize>]) {
        let content = self.content;
        let zones = content.params.difficulty_zones;
        let gate_factions: Vec<String> = content
            .factions_by_identifier()
            .into_iter()
            .map(|i| &content.factions[i])
            .filter(|f| f.primary_percentage > 0.0)
            .map(|f| f.identifier.clone())
            .collect();
        let mut i = self.clist.len();
        while i > 0 {
            i -= 1;
            let c = self.clist[i];
            let [a, b] = self.conns[c].ends;
            let (za, zb) = (self.zone(a), self.zone(b));
            if za == zb || za == zones || zb == zones {
                continue;
            }
            let left = za.min(zb);
            if self.gate_count(left) == 0 {
                continue;
            }
            let pos = usize::try_from(left)
                .ok()
                .and_then(|z| gates.get(z))
                .and_then(|g| g.iter().position(|x| *x == c));
            let Some(gi) = pos else {
                self.clist.remove(i);
                continue;
            };
            let (l, _) = self.left_right(c);
            let capable = self
                .type_index(l)
                .is_some_and(|t| content.location_types[t].gate_capable());
            if !capable {
                self.retype.push(l);
            }
            self.locs[l].is_gate_between_biomes = true;
            self.conns[c].locked = true;
            if !gate_factions.is_empty() {
                self.locs[l].faction = Some(gate_factions[gi % gate_factions.len()].clone());
            }
        }
        let alive: HashSet<usize> = self.clist.iter().copied().collect();
        for loc in &mut self.locs {
            loc.connections.retain(|c| alive.contains(c));
        }
    }

    /// §4.14.
    fn fix_dead_ends(&mut self) -> Result<(), MapError> {
        let mut k = 0;
        while k < self.clist.len() {
            let c = self.clist[k];
            k += 1;
            if !self.conns[c].locked {
                continue;
            }
            let [a, b] = self.conns[c].ends;
            let r = if self.x(a) > self.x(b) { a } else { b };
            let xr = self.x(r);
            if !self.locs[r]
                .connections
                .iter()
                .all(|cc| self.x(self.other(*cc, r)) < xr)
            {
                continue;
            }
            let mut best: Option<(usize, f32)> = None;
            for &l in &self.list {
                if l == r || self.x(l) < xr {
                    continue;
                }
                let d = dist_sq(self.locs[l].position, self.locs[r].position);
                if best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((l, d));
                }
            }
            let Some((target, _)) = best else {
                return Err(MapError::Generation(
                    "a gate leads to a dead end with nothing to its right".to_owned(),
                ));
            };
            let nc = self.new_conn(r, target);
            self.clist.push(nc);
            self.locs[r].connections.push(nc);
            self.locs[target].connections.push(nc);
            if self.opts.mode == GenerationMode::Client {
                let length = self.conns[nc].length;
                crack_line_draws(&mut self.synced, length, &self.content.params);
            }
        }
        Ok(())
    }

    /// §4.16.
    fn remove_orphans_and_assign_biomes(&mut self) -> Result<(), MapError> {
        let content = self.content;
        let used: HashSet<usize> = self
            .clist
            .iter()
            .flat_map(|c| self.conns[*c].ends)
            .collect();
        self.list.retain(|l| used.contains(l));
        let zw = content.params.zone_width();
        let by_id = content.biomes_by_identifier();
        for k in 1..=content.params.difficulty_zones {
            let boundary = k as f32 * zw;
            let allowed: Vec<usize> = by_id
                .iter()
                .copied()
                .filter(|i| content.level.biomes[*i].allowed_zones.contains(&k))
                .collect();
            for idx in 0..self.list.len() {
                let l = self.list[idx];
                if self.locs[l].biome.is_some() || self.x(l) >= boundary {
                    continue;
                }
                if allowed.is_empty() {
                    return Err(MapError::Generation(format!(
                        "no biome allowed in zone {k}"
                    )));
                }
                let n = i32::try_from(allowed.len()).unwrap_or(i32::MAX);
                let pick = usize::try_from(self.synced.next_int() % n).unwrap_or(0);
                self.locs[l].biome = Some(content.level.biomes[allowed[pick]].identifier.clone());
            }
        }
        for idx in 0..self.clist.len() {
            let c = self.clist[idx];
            if self.conns[c].biome.is_some() {
                continue;
            }
            let [a, b] = self.conns[c].ends;
            let right = if self.x(a) > self.x(b) { a } else { b };
            self.conns[c].biome = self.locs[right].biome.clone();
        }
        Ok(())
    }

    fn records(&self, ti: usize) -> Option<&Vec<CountRecord>> {
        self.counts.iter().find(|(t, _)| *t == ti).map(|(_, r)| r)
    }

    /// §4.19 "subtract one".
    fn subtract_one(&mut self, ti: usize, l: usize) {
        let zone = self.zone(l);
        let biome = self.locs[l].biome.clone();
        let Some((_, recs)) = self.counts.iter_mut().find(|(t, _)| *t == ti) else {
            return;
        };
        if let Some(r) = recs
            .iter_mut()
            .find(|r| r.zone == Some(zone) && r.amount > 0)
        {
            r.amount -= 1;
        }
        if let Some(b) = biome
            && let Some(r) = recs
                .iter_mut()
                .find(|r| r.biome.as_deref().is_some_and(|rb| id_eq(rb, &b)) && r.amount > 0)
        {
            r.amount -= 1;
        }
    }

    /// §4.19 "remaining for an area setting".
    fn remaining_for(&self, ti: usize, s: &AreaSetting) -> i32 {
        let Some(recs) = self.records(ti) else {
            return 0;
        };
        recs.iter()
            .find(|r| match &s.biome {
                Some(b) => r.biome.as_deref().is_some_and(|rb| id_eq(rb, b)),
                None => r.biome.is_none() && r.zone == s.zone,
            })
            .map_or(0, |r| r.amount)
    }

    fn change_type(&mut self, l: usize, ti: usize) {
        change_type(
            self.content,
            self.texts,
            &mut self.locs[l],
            ti,
            ChangeTypeOptions {
                create_stores: false,
                unlock_missions: false,
                critically_radiated: false,
            },
            self.unsynced,
        );
    }

    /// §4.19 "change type and rename".
    fn change_type_and_rename(&mut self, l: usize, ti: usize) {
        let before = self.locs[l].location_type.clone();
        self.change_type(l, ti);
        if self.locs[l].location_type != before {
            // Its resources are drawn by the name it still has.
            crate::home_harbor::outpost::renew(self.content, &mut self.locs[l], l);
        }
        let ty = &self.content.location_types[ti];
        if let Some(forced) = &ty.forced_name {
            self.locs[l].name_identifier = forced.clone();
            self.locs[l].raw_name = None;
        } else {
            let (ids, names) = self.used_names();
            let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            let pick = random_name(ty, &mut self.synced, &ids, &names, self.texts);
            let loc = &mut self.locs[l];
            loc.name_identifier = pick.name_identifier;
            loc.raw_name = pick.raw_name;
            if let Some(f) = pick.format_index {
                loc.name_format_index = f;
            }
        }
        let loc = &mut self.locs[l];
        loc.display_name = display_name(
            Some(ty),
            &loc.name_identifier,
            loc.raw_name.as_deref(),
            loc.name_format_index,
            self.texts,
        );
    }

    /// §4.17.
    fn retype_gates(&mut self) {
        let content = self.content;
        let capable: Vec<usize> = content
            .types_by_identifier()
            .into_iter()
            .filter(|t| content.location_types[*t].gate_capable())
            .collect();
        for l in self.retype.clone() {
            let zone = self.zone(l);
            let biome = self.locs[l].biome.clone();
            let matches = |s: &AreaSetting| s.matches(zone, biome.as_deref());
            let tiers: [Vec<usize>; 3] = [
                capable
                    .iter()
                    .copied()
                    .filter(|t| {
                        content.location_types[*t]
                            .area_settings
                            .iter()
                            .any(|s| matches(s) && s.commonness > 0.0)
                    })
                    .collect(),
                capable
                    .iter()
                    .copied()
                    .filter(|t| {
                        content.location_types[*t]
                            .area_settings
                            .iter()
                            .any(|s| matches(s) && s.min_count.is_some_and(|m| m > 0))
                    })
                    .collect(),
                capable
                    .iter()
                    .copied()
                    .filter(|t| {
                        !content.location_types[*t]
                            .area_settings
                            .iter()
                            .any(|s| s.commonness > 0.0 || s.has_counts())
                    })
                    .collect(),
            ];
            let Some(mut tier) = tiers.into_iter().find(|t| !t.is_empty()) else {
                tracing::error!("map: no gate-capable location type for a biome gate");
                continue;
            };
            tier.sort_by_key(|t| content.location_types[*t].numeric_id);
            let Some(k) = random_index(&mut self.synced, tier.len()) else {
                continue;
            };
            let ti = tier[k];
            self.change_type(l, ti);
            self.subtract_one(ti, l);
        }
    }

    /// §4.18.
    fn force_gate_types(&mut self) {
        let content = self.content;
        let forced: Vec<usize> = content
            .types_by_identifier()
            .into_iter()
            .filter(|t| content.location_types[*t].biome_gate == BiomeGate::Force)
            .collect();
        if forced.is_empty() {
            return;
        }
        for l in self.list.clone() {
            if !self.locs[l].is_gate_between_biomes {
                continue;
            }
            let zone = self.zone(l);
            let biome = self.locs[l].biome.clone();
            for &ti in &forced {
                let ty = &content.location_types[ti];
                if ty.has_counts() {
                    let recs = self.records(ti);
                    let left_zone = recs
                        .and_then(|r| r.iter().find(|r| r.zone == Some(zone)))
                        .map_or(0, |r| r.amount);
                    let left_biome = recs
                        .and_then(|r| {
                            r.iter().find(|r| {
                                r.biome.as_deref().is_some_and(|rb| {
                                    biome.as_deref().is_some_and(|b| id_eq(rb, b))
                                })
                            })
                        })
                        .map_or(0, |r| r.amount);
                    if left_zone <= 0 && left_biome <= 0 {
                        continue;
                    }
                }
                if let FactionSpec::Named(f) = &ty.faction
                    && !self.locs[l]
                        .faction
                        .as_deref()
                        .is_some_and(|lf| id_eq(lf, f))
                {
                    continue;
                }
                if self.locs[l].is_type(&ty.identifier) {
                    self.filled[l] = true;
                    self.subtract_one(ti, l);
                    break;
                }
                let valid = ty
                    .area_settings
                    .iter()
                    .any(|s| s.matches(zone, biome.as_deref()));
                if !self.filled[l] && valid {
                    self.filled[l] = true;
                    self.change_type_and_rename(l, ti);
                    self.subtract_one(ti, l);
                    break;
                }
            }
        }
    }

    /// §4.20 step 1.
    fn connection_difficulties(&mut self) {
        let content = self.content;
        let m = self.opts.level_difficulty_multiplier;
        for idx in 0..self.clist.len() {
            let c = self.clist[idx];
            let [a, b] = self.conns[c].ends;
            let cb = self.conns[c]
                .biome
                .as_deref()
                .and_then(|b| content.biome(b));
            let gate = self.locs[a].is_gate_between_biomes || self.locs[b].is_gate_between_biomes;
            let d = if gate {
                let mut d = f32::MAX;
                for e in [a, b] {
                    if let Some(bd) = self.locs[e].biome.as_deref().and_then(|x| content.biome(x)) {
                        d = d.min(bd.max_difficulty);
                    }
                }
                if let Some(cb) = cb {
                    d = d.min(cb.adjusted_max_difficulty());
                }
                d
            } else {
                let cx = (self.x(a) + self.x(b)) / 2.0;
                difficulty_at(cx, content.params.width, cb, m)
            };
            self.conns[c].difficulty = d;
        }
    }

    /// §4.20 step 2.
    fn start_outpost(&mut self) {
        let mut start: Option<usize> = None;
        for &l in &self.list {
            if start.is_none_or(|s| self.x(l) < self.x(s)) {
                start = Some(l);
            }
        }
        if let (Some(s), Some(ti)) = (start, self.content.location_type_index("outpost")) {
            self.change_type_and_rename(s, ti);
            self.filled[s] = true;
        }
    }

    /// §4.20 step 3.
    fn positioned_types(&mut self) {
        let content = self.content;
        for (ti, ty) in content.location_types.iter().enumerate() {
            for s in &ty.area_settings {
                let Some(dp) = s.desired_position else {
                    continue;
                };
                let remaining = self.remaining_for(ti, s);
                if remaining <= 0 {
                    continue;
                }
                let area: Vec<usize> = self
                    .list
                    .iter()
                    .copied()
                    .filter(|l| {
                        !self.locs[*l].is_gate_between_biomes
                            && s.matches(self.zone(*l), self.locs[*l].biome.as_deref())
                    })
                    .collect();
                if area.is_empty() {
                    continue;
                }
                let min_x = area.iter().map(|l| self.x(*l)).fold(f32::MAX, f32::min);
                let max_x = area.iter().map(|l| self.x(*l)).fold(f32::MIN, f32::max);
                let target = lerp(min_x, max_x, dp);
                let mut cand: Vec<usize> = area.into_iter().filter(|l| !self.filled[*l]).collect();
                cand.sort_by(|a, b| {
                    (self.x(*a) - target)
                        .abs()
                        .total_cmp(&(self.x(*b) - target).abs())
                });
                for l in cand
                    .into_iter()
                    .take(usize::try_from(remaining).unwrap_or(0))
                {
                    self.change_type_and_rename(l, ti);
                    self.filled[l] = true;
                    self.subtract_one(ti, l);
                }
            }
        }
    }

    /// §4.21.
    fn location_levels_and_factions(&mut self) -> Result<(), MapError> {
        let content = self.content;
        let m = self.opts.level_difficulty_multiplier;
        for idx in 0..self.list.len() {
            let l = self.list[idx];
            let biome_id = self.locs[l].biome.clone().unwrap_or_default();
            let biome = content.biome(&biome_id);
            let diff = difficulty_at(self.x(l), content.params.width, biome, m);
            let level = level_data::location_level(
                content,
                &mut self.synced,
                &self.locs[l].name_identifier,
                idx,
                &biome_id,
                diff,
            )?;
            self.locs[l].level = Some(level);
            let Some(ti) = self.type_index(l) else {
                continue;
            };
            let ty = &content.location_types[ti];
            apply_fixed_factions(content, &mut self.locs[l], ty);
            if ty.friendly_outpost() {
                if !ty.faction.is_fixed() && self.locs[l].faction.is_none() {
                    self.locs[l].faction = random_faction(content, &mut self.synced, false);
                }
                if !ty.secondary_faction.is_fixed() && self.locs[l].secondary_faction.is_none() {
                    self.locs[l].secondary_faction =
                        random_faction(content, &mut self.synced, true);
                }
            }
        }
        for l in self.retype.clone() {
            if let Some(ti) = self.type_index(l) {
                let picks = initial_missions(&content.location_types[ti], &mut self.synced);
                self.locs[l].initial_missions.extend(picks);
            }
        }
        Ok(())
    }

    /// The non-end-biome location with the largest x (first wins).
    fn before_end(&self) -> Option<usize> {
        let mut best: Option<usize> = None;
        for &l in &self.list {
            if self.is_end_biome(l) {
                continue;
            }
            if best.is_none_or(|b| self.x(l) > self.x(b)) {
                best = Some(l);
            }
        }
        best
    }

    /// §4.22.
    fn counted_types(&mut self) {
        let content = self.content;
        let before_end = self.before_end();
        let mut order: Vec<usize> = self
            .list
            .iter()
            .copied()
            .filter(|l| Some(*l) != before_end)
            .collect();
        shuffle(&mut self.synced, &mut order);
        for l in order {
            if self.filled[l] {
                continue;
            }
            let gate = self.locs[l].is_gate_between_biomes;
            let cur = self.type_index(l).map(|t| &content.location_types[t]);
            if gate && cur.is_some_and(|t| t.biome_gate == BiomeGate::Force) {
                continue;
            }
            if !self
                .counts
                .iter()
                .any(|(_, r)| r.iter().any(|r| r.amount > 0))
            {
                break;
            }
            let zone = self.zone(l);
            let biome = self.locs[l].biome.clone();
            let mut zone_matches: Vec<usize> = Vec::new();
            let mut biome_matches: Vec<usize> = Vec::new();
            for (ti, recs) in &self.counts {
                if gate && content.location_types[*ti].biome_gate == BiomeGate::Deny {
                    continue;
                }
                for r in recs.iter().filter(|r| r.amount > 0) {
                    if r.zone == Some(zone) {
                        zone_matches.push(*ti);
                    }
                    if r.biome
                        .as_deref()
                        .is_some_and(|rb| biome.as_deref().is_some_and(|b| id_eq(rb, b)))
                    {
                        biome_matches.push(*ti);
                    }
                }
            }
            let chosen = if !zone_matches.is_empty() && !biome_matches.is_empty() {
                zone_matches
                    .iter()
                    .copied()
                    .find(|t| biome_matches.contains(t))
                    .or(zone_matches.first().copied())
            } else {
                zone_matches.first().or(biome_matches.first()).copied()
            };
            let Some(ti) = chosen else { continue };
            self.subtract_one(ti, l);
            self.change_type_and_rename(l, ti);
            self.filled[l] = true;
        }
        for (ti, recs) in &self.counts {
            for r in recs.iter().filter(|r| r.amount > 0) {
                tracing::warn!(
                    "map: {} more location(s) of type \"{}\" could not be placed ({})",
                    r.amount,
                    content.location_types[*ti].identifier,
                    r.biome
                        .clone()
                        .unwrap_or_else(|| format!("zone {}", r.zone.unwrap_or(0)))
                );
            }
        }
    }

    fn beacon_chance(&self, a: usize, b: usize) -> f32 {
        let chance = |l: usize| {
            self.type_index(l).map_or(0.0, |t| {
                self.content.location_types[t].beacon_station_chance
            })
        };
        chance(a).max(chance(b))
    }

    fn connection_level(&mut self, c: usize) -> Result<LevelData, MapError> {
        let [a, b] = self.conns[c].ends;
        let seed = |l: usize| {
            self.locs[l]
                .level
                .as_ref()
                .map(|lv| lv.seed.clone())
                .unwrap_or_default()
        };
        let (s1, s2) = (seed(a), seed(b));
        let transition = !same_biome(self.locs[a].biome.as_deref(), self.locs[b].biome.as_deref());
        let biome = self.conns[c].biome.clone().unwrap_or_default();
        let input = ConnectionLevelInput {
            first_seed: &s1,
            second_seed: &s2,
            transition,
            biome: &biome,
            difficulty: self.conns[c].difficulty,
            length: self.conns[c].length,
            beacon_chance: self.beacon_chance(a, b),
        };
        level_data::connection_level(self.content, &mut self.synced, input)
    }

    /// §4.23 steps 1–6.
    fn connection_levels_and_end(&mut self) -> Result<EndResult, MapError> {
        for idx in 0..self.clist.len() {
            let c = self.clist[idx];
            let level = self.connection_level(c)?;
            self.conns[c].level = Some(level);
        }
        let p = &self.content.params;
        let target = [p.width as f32 - 0.7 * p.zone_width(), (p.height / 2) as f32];
        let mut end: Option<usize> = None;
        let mut best = f32::MAX;
        for &l in &self.list {
            if !self.is_end_biome(l) {
                continue;
            }
            let d = dist_sq(self.locs[l].position, target);
            if end.is_none() || d < best {
                end = Some(l);
                best = d;
            }
        }
        let end = end.or(self.list.first().copied());
        let before_end = self.before_end();
        let (Some(end), Some(before_end)) = (end, before_end) else {
            return Ok(EndResult {
                end_locations: end.into_iter().collect(),
                complete: false,
            });
        };
        // Step 3: more end locations by a depth-first walk.
        let end_biome = self.locs[end].biome.clone();
        let wanted = end_biome
            .as_deref()
            .and_then(|b| self.content.biome(b))
            .map_or(1, |b| b.end_biome_location_count.max(1));
        let mut ends = vec![end];
        self.walk_end(end, end_biome.as_deref(), wanted, &mut ends);
        // Step 4.
        if let Some(ti) = self.content.location_type_index("none") {
            change_type(
                self.content,
                self.texts,
                &mut self.locs[before_end],
                ti,
                ChangeTypeOptions {
                    create_stores: false,
                    unlock_missions: true,
                    critically_radiated: false,
                },
                self.unsynced,
            );
        }
        self.locs[before_end].forbid_type_changes = true;
        // Step 5.
        let mut i = self.list.len();
        while i > 0 {
            i -= 1;
            let l = self.list[i];
            if !self.is_end_biome(l) {
                continue;
            }
            for c in self.locs[l].connections.clone() {
                let [a, b] = self.conns[c].ends;
                self.locs[a].connections.retain(|x| *x != c);
                self.locs[b].connections.retain(|x| *x != c);
                self.clist.retain(|x| *x != c);
            }
            if !ends.contains(&l) {
                self.list.remove(i);
            }
        }
        // Step 6.
        if self.locs[before_end].connections.is_empty() {
            let mut other: Option<usize> = None;
            for &l in &self.list {
                if l == before_end || self.is_end_biome(l) {
                    continue;
                }
                if other.is_none_or(|o| self.x(l) > self.x(o)) {
                    other = Some(l);
                }
            }
            match other {
                Some(o) => self.end_connection(before_end, o, end_biome.clone())?,
                None => tracing::error!("map: nothing to connect the location before the end to"),
            }
        }
        self.end_connection(before_end, end, end_biome)?;
        Ok(EndResult {
            end_locations: ends,
            complete: true,
        })
    }

    fn walk_end(&self, from: usize, biome: Option<&str>, wanted: i32, ends: &mut Vec<usize>) {
        for &c in &self.locs[from].connections {
            if ends.len() >= usize::try_from(wanted).unwrap_or(1) {
                return;
            }
            if !same_biome(self.conns[c].biome.as_deref(), biome) {
                continue;
            }
            let o = self.other(c, from);
            if ends.contains(&o) {
                continue;
            }
            ends.push(o);
            if ends.len() >= usize::try_from(wanted).unwrap_or(1) {
                return;
            }
            self.walk_end(o, biome, wanted, ends);
        }
    }

    fn end_connection(
        &mut self,
        a: usize,
        b: usize,
        biome: Option<String>,
    ) -> Result<(), MapError> {
        let c = self.new_conn(a, b);
        self.conns[c].biome = biome;
        self.conns[c].difficulty = 100.0;
        let level = self.connection_level(c)?;
        self.conns[c].level = Some(level);
        self.clist.push(c);
        self.locs[a].connections.push(c);
        self.locs[b].connections.push(c);
        Ok(())
    }

    /// The final index-based model.
    fn into_model(mut self, ends: EndResult) -> Result<(CampaignMap, MtRandom), MapError> {
        let loc_index: abyssal_core::collections::HashMap<usize, usize> =
            self.list.iter().enumerate().map(|(i, l)| (*l, i)).collect();
        let conn_index: abyssal_core::collections::HashMap<usize, usize> = self
            .clist
            .iter()
            .enumerate()
            .map(|(i, c)| (*c, i))
            .collect();
        let mut connections = Vec::with_capacity(self.clist.len());
        for &c in &self.clist {
            let gc = &mut self.conns[c];
            let map_end = |l: usize| {
                loc_index.get(&l).copied().ok_or_else(|| {
                    MapError::Generation("a connection ends at a removed location".to_owned())
                })
            };
            connections.push(Connection {
                locations: [map_end(gc.ends[0])?, map_end(gc.ends[1])?],
                length: gc.length,
                biome: gc.biome.take(),
                difficulty: gc.difficulty,
                level: gc.level.take(),
                passed: false,
                locked: gc.locked,
                source: None,
            });
        }
        let mut locations = Vec::with_capacity(self.list.len());
        for &l in &self.list {
            let mut loc = std::mem::replace(&mut self.locs[l], Location::new("", [0.0, 0.0]));
            loc.connections = loc
                .connections
                .iter()
                .filter_map(|c| conn_index.get(c).copied())
                .collect();
            locations.push(loc);
        }
        let end_locations = ends
            .end_locations
            .iter()
            .filter_map(|l| loc_index.get(l).copied())
            .collect();
        let p = &self.content.params;
        let radiation = p.radiation.as_ref().map(|r| Radiation {
            amount: r.starting_radiation,
            enabled: self.opts.radiation_enabled,
            critical_threshold: r.critical_radiation_threshold,
            source: None,
        });
        let map = CampaignMap {
            seed: self.opts.seed.clone(),
            width: p.width,
            height: p.height,
            locations,
            connections,
            start_location: None,
            end_locations,
            current_location: None,
            selected_location: None,
            selected_connection: None,
            current_location_connection: None,
            world_step_count: 0,
            discovered: Vec::new(),
            visited: Vec::new(),
            visited_remotely: Vec::new(),
            furthest_discovered: None,
            order_tracking_unknown: false,
            radiation,
            loaded_version: None,
            discovered_source: None,
            visited_source: None,
            source: None,
        };
        Ok((map, self.synced))
    }
}

// ---- steps on the final model ----------------------------------------------------------------

fn location_biome<'c>(
    content: &'c MapContent,
    loc: &Location,
) -> Option<&'c super::content::Biome> {
    loc.biome.as_deref().and_then(|b| content.biome(b))
}

/// Rebuilds a connection's level data on the model (§5.2).
pub(crate) fn rebuild_connection_level(
    map: &mut CampaignMap,
    content: &MapContent,
    synced: &mut MtRandom,
    c: usize,
) -> Result<(), MapError> {
    let conn = &map.connections[c];
    let [a, b] = conn.locations;
    let (la, lb) = (&map.locations[a], &map.locations[b]);
    let seed = |l: &Location| {
        l.level
            .as_ref()
            .map(|lv| lv.seed.clone())
            .unwrap_or_default()
    };
    let chance = |l: &Location| {
        content
            .location_type(&l.location_type)
            .map_or(0.0, |t| t.beacon_station_chance)
    };
    let (s1, s2) = (seed(la), seed(lb));
    let biome = conn.biome.clone().unwrap_or_default();
    let input = ConnectionLevelInput {
        first_seed: &s1,
        second_seed: &s2,
        transition: !same_biome(la.biome.as_deref(), lb.biome.as_deref()),
        biome: &biome,
        difficulty: conn.difficulty,
        length: conn.length,
        beacon_chance: chance(la).max(chance(lb)),
    };
    let level = level_data::connection_level(content, synced, input)?;
    map.connections[c].level = Some(level);
    Ok(())
}

/// Rebuilds a location's level data on the model (§5.1, seed with its
/// current index).
pub(crate) fn rebuild_location_level(
    map: &mut CampaignMap,
    content: &MapContent,
    synced: &mut MtRandom,
    l: usize,
    difficulty: f32,
) -> Result<(), MapError> {
    let loc = &map.locations[l];
    let biome = loc.biome.clone().unwrap_or_default();
    let level =
        level_data::location_level(content, synced, &loc.name_identifier, l, &biome, difficulty)?;
    map.locations[l].level = Some(level);
    Ok(())
}

/// End location setup (§4.23 step 7, also run on every load).
pub fn end_location_setup(
    map: &mut CampaignMap,
    content: &MapContent,
    texts: &dyn MapTexts,
    synced: &mut MtRandom,
    unsynced: &mut MtRandom,
) -> Result<(), MapError> {
    let end_biome = content
        .end_biome()
        .ok_or_else(|| MapError::Generation("there is no end biome".to_owned()))?;
    let end_biome_id = content.level.biomes[end_biome].identifier.clone();
    let zones = content.params.difficulty_zones;
    let end_type = content
        .types_by_numeric_id()
        .into_iter()
        .find(|t| {
            content.location_types[*t]
                .area_settings
                .iter()
                .any(|s| s.commonness > 0.0 && s.matches(zones, Some(&end_biome_id)))
        })
        .ok_or_else(|| MapError::Generation("no location type for the end biome".to_owned()))?;
    let ty = &content.location_types[end_type];
    for (k, e) in map.end_locations.clone().into_iter().enumerate() {
        if e >= map.locations.len() {
            continue;
        }
        let biome_ok = map.locations[e]
            .biome
            .as_deref()
            .is_some_and(|b| id_eq(b, &end_biome_id));
        if !biome_ok {
            map.locations[e].biome = Some(end_biome_id.clone());
            let difficulty = map.locations[e]
                .level
                .as_ref()
                .map_or(0.0, |l| l.difficulty);
            rebuild_location_level(map, content, synced, e, difficulty)?;
        }
        let radiated = map.locations[e].is_critically_radiated(map.radiation.as_ref());
        change_type(
            content,
            texts,
            &mut map.locations[e],
            end_type,
            ChangeTypeOptions {
                create_stores: true,
                unlock_missions: true,
                critically_radiated: radiated,
            },
            unsynced,
        );
        let loc = &mut map.locations[e];
        if let Some(forced) = &ty.forced_name {
            loc.name_identifier = forced.clone();
            loc.raw_name = None;
            loc.display_name = display_name(
                Some(ty),
                &loc.name_identifier,
                None,
                loc.name_format_index,
                texts,
            );
        }
        if let Some(level) = &mut loc.level {
            let chosen = level_data::choose_params(
                content,
                synced,
                &map.seed,
                super::content::LevelType::Outpost,
                level.difficulty,
                &level.biome,
                false,
            )?;
            if let Some(i) = chosen {
                level.generation_params = content.level.params[i].identifier.clone();
            }
            level.forced_outpost_params = content
                .outpost_end_indices
                .iter()
                .find(|o| usize::try_from(o.force_to_end_location_index).ok() == Some(k))
                .map(|o| o.identifier.clone());
        }
    }
    Ok(())
}

/// The non-end-biome location with the largest x (first wins), on the model.
pub fn before_end_location(map: &CampaignMap, content: &MapContent) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (i, l) in map.locations.iter().enumerate() {
        if location_biome(content, l).is_some_and(|b| b.is_end_biome) {
            continue;
        }
        if best.is_none_or(|b| l.position[0] > map.locations[b].position[0]) {
            best = Some(i);
        }
    }
    best
}

/// The crack line of every connection (§4.15, client builds).
pub fn crack_lines(
    map: &CampaignMap,
    content: &MapContent,
    synced: &mut MtRandom,
) -> Vec<CrackLine> {
    map.connections
        .iter()
        .map(|c| {
            let [a, b] = c.locations.map(|l| map.locations[l].position);
            crack_line(synced, a, b, &content.params)
        })
        .collect()
}

/// The campaign start after generation (§6.1).
fn start_campaign(
    map: &mut CampaignMap,
    content: &MapContent,
    texts: &dyn MapTexts,
    opts: &GenerationOptions,
    synced: &mut MtRandom,
    unsynced: &mut MtRandom,
) -> Result<(), MapError> {
    if map.locations.is_empty() {
        return Err(MapError::Generation("the map has no locations".to_owned()));
    }
    let x = |map: &CampaignMap, i: usize| map.locations[i].position[0];
    // Step 2.
    let mut start: Option<usize> = None;
    for i in 0..map.locations.len() {
        if map.locations[i].is_type("outpost") && start.is_none_or(|s| x(map, i) < x(map, s)) {
            start = Some(i);
        }
    }
    if start.is_none() {
        for i in 0..map.locations.len() {
            let friendly = content
                .location_type(&map.locations[i].location_type)
                .is_some_and(|t| t.friendly_outpost());
            if friendly && start.is_none_or(|s| x(map, i) < x(map, s)) {
                start = Some(i);
            }
        }
    }
    let start = start.ok_or_else(|| MapError::Generation("no start outpost".to_owned()))?;
    map.start_location = Some(start);
    map.current_location = Some(start);
    map.furthest_discovered = Some(start);
    // Step 3.
    let start_faction = content
        .factions
        .iter()
        .find(|f| f.start_outpost)
        .map(|f| f.identifier.clone());
    map.locations[start].secondary_faction = None;
    if start_faction.is_some() {
        map.locations[start].faction = start_faction.clone();
    }
    // Step 4.
    let outpost_type = content.location_type_index("outpost");
    for c in map.locations[start].connections.clone() {
        let other = map.connections[c].other(start);
        let radiation = map.radiation.clone();
        if !map.locations[other].has_outpost(content, radiation.as_ref())
            && let Some(ti) = outpost_type
        {
            change_type(
                content,
                texts,
                &mut map.locations[other],
                ti,
                ChangeTypeOptions {
                    create_stores: false,
                    unlock_missions: true,
                    critically_radiated: false,
                },
                unsynced,
            );
        }
        let ty = content.location_type(&map.locations[other].location_type);
        if map.locations[other].has_outpost(content, radiation.as_ref())
            && ty.is_some_and(|t| t.friendly_outpost() && !t.faction.is_fixed())
        {
            map.locations[other].faction = start_faction.clone();
        }
    }
    // Step 5.
    if opts.campaign_endings == 0
        && matches!(
            opts.world_hostility,
            WorldHostility::Low | WorldHostility::Medium
        )
    {
        rebuild_location_level(map, content, synced, start, 0.0)?;
        for c in map.locations[start].connections.clone() {
            if map.connections[c].difficulty > 0.0 {
                map.connections[c].difficulty = 0.0;
                rebuild_connection_level(map, content, synced, c)?;
            }
        }
    }
    // Step 6.
    let tutorial = content.location_type_index("tutorialoutpost");
    let forced_start: Option<usize> =
        if opts.single_player && opts.tutorial_enabled && tutorial.is_some() {
            tutorial
        } else {
            let cand: Vec<usize> = content
                .types_by_numeric_id()
                .into_iter()
                .filter(|t| content.location_types[*t].force_as_start_outpost)
                .collect();
            random_index(synced, cand.len()).map(|k| cand[k])
        };
    if let Some(ti) = forced_start {
        change_type(
            content,
            texts,
            &mut map.locations[start],
            ti,
            ChangeTypeOptions {
                create_stores: true,
                unlock_missions: true,
                critically_radiated: false,
            },
            unsynced,
        );
    }
    crate::home_harbor::shortcuts::generate(map, content, synced);
    // Step 8.
    map.discover(start);
    map.visit(start, true, true, false);
    // Step 9.
    for loc in &mut map.locations {
        loc.original_faction = loc.faction.clone();
        loc.original_type = loc.location_type.clone();
        if let Some(ty) = content.location_type(&loc.location_type) {
            let picks = initial_missions(ty, synced);
            loc.initial_missions.extend(picks);
        }
    }
    // Step 10.
    if let Some(&end) = map.end_locations.first()
        && !reachable(map, start, end)
    {
        tracing::error!("map: the end location cannot be reached from the start");
    }
    let zone1_outpost = map
        .locations
        .iter()
        .any(|l| l.is_type("outpost") && content.params.zone(l.position[0]) == 1);
    if !zone1_outpost {
        tracing::error!("map: no outpost in the first zone");
    }
    Ok(())
}

/// Breadth-first reachability over connections (§3.1).
pub fn reachable(map: &CampaignMap, from: usize, to: usize) -> bool {
    let mut seen = vec![false; map.locations.len()];
    let mut queue = std::collections::VecDeque::from([from]);
    while let Some(l) = queue.pop_front() {
        if l == to {
            return true;
        }
        if std::mem::replace(&mut seen[l], true) {
            continue;
        }
        for &c in &map.locations[l].connections {
            let o = map.connections[c].other(l);
            if !seen[o] {
                queue.push_back(o);
            }
        }
    }
    false
}

#[cfg(test)]
#[path = "generate_tests.rs"]
mod tests;
