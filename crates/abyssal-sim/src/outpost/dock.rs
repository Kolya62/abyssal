// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Submarine borders, docking the player sub to an outpost at round start
//! (with the docking-port extension) and the spawn position search.
//!
//! Rules: `docs/specs/outpost-generation.md` §16.2–§16.5. The level parts
//! of §16.1, §16.5 (rays and cells) and the waypoint ring of §16.6 need
//! the generated level; the search reads the level through
//! [`SpawnLevel`], which level generation will implement.

use abyssal_content::outposts::OutpostContent;
use abyssal_content::outposts::modules::LocationTypeRef;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::item::StaticBodyDef;
use abyssal_content::prefabs::weapons::{WeaponDefs, mirrored_barrel};

use super::GeneratedOutpost;
use crate::entities::{EntityKind, MapEntity, Rect};
use crate::sim::docking::placement::port_def;
use crate::{EntityId, Submarine, World};

/// A rectangle with `y` = **top** (Y up), as submarine borders are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Borders {
    /// Left.
    pub x: i32,
    /// Top.
    pub y: i32,
    /// Width.
    pub w: i32,
    /// Height.
    pub h: i32,
}

impl Borders {
    /// Bottom edge.
    pub fn bottom(&self) -> i32 {
        self.y - self.h
    }

    /// Geometric union.
    fn union(&self, o: &Self) -> Self {
        let x = self.x.min(o.x);
        let top = self.y.max(o.y);
        let right = (self.x + self.w).max(o.x + o.w);
        let bottom = self.bottom().min(o.bottom());
        Self {
            x,
            y: top,
            w: right - x,
            h: top - bottom,
        }
    }
}

/// Turns `p` around `c` by a float angle, with the sine and cosine in double
/// like the original.
fn rotate(p: [f32; 2], c: [f32; 2], angle: f32) -> [f32; 2] {
    let (s, co) = f64::from(angle).sin_cos();
    let d = [f64::from(p[0] - c[0]), f64::from(p[1] - c[1])];
    [
        (d[0] * co - d[1] * s + f64::from(c[0])) as f32,
        (d[0] * s + d[1] * co + f64::from(c[1])) as f32,
    ]
}

/// Half extents of an item's static shape around its centre (§16.5.1): a
/// rectangle, a capsule lying or standing, or a circle. `None`: no shape.
/// The capsules extend by the radius along their axis only.
fn static_half_extents(body: &StaticBodyDef, scale: f32) -> Option<[f32; 2]> {
    let (w, h, r) = (body.width * scale, body.height * scale, body.radius * scale);
    if w > 0.0 && h > 0.0 {
        Some([w / 2.0, h / 2.0])
    } else if r > 0.0 && w > 0.0 {
        Some([w / 2.0 + r, h / 2.0])
    } else if r > 0.0 && h > 0.0 {
        Some([w / 2.0, h / 2.0 + r])
    } else if r > 0.0 {
        Some([r, r])
    } else {
        None
    }
}

/// Own borders B of a sub (§16.5.1): extents from the local origin over
/// collider walls (rotated quads), hulls and items with a static body
/// (rotated quad and static shapes).
///
/// Level generation reads them (tunnel widths, ruin cuts), so a few pixels
/// decide whether both sides of a multiplayer round get the same level.
pub fn own_borders(sub: &Submarine, prefabs: &MapPrefabs) -> Borders {
    extents(sub, prefabs, false)
}

/// The visible borders of a sub (§16.5.1): like [`own_borders`], but walls
/// without a collider count too. This is the size submarine files store.
pub fn visible_borders(sub: &Submarine, prefabs: &MapPrefabs) -> Borders {
    extents(sub, prefabs, true)
}

fn extents(sub: &Submarine, prefabs: &MapPrefabs, with_decoration: bool) -> Borders {
    if !sub
        .entities
        .iter()
        .any(|e| matches!(e.kind, EntityKind::Hull(_)))
    {
        return Borders::default();
    }
    let (mut min, mut max) = ([0.0f32; 2], [0.0f32; 2]);
    let mut add = |p: [f32; 2]| {
        min = [min[0].min(p[0]), min[1].min(p[1])];
        max = [max[0].max(p[0]), max[1].max(p[1])];
    };
    for e in &sub.entities {
        let r = e.rect;
        let corners = [
            [r.x as f32, r.y as f32],
            [(r.x + r.w) as f32, r.y as f32],
            [r.x as f32, r.bottom() as f32],
            [(r.x + r.w) as f32, r.bottom() as f32],
        ];
        match &e.kind {
            EntityKind::Structure(s) => {
                let Some(p) = prefabs.structures.get(s.prefab) else {
                    continue;
                };
                let solid =
                    p.body && !p.platform && !p.is_stairs() && !s.disable_collision && !e.disabled;
                if !solid && !with_decoration {
                    continue;
                }
                // A single flip turns the wall the other way.
                let turn = crate::sim::walls::rotation_from_degrees(s.rotation);
                let angle = if s.flipped[0] != s.flipped[1] {
                    turn
                } else {
                    -turn
                };
                for c in corners {
                    add(rotate(c, r.center(), angle));
                }
            }
            EntityKind::Hull(_) => {
                add(corners[0]);
                add(corners[3]);
            }
            EntityKind::Item(item) => {
                let Some(p) = prefabs.items.get(item.prefab) else {
                    continue;
                };
                let shape = p
                    .static_body
                    .as_ref()
                    .and_then(|body| static_half_extents(body, e.scale));
                let Some(half) = shape else { continue };
                let c = r.center();
                let angle = -crate::sim::walls::rotation_from_degrees(item.rotation);
                for corner in corners {
                    add(rotate(corner, c, angle));
                }
                add([c[0] - half[0], c[1] - half[1]]);
                add([c[0] + half[0], c[1] + half[1]]);
            }
            _ => {}
        }
    }
    Borders {
        x: min[0] as i32,
        y: max[1] as i32,
        w: (max[0] - min[0]) as i32,
        h: (max[1] - min[1]) as i32,
    }
}

/// Docked borders D of sub `index` (§16.5.1): its own borders united with
/// the subs docked to it at load (recursively, outposts skipped), moved by
/// their docked offset.
pub fn docked_borders(world: &World, prefabs: &MapPrefabs, index: usize) -> Borders {
    let mut visited = vec![index];
    docked_rec(world, prefabs, index, &mut visited)
}

fn docked_rec(
    world: &World,
    prefabs: &MapPrefabs,
    index: usize,
    visited: &mut Vec<usize>,
) -> Borders {
    let sub = &world.submarines[index];
    let mut d = own_borders(sub, prefabs);
    for (j, other) in world.submarines.iter().enumerate() {
        if visited.contains(&j) || other.sub_type.eq_ignore_ascii_case("outpost") {
            continue;
        }
        let docked_here = other
            .docked_at_load
            .is_some_and(|(parent, _)| sub.entity(parent).is_some())
            || sub
                .docked_at_load
                .is_some_and(|(parent, _)| other.entity(parent).is_some());
        if !docked_here {
            continue;
        }
        visited.push(j);
        let mut child = docked_rec(world, prefabs, j, visited);
        child.x += (other.position[0] - sub.position[0]) as i32;
        child.y += (other.position[1] - sub.position[1]) as i32;
        d = d.union(&child);
    }
    d
}

/// A docking port of the world.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Port {
    /// Submarine index.
    pub sub: usize,
    /// The port item.
    pub id: EntityId,
    /// World centre.
    pub pos: [f32; 2],
    /// `MainDockingPort`.
    pub main: bool,
    /// Docked distance (unscaled).
    pub docked_distance: f32,
    /// Item scale.
    pub scale: f32,
}

/// Vertical ports not docked at load, in the global port order (subs in
/// load order, entities in order).
pub fn vertical_ports(world: &World, prefabs: &MapPrefabs) -> Vec<Port> {
    let docked: Vec<EntityId> = world
        .submarines
        .iter()
        .filter_map(|s| s.docked_at_load)
        .flat_map(|(a, b)| [a, b])
        .collect();
    let mut out = Vec::new();
    for (si, sub) in world.submarines.iter().enumerate() {
        for e in &sub.entities {
            let Some((_, def)) = port_def(e, prefabs) else {
                continue;
            };
            if def.horizontal || docked.contains(&e.id) || e.disabled {
                continue;
            }
            let c = e.rect.center();
            out.push(Port {
                sub: si,
                id: e.id,
                pos: [sub.position[0] + c[0], sub.position[1] + c[1]],
                main: def.main,
                docked_distance: def.docked_distance,
                scale: e.scale,
            });
        }
    }
    out
}

/// What [`place_sub_at_outpost`] did.
#[derive(Debug, Clone, PartialEq)]
pub enum Placement {
    /// At the outpost's `Submarine` spawn waypoint.
    SpawnPoint,
    /// Docked to the outpost port (sub port, outpost-side port).
    Docked(EntityId, EntityId),
    /// Below the outpost without docking (ports missing or refused).
    Below,
}

/// §16.2 steps 2–5 and 7 (with §16.3) for a sub and a generated outpost
/// already placed at its position: moves the sub (and the subs docked to
/// it at load) and records the dock for the simulation build
/// (`Submarine::docked_at_load`). `dock` = forced docking or an outpost
/// level without refusal.
///
/// Abyssal places the sub (and the extension) at the exact docked offset,
/// where the original puts it one unscaled docked distance below and lets
/// the lock pull it in; the end positions are the same.
pub fn place_sub_at_outpost(
    world: &mut World,
    prefabs: &MapPrefabs,
    content: &OutpostContent,
    location_type: Option<LocationTypeRef<'_>>,
    sub: usize,
    outpost: &GeneratedOutpost,
    dock: bool,
) -> Placement {
    let o = outpost.submarine;
    // Step 2.
    let spawn = world.submarines[o].entities.iter().find(|e| {
        matches!(&e.kind, EntityKind::WayPoint(w) if w.spawn.split(',').any(|s| s.trim() == "Submarine"))
    });
    if let Some(wp) = spawn {
        let c = wp.rect.center();
        let p = world.submarines[o].position;
        move_with_docked(world, sub, [p[0] + c[0], p[1] + c[1]]);
        return Placement::SpawnPoint;
    }
    // Step 3.
    let od = docked_borders(world, prefabs, o);
    let sd = docked_borders(world, prefabs, sub);
    let op = world.submarines[o].position;
    let below = [op[0], op[1] - (od.h / 2 + sd.h / 2) as f32];
    move_with_docked(world, sub, below);
    let ports = vertical_ports(world, prefabs);
    let mut outpost_port: Option<&Port> = None;
    let mut sub_port: Option<&Port> = None;
    for p in &ports {
        if p.sub == o {
            // Matches original behaviour: any port without a partner
            // replaces the current choice.
            outpost_port = Some(p);
        } else if p.sub == sub && p.pos[1] >= world.submarines[sub].position[1] {
            let d = (p.pos[0] - op[0]).powi(2) + (p.pos[1] - op[1]).powi(2);
            let take = match sub_port {
                None => true,
                Some(c) if c.main => false,
                Some(c) => {
                    let dc = (c.pos[0] - op[0]).powi(2) + (c.pos[1] - op[1]).powi(2);
                    d < dc || p.main
                }
            };
            if take {
                sub_port = Some(p);
            }
        }
    }
    let (Some(op_port), Some(sp)) = (outpost_port, sub_port) else {
        return Placement::Below;
    };
    let (mut target_port_pos, mut target_port_id) = (op_port.pos, op_port.id);
    let (sp_id, sp_local, sp_offset) = (
        sp.id,
        [
            sp.pos[0] - world.submarines[sub].position[0],
            sp.pos[1] - world.submarines[sub].position[1],
        ],
        sp.docked_distance * sp.scale,
    );
    let unscaled = op_port.docked_distance;
    let target = |port: [f32; 2], d: f32| [port[0] - sp_local[0], port[1] - sp_local[1] - d];
    if !dock {
        let t = target(target_port_pos, unscaled);
        move_with_docked(world, sub, [t[0], t[1] - 100.0]);
        return Placement::Below;
    }
    // §16.3: the docking-port extension.
    let placed = target(target_port_pos, unscaled);
    move_with_docked(world, sub, placed);
    if let Some((ext_main, ext_main_pos)) = add_extension(
        world,
        prefabs,
        content,
        location_type,
        sub,
        outpost,
        (op_port.id, op_port.pos),
    ) {
        target_port_pos = ext_main_pos;
        target_port_id = ext_main;
    }
    let t = target(target_port_pos, sp_offset);
    move_with_docked(world, sub, t);
    world.submarines[sub].docked_at_load = Some((target_port_id, sp_id));
    Placement::Docked(sp_id, target_port_id)
}

/// Moves sub `sub` to `to` and the subs docked to it at load by the same
/// amount (§16.2 step 7).
pub fn move_with_docked(world: &mut World, sub: usize, to: [f32; 2]) {
    let from = world.submarines[sub].position;
    let d = [to[0] - from[0], to[1] - from[1]];
    let ports: Vec<EntityId> = world.submarines[sub]
        .entities
        .iter()
        .map(|e| e.id)
        .collect();
    world.submarines[sub].position = to;
    for (j, other) in world.submarines.iter_mut().enumerate() {
        if j != sub
            && ((other.parent == Some(sub) && !other.left_here)
                || other
                    .docked_at_load
                    .is_some_and(|(p, _)| ports.contains(&p)))
            && !other.sub_type.eq_ignore_ascii_case("outpost")
        {
            other.position[0] += d[0];
            other.position[1] += d[1];
        }
    }
}

/// The lowest point of the outpost's non-initial records (§16.3 step 1),
/// in world coordinates.
fn lowest_outpost_point(
    world: &World,
    prefabs: &MapPrefabs,
    outpost: &GeneratedOutpost,
) -> Option<f32> {
    let sub = &world.submarines[outpost.submarine];
    let hulls: Vec<&MapEntity> = sub
        .entities
        .iter()
        .filter(|e| matches!(e.kind, EntityKind::Hull(_)))
        .collect();
    let mut lowest: Option<f32> = None;
    for ids in outpost.record_entities.iter().skip(1) {
        for id in ids {
            let Some(e) = sub.entity(*id) else { continue };
            let y = match &e.kind {
                EntityKind::Item(item) => {
                    let Some(p) = prefabs.items.get(item.prefab) else {
                        continue;
                    };
                    let c = e.rect.center();
                    let inside = hulls.iter().any(|h| h.rect.contains(c));
                    if p.static_body.is_none() || inside {
                        continue;
                    }
                    let bottom = e.rect.bottom() as f32;
                    // Only turrets have to be looked at more closely.
                    let turret = { p.turret.as_ref() }.and_then(|_| WeaponDefs::parse(p).turret);
                    turret.map_or(bottom, |t| {
                        let mut barrel = t.barrel_pos;
                        if item.flipped[0] {
                            let width = e.rect.w as f32 / e.scale;
                            barrel = mirrored_barrel(barrel, t.rotation_limits, width);
                        }
                        let [barrel, offset] =
                            [barrel, t.firing_offset].map(|v| v.map(|v| v * e.scale));
                        bottom.min(barrel_end(e.rect, barrel, offset[1]))
                    })
                }
                _ => e.rect.bottom() as f32,
            };
            lowest = Some(lowest.map_or(y, |l: f32| l.min(y)));
        }
    }
    lowest.map(|l| l + sub.position[1])
}

/// How low a turret reaches when its barrel points down (§16.3 step 1), local to the submarine.
/// `barrel`: where the barrel begins, from the top left corner, and `muzzle`, how much higher than
/// that it ends, both with the item's scale.
fn barrel_end(rect: Rect, barrel: [f32; 2], muzzle: f32) -> f32 {
    // Matches original behaviour: half a turn in radians is taken for degrees.
    let (sin, cos) = std::f32::consts::PI.to_radians().sin_cos();
    let (w, h) = (rect.w as f32, rect.h as f32);
    let below_top = sin * (barrel[0] - w / 2.0) + cos * (barrel[1] - h / 2.0) + h / 2.0;
    rect.y as f32 - below_top + muzzle - 20.0
}

/// Module height for the extension choice: the `dimensions` attribute's
/// height (UNVERIFIED: the spec says "height").
fn module_height(root: &abyssal_xml::Element) -> f32 {
    root.attr("dimensions")
        .and_then(|v| abyssal_xml::values::parse_vec2(v).ok())
        .map_or(0.0, |d| d[1])
}

/// §16.3. Returns the extension's main port (id, world position).
fn add_extension(
    world: &mut World,
    prefabs: &MapPrefabs,
    content: &OutpostContent,
    location_type: Option<LocationTypeRef<'_>>,
    sub: usize,
    outpost: &GeneratedOutpost,
    outpost_port: (EntityId, [f32; 2]),
) -> Option<(EntityId, [f32; 2])> {
    if outpost.modules.is_empty() {
        return None;
    }
    let b = own_borders(&world.submarines[sub], prefabs);
    let sub_top = world.submarines[sub].position[1] + b.y as f32;
    let lowest = lowest_outpost_point(world, prefabs, outpost)?;
    let overlap = sub_top - lowest;
    if overlap <= 0.0 {
        return None;
    }
    let mut ext: Vec<usize> = (0..content.modules.len())
        .filter(|&m| content.modules[m].info.has_flag("dockingportextension"))
        .collect();
    ext.sort_by(|a, b| content.modules[*a].name.cmp(&content.modules[*b].name));
    let t = location_type.as_ref();
    let specific: Vec<usize> = ext
        .iter()
        .copied()
        .filter(|&m| {
            let i = &content.modules[m].info;
            !i.is_generic() && i.allowed_specifically_in(t)
        })
        .collect();
    let generic: Vec<usize> = ext
        .iter()
        .copied()
        .filter(|&m| content.modules[m].info.is_generic())
        .collect();
    let pool = if !specific.is_empty() {
        specific
    } else if !generic.is_empty() {
        generic
    } else {
        tracing::warn!("no docking port extension for the location type; using any");
        ext
    };
    let heights: Vec<(usize, f32)> = pool
        .iter()
        .map(|&m| (m, module_height(&content.modules[m].root())))
        .collect();
    let chosen = heights
        .iter()
        .filter(|(_, h)| *h >= overlap)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .or_else(|| {
            tracing::warn!("no docking port extension is tall enough; using the tallest");
            heights.iter().max_by(|a, b| a.1.total_cmp(&b.1))
        })?
        .0;
    let index = world
        .load_submarine(&content.modules[chosen].root(), prefabs, [0.0; 2])
        .ok()?;
    let ports: Vec<(EntityId, [f32; 2], bool, f32)> = world.submarines[index]
        .entities
        .iter()
        .filter_map(|e| {
            port_def(e, prefabs)
                .map(|(_, d)| (e.id, e.rect.center(), d.main, d.docked_distance * e.scale))
        })
        .collect();
    let lower = ports.iter().find(|p| !p.2)?;
    let Some(main) = ports.iter().find(|p| p.2) else {
        tracing::error!("the docking port extension has no main docking port");
        return None;
    };
    // The extension's non-main port sits at the docked offset under the
    // outpost port.
    let pos = [
        outpost_port.1[0] - lower.1[0],
        outpost_port.1[1] - lower.1[1] - lower.3,
    ];
    world.submarines[index].position = pos;
    world.submarines[index].docked_at_load = Some((outpost_port.0, lower.0));
    Some((main.0, [pos[0] + main.1[0], pos[1] + main.1[1]]))
}

/// A level cell for the search: its site x and its edges.
pub type LevelCell = (f32, Vec<([f32; 2], [f32; 2])>);

/// The level as the spawn position search sees it (§16.5).
pub trait SpawnLevel {
    /// Level width and height (px).
    fn size(&self) -> [f32; 2];
    /// Nearest hit of a ray against the Level category (sim-unit
    /// endpoints are the caller's concern: positions in px here).
    fn ray_level(&self, from: [f32; 2], to: [f32; 2]) -> Option<[f32; 2]>;
    /// Nearest hit against Level | Wall, rays starting inside a fixture
    /// allowed, destructible level cells ignored.
    fn ray_level_wall(&self, from: [f32; 2], to: [f32; 2]) -> Option<[f32; 2]>;
    /// Every level cell: its site x and its edges.
    fn cells(&self) -> Vec<LevelCell>;
    /// Ruin areas (x = left, y = bottom, w, h).
    fn ruins(&self) -> Vec<[i32; 4]>;
}

/// §16.5.2: the spawn position search for sub `s` around `p`.
#[allow(clippy::too_many_arguments)]
pub fn find_spawn_pos(
    world: &World,
    prefabs: &MapPrefabs,
    level: &dyn SpawnLevel,
    s: usize,
    mut p: [f32; 2],
    size: Option<[i32; 2]>,
    offset: f32,
    mut v: f32,
) -> [f32; 2] {
    let [w_level, h_level] = level.size();
    let b = own_borders(&world.submarines[s], prefabs);
    let d = docked_borders(world, prefabs, s);
    let diff = [
        ((d.x + d.w / 2) - (b.x + b.w / 2)) as f32,
        ((d.y - d.h / 2) - (b.y - b.h / 2)) as f32,
    ];
    let min_w = size.map_or(d.w, |s| s[0]).max(500) + 100;
    let min_h = size.map_or(d.h, |s| s[1]).max(1000) + 100;
    for _ in 0..5 {
        let mut q = p;
        // Inside another sub.
        let inside = world.submarines.iter().enumerate().find(|(j, other)| {
            if *j == s {
                return false;
            }
            let ob = own_borders(other, prefabs);
            let x = ob.x + other.position[0] as i32 - 500;
            let y = ob.y + other.position[1] as i32 - ob.h - 500;
            let (w, h) = (ob.w + 1000, ob.h + 1000);
            (x as f32) <= q[0]
                && q[0] < (x + w) as f32
                && (y as f32) <= q[1]
                && q[1] < (y + h) as f32
        });
        if let Some((_, other)) = inside {
            let ob = own_borders(other, prefabs);
            let up = level.ray_level(q, [q[0], q[1] + 10_000.0]);
            let down = level.ray_level(q, [q[0], q[1] - 10_000.0]);
            let above = up.map_or(f32::MAX, |h| h[1] - q[1]);
            let below = down.map_or(f32::MAX, |h| q[1] - h[1]);
            let dir = if above > below {
                1.0
            } else if below > above {
                -1.0
            } else {
                v
            };
            if dir < 0.0 {
                q[1] = q[1].min(other.position[1] - (ob.h / 2) as f32 - 100.0 - min_h as f32);
            } else {
                q[1] = q[1].max(other.position[1] + (ob.h / 2) as f32 + 100.0 + min_h as f32);
            }
            p[1] = q[1];
        }
        if v != 0.0 {
            v = v.signum();
            let end = [q[0], if v > 0.0 { h_level } else { 0.0 }];
            let mut best = end[1];
            let mut x = -1.0f32;
            while x <= 1.0 {
                let lateral = min_w as f32 / 2.0 * x + offset;
                if let Some(hit) =
                    level.ray_level_wall([q[0] + lateral, q[1]], [end[0] + lateral, end[1]])
                {
                    let y = hit[1] - 10.0 * v;
                    best = if v > 0.0 { best.min(y) } else { best.max(y) };
                }
                x += 0.2;
            }
            q[1] = best;
        }
        let h = min_h as f32;
        let r = [q[0], q[1] - h * 0.5 * v.signum()];
        let (mut lo, mut hi) = (f32::MIN, f32::MAX);
        for (site_x, edges) in level.cells() {
            for (a, bb) in edges {
                if (a[1] < r[1] - h / 2.0 && bb[1] < r[1] - h / 2.0)
                    || (a[1] > r[1] + h / 2.0 && bb[1] > r[1] + h / 2.0)
                {
                    continue;
                }
                if site_x < r[0] {
                    lo = lo.max(a[0].max(bb[0]));
                } else {
                    hi = hi.min(a[0].min(bb[0]));
                }
            }
        }
        for ruin in level.ruins() {
            let cy = (ruin[1] + ruin[3] / 2) as f32;
            if (cy - r[1]).abs() > (h + ruin[3] as f32) * 0.5 {
                continue;
            }
            let cx = (ruin[0] + ruin[2] / 2) as f32;
            if cx < r[0] {
                lo = lo.max((ruin[0] + ruin[2]) as f32 + 100.0);
            } else {
                hi = hi.min(ruin[0] as f32 - 100.0);
            }
        }
        let lo = lo.max(q[0] - min_w as f32 - 100.0).max(0.0);
        let hi = hi.min(q[0] + min_w as f32 + 100.0).min(w_level);
        if hi - lo >= min_w as f32 {
            let n = [(lo + hi) / 2.0, q[1] - d.h as f32 * 0.5 * v];
            let sign = |x: f32| {
                if x > 0.0 {
                    1
                } else if x < 0.0 {
                    -1
                } else {
                    0
                }
            };
            let moved = sign(n[1] - p[1]) == sign(v);
            p = n;
            if !moved {
                break;
            }
        }
    }
    p[1] = p[1].clamp(
        (d.h / 2 + 10) as f32,
        (h_level - (d.h / 2) as f32 - 200.0).max((d.h / 2 + 10) as f32),
    );
    [p[0] + offset - diff[0], p[1] - diff[1]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_barrel_reaches_below_its_turret() {
        let rect = Rect {
            x: 100,
            y: 1000,
            w: 128,
            h: 128,
        };
        // In the middle nothing turns.
        assert_eq!(barrel_end(rect, [64.0, 64.0], -185.0), 731.0);
        // 3.14 degrees, not half a turn: 64 to the right is 3.5 lower.
        let end = barrel_end(rect, [128.0, 64.0], 0.0);
        assert!(
            (end - (1000.0 - 64.0 - 3.5073 - 20.0)).abs() < 0.01,
            "{end}"
        );
    }
}
