// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Hand-made site sets. Expected edges were checked by hand for geometry
//! (perpendicular bisectors, circumcentres, clipping); the order is the
//! port's and stays pinned until the probe vectors of
//! `level-generation.md` §29.2.1 replace it.

use super::*;

const BOX: Bounds = Bounds {
    min_x: 0.0,
    max_x: 100.0,
    min_y: 0.0,
    max_y: 100.0,
};

fn pts(v: &[(f64, f64)]) -> Vec<Point> {
    v.iter().map(|&(x, y)| Point::new(x, y)).collect()
}

fn e(x1: f64, y1: f64, x2: f64, y2: f64, site1: usize, site2: usize) -> GraphEdge {
    GraphEdge {
        p1: Point::new(x1, y1),
        p2: Point::new(x2, y2),
        site1,
        site2,
    }
}

fn run(sites: &[(f64, f64)]) -> Vec<GraphEdge> {
    Voronoi::new(1.0)
        .generate(&pts(sites), BOX)
        .expect("valid input")
}

#[test]
fn square_has_a_zero_length_centre_edge() {
    // Four cocircular sites: the diagonal pair gets a degenerate edge at the
    // shared vertex, emitted first.
    let out = run(&[(25.0, 25.0), (75.0, 25.0), (25.0, 75.0), (75.0, 75.0)]);
    assert_eq!(
        out,
        vec![
            e(50.0, 50.0, 50.0, 50.0, 0, 3),
            e(0.0, 50.0, 50.0, 50.0, 0, 2),
            e(50.0, 50.0, 50.0, 100.0, 2, 3),
            e(50.0, 50.0, 100.0, 50.0, 1, 3),
            e(50.0, 0.0, 50.0, 50.0, 0, 1),
        ]
    );
}

#[test]
fn triangle_meets_at_the_circumcentre() {
    let out = run(&[(10.0, 10.0), (90.0, 20.0), (40.0, 80.0)]);
    assert_eq!(
        out,
        vec![
            e(
                0.0,
                55.714285714285715,
                47.45283018867924,
                35.37735849056604,
                0,
                2
            ),
            e(
                47.45283018867924,
                35.37735849056604,
                100.0,
                79.16666666666667,
                1,
                2
            ),
            e(51.875, 0.0, 47.45283018867924, 35.377358490566046, 0, 1),
        ]
    );
}

#[test]
fn hexagon_around_a_centre_site() {
    let out = run(&[
        (50.0, 50.0),
        (80.0, 50.0),
        (65.0, 76.0),
        (35.0, 76.0),
        (20.0, 50.0),
        (35.0, 24.0),
        (65.0, 24.0),
    ]);
    assert_eq!(
        out,
        vec![
            e(
                35.00000000000001,
                41.32692307692307,
                50.0,
                32.67307692307692,
                5,
                0
            ),
            e(50.0, 32.67307692307692, 65.0, 41.32692307692308, 6, 0),
            e(35.0, 41.32692307692307, 35.0, 58.67307692307692, 4, 0),
            e(65.0, 41.32692307692308, 65.0, 58.67307692307692, 0, 1),
            e(35.0, 58.67307692307692, 50.0, 67.32692307692308, 0, 3),
            e(50.0, 67.32692307692308, 65.0, 58.67307692307692, 0, 2),
            e(
                0.0,
                21.134615384615383,
                35.00000000000001,
                41.32692307692308,
                5,
                4
            ),
            e(0.0, 78.86538461538461, 35.0, 58.67307692307692, 4, 3),
            e(50.0, 67.32692307692307, 50.0, 100.0, 3, 2),
            e(65.0, 58.67307692307692, 100.0, 78.86538461538461, 1, 2),
            e(65.0, 41.32692307692308, 100.0, 21.134615384615394, 6, 1),
            e(50.0, 0.0, 50.0, 32.67307692307692, 5, 6),
        ]
    );
    // The centre cell is closed: six edges touch site 0.
    let centre = out.iter().filter(|g| g.site1 == 0 || g.site2 == 0).count();
    assert_eq!(centre, 6);
}

#[test]
fn collinear_row_emits_every_edge_twice() {
    // Parallel bisectors never meet, so both half-edges of every edge are
    // still on the beach line at the end: left to right, then mirrored.
    let out = run(&[(70.0, 50.0), (10.0, 50.0), (50.0, 50.0), (30.0, 50.0)]);
    assert_eq!(
        out,
        vec![
            e(20.0, 0.0, 20.0, 100.0, 1, 3),
            e(40.0, 0.0, 40.0, 100.0, 3, 2),
            e(60.0, 0.0, 60.0, 100.0, 2, 0),
            e(60.0, 0.0, 60.0, 100.0, 2, 0),
            e(40.0, 0.0, 40.0, 100.0, 3, 2),
            e(20.0, 0.0, 20.0, 100.0, 1, 3),
        ]
    );
}

#[test]
fn collinear_column_with_zero_x_spread() {
    // deltax = 0 makes the beach-line hash index NaN (bucket 0).
    let out = run(&[(50.0, 70.0), (50.0, 10.0), (50.0, 50.0), (50.0, 30.0)]);
    assert_eq!(
        out,
        vec![
            e(0.0, 20.0, 100.0, 20.0, 1, 3),
            e(0.0, 40.0, 100.0, 40.0, 3, 2),
            e(0.0, 60.0, 100.0, 60.0, 2, 0),
            e(0.0, 60.0, 100.0, 60.0, 2, 0),
            e(0.0, 40.0, 100.0, 40.0, 3, 2),
            e(0.0, 20.0, 100.0, 20.0, 1, 3),
        ]
    );
}

#[test]
fn too_close_sites_lose_their_edge() {
    let out = run(&[(20.0, 20.0), (20.5, 20.0), (80.0, 70.0)]);
    assert_eq!(
        out,
        vec![
            e(20.25, 80.69999999999999, 4.166666666666657, 100.0, 0, 2),
            e(88.06512605042016, 0.0, 20.25, 80.69999999999999, 1, 2),
        ]
    );
    // With no minimum distance the short edge is kept.
    let all = Voronoi::new(0.0)
        .generate(&pts(&[(20.0, 20.0), (20.5, 20.0), (80.0, 70.0)]), BOX)
        .expect("valid input");
    assert_eq!(all.len(), 3);
    assert!(all.iter().any(|g| (g.site1, g.site2) == (0, 1)));
}

#[test]
fn exact_duplicates_do_not_panic() {
    // The duplicate's bisector is NaN and dropped by the distance check;
    // equal sites keep their input order (introsort on three entries).
    let out = run(&[(20.0, 20.0), (80.0, 70.0), (20.0, 20.0)]);
    assert_eq!(
        out,
        vec![
            e(87.5, 0.0, 4.166666666666657, 100.0, 0, 1),
            e(87.5, 0.0, 4.166666666666657, 100.0, 0, 1),
        ]
    );
}

#[test]
fn sites_on_the_box_edge() {
    let out = run(&[(0.0, 50.0), (100.0, 50.0)]);
    assert_eq!(
        out,
        vec![
            e(50.0, 0.0, 50.0, 100.0, 0, 1),
            e(50.0, 0.0, 50.0, 100.0, 0, 1)
        ]
    );
}

#[test]
fn edge_outside_the_box_is_dropped() {
    // The bisector x = 150 lies right of the box.
    let out = run(&[(140.0, 50.0), (160.0, 50.0)]);
    assert!(out.is_empty());
}

#[test]
fn reversed_box_is_swapped() {
    let sites = pts(&[(10.0, 10.0), (90.0, 20.0), (40.0, 80.0)]);
    let reversed = Bounds {
        min_x: 100.0,
        max_x: 0.0,
        min_y: 100.0,
        max_y: 0.0,
    };
    let v = Voronoi::new(1.0);
    assert_eq!(v.generate(&sites, reversed), v.generate(&sites, BOX));
}

#[test]
fn empty_and_single_site() {
    let v = Voronoi::new(1.0);
    assert_eq!(v.generate(&[], BOX), Err(VoronoiError::NoSites));
    assert_eq!(v.generate(&pts(&[(5.0, 5.0)]), BOX), Ok(Vec::new()));
}

#[test]
fn nan_site_does_not_panic() {
    let v = Voronoi::new(1.0);
    let sites = pts(&[(10.0, 10.0), (f64::NAN, 50.0), (90.0, 20.0), (40.0, 80.0)]);
    // Any outcome is acceptable as long as it is reported, not a panic.
    let _ = v.generate(&sites, BOX);
}

#[test]
fn dotnet_conversion_matches_x64() {
    assert_eq!(dotnet_x64_double_to_i32(3.9), 3);
    assert_eq!(dotnet_x64_double_to_i32(-3.9), -3);
    assert_eq!(dotnet_x64_double_to_i32(2_147_483_647.5), i32::MAX);
    assert_eq!(dotnet_x64_double_to_i32(-2_147_483_648.5), i32::MIN);
    assert_eq!(dotnet_x64_double_to_i32(f64::NAN), i32::MIN);
    assert_eq!(dotnet_x64_double_to_i32(f64::INFINITY), i32::MIN);
    assert_eq!(dotnet_x64_double_to_i32(3.0e9), i32::MIN);
    // So an overflowing bucket lands in bucket 0, not the last one.
    assert_eq!(bucket_index(f64::INFINITY, 8), 0);
    assert_eq!(bucket_index(7.5, 8), 7);
    assert_eq!(bucket_index(9.0, 8), 7);
}

/// Small deterministic generator for the property test.
struct Lcg(u64);

impl Lcg {
    fn next_f64(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

#[test]
fn jittered_grid_edges_are_voronoi_edges() {
    let mut rng = Lcg(12345);
    let mut sites = Vec::new();
    for gx in 0..30 {
        for gy in 0..20 {
            let x = 50.0 + f64::from(gx) * 100.0 + (rng.next_f64() - 0.5) * 80.0;
            let y = 50.0 + f64::from(gy) * 100.0 + (rng.next_f64() - 0.5) * 80.0;
            sites.push(Point::new(x, y));
        }
    }
    let bounds = Bounds {
        min_x: 0.0,
        max_x: 3000.0,
        min_y: 0.0,
        max_y: 2000.0,
    };
    let out = Voronoi::new(1.0)
        .generate(&sites, bounds)
        .expect("valid input");
    assert!(out.len() > 2 * sites.len());

    let mut seen = vec![false; sites.len()];
    let mut collapsed = 0;
    for g in &out {
        seen[g.site1] = true;
        seen[g.site2] = true;
        for p in [g.p1, g.p2] {
            assert!(p.x >= -1e-6 && p.x <= 3000.0 + 1e-6, "{g:?}");
            assert!(p.y >= -1e-6 && p.y <= 2000.0 + 1e-6, "{g:?}");
        }
        if g.p1 == g.p2 && (g.p1.y == 0.0 || g.p1.y == 2000.0 || g.p1.x == 0.0 || g.p1.x == 3000.0)
        {
            // An edge lying entirely outside the box across the clamped axis
            // collapses to a point on the border instead of being dropped
            // (only the other axis is tested for rejection). Upstream
            // behaviour; consumers skip near-zero edges.
            collapsed += 1;
            continue;
        }
        // The midpoint is equidistant to both sites and no site is closer.
        let m = Point::new((g.p1.x + g.p2.x) / 2.0, (g.p1.y + g.p2.y) / 2.0);
        let d1 = dist(m, sites[g.site1]);
        let d2 = dist(m, sites[g.site2]);
        assert!((d1 - d2).abs() < 1e-6, "{g:?}");
        let nearest = sites
            .iter()
            .map(|&s| dist(m, s))
            .fold(f64::INFINITY, f64::min);
        assert!(nearest > d1 - 1e-6, "{g:?}");
    }
    assert!(seen.iter().all(|&s| s), "every site borders an edge");
    assert!(collapsed > 0, "the fixture covers collapsed border edges");
    // Same input, same output.
    assert_eq!(
        Voronoi::new(1.0)
            .generate(&sites, bounds)
            .expect("valid input"),
        out
    );
}
