// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Hallways between joined modules: junction-box wires, the door and gap
//! reduction, the hallway module pick, loading and fitting it between the
//! two hulls, and its waypoints.
//!
//! Rules: `docs/specs/outpost-generation.md` §12.2.

use abyssal_content::outposts::modules::{Sides, id_eq};
use abyssal_core::random::GameRng;

use super::build::{Builder, Meta};
use super::geometry::{BRect, crosses_edges, strictly_inside};
use crate::entities::{EntityKind, MapEntity, Rect, WireLink};
use crate::submarine::{default_item_record, load_entity_list, parse_version};
use crate::{EntityId, IdRemap};

impl Builder<'_> {
    /// §12.2 for every record with a previous module, in placed order.
    pub(crate) fn build_hallways(&mut self, rng: &mut impl GameRng) {
        for x in 0..self.mods.len() {
            if !self.hallway(x, rng) {
                break;
            }
        }
    }

    fn linked_to_gap(&self, b: usize, gap: usize) -> bool {
        let door = self.door_of(gap);
        let bid = self.entities[b].id;
        let targets: Vec<EntityId> = std::iter::once(self.entities[gap].id)
            .chain(door.map(|d| self.entities[d].id))
            .collect();
        self.entities[b].links.iter().any(|l| targets.contains(l))
            || self.entities[gap].links.contains(&bid)
            || door.is_some_and(|d| self.entities[d].links.contains(&bid))
    }

    /// Step 1: wires between the junction boxes of the two gaps.
    fn connect_junction_boxes(&mut self, x: usize, g: usize, q: usize) {
        let boxes: Vec<usize> = (0..self.entities.len())
            .filter(|&i| self.alive(i) && self.is_item_with(i, "powertransfer"))
            .collect();
        let b1 = boxes.iter().copied().find(|&b| self.linked_to_gap(b, g));
        let b2 = boxes.iter().copied().find(|&b| self.linked_to_gap(b, q));
        let (Some(b1), Some(b2)) = (b1, b2) else {
            return;
        };
        let count = |b: usize| match &self.entities[b].kind {
            EntityKind::Item(i) => i.connections.len(),
            _ => 0,
        };
        let n = count(b1).min(count(b2));
        for i in 0..n {
            let power = match &self.entities[b1].kind {
                EntityKind::Item(it) => it.connections[i].power,
                _ => false,
            };
            let wire_id = if power { "redwire" } else { "bluewire" };
            let Some(pi) = self
                .prefabs
                .items
                .iter()
                .position(|p| p.identifier.eq_ignore_ascii_case(wire_id))
            else {
                self.issues.push(format!("item prefab {wire_id} not found"));
                return;
            };
            let prefab = &self.prefabs.items[pi];
            let id = match self.ids.take_first_free(self.offset) {
                Ok(id) => id,
                Err(e) => {
                    self.issues.push(e.to_string());
                    return;
                }
            };
            let c = self.entities[b1].rect.center();
            let size = [prefab.size[0] * prefab.scale, prefab.size[1] * prefab.scale];
            let mut record = default_item_record(pi, prefab);
            let mut links = 0u8;
            for (b, end) in [(b1, 0u8), (b2, 1u8)] {
                if let EntityKind::Item(it) = &mut self.entities[b].kind {
                    let conn = &mut it.connections[i];
                    if conn.wires.len() < conn.max_wires {
                        conn.wires.push(WireLink {
                            wire: id,
                            end: Some(end),
                        });
                        links += 1;
                    } else {
                        self.issues.push(
                            "junction box connection is full; hallway wire left loose".into(),
                        );
                    }
                }
            }
            record.wire_links = links;
            let wire = self.push(
                MapEntity {
                    id,
                    rect: Rect {
                        x: (c[0] - size[0] / 2.0) as i32,
                        y: (c[1] + size[1] / 2.0) as i32,
                        w: size[0] as i32,
                        h: size[1] as i32,
                    },
                    layer: String::new(),
                    hidden_in_game: false,
                    disabled: false,
                    sprite_depth: None,
                    scale: prefab.scale,
                    links: Vec::new(),
                    kind: EntityKind::Item(Box::new(record)),
                },
                Meta {
                    remove_if_linked: true,
                    ..Meta::default()
                },
            );
            self.mods[x].wires.push(wire);
        }
    }

    /// One record's hallway; false stops all later hallways (no hallway
    /// module, step 9).
    pub(super) fn hallway(&mut self, x: usize, rng: &mut impl GameRng) -> bool {
        let Some(p) = self.mods[x].prev else {
            return true;
        };
        let (Some(g), Some(q)) = (self.mods[x].this_gap, self.mods[x].prev_gap) else {
            return true;
        };
        self.connect_junction_boxes(x, g, q);
        let horizontal = matches!(self.mods[x].own_side, Sides::LEFT | Sides::RIGHT);
        let module_name = self.modules[self.mods[x].module].name.clone();
        let (gh, qh) = (self.hulls_of(g).to_vec(), self.hulls_of(q).to_vec());
        if gh.is_empty() || qh.is_empty() {
            self.issues
                .push(format!("{module_name}: a joining gap has no linked hulls"));
            return true;
        }
        let gc = self.entities[g].rect.center();
        let qc = self.entities[q].rect.center();
        let hulls = |gap: usize| if gap == g { &gh } else { &qh };
        let second_or_first = |l: &Vec<usize>| if l.len() > 1 { l[1] } else { l[0] };
        let left = hulls(if gc[0] < qc[0] { g } else { q })[0];
        let right = second_or_first(hulls(if gc[0] > qc[0] { g } else { q }));
        let top = hulls(if gc[1] > qc[1] { g } else { q })[0];
        let bottom = second_or_first(hulls(if gc[1] < qc[1] { g } else { q }));
        let (lr, rr, tr, br) = (
            self.entities[left].rect,
            self.entities[right].rect,
            self.entities[top].rect,
            self.entities[bottom].rect,
        );
        let length = if horizontal {
            rr.x - (lr.x + lr.w)
        } else {
            tr.bottom() - br.y
        };
        // Step 6.
        for (gap, owner) in [(g, x), (q, p)] {
            let has_door = self.door_of(gap).is_some();
            for w in self.walls_over_gap(&self.mods[owner].entities.clone(), gap) {
                self.entities[w].disabled = !has_door;
            }
        }
        // Step 7.
        let (disabled_gap, used_gap) = if self.door_of(g).is_none() {
            (g, q)
        } else {
            (q, g)
        };
        let disable = length <= 32;
        if let Some(door) = self.door_of(disabled_gap) {
            let linked: Vec<usize> = self.entities[door]
                .links
                .iter()
                .filter_map(|l| self.index_of(*l))
                .collect();
            for e in linked {
                match &self.entities[e].kind {
                    EntityKind::Structure(_) => self.entities[e].disabled = disable,
                    EntityKind::Item(_) if self.is_ladder(e) => {
                        self.entities[e].disabled = false;
                        let lid = self.entities[e].id;
                        for w in 0..self.entities.len() {
                            if matches!(&self.entities[w].kind, EntityKind::WayPoint(wp) if wp.ladder == Some(lid))
                            {
                                self.entities[w].disabled = false;
                            }
                        }
                    }
                    _ => {}
                }
            }
            let wires: Vec<EntityId> = match &self.entities[door].kind {
                EntityKind::Item(it) => it
                    .connections
                    .iter()
                    .flat_map(|c| c.wires.iter().map(|w| w.wire))
                    .collect(),
                _ => Vec::new(),
            };
            for w in wires {
                if let Some(j) = self.index_of(w) {
                    self.entities[j].disabled = disable;
                }
            }
        }
        let (wd, wu) = (
            self.waypoint_of_gap(disabled_gap),
            self.waypoint_of_gap(used_gap),
        );
        match (wd, wu) {
            (Some(d), Some(u)) => {
                if disable {
                    let linked: Vec<usize> = self.entities[d]
                        .links
                        .iter()
                        .filter_map(|l| self.index_of(*l))
                        .collect();
                    for w in linked {
                        if w != u {
                            self.connect(w, u);
                        }
                    }
                    self.entities[d].disabled = true;
                }
            }
            _ => self
                .issues
                .push(format!("{module_name}: no waypoint at a joining gap")),
        }
        if let Some(door) = self.door_of(disabled_gap) {
            self.entities[door].disabled = disable;
        }
        if length <= 1 {
            self.entities[disabled_gap].disabled = true;
        }
        // Step 8.
        if length <= 1 {
            return true;
        }
        // Step 9.
        let flag = if horizontal {
            "hallwayhorizontal"
        } else {
            "hallwayvertical"
        };
        let x_info = &self.modules[self.mods[x].module].info;
        let p_info = &self.modules[self.mods[p].module].info;
        let shares = |allow: &[String], flags: &[String]| {
            allow.iter().any(|a| flags.iter().any(|f| id_eq(a, f)))
        };
        let mut candidates: Vec<usize> = self
            .available
            .iter()
            .copied()
            .filter(|&m| {
                let i = &self.modules[m].info;
                i.has_flag(flag)
                    && shares(&i.allow_attach_to, &x_info.flags)
                    && shares(&i.allow_attach_to, &p_info.flags)
            })
            .collect();
        if candidates.is_empty() {
            candidates = self
                .available
                .iter()
                .copied()
                .filter(|&m| {
                    let a = &self.modules[m].info.allow_attach_to;
                    a.len() == 1 && id_eq(&a[0], "any")
                })
                .collect();
        }
        let Some(hm) = self.ctx.pick3(rng, &candidates, flag) else {
            self.issues.push(format!(
                "no {flag} module for {module_name}; hallways stop here"
            ));
            return false;
        };
        // Step 10.
        let root = self.modules[hm].root();
        let version = root
            .attr("gameversion")
            .and_then(parse_version)
            .unwrap_or([0; 4]);
        let list = match load_entity_list(
            &mut self.ids,
            &root,
            self.prefabs,
            IdRemap::discarding(),
            self.offset,
            version,
            false,
        ) {
            Ok(l) => l,
            Err(e) => {
                self.issues
                    .push(format!("hallway {}: {e}", self.modules[hm].name));
                return true;
            }
        };
        self.wearables += crate::wearable_draws(&list.entities, self.prefabs);
        self.draw_wearables(rng);
        let mut hall = Vec::new();
        for (e, src) in list.entities.into_iter().zip(list.sources) {
            self.elements.insert(e.id, (hm as u32, src as u32));
            let i = self.push(
                e,
                Meta {
                    remove_if_linked: true,
                    ..Meta::default()
                },
            );
            hall.push(i);
        }
        for &i in &hall {
            let r = self.entities[i].rect;
            let size = if horizontal { r.w } else { r.h };
            if matches!(self.entities[i].kind, EntityKind::Item(_))
                && !self.is_door(i)
                && size > length
            {
                self.remove(i);
            }
        }
        // Step 11.
        let hall_hulls: Vec<usize> = hall
            .iter()
            .copied()
            .filter(|&i| self.alive(i) && matches!(self.entities[i].kind, EntityKind::Hull(_)))
            .collect();
        let mut centre = [0.0f32; 2];
        let mut largest = f32::MIN;
        let (mut bl, mut bb, mut br_, mut bt) = (0i32, 0i32, 0i32, 0i32);
        for &h in &hall_hulls {
            let r = self.entities[h].rect;
            let v = r.w as f32 * r.h as f32;
            if v > largest {
                largest = v;
                centre = r.center();
            }
            bl = bl.min(r.x);
            bb = bb.min(r.bottom());
            br_ = br_.max(r.x + r.w);
            bt = bt.max(r.y);
        }
        let mut hbox = BRect {
            x: bl,
            y: bb,
            w: br_ - bl,
            h: bt - bb,
        };
        let span = if horizontal { hbox.w } else { hbox.h };
        let scale = if span != 0 {
            length as f32 / span as f32
        } else {
            1.0
        };
        // Step 12.
        let mid = [(gc[0] + qc[0]) / 2.0, (gc[1] + qc[1]) / 2.0];
        let amount = [mid[0] - centre[0], mid[1] - centre[1]];
        for &i in &hall {
            if self.alive(i) {
                self.move_entity(i, amount);
            }
        }
        hbox = hbox.moved(amount);
        // Step 13.
        let (lr, rr, tr, br) = (
            self.entities[left].rect,
            self.entities[right].rect,
            self.entities[top].rect,
            self.entities[bottom].rect,
        );
        let left_right = lr.x + lr.w;
        for &i in &hall {
            if !self.alive(i) {
                continue;
            }
            match &self.entities[i].kind {
                EntityKind::Hull(_) => {
                    let sized = [left, right, top, bottom, i];
                    let before = sized.map(|h| self.entities[h].rect);
                    if length <= 32 {
                        if horizontal {
                            let m = (left_right + rr.x) / 2;
                            self.entities[left].rect.w = m - self.entities[left].rect.x;
                            let r = &mut self.entities[right].rect;
                            r.w += r.x - m;
                            r.x = m;
                        } else {
                            let m = (tr.bottom() + br.y) / 2;
                            let t = &mut self.entities[top].rect;
                            t.h = t.y - m;
                            let b = &mut self.entities[bottom].rect;
                            b.h = m - b.bottom();
                            b.y = m;
                        }
                        self.remove(i);
                    } else {
                        let r = &mut self.entities[i].rect;
                        if horizontal {
                            r.x = left_right;
                            r.w = rr.x - left_right;
                        } else {
                            r.y = tr.bottom();
                            r.h = tr.bottom() - br.y;
                        }
                    }
                    for (k, old) in before.into_iter().enumerate() {
                        // The four neighbours are two hulls.
                        if !sized[..k].contains(&sized[k]) {
                            self.keep_air(sized[k], old);
                        }
                    }
                }
                EntityKind::Structure(_) | EntityKind::Item(_) => {
                    if self.is_door(i) {
                        continue;
                    }
                    let resize = match &self.entities[i].kind {
                        EntityKind::Structure(s) => self
                            .prefabs
                            .structures
                            .get(s.prefab)
                            .map_or([false; 2], |p| p.resize),
                        EntityKind::Item(it) => self
                            .prefabs
                            .items
                            .get(it.prefab)
                            .map_or([false; 2], |p| p.resize),
                        _ => [false; 2],
                    };
                    let r = self.entities[i].rect;
                    let c = r.center();
                    let out = &mut self.entities[i].rect;
                    if horizontal {
                        let base = left_right as f32;
                        if !resize[0] {
                            let xx = (base + (c[0] - hbox.x as f32) * scale) as i32;
                            out.x = xx - r.w / 2;
                        } else {
                            let l = (base + (r.x - hbox.x) as f32 * scale) as i32;
                            let rt = (base + (r.x + r.w - hbox.x) as f32 * scale) as i32;
                            out.x = l;
                            out.w = (rt - l).max(16);
                        }
                    } else if !resize[1] {
                        let yy = (tr.bottom() as f32 + (c[1] - hbox.top() as f32) * scale) as i32;
                        out.y = yy + r.h / 2;
                    } else {
                        let base = br.y as f32;
                        let b = (base + (r.bottom() - hbox.y) as f32 * scale) as i32;
                        let t = (base + (r.y - hbox.y) as f32 * scale) as i32;
                        out.y = t;
                        out.h = (t - b).max(16);
                    }
                }
                _ => {}
            }
        }
        self.mods[x].hallway.extend(hall.iter().copied());
        // Step 14.
        if length <= 32 {
            return true;
        }
        let (Some(mut start), Some(mut end)) = (self.waypoint_of_gap(g), self.waypoint_of_gap(q))
        else {
            self.issues
                .push(format!("{module_name}: hallway waypoints missing"));
            return true;
        };
        if self.entities[start].rect.center()[0] > self.entities[end].rect.center()[0] {
            std::mem::swap(&mut start, &mut end);
        }
        self.entities[start].disabled = false;
        self.entities[end].disabled = false;
        let (lr, rr, tr, br) = (
            self.entities[left].rect,
            self.entities[right].rect,
            self.entities[top].rect,
            self.entities[bottom].rect,
        );
        if length > 100 {
            let mut points = Vec::new();
            if horizontal {
                let mut xx = (lr.x + lr.w) as f32 + 50.0;
                while xx < rr.x as f32 - 50.0 {
                    points.push([xx, (hbox.y + 110) as f32]);
                    xx += 100.0;
                }
            } else {
                let has_ladder = matches!(&self.entities[start].kind, EntityKind::WayPoint(w) if w.ladder.is_some());
                if has_ladder {
                    return true;
                }
                let sx = self.entities[start].rect.center()[0];
                let mut yy = br.y as f32 + 100.0;
                while yy < tr.bottom() as f32 - 100.0 {
                    points.push([sx, yy]);
                    yy += 100.0;
                }
            }
            let mut prev = start;
            for pt in points {
                let Some(n) = self.new_waypoint(pt, None) else {
                    break;
                };
                self.connect(prev, n);
                self.mods[x].hallway.push(n);
                prev = n;
            }
            self.connect(prev, end);
        } else {
            self.connect(start, end);
        }
        for (a, b) in [(start, end), (end, start)] {
            let links: Vec<usize> = self.entities[b]
                .links
                .iter()
                .filter_map(|l| self.index_of(*l))
                .filter(|&w| w != a)
                .collect();
            for w in links {
                if self.wall_between(b, w) {
                    let (ib, iw) = (self.entities[b].id, self.entities[w].id);
                    self.entities[b].links.retain(|l| *l != iw);
                    self.entities[w].links.retain(|l| *l != ib);
                }
            }
        }
        true
    }

    /// Links two waypoints both ways.
    pub(crate) fn connect(&mut self, a: usize, b: usize) {
        let (ia, ib) = (self.entities[a].id, self.entities[b].id);
        if !self.entities[a].links.contains(&ib) {
            self.entities[a].links.push(ib);
        }
        if !self.entities[b].links.contains(&ia) {
            self.entities[b].links.push(ia);
        }
    }

    /// A hull that changes its size keeps its share of oxygen (§12.2 step
    /// 13); the record stores an amount.
    fn keep_air(&mut self, hull: usize, old: Rect) {
        let e = &mut self.entities[hull];
        let volume = |r: Rect| r.w as f32 * r.h as f32;
        let (was, now) = (volume(old), volume(e.rect));
        if let EntityKind::Hull(h) = &mut e.kind
            && was > 0.0
            && was != now
        {
            h.oxygen = (h.oxygen / was * now).clamp(0.0, now.max(0.0));
        }
    }

    /// A collider wall between two waypoints. Abyssal tests the segment
    /// against the walls' rectangles instead of a physics ray (the bodies
    /// do not exist during generation).
    fn wall_between(&self, a: usize, b: usize) -> bool {
        let pa = self.entities[a].rect.center();
        let pb = self.entities[b].rect.center();
        (0..self.entities.len()).any(|i| {
            let EntityKind::Structure(s) = &self.entities[i].kind else {
                return false;
            };
            let Some(p) = self.prefabs.structures.get(s.prefab) else {
                return false;
            };
            if !self.alive(i) || self.entities[i].disabled || !p.body || p.platform {
                return false;
            }
            let r = BRect::from_rect(&self.entities[i].rect);
            strictly_inside(pa, &r) || strictly_inside(pb, &r) || crosses_edges(pa, pb, &r)
        })
    }
}
