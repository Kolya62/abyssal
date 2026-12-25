// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Changes to an outpost that stands already (Home & Harbor): modules that
//! were bought are joined to it, modules that were given up go, hallways are
//! made anew where modules were moved.
//!
//! Rules: `docs/specs/home-harbor/05-building.md` §2–§4.

use abyssal_content::outposts::modules::Sides;
use abyssal_core::random::GameRng;

use super::build::{Builder, gap_center};
use super::geometry::BRect;
use super::select::direction;
use crate::EntityId;
use crate::entities::{EntityKind, Rect};

/// Matches original behaviour: a module that would stand in another goes on
/// along its hallway in steps of this, no farther than that.
const STEP: f32 = 50.0;
const FARTHEST: f32 = 2000.0;
/// Hulls and modules side by side may overlap this much on each side.
const OVERLAP: i32 = 16;

/// A module to be joined to an outpost.
#[derive(Debug, Clone, PartialEq)]
pub struct Addition {
    /// The gap it joins, as the saved outpost numbers it.
    pub gap: i64,
    /// The module file (index into the content's).
    pub module: usize,
    /// What it was bought as.
    pub category: String,
    /// Its own gap: the rect relative to the centre of its hulls, and the
    /// side it is on.
    pub opening: (Rect, Sides),
    /// Length of the hallway; below 0 towards the left or down.
    pub hallway: f32,
    /// Nothing may stand above it.
    pub nothing_above: bool,
}

/// What is to be done to an outpost while it is loaded.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Changes {
    /// Modules that are ready, in the order they were bought.
    pub additions: Vec<Addition>,
    /// Indices of modules to take down.
    pub removals: Vec<usize>,
    /// Module files nothing may stand above (indices into the content's).
    pub nothing_above: Vec<usize>,
    /// Gaps, as the saved outpost numbers them, whose ids in the round the
    /// caller wants to know.
    pub gaps: Vec<i64>,
}

impl Builder<'_> {
    /// Joins a module at gap `at` of the outpost. Says why when it cannot.
    pub(super) fn attach(
        &mut self,
        a: &Addition,
        at: EntityId,
        nothing_above: &[usize],
        rng: &mut impl GameRng,
    ) -> Result<(), String> {
        let name = self.modules[a.module].name.clone();
        let mut gap = self
            .index_of(at)
            .ok_or_else(|| format!("{name}: the gap to join is not there"))?;
        let owner = { self.mods.iter() }
            .position(|m| m.gaps.contains(&gap))
            .ok_or_else(|| format!("{name}: the gap to join belongs to no module"))?;
        let own_side = a.opening.1;
        let side = own_side.opposite();
        // The module file has changed since: another gap on that side.
        if self.side_of(owner, gap) != Some(side) {
            let m = &self.mods[owner];
            gap = { self.gap_on_side(&m.entities, &m.gaps, side) }
                .ok_or_else(|| format!("{name}: nothing to join on that side"))?;
        }
        let index = self.mods.iter().map(|m| m.index + 1).max().unwrap_or(0);
        let running = self.ids.next_offset();
        let (mut m, _) =
            { self.read_module(a.module, index, running) }.map_err(|e| e.to_string())?;
        self.draw_wearables(rng);
        let centre = self.centre_of(&m.entities);
        let is_it = |r: &Rect| {
            let o = &a.opening.0;
            [r.x - centre[0], r.y - centre[1], r.w, r.h] == [o.x, o.y, o.w, o.h]
        };
        let named = { m.gaps.iter().copied() }.find(|&g| is_it(&self.entities[g].rect));
        let this_gap = named
            .or_else(|| self.gap_on_side(&m.entities, &m.gaps, own_side))
            .ok_or_else(|| format!("{name} has no gap to join by"))?;
        let (from, to) = (
            gap_center(&self.entities[gap]),
            gap_center(&self.entities[this_gap]),
        );
        let away = direction(own_side);
        let mut moved = [from[0] - to[0], from[1] - to[1]];
        let door = self.door_of(this_gap).is_some() || self.door_of(gap).is_some();
        if self.params.always_generate_hallways && door {
            moved[0] += away[0] * self.params.min_hallway_length;
            moved[1] += away[1] * self.params.min_hallway_length;
        }
        if matches!(own_side, Sides::LEFT | Sides::RIGHT) {
            moved[0] += a.hallway;
        } else {
            moved[1] += a.hallway;
        }
        m.prev = Some(owner);
        m.own_side = own_side;
        m.this_gap = Some(this_gap);
        m.prev_gap = Some(gap);
        m.this_gap_center = to;
        let p = self.mods[owner].position();
        m.prev_gap_center = [from[0] - p[0], from[1] - p[1]];
        m.offset = moved;
        self.entities[gap].disabled = false;
        self.mods.push(m);
        let x = self.mods.len() - 1;
        self.make_room(x, away, a.nothing_above, nothing_above);
        let moved = self.mods[x].position();
        self.mods[x].offset = moved;
        self.mods[x].temp = [0.0; 2];
        for i in self.mods[x].entities.clone() {
            self.move_entity(i, moved);
        }
        self.relink_gaps();
        self.hallway(x, rng);
        Ok(())
    }

    /// The side of module `m` a gap of it is on.
    fn side_of(&self, m: usize, gap: usize) -> Option<Sides> {
        let EntityKind::Gap(g) = &self.entities[gap].kind else {
            return None;
        };
        let c = self.entities[gap].rect.center();
        let hulls = { self.mods[m].entities.iter() }
            .filter(|&&i| matches!(self.entities[i].kind, EntityKind::Hull(_)))
            .map(|&i| self.entities[i].rect);
        // The hull it opens is the nearest.
        let near = hulls.min_by_key(|h| {
            let d = |a: f32, low: i32, high: i32| (low as f32 - a).max(a - high as f32).max(0.0);
            (d(c[0], h.x, h.x + h.w) + d(c[1], h.bottom(), h.y)) as i32
        })?;
        let h = near.center();
        Some(match (g.horizontal, c[0] > h[0], c[1] > h[1]) {
            (true, true, _) => Sides::RIGHT,
            (true, false, _) => Sides::LEFT,
            (false, _, true) => Sides::TOP,
            (false, _, false) => Sides::BOTTOM,
        })
    }

    /// The snapped centre of the hulls of some entities.
    fn centre_of(&self, entities: &[usize]) -> [i32; 2] {
        let hulls = { entities.iter() }
            .filter(|&&i| matches!(self.entities[i].kind, EntityKind::Hull(_)))
            .map(|&i| BRect::from_rect(&self.entities[i].rect));
        let b = BRect::bounds(hulls);
        let snap = |v: f32| ((v / 16.0).trunc() * 16.0) as i32;
        [
            snap((b.x + b.right()) as f32 / 2.0),
            snap((b.y + b.top()) as f32 / 2.0),
        ]
    }

    /// Moves the new module `x` on along its hallway until it stands in no
    /// other. If that brings it across a hallway, under the first module or
    /// above one that needs a free way up, it stays where it was.
    fn make_room(&mut self, x: usize, away: [f32; 2], alone: bool, restricted: &[usize]) {
        let others: Vec<usize> = (0..x).collect();
        let mut gone = 0.0;
        while others.iter().any(|&o| self.stands_in(x, o)) {
            self.mods[x].temp[0] += away[0] * STEP;
            self.mods[x].temp[1] += away[1] * STEP;
            gone += STEP;
            let below = self.wall_at(x).y < self.wall_at(0).y;
            let all: Vec<usize> = (0..=x).collect();
            let crosses = all.iter().any(|&m| self.crosses_hallway(m, &all));
            if crosses || below || self.in_the_way(x, alone, restricted) {
                self.mods[x].temp = [0.0; 2];
                self.issues.push(format!(
                    "no room for the module {}",
                    self.modules[self.mods[x].module].name
                ));
                break;
            }
            if gone > FARTHEST {
                break;
            }
        }
    }

    /// Modules overlap more than their walls need.
    fn stands_in(&self, a: usize, b: usize) -> bool {
        let (mut wa, mut wb) = (self.wall_at(a), self.wall_at(b));
        if self.mods[a].prev == Some(b) || self.mods[b].prev == Some(a) {
            wa = wa.shrunk(OVERLAP);
            wb = wb.shrunk(OVERLAP);
        }
        let hull = |m: usize| {
            let m = &self.mods[m];
            m.hull_bounds.moved(m.position()).shrunk(OVERLAP)
        };
        let (ha, hb) = (hull(a), hull(b));
        ha.intersects(&hb) || ha.intersects(&wb) || hb.intersects(&wa)
    }

    /// Module `x` stands above one that nothing may stand above, or is one
    /// (`alone`) with something above it.
    fn in_the_way(&self, x: usize, alone: bool, restricted: &[usize]) -> bool {
        let hull = |m: usize| {
            let m = &self.mods[m];
            m.hull_bounds.moved(m.position())
        };
        let above = |a: usize, b: usize| {
            let (a, mut b) = (hull(a), hull(b));
            b.x += OVERLAP;
            b.w -= 2 * OVERLAP;
            a.top() > b.top() && a.right() > b.x && a.x < b.right()
        };
        (0..self.mods.len()).filter(|&o| o != x).any(|o| {
            (restricted.contains(&self.mods[o].module) && above(x, o)) || (alone && above(o, x))
        })
    }

    /// Takes a module down, with its hallway and the wires of its devices.
    /// False when there is none with this index.
    pub(super) fn detach(&mut self, index: usize) -> bool {
        let Some(k) = self.mods.iter().position(|m| m.index == index) else {
            return false;
        };
        let m = self.mods.remove(k);
        for o in &mut self.mods {
            o.prev = match o.prev {
                Some(p) if p == k => None,
                Some(p) if p > k => Some(p - 1),
                p => p,
            };
        }
        let mut gone: Vec<usize> = Vec::new();
        for &i in &m.entities {
            if let EntityKind::Item(item) = &self.entities[i].kind {
                let wires = item.connections.iter().flat_map(|c| &c.wires);
                gone.extend(wires.filter_map(|w| self.index_of(w.wire)));
            }
        }
        gone.extend(m.entities.iter().chain(&m.hallway).chain(&m.wires).copied());
        for i in gone {
            self.take_out(i);
        }
        // A ladder that led up into it ends below its hatch again.
        if let (Some(p), Some(this), Some(prev)) = (m.prev, m.this_gap, m.prev_gap)
            && m.own_side == Sides::BOTTOM
            && p != k
        {
            let p = if p > k { p - 1 } else { p };
            let (hatch, below) = (self.entities[this].rect, self.entities[prev].rect);
            for i in self.mods[p].entities.clone() {
                let r = self.entities[i].rect;
                let x = r.center()[0];
                if self.alive(i)
                    && self.is_ladder(i)
                    && x > hatch.x as f32
                    && x < (hatch.x + hatch.w) as f32
                    && r.y as f32 > below.center()[1] + 100.0
                {
                    self.entities[i].rect = Rect {
                        y: below.y,
                        h: below.y - r.bottom(),
                        ..r
                    };
                }
            }
        }
        if let Some(g) = m.prev_gap {
            self.entities[g].disabled = true;
        }
        true
    }

    /// Removes an entity and everything that mentions it.
    fn take_out(&mut self, i: usize) {
        if !self.alive(i) {
            return;
        }
        let id = self.entities[i].id;
        self.remove(i);
        for e in &mut self.entities {
            match &mut e.kind {
                EntityKind::Item(item) => {
                    for c in &mut item.connections {
                        c.wires.retain(|w| w.wire != id);
                    }
                    item.disconnected_wires.retain(|w| *w != id);
                    for stack in item
                        .containers
                        .iter_mut()
                        .flatten()
                        .chain(&mut item.contained)
                    {
                        stack.retain(|x| *x != id);
                    }
                }
                EntityKind::WayPoint(w) => {
                    if w.gap == Some(id) {
                        w.gap = None;
                    }
                    if w.ladder == Some(id) {
                        w.ladder = None;
                    }
                }
                _ => {}
            }
        }
    }

    /// The modules at both ends of a hallway have moved: a new one, with
    /// the doors to it open.
    pub(super) fn new_hallway(&mut self, x: usize, rng: &mut impl GameRng) {
        for g in [self.mods[x].this_gap, self.mods[x].prev_gap]
            .into_iter()
            .flatten()
        {
            self.entities[g].disabled = false;
            if let Some(d) = self.door_of(g) {
                self.entities[d].disabled = false;
                if let Some(w) = self.waypoint_of_gap(g) {
                    self.entities[w].disabled = false;
                }
            }
        }
        self.relink_gaps();
        self.hallway(x, rng);
    }
}
