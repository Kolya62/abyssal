// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Headless debug output of a generated level: a text summary and an SVG
//! picture of the cells, tunnels, waypoints and positions of interest.
//! Abyssal's own tool (no original behaviour).

use std::fmt::Write;

use super::graph::{CellId, CellType};
use super::rng::CheckStage;
use super::{Level, PositionType, TunnelType};

/// A short text summary: size, check values, counts.
pub fn summary(level: &Level) -> String {
    let mut s = String::new();
    let _ = writeln!(
        s,
        "level seed {:?} params {} biome {} size {}x{} mirrored {}",
        level.seed, level.params.identifier, level.biome, level.width, level.height, level.mirrored
    );
    let _ = writeln!(
        s,
        "start {:?} end {:?} main path width {}",
        level.start, level.end, level.min_main_path_width
    );
    for stage in CheckStage::ALL {
        let v = level.checks.get(stage);
        if v != 0 {
            let _ = writeln!(s, "  check {stage:?} = {v}");
        }
    }
    let _ = writeln!(
        s,
        "tunnels {} caves {} sites {} cells {} solid {} path {} islands {} waypoints {} pois {} ruins {} extra walls {}",
        level.tunnels.len(),
        level.caves.len(),
        level.voronoi_sites.len(),
        level.cells.len(),
        level.solid_cells.len(),
        level.path_cells.len(),
        level.abyss_islands.len(),
        level.waypoints.len(),
        level.positions_of_interest.len(),
        level.ruin_positions.len(),
        level.extra_walls.len()
    );
    s
}

fn cell_path(level: &Level, c: CellId, h: f32) -> String {
    let geo = &level.geometry;
    let t = geo.cells[c].translation;
    let mut d = String::new();
    for &e in &geo.cells[c].edges {
        let e = &geo.edges[e];
        let _ = write!(
            d,
            "M{:.0} {:.0}L{:.0} {:.0}",
            e.p1.x + t.x,
            h - (e.p1.y + t.y),
            e.p2.x + t.x,
            h - (e.p2.y + t.y)
        );
    }
    d
}

fn tri_path(tris: &[[super::math::Vec2; 3]], offset: super::math::Vec2, h: f32) -> String {
    let mut d = String::new();
    for t in tris {
        let _ = write!(
            d,
            "M{:.0} {:.0}L{:.0} {:.0}L{:.0} {:.0}Z",
            t[0].x + offset.x,
            h - (t[0].y + offset.y),
            t[1].x + offset.x,
            h - (t[1].y + offset.y),
            t[2].x + offset.x,
            h - (t[2].y + offset.y)
        );
    }
    d
}

/// An SVG of the level (Y flipped so the top of the level is up). Solid
/// cells grey, path cells blue, removed cells faint, tunnels as lines,
/// waypoints as dots, positions of interest as circles.
pub fn to_svg(level: &Level) -> String {
    to_svg_with(level, &[])
}

/// [`to_svg`] with extra labelled boxes (submarine borders in world
/// space, x = left, y = lower edge): the wall bodies' render triangles,
/// extra walls, ruin areas, outposts, obstructed connections and the
/// start and end positions are drawn too.
pub fn to_svg_with(level: &Level, boxes: &[(super::math::Rect, String)]) -> String {
    let w = level.width as f32;
    let top = level.height as f32;
    let bottom = level.sea_floor.bottom_pos.min(level.abyss.end) as f32 - 2000.0;
    let h = top - bottom;
    let mut s = String::new();
    let _ = writeln!(
        s,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 {:.0} {:.0} {:.0}" width="{:.0}" height="{:.0}">"#,
        0.0,
        w,
        h,
        w / 50.0,
        h / 50.0
    );
    let _ = writeln!(
        s,
        r##"<rect x="0" y="0" width="{w:.0}" height="{h:.0}" fill="#0b1a26"/>"##
    );
    let flip = top;
    let mut fill = String::new();
    for b in &level.batches {
        fill.push_str(&tri_path(&b.triangles, super::math::Vec2::ZERO, flip));
    }
    if !fill.is_empty() {
        let _ = writeln!(s, r##"<path d="{fill}" fill="#3c4a55" stroke="none"/>"##);
    }
    let mut solid = String::new();
    for &c in &level.solid_cells {
        solid.push_str(&cell_path(level, c, flip));
    }
    let _ = writeln!(
        s,
        r##"<path d="{solid}" stroke="#9aa" stroke-width="40" fill="none"/>"##
    );
    let mut path = String::new();
    for &c in &level.path_cells {
        if level.geometry.cells[c].cell_type == CellType::Path {
            path.push_str(&cell_path(level, c, flip));
        }
    }
    let _ = writeln!(
        s,
        r##"<path d="{path}" stroke="#246" stroke-width="20" fill="none"/>"##
    );
    for wall in &level.extra_walls {
        if !wall.triangles.is_empty() && wall.kind != super::ExtraWallKind::SeaFloor {
            let o = wall.body.position * 100.0;
            let _ = writeln!(
                s,
                r##"<path d="{}" fill="#5ab" stroke="none" opacity="0.8"/>"##,
                tri_path(&wall.triangles, o, flip)
            );
        }
        let mut d = String::new();
        for &c in &wall.cells {
            d.push_str(&cell_path(level, c, flip));
        }
        let _ = writeln!(
            s,
            r##"<path d="{d}" stroke="#7df" stroke-width="40" fill="none"/>"##
        );
    }
    let floor: Vec<String> = level
        .sea_floor
        .points
        .iter()
        .map(|p| format!("{},{}", p.x, flip - p.y as f32))
        .collect();
    let _ = writeln!(
        s,
        r##"<polyline points="{}" stroke="#a84" stroke-width="80" fill="none"/>"##,
        floor.join(" ")
    );
    for t in &level.tunnels {
        let colour = match t.tunnel_type {
            TunnelType::MainPath => "#f44",
            TunnelType::SidePath => "#fa4",
            TunnelType::Cave => "#4f4",
        };
        let pts: Vec<String> = t
            .nodes
            .iter()
            .map(|p| format!("{},{}", p.x, flip - p.y as f32))
            .collect();
        let _ = writeln!(
            s,
            r##"<polyline points="{}" stroke="{colour}" stroke-width="60" fill="none" opacity="0.7"/>"##,
            pts.join(" ")
        );
    }
    for (i, wp) in level.waypoints.iter().enumerate() {
        if wp.removed {
            continue;
        }
        let p = wp.position();
        for &l in &wp.links {
            if l > i {
                let q = level.waypoints[l].position();
                let blocked =
                    level.obstructed.contains(&(i, l)) || level.obstructed.contains(&(l, i));
                let colour = if blocked {
                    "#f00"
                } else if wp.submarine.is_some() {
                    "#0ff"
                } else {
                    "#ff0"
                };
                let _ = writeln!(
                    s,
                    r##"<line x1="{:.0}" y1="{:.0}" x2="{:.0}" y2="{:.0}" stroke="{colour}" stroke-width="15"/>"##,
                    p.x,
                    flip - p.y,
                    q.x,
                    flip - q.y
                );
            }
        }
    }
    for poi in &level.positions_of_interest {
        let colour = match poi.position_type {
            PositionType::MainPath => "#f88",
            PositionType::SidePath => "#fc8",
            PositionType::Cave | PositionType::AbyssCave => "#8f8",
            PositionType::Abyss => "#88f",
            _ => "#fff",
        };
        let _ = writeln!(
            s,
            r##"<circle cx="{}" cy="{}" r="250" fill="{colour}"/>"##,
            poi.position.x,
            flip - poi.position.y as f32
        );
    }
    for r in &level.ruin_positions {
        let _ = writeln!(
            s,
            r##"<rect x="{}" y="{}" width="5000" height="5000" fill="none" stroke="#f0f" stroke-width="80"/>"##,
            r.x - 2500,
            flip - r.y as f32 - 2500.0
        );
    }
    for ruin in &level.ruins {
        let a = ruin.area;
        let _ = writeln!(
            s,
            r##"<rect x="{}" y="{}" width="{}" height="{}" fill="#f0f" opacity="0.4"/>"##,
            a.x,
            flip - a.y1() as f32,
            a.w,
            a.h
        );
    }
    for (b, label) in boxes {
        let _ = writeln!(
            s,
            r##"<rect x="{}" y="{}" width="{}" height="{}" fill="#fff" opacity="0.5"/><text x="{}" y="{}" font-size="1200" fill="#fff">{label}</text>"##,
            b.x,
            flip - b.y1() as f32,
            b.w,
            b.h,
            b.x,
            flip - b.y1() as f32 - 300.0
        );
    }
    for (p, colour) in [(level.start, "#0f0"), (level.end, "#f00")] {
        let _ = writeln!(
            s,
            r##"<circle cx="{}" cy="{}" r="600" fill="none" stroke="{colour}" stroke-width="150"/>"##,
            p.x,
            flip - p.y as f32
        );
    }
    s.push_str("</svg>\n");
    s
}
