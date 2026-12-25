// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Building the outpost submarine from the selected modules: loading each
//! module with its own id remap, joining gaps, overlap resolution, moving
//! the modules into place, oxygen links, unused doors, draw depth,
//! ladders, water and recentring. Hallways are in [`super::hallway`].
//!
//! Rules: `docs/specs/outpost-generation.md` §10–§12, §14, §15.

use abyssal_core::collections::HashMap;

use abyssal_content::outposts::modules::{Sides, SubFile};
use abyssal_content::outposts::params::OutpostGenerationParams;
use abyssal_content::prefabs::{ItemPrefab, MapPrefabs};
use abyssal_core::random::{GameRng, range_f32};
use abyssal_xml::Element;

use super::geometry::{BRect, crosses_edges, nearly_equal2, segments_intersect, strictly_inside};
use super::select::{Entries, Layout, PickContext, direction};
use crate::entities::{EntityKind, MapEntity, Rect, WayPoint};
use crate::submarine::{
    EntityList, Version, file_id, hide_layers, load_entity_list, parse_version,
};
use crate::{EntityId, EntityIds, IdRemap};

/// Why a build attempt failed (§10.6, §11).
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum BuildError {
    /// A module could not be loaded.
    #[error("loading module {0} failed: {1}")]
    Module(String, String),
    /// A joining gap is missing.
    #[error("module {0}: no gap on the {1} side")]
    MissingGap(String, &'static str),
    /// Overlaps could not be resolved in 20 passes.
    #[error("could not resolve module overlaps")]
    Overlaps,
}

/// Per-entity facts the generator needs besides the record.
#[derive(Debug, Clone, Default)]
pub(crate) struct Meta {
    /// Removed (deleted) entity.
    pub removed: bool,
    /// `RemoveIfLinkedOutpostDoorInUse` (default true).
    pub remove_if_linked: bool,
}

/// One placed module during the build.
#[derive(Debug, Clone)]
pub(crate) struct ModBuild {
    /// Arena id of the selection record; none when it was not selected.
    pub rec: Option<usize>,
    /// Record index (stored on items as the original module index).
    pub index: usize,
    /// Module file.
    pub module: usize,
    /// Build index of the previous module.
    pub prev: Option<usize>,
    /// Own joining side.
    pub own_side: Sides,
    /// Entities (indices into the outpost list) in module order.
    pub entities: Vec<usize>,
    /// Gaps of the module.
    pub gaps: Vec<usize>,
    /// Real offset (§10.4).
    pub offset: [f32; 2],
    /// Temporary move (§11).
    pub temp: [f32; 2],
    /// Hull bounds in file coordinates.
    pub hull_bounds: BRect,
    /// Wall bounds in file coordinates.
    pub wall_bounds: BRect,
    /// The module's joining gap.
    pub this_gap: Option<usize>,
    /// The previous module's joining gap.
    pub prev_gap: Option<usize>,
    /// Gap centres in file coordinates (this, previous).
    pub this_gap_center: [f32; 2],
    /// The previous gap centre in the previous module's file coordinates.
    pub prev_gap_center: [f32; 2],
    /// Hallway entities (§12.2 step 15).
    pub hallway: Vec<usize>,
    /// Wires between the junction boxes at both ends; they count as part of
    /// the hallway even where there is none.
    pub wires: Vec<usize>,
    /// Fulfils an entry that needs downward visibility.
    pub downward: bool,
    /// Bounds of what can be seen of it, in file coordinates.
    pub visible: BRect,
    /// The gaps with the rects they have in the file.
    pub file_gaps: Vec<(EntityId, Rect)>,
}

impl ModBuild {
    pub(super) fn position(&self) -> [f32; 2] {
        [self.offset[0] + self.temp[0], self.offset[1] + self.temp[1]]
    }
}

/// The outpost being built.
pub(crate) struct Builder<'a> {
    pub prefabs: &'a MapPrefabs,
    pub modules: &'a [SubFile],
    pub params: &'a OutpostGenerationParams,
    pub ctx: PickContext<'a>,
    /// The full available list of §2.3 (hallway picks).
    pub available: &'a [usize],
    /// Id offset O.
    pub offset: u16,
    /// Hidden position H.
    pub hidden: [f32; 2],
    pub ids: EntityIds,
    pub entities: Vec<MapEntity>,
    pub meta: Vec<Meta>,
    pub by_id: HashMap<EntityId, usize>,
    pub mods: Vec<ModBuild>,
    pub issues: Vec<String>,
    pub hull_decals: Vec<(EntityId, Vec<Element>)>,
    pub module_tags: Vec<(EntityId, Vec<String>)>,
    /// Gap → linked hulls (after §12.1).
    pub gap_hulls: HashMap<usize, Vec<usize>>,
    /// Original module index of each item (§10.2 step 3).
    pub module_index: HashMap<EntityId, usize>,
    /// Max moves M (§11).
    pub max_moves: i32,
    /// Gap → its door.
    pub door_map: HashMap<usize, usize>,
    /// The element of each entity: module file and child of its root.
    pub elements: HashMap<EntityId, (u32, u32)>,
    /// Synced draws the entities loaded last still have to make
    /// ([`crate::wearable_draws`]).
    pub wearables: usize,
}

/// Does the item prefab have a component of that name?
pub(crate) fn has_component(prefab: &ItemPrefab, name: &str) -> bool {
    prefab
        .components
        .iter()
        .any(|c| c.name.eq_ignore_ascii_case(name))
}

/// A gap's horizontal flag and rect centre.
pub(super) fn gap_center(e: &MapEntity) -> [f32; 2] {
    e.rect.center()
}

impl<'a> Builder<'a> {
    pub(crate) fn item_prefab(&self, i: usize) -> Option<&'a ItemPrefab> {
        match &self.entities[i].kind {
            EntityKind::Item(item) => self.prefabs.items.get(item.prefab).map(|p| &**p),
            _ => None,
        }
    }

    pub(crate) fn is_item_with(&self, i: usize, component: &str) -> bool {
        self.item_prefab(i)
            .is_some_and(|p| has_component(p, component))
    }

    pub(crate) fn is_door(&self, i: usize) -> bool {
        self.item_prefab(i).is_some_and(|p| p.door.is_some())
    }

    pub(crate) fn is_ladder(&self, i: usize) -> bool {
        self.is_item_with(i, "ladder")
    }

    pub(crate) fn alive(&self, i: usize) -> bool {
        !self.meta[i].removed
    }

    /// Adds an entity created by the generator.
    pub(crate) fn push(&mut self, e: MapEntity, meta: Meta) -> usize {
        let i = self.entities.len();
        self.by_id.insert(e.id, i);
        self.entities.push(e);
        self.meta.push(meta);
        i
    }

    /// Deletes an entity and frees its id.
    pub(crate) fn remove(&mut self, i: usize) {
        if self.meta[i].removed {
            return;
        }
        self.meta[i].removed = true;
        self.ids.free(self.entities[i].id);
        // Drop links to it from waypoints (unlink first, §12.8).
        let id = self.entities[i].id;
        for e in &mut self.entities {
            e.links.retain(|l| *l != id);
        }
    }

    pub(crate) fn index_of(&self, id: EntityId) -> Option<usize> {
        self.by_id.get(&id).copied().filter(|&i| self.alive(i))
    }

    /// The door of a gap: the first door item (entity order) whose first
    /// linked gap is it.
    pub(crate) fn door_of(&self, gap: usize) -> Option<usize> {
        self.door_map.get(&gap).copied().filter(|&d| self.alive(d))
    }

    /// Records the doors of entities `from..` (§6.2: a door's first linked
    /// gap).
    pub(crate) fn map_doors(&mut self, from: usize) {
        for d in from..self.entities.len() {
            if !self.is_door(d) {
                continue;
            }
            let gap = self.entities[d].links.iter().find_map(|l| {
                self.by_id
                    .get(l)
                    .copied()
                    .filter(|&j| matches!(self.entities[j].kind, EntityKind::Gap(_)))
            });
            if let Some(g) = gap {
                self.door_map.entry(g).or_insert(d);
            }
        }
    }

    /// `UseBetweenOutpostModules` of a door (default true).
    pub(super) fn door_usable_between_modules(&self, door: usize) -> bool {
        let EntityKind::Item(item) = &self.entities[door].kind else {
            return true;
        };
        let Some(prefab) = self.prefabs.items.get(item.prefab) else {
            return true;
        };
        let Some(def) = &prefab.door else {
            return true;
        };
        item.components
            .get(def.component)
            .and_then(Option::as_ref)
            .and_then(|e| e.attr("usebetweenoutpostmodules"))
            .or_else(|| {
                prefab.components[def.component]
                    .element
                    .attr("usebetweenoutpostmodules")
            })
            .and_then(|v| abyssal_xml::values::parse_bool(v).ok())
            .unwrap_or(true)
    }

    /// The first waypoint (list order) whose gap is `gap`.
    pub(crate) fn waypoint_of_gap(&self, gap: usize) -> Option<usize> {
        let gid = self.entities[gap].id;
        (0..self.entities.len()).find(|&i| {
            self.alive(i)
                && matches!(&self.entities[i].kind, EntityKind::WayPoint(w) if w.gap == Some(gid))
        })
    }

    // ---- §10.2 loading ----

    /// Loads the entities of a module file at the running offset, where the
    /// file has them; returns the module and the next running offset.
    pub(crate) fn read_module(
        &mut self,
        module: usize,
        index: usize,
        running: u16,
    ) -> Result<(ModBuild, u16), BuildError> {
        let file = &self.modules[module];
        let root: &Element = &file.root();
        let fail = |m: String| BuildError::Module(file.name.clone(), m);
        let version: Version = match root.attr("gameversion") {
            Some(v) => parse_version(v).ok_or_else(|| fail(format!("invalid version {v}")))?,
            None => [0; 4],
        };
        let remap = IdRemap::new(root.children.iter().map(file_id), running)
            .map_err(|e| fail(e.to_string()))?;
        let list: EntityList<'_> = load_entity_list(
            &mut self.ids,
            root,
            self.prefabs,
            remap,
            running,
            version,
            false,
        )
        .map_err(|e| fail(e.to_string()))?;
        let EntityList {
            mut entities,
            issues,
            hull_decals,
            sources,
            ..
        } = list;
        for issue in issues {
            self.issues.push(format!("{}: {issue}", file.name));
        }
        self.hull_decals.extend(hull_decals);
        self.wearables += crate::wearable_draws(&entities, self.prefabs);
        // Step 7: layers hidden by default.
        hide_layers(root, &mut entities);
        let next = entities
            .iter()
            .map(|e| e.id.0)
            .max()
            .ok_or_else(|| fail("the module has no entities".to_owned()))?
            .wrapping_add(1);
        let first = self.entities.len();
        let mut list_idx = Vec::new();
        let mut gaps = Vec::new();
        for (e, src) in entities.into_iter().zip(sources) {
            let remove_if_linked = root
                .children
                .get(src)
                .and_then(|el| el.attr("removeiflinkedoutpostdoorinuse"))
                .and_then(|v| abyssal_xml::values::parse_bool(v).ok())
                .unwrap_or(true);
            if matches!(e.kind, EntityKind::Item(_)) {
                self.module_index.insert(e.id, index);
            }
            self.elements.insert(e.id, (module as u32, src as u32));
            if matches!(e.kind, EntityKind::Hull(_)) {
                self.module_tags.push((e.id, file.info.flags.clone()));
            }
            let is_gap = matches!(e.kind, EntityKind::Gap(_));
            let i = self.push(
                e,
                Meta {
                    remove_if_linked,
                    ..Meta::default()
                },
            );
            if is_gap {
                gaps.push(i);
            }
            list_idx.push(i);
        }
        self.map_doors(first);
        let hull_bounds = BRect::bounds(
            list_idx
                .iter()
                .filter(|&&i| matches!(self.entities[i].kind, EntityKind::Hull(_)))
                .map(|&i| BRect::from_rect(&self.entities[i].rect)),
        );
        let wall_bounds = BRect::bounds(
            list_idx
                .iter()
                .filter(|&&i| match &self.entities[i].kind {
                    EntityKind::Structure(s) => self
                        .prefabs
                        .structures
                        .get(s.prefab)
                        .is_some_and(|p| p.body),
                    _ => false,
                })
                .map(|&i| BRect::from_rect(&self.entities[i].rect)),
        );
        let visible = BRect::bounds(
            list_idx
                .iter()
                .filter(|&&i| match &self.entities[i].kind {
                    EntityKind::Structure(_) | EntityKind::Hull(_) => true,
                    EntityKind::Item(item) => {
                        item.container.is_none() && !self.is_item_with(i, "wire")
                    }
                    _ => false,
                })
                .map(|&i| BRect::from_rect(&self.entities[i].rect)),
        );
        let file_gaps = gaps
            .iter()
            .map(|&g: &usize| (self.entities[g].id, self.entities[g].rect))
            .collect();
        let mb = ModBuild {
            rec: None,
            index,
            module,
            prev: None,
            own_side: Sides::NONE,
            entities: list_idx,
            gaps,
            offset: [0.0; 2],
            temp: [0.0; 2],
            hull_bounds,
            wall_bounds,
            this_gap: None,
            prev_gap: None,
            this_gap_center: [0.0; 2],
            prev_gap_center: [0.0; 2],
            hallway: Vec::new(),
            wires: Vec::new(),
            downward: false,
            visible,
            file_gaps,
        };
        Ok((mb, next))
    }

    /// Loads module `k` of the placed list at the running offset; returns
    /// the next running offset.
    /// Makes the synced draws of what has been loaded.
    pub(crate) fn draw_wearables(&mut self, rng: &mut impl GameRng) {
        for _ in 0..std::mem::take(&mut self.wearables) {
            rng.next_double();
        }
    }

    pub(crate) fn load_module(
        &mut self,
        layout: &Layout,
        entries: &Entries,
        k: usize,
        running: u16,
    ) -> Result<u16, BuildError> {
        let rec = &layout.recs[layout.placed[k]];
        let file = &self.modules[rec.module];
        let (mut mb, next) = self.read_module(rec.module, rec.index, running)?;
        let prev = rec
            .previous
            .and_then(|p| self.mods.iter().position(|m| m.rec == Some(p)));
        mb.rec = Some(layout.placed[k]);
        mb.prev = prev;
        mb.own_side = rec.own_side;
        mb.downward = rec
            .fulfilled
            .iter()
            .any(|&e| entries.list[e].require_downwards_visibility);
        // Step 9: joining (§10.3–§10.4).
        if let Some(p) = prev {
            let prev_side = rec.own_side.opposite();
            let pg = self
                .gap_on_side(&self.mods[p].entities, &self.mods[p].gaps, prev_side)
                .ok_or_else(|| {
                    BuildError::MissingGap(
                        self.modules[self.mods[p].module].name.clone(),
                        prev_side.name(),
                    )
                })?;
            let tg = self
                .gap_on_side(&mb.entities, &mb.gaps, rec.own_side)
                .ok_or_else(|| BuildError::MissingGap(file.name.clone(), rec.own_side.name()))?;
            let pc = gap_center(&self.entities[pg]);
            let tc = gap_center(&self.entities[tg]);
            let po = self.mods[p].offset;
            let mut offset = [pc[0] + po[0] - tc[0], pc[1] + po[1] - tc[1]];
            if self.params.always_generate_hallways
                && (self.door_of(tg).is_some() || self.door_of(pg).is_some())
            {
                let d = direction(rec.own_side);
                offset[0] += d[0] * self.params.min_hallway_length;
                offset[1] += d[1] * self.params.min_hallway_length;
            }
            mb.offset = offset;
            mb.this_gap = Some(tg);
            mb.prev_gap = Some(pg);
            mb.this_gap_center = tc;
            mb.prev_gap_center = pc;
        }
        self.mods.push(mb);
        Ok(next)
    }

    /// §10.3: the gap on a side of a module's entity list.
    pub(super) fn gap_on_side(&self, list: &[usize], gaps: &[usize], side: Sides) -> Option<usize> {
        let hulls: Vec<Rect> = list
            .iter()
            .filter(|&&i| matches!(self.entities[i].kind, EntityKind::Hull(_)))
            .map(|&i| self.entities[i].rect)
            .collect();
        let mut best: Option<(usize, f32)> = None;
        for &g in gaps {
            if self
                .door_of(g)
                .is_some_and(|d| !self.door_usable_between_modules(d))
            {
                continue;
            }
            let EntityKind::Gap(gap) = &self.entities[g].kind else {
                continue;
            };
            let r = self.entities[g].rect;
            let c = r.center();
            let horizontal = matches!(side, Sides::RIGHT | Sides::LEFT);
            if gap.horizontal != horizontal {
                continue;
            }
            let (value, sign) = match side {
                Sides::RIGHT => (c[0], 1.0),
                Sides::LEFT => (c[0], -1.0),
                Sides::TOP => (c[1], 1.0),
                Sides::BOTTOM => (c[1], -1.0),
                _ => continue,
            };
            let blocked = hulls.iter().any(|h| {
                let hc = h.center();
                if horizontal {
                    let overlaps = h.bottom() <= r.y && r.bottom() <= h.y;
                    overlaps && (hc[0] - c[0]) * sign > 0.0
                } else {
                    let overlaps = h.x <= r.x + r.w && r.x <= h.x + h.w;
                    overlaps && (hc[1] - c[1]) * sign > 0.0
                }
            });
            if blocked {
                continue;
            }
            if best.is_none_or(|(_, b)| value * sign > b * sign) {
                best = Some((g, value));
            }
        }
        best.map(|(g, _)| g)
    }

    // ---- §11 overlaps ----

    pub(super) fn wall_at(&self, m: usize) -> BRect {
        self.mods[m].wall_bounds.moved(self.mods[m].position())
    }

    fn records_overlap(&self, a: usize, b: usize) -> bool {
        let related = self.mods[a].prev == Some(b) || self.mods[b].prev == Some(a);
        let mut wa = self.wall_at(a);
        let mut wb = self.wall_at(b);
        if related {
            wa = wa.shrunk(16);
            wb = wb.shrunk(16);
        }
        let ha = self.mods[a]
            .hull_bounds
            .moved(self.mods[a].position())
            .shrunk(32);
        let hb = self.mods[b]
            .hull_bounds
            .moved(self.mods[b].position())
            .shrunk(32);
        ha.intersects(&hb) || ha.intersects(&wb) || hb.intersects(&wa)
    }

    fn joining_segment(&self, y: usize, edge: f32) -> Option<([f32; 2], [f32; 2])> {
        let m = &self.mods[y];
        let p = m.prev?;
        let g = m.this_gap?;
        let horizontal = matches!(&self.entities[g].kind, EntityKind::Gap(gap) if gap.horizontal);
        let r = self.entities[g].rect;
        let off = if horizontal {
            [0.0, (r.h / 2) as f32 * edge * 0.9]
        } else {
            [(r.w / 2) as f32 * edge * 0.9, 0.0]
        };
        let a = m.position();
        let b = self.mods[p].position();
        Some((
            [
                m.this_gap_center[0] + a[0] + off[0],
                m.this_gap_center[1] + a[1] + off[1],
            ],
            [
                m.prev_gap_center[0] + b[0] + off[0],
                m.prev_gap_center[1] + b[1] + off[1],
            ],
        ))
    }

    /// §11.2 hallway crossing test of module `x` against `set`.
    pub(super) fn crosses_hallway(&self, x: usize, set: &[usize]) -> bool {
        let rect = self.wall_at(x);
        let own = self.joining_segment(x, 0.0);
        for &y in set {
            if y == x || self.mods[y].prev.is_none() || self.mods[y].prev == Some(x) {
                continue;
            }
            for e in [-1.0f32, 1.0] {
                let Some((a, b)) = self.joining_segment(y, e) else {
                    continue;
                };
                if strictly_inside(a, &rect)
                    || strictly_inside(b, &rect)
                    || crosses_edges(a, b, &rect)
                {
                    return true;
                }
                if let Some((oa, ob)) = own
                    && !nearly_equal2(a, b)
                    && !nearly_equal2(oa, ob)
                    && segments_intersect(a, b, oa, ob)
                {
                    return true;
                }
            }
        }
        false
    }

    fn any_crosses(&self) -> bool {
        let all: Vec<usize> = (0..self.mods.len()).collect();
        all.iter().any(|&x| self.crosses_hallway(x, &all))
    }

    fn subtree(&self, root: usize, within: Option<&[usize]>) -> Vec<usize> {
        let mut out = vec![root];
        // Depth-first in placed order.
        fn walk(b: &Builder<'_>, n: usize, within: Option<&[usize]>, out: &mut Vec<usize>) {
            for c in 0..b.mods.len() {
                if b.mods[c].prev == Some(n)
                    && !out.contains(&c)
                    && within.is_none_or(|w| w.contains(&c))
                {
                    out.push(c);
                    walk(b, c, within, out);
                }
            }
        }
        walk(self, root, within, &mut out);
        out
    }

    /// §11.1 + §11.4. Returns false when the build failed.
    pub(crate) fn resolve_overlaps(&mut self, below_airlock_rule: bool) -> bool {
        let mut largest = 2000;
        for m in &self.mods {
            largest = largest.max(m.wall_bounds.w).max(m.wall_bounds.h);
        }
        self.max_moves = largest;
        let mut ok = true;
        let mut passes = 0;
        loop {
            let mut found = false;
            for r in 1..self.mods.len() {
                let subtree = self.subtree(r, None);
                let others: Vec<usize> = (0..self.mods.len())
                    .filter(|o| !subtree.contains(o))
                    .collect();
                for _ in 0..10 {
                    let pair = subtree.iter().find_map(|&s| {
                        others
                            .iter()
                            .find(|&&o| self.records_overlap(s, o))
                            .map(|&o| (s, o))
                    });
                    let Some(pair) = pair else { break };
                    found = true;
                    match self.solution(&subtree, pair) {
                        Some(sol) => {
                            for (m, mv) in sol {
                                self.mods[m].offset[0] += mv[0];
                                self.mods[m].offset[1] += mv[1];
                            }
                        }
                        None => break,
                    }
                }
                if below_airlock_rule {
                    let w = self.wall_at(r);
                    let initial = self.wall_at(0);
                    if w.x < 5000 && w.right() > -5000 && w.y < initial.y {
                        found = true;
                    }
                }
            }
            passes += 1;
            if passes > 20 {
                ok = false;
                break;
            }
            if !found {
                break;
            }
        }
        self.turret_fix();
        ok
    }

    fn gap_has_door(&self, g: Option<usize>) -> bool {
        g.is_some_and(|g| self.door_of(g).is_some())
    }

    /// §11.3.
    fn solution(
        &mut self,
        movable: &[usize],
        pair: (usize, usize),
    ) -> Option<Vec<(usize, [f32; 2])>> {
        let max = self.max_moves as f32;
        let mut best: Option<Vec<(usize, [f32; 2])>> = None;
        let mut shortest = [f32::MAX, f32::MAX];
        let len2 = |v: [f32; 2]| v[0] * v[0] + v[1] * v[1];
        for &r in movable {
            if !(self.gap_has_door(self.mods[r].this_gap)
                || self.gap_has_door(self.mods[r].prev_gap))
            {
                continue;
            }
            let dir = direction(self.mods[r].own_side);
            let step0 = self.params.min_hallway_length.max(50.0);
            let mut mv = [dir[0] * step0, dir[1] * step0];
            let sub = self.subtree(r, Some(movable));
            while len2(mv) < max * max {
                for &s in &sub {
                    self.mods[s].temp = mv;
                }
                if !self.records_overlap(pair.0, pair.1)
                    && !self.any_crosses()
                    && len2(mv) < len2(shortest)
                {
                    shortest = mv;
                    best = Some(sub.iter().map(|&s| (s, mv)).collect());
                    break;
                }
                mv[0] += dir[0] * 50.0;
                mv[1] += dir[1] * 50.0;
            }
            for m in &mut self.mods {
                m.temp = [0.0; 2];
            }
        }
        best
    }

    /// §11.4.
    fn turret_fix(&mut self) {
        let max = self.max_moves as f32;
        for r in 0..self.mods.len() {
            if !self.mods[r].downward
                || !matches!(self.mods[r].own_side, Sides::LEFT | Sides::RIGHT)
            {
                continue;
            }
            let dir = direction(self.mods[r].own_side);
            let mut moved = 0.0f32;
            let mut limit = false;
            let mut found_prev = true;
            while found_prev && !limit {
                found_prev = false;
                for o in 0..self.mods.len() {
                    if o == r {
                        continue;
                    }
                    let bx = self.wall_at(o);
                    loop {
                        let p = self.mods[r].position();
                        if !crosses_edges(p, [p[0], p[1] - 100_000.0], &bx) {
                            break;
                        }
                        found_prev = true;
                        moved += 200.0;
                        self.mods[r].temp[0] += dir[0] * 200.0;
                        self.mods[r].temp[1] += dir[1] * 200.0;
                        if moved + 200.0 > max {
                            limit = true;
                            break;
                        }
                    }
                    let others: Vec<usize> = (0..self.mods.len()).filter(|&x| x != r).collect();
                    if self.crosses_hallway(r, &others)
                        || others.iter().any(|&x| self.records_overlap(r, x))
                    {
                        self.issues.push(format!(
                            "turret module {}: no clear view below",
                            self.modules[self.mods[r].module].name
                        ));
                        self.mods[r].temp = [0.0; 2];
                        break;
                    }
                    if limit {
                        self.mods[r].temp = [0.0; 2];
                        break;
                    }
                }
            }
            let t = self.mods[r].temp;
            self.mods[r].offset[0] += t[0];
            self.mods[r].offset[1] += t[1];
            self.mods[r].temp = [0.0; 2];
        }
    }

    // ---- §12.1 ----

    /// Moves an entity (rect truncated, wire nodes as floats).
    pub(crate) fn move_entity(&mut self, i: usize, amount: [f32; 2]) {
        let e = &mut self.entities[i];
        e.rect.x += amount[0] as i32;
        e.rect.y += amount[1] as i32;
        if let EntityKind::Item(item) = &mut e.kind {
            for n in &mut item.wire_nodes {
                n[0] += amount[0];
                n[1] += amount[1];
            }
        }
    }

    pub(crate) fn place_modules(&mut self) {
        for m in 0..self.mods.len() {
            let o = self.mods[m].offset;
            let mv = [o[0] + self.hidden[0], o[1] + self.hidden[1]];
            if mv[0] * mv[0] + mv[1] * mv[1] < 1e-5 {
                continue;
            }
            for i in self.mods[m].entities.clone() {
                self.move_entity(i, mv);
            }
        }
        self.relink_gaps();
    }

    /// Every gap finds its hulls (`hull-water.md` §4.3).
    pub(crate) fn relink_gaps(&mut self) {
        let hulls: Vec<usize> = (0..self.entities.len())
            .filter(|&i| self.alive(i) && matches!(self.entities[i].kind, EntityKind::Hull(_)))
            .collect();
        let mut links = HashMap::default();
        for g in 0..self.entities.len() {
            let EntityKind::Gap(gap) = &self.entities[g].kind else {
                continue;
            };
            if !self.alive(g) {
                continue;
            }
            let r = self.entities[g].rect;
            let (a, b) = if gap.horizontal {
                let y = (r.y - r.h / 2) as f32;
                ([(r.x - 1) as f32, y], [(r.x + r.w + 1) as f32, y])
            } else {
                let x = (r.x + r.w / 2) as f32;
                ([x, (r.y + 1) as f32], [x, (r.y - r.h - 1) as f32])
            };
            let find = |p: [f32; 2]| {
                hulls
                    .iter()
                    .copied()
                    .find(|&h| self.entities[h].rect.contains(p))
            };
            let found: Vec<usize> = find(a).into_iter().chain(find(b)).collect();
            links.insert(g, found);
        }
        self.gap_hulls = links;
    }

    /// Linked hulls of a gap.
    pub(crate) fn hulls_of(&self, g: usize) -> &[usize] {
        self.gap_hulls.get(&g).map_or(&[], Vec::as_slice)
    }

    /// Walls marked "remove if linked outpost door in use" with a body, not
    /// platforms, strictly containing the gap centre (§12.2 step 6).
    pub(crate) fn walls_over_gap(&self, list: &[usize], g: usize) -> Vec<usize> {
        let c = gap_center(&self.entities[g]);
        list.iter()
            .copied()
            .filter(|&i| {
                let EntityKind::Structure(s) = &self.entities[i].kind else {
                    return false;
                };
                let Some(p) = self.prefabs.structures.get(s.prefab) else {
                    return false;
                };
                let r = self.entities[i].rect;
                self.alive(i)
                    && self.meta[i].remove_if_linked
                    && p.body
                    && !p.platform
                    && c[0] > r.x as f32
                    && c[0] < (r.x + r.w) as f32
                    && c[1] < r.y as f32
                    && c[1] > r.bottom() as f32
            })
            .collect()
    }

    // ---- §12.3 ----

    /// No oxygen generator knows its vents any more.
    pub(crate) fn unlink_oxygen(&mut self) {
        for g in 0..self.entities.len() {
            if !self.is_item_with(g, "oxygengenerator") {
                continue;
            }
            let mut links = std::mem::take(&mut self.entities[g].links);
            links.retain(|l| {
                self.index_of(*l)
                    .is_none_or(|v| !self.is_item_with(v, "vent"))
            });
            self.entities[g].links = links;
        }
    }

    pub(crate) fn link_oxygen(&mut self) {
        let order: Vec<usize> = self.ordered_entities();
        let generators: Vec<usize> = order
            .iter()
            .copied()
            .filter(|&i| self.is_item_with(i, "oxygengenerator"))
            .collect();
        if generators.is_empty() {
            return;
        }
        for &v in &order {
            if !self.is_item_with(v, "vent") {
                continue;
            }
            let vid = self.entities[v].id;
            if generators
                .iter()
                .any(|&g| self.entities[g].links.contains(&vid))
            {
                continue;
            }
            let vc = self.entities[v].rect.center();
            let mut best: Option<(usize, f32)> = None;
            for &g in &generators {
                let gc = self.entities[g].rect.center();
                let d = (gc[0] - vc[0]).powi(2) + (gc[1] - vc[1]).powi(2);
                if best.is_none_or(|(_, b)| d < b) {
                    best = Some((g, d));
                }
            }
            if let Some((g, _)) = best {
                self.entities[g].links.push(vid);
            }
        }
    }

    /// Module entities (placed order) then hallway entities (§12.5).
    pub(crate) fn ordered_entities(&self) -> Vec<usize> {
        let mut out: Vec<usize> = self
            .mods
            .iter()
            .flat_map(|m| m.entities.iter().copied())
            .collect();
        out.extend(self.mods.iter().flat_map(|m| m.hallway.iter().copied()));
        out.retain(|&i| self.alive(i));
        out
    }

    // ---- §12.6 ----

    fn gap_in_use(&self, g: usize) -> bool {
        self.mods
            .iter()
            .any(|m| m.this_gap == Some(g) || m.prev_gap == Some(g))
    }

    fn doors_linking(&self, target: usize) -> Vec<usize> {
        let tid = self.entities[target].id;
        let mut out: Vec<usize> = (0..self.entities.len())
            .filter(|&d| self.alive(d) && self.is_door(d) && self.entities[d].links.contains(&tid))
            .collect();
        for l in &self.entities[target].links {
            if let Some(d) = self.index_of(*l)
                && self.is_door(d)
                && !out.contains(&d)
            {
                out.push(d);
            }
        }
        out
    }

    fn door_gap(&self, door: usize) -> Option<usize> {
        self.entities[door].links.iter().find_map(|l| {
            self.index_of(*l)
                .filter(|&j| matches!(self.entities[j].kind, EntityKind::Gap(_)))
        })
    }

    fn should_disable(&self, e: usize, in_use: bool) -> bool {
        if self.is_item_with(e, "powertransfer") {
            return false;
        }
        if self.is_ladder(e) {
            let doors = self.doors_linking(e);
            if doors.len() > 1 {
                if self.meta[e].remove_if_linked {
                    return false;
                }
                return !doors
                    .iter()
                    .any(|&d| self.door_gap(d).is_some_and(|g| self.gap_in_use(g)));
            }
        }
        self.meta[e].remove_if_linked == in_use
    }

    fn waypoints_of_ladder(&self, ladder: usize) -> Vec<usize> {
        let lid = self.entities[ladder].id;
        (0..self.entities.len())
            .filter(|&i| {
                self.alive(i)
                    && matches!(&self.entities[i].kind, EntityKind::WayPoint(w) if w.ladder == Some(lid))
            })
            .collect()
    }

    fn connect_waypoints(&mut self, a: usize, b: usize) {
        let (ia, ib) = (self.entities[a].id, self.entities[b].id);
        if !self.entities[a].links.contains(&ib) {
            self.entities[a].links.push(ib);
        }
        if !self.entities[b].links.contains(&ia) {
            self.entities[b].links.push(ia);
        }
    }

    fn set_disabled(&mut self, e: usize, disabled: bool) {
        self.entities[e].disabled = disabled;
        if !disabled {
            return;
        }
        // Items: their wires likewise.
        if let EntityKind::Item(item) = &self.entities[e].kind {
            let wires: Vec<EntityId> = item
                .connections
                .iter()
                .flat_map(|c| c.wires.iter().map(|w| w.wire))
                .collect();
            for w in wires {
                if let Some(j) = self.index_of(w) {
                    self.entities[j].disabled = true;
                }
            }
        }
        if self.is_ladder(e) {
            for w in self.waypoints_of_ladder(e) {
                let linked: Vec<usize> = self.entities[w]
                    .links
                    .iter()
                    .filter_map(|l| self.index_of(*l))
                    .filter(|&j| {
                        !matches!(&self.entities[j].kind, EntityKind::WayPoint(p) if p.ladder.is_some())
                    })
                    .collect();
                for i in 0..linked.len() {
                    for j in i + 1..linked.len() {
                        self.connect_waypoints(linked[i], linked[j]);
                    }
                }
                self.entities[w].disabled = true;
            }
        }
    }

    fn door_waypoints(&self, g: usize) -> Vec<usize> {
        let gid = self.entities[g].id;
        (0..self.entities.len())
            .filter(|&i| {
                self.alive(i)
                    && matches!(&self.entities[i].kind, EntityKind::WayPoint(w) if w.gap == Some(gid))
            })
            .collect()
    }

    pub(crate) fn lock_unused_doors(&mut self) {
        let ports: Vec<Rect> = (0..self.entities.len())
            .filter(|&i| self.alive(i) && self.is_item_with(i, "dockingport"))
            .map(|i| self.entities[i].rect)
            .collect();
        for m in 0..self.mods.len() {
            for g in self.mods[m].gaps.clone() {
                if !self.alive(g) {
                    continue;
                }
                let door = self.door_of(g);
                if door.is_some_and(|d| !self.door_usable_between_modules(d)) {
                    continue;
                }
                if self.gap_in_use(g) {
                    match door {
                        None => {
                            for w in self.walls_over_gap(&self.mods[m].entities.clone(), g) {
                                self.entities[w].disabled = true;
                            }
                        }
                        Some(d) => {
                            let linked: Vec<usize> = self.entities[d]
                                .links
                                .iter()
                                .filter_map(|l| self.index_of(*l))
                                .collect();
                            for e in linked {
                                if self.should_disable(e, true) {
                                    self.set_disabled(e, true);
                                }
                            }
                        }
                    }
                    continue;
                }
                if let Some(d) = door {
                    let c = self.entities[d].rect.center();
                    let in_port = ports.iter().any(|r| {
                        c[0] > r.x as f32
                            && c[0] < (r.x + r.w) as f32
                            && c[1] < r.y as f32
                            && c[1] > r.bottom() as f32
                    });
                    if in_port {
                        continue;
                    }
                }
                let hulls = self.hulls_of(g);
                if hulls.len() == 2 && hulls.iter().all(|h| self.mods[m].entities.contains(h)) {
                    continue;
                }
                match door {
                    Some(d) => {
                        let linked: Vec<usize> = self.entities[d]
                            .links
                            .iter()
                            .filter_map(|l| self.index_of(*l))
                            .collect();
                        let has_structure = linked
                            .iter()
                            .any(|&e| matches!(self.entities[e].kind, EntityKind::Structure(_)));
                        if has_structure {
                            for e in linked {
                                let v = self.should_disable(e, false);
                                self.set_disabled(e, v);
                            }
                            for w in self.door_waypoints(g) {
                                self.entities[w].disabled = true;
                            }
                            self.entities[d].disabled = true;
                        } else {
                            self.make_door_stuck(d);
                        }
                    }
                    None => {
                        if self.params.remove_unused_gaps {
                            self.entities[g].disabled = true;
                            for w in self.door_waypoints(g) {
                                self.entities[w].disabled = true;
                            }
                        }
                    }
                }
            }
        }
    }

    /// Stuck 100 and non-interactable (§12.6). The panel's temporary lock
    /// has no record field; the simulation leaves the panel unlocked.
    fn make_door_stuck(&mut self, d: usize) {
        let Some(prefab) = self.item_prefab(d) else {
            return;
        };
        let Some(def) = prefab.door.as_ref() else {
            return;
        };
        let k = def.component;
        let name = prefab.components[k].name.clone();
        if let EntityKind::Item(item) = &mut self.entities[d].kind {
            item.non_interactable = true;
            if let Some(slot) = item.components.get_mut(k) {
                let el = slot.get_or_insert_with(|| Element {
                    name,
                    ..Element::default()
                });
                el.attributes
                    .retain(|(n, _)| !n.eq_ignore_ascii_case("stuck"));
                el.attributes.push(("Stuck".to_owned(), "100".to_owned()));
            }
        }
    }

    // ---- §12.7 ----

    pub(crate) fn draw_behind_subs(&mut self) {
        for i in 0..self.entities.len() {
            match &mut self.entities[i].kind {
                EntityKind::Structure(s) => {
                    let base = self
                        .prefabs
                        .structures
                        .get(s.prefab)
                        .and_then(|p| p.sprite.as_ref())
                        .map_or(0.001, |sp| sp.depth);
                    let d = self.entities[i].sprite_depth.unwrap_or(base);
                    self.entities[i].sprite_depth = Some(0.999 + (0.9999 - 0.999) * d);
                }
                EntityKind::Item(item) => {
                    for l in &mut item.lights {
                        l.draw_behind_subs = true;
                    }
                }
                _ => {}
            }
        }
    }

    // ---- §12.8 ----

    /// Creates a path waypoint at `p` (6 × 6 rect around the truncated
    /// point), first free id from O.
    pub(crate) fn new_waypoint(&mut self, p: [f32; 2], ladder: Option<EntityId>) -> Option<usize> {
        let id = match self.ids.take_first_free(self.offset) {
            Ok(id) => id,
            Err(e) => {
                self.issues.push(e.to_string());
                return None;
            }
        };
        Some(self.push(
            MapEntity {
                id,
                rect: Rect {
                    x: p[0] as i32 - 3,
                    y: p[1] as i32 + 3,
                    w: 6,
                    h: 6,
                },
                layer: String::new(),
                hidden_in_game: true,
                disabled: false,
                sprite_depth: None,
                scale: 1.0,
                links: Vec::new(),
                kind: EntityKind::WayPoint(WayPoint {
                    spawn: "Path".to_owned(),
                    job: None,
                    id_card_tags: Vec::new(),
                    id_card_desc: String::new(),
                    tags: Vec::new(),
                    ladder,
                    gap: None,
                    exit_point_size: [0.0, 0.0],
                }),
            },
            Meta {
                remove_if_linked: true,
                ..Meta::default()
            },
        ))
    }

    pub(crate) fn align_ladders(&mut self) {
        for x in 0..self.mods.len() {
            // The module above X and the joining pair.
            let pair = if self.mods[x].own_side == Sides::TOP {
                self.mods[x]
                    .prev
                    .map(|p| (p, self.mods[x].prev_gap, self.mods[x].this_gap, x))
            } else {
                (0..self.mods.len())
                    .find(|&c| {
                        self.mods[c].prev == Some(x) && self.mods[c].own_side == Sides::BOTTOM
                    })
                    .map(|c| (c, self.mods[c].this_gap, self.mods[c].prev_gap, c))
            };
            let Some((top, Some(top_gap), Some(bottom_gap), owner)) = pair else {
                continue;
            };
            let tg = self.entities[top_gap].rect;
            for l in self.mods[x].entities.clone() {
                if !self.alive(l) || !self.is_ladder(l) {
                    continue;
                }
                let lr = self.entities[l].rect;
                if lr.x > tg.x + tg.w || lr.x + lr.w < tg.x {
                    continue;
                }
                let lc = lr.center();
                let top_ladder = self.mods[top].entities.iter().copied().find(|&t| {
                    self.alive(t)
                        && self.is_ladder(t)
                        && (self.entities[t].rect.center()[0] - lc[0]).abs() <= 30.0
                });
                let bottom = match top_ladder {
                    Some(t) => self.entities[t].rect.bottom(),
                    None => {
                        let lowest = self.mods[top]
                            .entities
                            .iter()
                            .filter(|&&h| matches!(self.entities[h].kind, EntityKind::Hull(_)))
                            .map(|&h| self.entities[h].rect.bottom())
                            .min();
                        let Some(b) = lowest else { continue };
                        b
                    }
                };
                let new = Rect {
                    x: lr.x,
                    y: bottom,
                    w: lr.w,
                    h: bottom - lr.bottom(),
                };
                // Matches original behaviour: the lowest 90 may touch a floor.
                let test = BRect {
                    x: new.x,
                    y: new.bottom() + 90,
                    w: new.w,
                    h: new.h - 60,
                };
                if test.h <= 0 {
                    continue;
                }
                let blocked = self.mods[x].entities.iter().any(|&w| {
                    let EntityKind::Structure(s) = &self.entities[w].kind else {
                        return false;
                    };
                    let Some(p) = self.prefabs.structures.get(s.prefab) else {
                        return false;
                    };
                    let r = BRect::from_rect(&self.entities[w].rect);
                    // A disabled wall (the cover of a hatch in use) has no
                    // body.
                    self.alive(w)
                        && !self.entities[w].disabled
                        && p.body
                        && !p.platform
                        && r.x <= test.right()
                        && test.x <= r.right()
                        && r.y <= test.top()
                        && test.y <= r.top()
                });
                if blocked {
                    continue;
                }
                self.entities[l].rect = new;
                let (Some(start), Some(end)) = (
                    self.waypoint_of_gap(bottom_gap),
                    self.waypoint_of_gap(top_gap),
                ) else {
                    continue;
                };
                for w in [start, end] {
                    self.entities[w].disabled = false;
                    if let EntityKind::WayPoint(p) = &self.entities[w].kind
                        && let Some(lid) = p.ladder
                        && let Some(li) = self.index_of(lid)
                    {
                        self.entities[li].disabled = false;
                    }
                }
                let lo = gap_center(&self.entities[bottom_gap])[1];
                let hi = gap_center(&self.entities[top_gap])[1];
                for w in self.waypoints_of_ladder(l) {
                    let y = self.entities[w].rect.center()[1];
                    if y > lo && y < hi {
                        self.remove(w);
                    }
                }
                let lid = self.entities[l].id;
                let sx = self.entities[start].rect.center()[0];
                let mut prev = start;
                let mut y = lo + 100.0;
                while y <= hi - 100.0 {
                    let Some(n) = self.new_waypoint([sx, y], Some(lid)) else {
                        break;
                    };
                    self.connect_waypoints(prev, n);
                    self.mods[owner].hallway.push(n);
                    prev = n;
                    y += 75.0;
                }
                self.connect_waypoints(prev, end);
            }
        }
    }

    // ---- §12.9 ----

    pub(crate) fn fill_water(&mut self, rng: &mut impl GameRng) {
        let (min, max) = (
            self.params.min_water_percentage,
            self.params.max_water_percentage,
        );
        if max <= 0.0 {
            return;
        }
        for i in self.ordered_entities() {
            let r = self.entities[i].rect;
            if let EntityKind::Hull(h) = &mut self.entities[i].kind {
                let volume = r.w as f32 * r.h as f32;
                h.water = if max - min < 0.01 {
                    2.0 * volume
                } else {
                    volume * range_f32(rng, min, max) * 0.01
                };
            }
        }
    }

    // ---- §14 ----

    /// What is known of each module afterwards.
    pub(crate) fn placed_modules(&self, files: &[SubFile]) -> Vec<super::PlacedModuleInfo> {
        let alive = |list: &[usize]| list.iter().filter(|&&i| self.alive(i)).count();
        let id = |i: Option<usize>| i.map(|i| self.entities[i].id);
        self.mods
            .iter()
            .enumerate()
            .map(|(k, m)| {
                let joined = self.mods.iter().filter(|o| o.prev == Some(k));
                let used = joined.fold(m.own_side.0, |s, o| s | o.own_side.opposite().0);
                super::PlacedModuleInfo {
                    file: files[m.module].name.clone(),
                    index: m.index,
                    previous: m.prev.map(|p| self.mods[p].index),
                    own_side: m.own_side,
                    offset: m.offset,
                    entities: alive(&m.entities),
                    hallway: alive(&m.hallway) + alive(&m.wires),
                    used_sides: Sides(used),
                    this_gap: id(m.this_gap),
                    previous_gap: id(m.prev_gap),
                    moved: [m.offset[0] + self.hidden[0], m.offset[1] + self.hidden[1]],
                    walls: m.wall_bounds,
                    hulls: m.hull_bounds,
                    visible: m.visible,
                    gaps: m.file_gaps.clone(),
                    category: String::new(),
                }
            })
            .collect()
    }

    /// The entities of each module, those of its hallway last.
    pub(crate) fn record_entities(&self) -> Vec<Vec<EntityId>> {
        let of = |m: &ModBuild| {
            let all = m.entities.iter().chain(&m.hallway).chain(&m.wires);
            all.filter(|&&i| self.alive(i))
                .map(|&i| self.entities[i].id)
                .collect()
        };
        self.mods.iter().map(of).collect()
    }

    /// Recentres on the hull box (snapped to 16, in the hidden frame) and
    /// returns the live entities in sub-local coordinates (§12.5 order,
    /// then generator-created entities).
    pub(crate) fn finish(&mut self) -> Vec<MapEntity> {
        let hulls: Vec<Rect> = (0..self.entities.len())
            .filter(|&i| self.alive(i) && matches!(self.entities[i].kind, EntityKind::Hull(_)))
            .map(|i| self.entities[i].rect)
            .collect();
        let mut out_order = self.ordered_entities();
        for i in 0..self.entities.len() {
            if self.alive(i) && !out_order.contains(&i) {
                out_order.push(i);
            }
        }
        let mut out: Vec<MapEntity> = out_order
            .into_iter()
            .map(|i| self.entities[i].clone())
            .collect();
        if !hulls.is_empty() {
            let left = hulls.iter().map(|r| r.x).min().unwrap_or(0);
            let right = hulls.iter().map(|r| r.x + r.w).max().unwrap_or(0);
            let top = hulls.iter().map(|r| r.y).max().unwrap_or(0);
            let bottom = hulls.iter().map(|r| r.bottom()).min().unwrap_or(0);
            let snap = |v: f32| ((v / 16.0).trunc() * 16.0) as i32;
            let cx = snap((left + right) as f32 / 2.0);
            let cy = snap((top + bottom) as f32 / 2.0);
            for e in &mut out {
                e.rect.x -= cx;
                e.rect.y -= cy;
                if let EntityKind::Item(item) = &mut e.kind {
                    for n in &mut item.wire_nodes {
                        n[0] -= cx as f32;
                        n[1] -= cy as f32;
                    }
                }
            }
        }
        out
    }
}
