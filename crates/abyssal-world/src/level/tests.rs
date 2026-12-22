// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Pipeline tests with hand-written parameter fixtures
//! (`docs/specs/level-generation.md` §29.1).

use std::sync::Arc;

use abyssal_core::random::{GameRng, MtRandom, SyncedStreams, string_to_int};
use abyssal_xml::Document;

use super::data::{RandomRequest, create_random};
use super::generate::{Gen, new_level};
use super::graph::{CellType, Edge, Geometry, Grid};
use super::math::DVec2;
use super::params::{ChoiceRequest, ContentFile, choose_params};
use super::rng::RESEED_MARK;
use super::*;

const LEVEL_FILE: &str = r#"<LevelGenerationParameters>
  <Biomes>
    <Biome identifier="testbiome"/>
    <Biome identifier="testend" endbiome="true"/>
  </Biomes>
  <SmallBasic identifier="smallbasic" biomes="testbiome" commonness="10"
    StartPosition="0.1,0.1" EndPosition="0.9,0.1"
    MinWidth="30000" MaxWidth="40000" Height="24000"
    InitialDepthMin="100000" InitialDepthMax="200000"
    MinTunnelRadius="3000" SideTunnelCount="1,2" MinSideTunnelRadius="1000,2000"
    VoronoiSiteInterval="2000,2000" VoronoiSiteVariance="600,600"
    MainPathNodeIntervalRange="4000,8000" CaveCount="1" IslandCount="2"
    AbyssIslandCount="3" AbyssIslandSizeMin="4000,4000" AbyssIslandSizeMax="6000,6000"
    AbyssIslandCaveProbability="0.5" SeaFloorDepth="-60000" SeaFloorVariance="1000"
    MountainCountMin="1" MountainCountMax="2" MountainHeightMin="2000" MountainHeightMax="5000"
    RuinCount="1" BottomHoleProbability="0.4"/>
  <PvpSet identifier="pvpset" biomes="testbiome" commonness="30" IsPvPLevel="true"/>
  <TransitionSet identifier="transitionset" biomes="testbiome" commonness="5"
    TransitionFromPreviousBiome="True"/>
  <EndSet identifier="endset" biomes="testend" commonness="1"/>
  <AnySet identifier="anyset" biomes="Any" commonness="20"/>
  <OutpostSet identifier="outpostset" biomes="testbiome" Type="Outpost"/>
  <NoneSet identifier="noneset" biomes="None"/>
</LevelGenerationParameters>"#;

const CAVE_FILE: &str = r#"<CaveGenerationParameters>
  <Cave identifier="testcave" minwidth="5000" maxwidth="6000" minheight="5000" maxheight="6000"
    commonness="1" minbranchcount="1" maxbranchcount="2" destructiblewallratio="0.5"/>
  <Cave identifier="zerocave" commonness="0">
    <overridecommonness leveltype="abyss" commonness="0"/>
  </Cave>
</CaveGenerationParameters>"#;

pub(super) fn content() -> LevelGenContent {
    let level = Document::parse(LEVEL_FILE).unwrap();
    let cave = Document::parse(CAVE_FILE).unwrap();
    let c = LevelGenContent::build(
        &[ContentFile {
            root: &level.root,
            priority: 0,
        }],
        &[ContentFile {
            root: &cave.root,
            priority: 0,
        }],
    );
    assert!(c.errors.is_empty(), "{:?}", c.errors);
    c
}

pub(super) fn streams() -> SyncedStreams {
    SyncedStreams {
        synced: MtRandom::from_u32(12345),
        client_only: None,
    }
}

pub(super) fn data(content: &LevelGenContent, seed: &str, params: &str) -> LevelData {
    LevelData {
        seed: seed.to_owned(),
        level_type: LevelType::LocationConnection,
        difficulty: 50.0,
        biome: Arc::clone(content.biome("testbiome").unwrap()),
        params: Arc::clone(content.params(params).unwrap()),
        size: (36_000, 24_000),
        initial_depth: 150_000,
        has_beacon_station: false,
        is_beacon_active: false,
        has_hunting_grounds: false,
        originally_had_hunting_grounds: false,
        min_main_path_width: None,
    }
}

fn input<'a>(
    data: &'a LevelData,
    caves: &'a [Arc<CaveGenerationParams>],
    mirror: bool,
) -> GenerationInput<'a> {
    GenerationInput {
        data,
        caves,
        mirror,
        main_sub_borders: None,
        has_start_outpost: true,
        has_end_outpost: true,
        mission_requires_cave: false,
        mission_requires_ruin: false,
        client: true,
    }
}

fn generate(seed: &str, mirror: bool) -> (Level, Vec<rng::Draw>) {
    let c = content();
    let d = data(&c, seed, "smallbasic");
    let mut s = streams();
    let mut rng = LevelRng::new(&mut s, seed, false);
    rng.enable_trace();
    let level = generate_geometry(&input(&d, &c.caves, mirror), &mut rng).unwrap();
    let trace = rng.take_trace();
    (level, trace)
}

/// The value of `Check` drawn as the `k`-th draw after a reseed with the
/// seed's hash (straight from the generator, `random.md` §2).
fn check_at(seed: &str, k: usize) -> i32 {
    let mut mt = MtRandom::new(string_to_int(seed)).unwrap();
    for _ in 0..k {
        mt.next_double();
    }
    (mt.next_double() * f64::from(i32::MAX)) as i32
}

/// Draws since the last reseed at the position of each `check` draw.
fn check_offsets(trace: &[rng::Draw]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut since = 0;
    for d in trace {
        if d.tag == RESEED_MARK {
            since = 0;
        } else {
            if d.tag == "check" {
                out.push(since);
            }
            since += 1;
        }
    }
    out
}

pub(super) fn count(trace: &[rng::Draw], tag: &str) -> usize {
    trace.iter().filter(|d| d.tag == tag).count()
}

// ---- parameters ------------------------------------------------------------------------

#[test]
fn parameter_defaults_and_order_dependent_clamps() {
    let doc = Document::parse(
        r#"<Root>
          <A identifier="a" voronoisiteinterval="9000,9000" minwidth="10000" height="10000"/>
          <B identifier="b" minwidth="10000" height="10000" voronoisiteinterval="9000,9000"
             voronoisitevariance="99999,-5" mainpathnodeintervalrange="50,40"
             startposition="1.5,-1" initialdepthmin="-5" initialdepthmax="10" cavecount="500"
             maxwidth="1" bottomholeprobability="3" cellsubdivisionlength="2"/>
          <C/>
        </Root>"#,
    )
    .unwrap();
    let mut e = Vec::new();
    let a = LevelGenerationParams::parse(&doc.root.children[0], &mut e);
    // Interval set before the widths: clamped against the defaults
    // (100 000 / 50 000 halved).
    assert_eq!(a.voronoi_site_interval, IPoint::new(9000, 9000));
    let b = LevelGenerationParams::parse(&doc.root.children[1], &mut e);
    // After the widths: clamped to 5000.
    assert_eq!(b.voronoi_site_interval, IPoint::new(5000, 5000));
    assert_eq!(b.voronoi_site_variance, IPoint::new(5000, 0));
    // y clamped to [new x, MinWidth ÷ 2].
    assert_eq!(b.main_path_node_interval_range, IPoint::new(100, 100));
    assert_eq!(b.start_position, Vec2::new(1.0, 0.0));
    assert_eq!((b.initial_depth_min, b.initial_depth_max), (0, 10));
    assert_eq!(b.cave_count, 100);
    assert_eq!(b.max_width, 2000);
    assert_eq!(b.bottom_hole_probability, 1.0);
    assert_eq!(b.cell_subdivision_length, 10.0);
    let c = LevelGenerationParams::parse(&doc.root.children[2], &mut e);
    assert_eq!(c.identifier, "C");
    let d = LevelGenerationParams {
        identifier: "C".into(),
        ..LevelGenerationParams::default()
    };
    assert_eq!(c, d);
    assert_eq!(c.end_position, Vec2::new(1.0, 0.0));
    assert!(e.is_empty(), "{e:?}");
}

#[test]
fn registry_biomes_caves_and_numeric_ids() {
    let c = content();
    assert_eq!(c.params.len(), 7);
    assert_eq!(c.biomes.len(), 2);
    assert!(c.biome("TESTEND").unwrap().is_end_biome);
    let any = c.params("anyset").unwrap();
    assert!(any.any_biome && any.biomes.is_empty());
    assert_eq!(any.numeric_id, params::identifier_hash("anyset"));
    let cave = &c.caves[0];
    assert_eq!((cave.min_width, cave.max_width), (5000, 6000));
    let zero = &c.caves[1];
    let p = c.params("smallbasic").unwrap();
    assert_eq!(zero.commonness_in(p, "testbiome", true), 0.0);
    assert_eq!(cave.commonness_in(p, "testbiome", true), 1.0);
}

fn expected_weighted(seed: &str, weights: &[f32]) -> usize {
    let mut mt = MtRandom::new(string_to_int(seed)).unwrap();
    let total = weights.iter().map(|w| f64::from(*w)).sum::<f64>() as f32;
    let mut r = (mt.next_double() * f64::from(total)) as f32;
    for (i, w) in weights.iter().enumerate() {
        if r <= *w {
            return i;
        }
        r -= *w;
    }
    weights.len() - 1
}

#[test]
fn parameter_choice_rules() {
    let c = content();
    let mut s = streams();
    let choose = |s: &mut SyncedStreams, seed: &str, req: ChoiceRequest<'_>| {
        let mut rng = LevelRng::new(s, seed, false);
        let mut w = Vec::new();
        choose_params(&c, &mut rng, seed, req, &mut w).map(|p| p.identifier.clone())
    };
    let base = ChoiceRequest {
        level_type: LevelType::LocationConnection,
        difficulty: 50.0,
        biome: "testbiome",
        pvp_only: false,
        transition: false,
    };
    // Transition: only the transition set lists the biome.
    let t = choose(
        &mut s,
        "x",
        ChoiceRequest {
            transition: true,
            ..base
        },
    )
    .unwrap();
    assert_eq!(t, "transitionset");
    // PvP only.
    let p = choose(
        &mut s,
        "x",
        ChoiceRequest {
            pvp_only: true,
            ..base
        },
    )
    .unwrap();
    assert_eq!(p, "pvpset");
    // End biome listed by a set: only that set.
    let e = choose(
        &mut s,
        "x",
        ChoiceRequest {
            biome: "testend",
            ..base
        },
    )
    .unwrap();
    assert_eq!(e, "endset");
    // Ordinary: smallbasic and anyset in numeric-id order.
    for seed in ["a", "0", "testseed", "1537834231"] {
        let mut sets = [("smallbasic", 10.0), ("anyset", 20.0)];
        sets.sort_by_key(|(id, _)| params::identifier_hash(id));
        let weights: Vec<f32> = sets.iter().map(|s| s.1).collect();
        let want = sets[expected_weighted(seed, &weights)].0;
        assert_eq!(choose(&mut s, seed, base).unwrap(), want, "seed {seed}");
        // Random biome: the end-biome-only set is dropped too.
        let got = choose(
            &mut s,
            seed,
            ChoiceRequest {
                biome: "Random",
                ..base
            },
        )
        .unwrap();
        assert_eq!(got, want, "seed {seed}");
    }
    // Outpost type.
    let o = choose(
        &mut s,
        "a",
        ChoiceRequest {
            level_type: LevelType::Outpost,
            ..base
        },
    )
    .unwrap();
    assert_eq!(o, "outpostset");
}

#[test]
fn create_random_draws() {
    let c = content();
    let params = Arc::clone(c.params("smallbasic").unwrap());
    let mut s = streams();
    let mut rng = LevelRng::new(&mut s, "", false);
    let mut w = Vec::new();
    let d = create_random(
        &c,
        &mut rng,
        &RandomRequest {
            seed: "testseed".into(),
            params: Some(Arc::clone(&params)),
            ..RandomRequest::default()
        },
        &mut w,
    )
    .unwrap();
    let mut mt = MtRandom::new(string_to_int("testseed")).unwrap();
    let u: Vec<f64> = (0..3).map(|_| mt.next_double()).collect();
    let difficulty = (u[0] * 50.0 + 30.0) as f32;
    assert_eq!(d.difficulty, difficulty);
    // The set lists one biome: no draw for it.
    assert_eq!(d.biome.identifier, "testbiome");
    let factor = u[1] as f32;
    let width = math::lerp(30000.0, 40000.0, factor) as i32;
    assert_eq!(d.size, (width / 2000 * 2000, 24000));
    assert_eq!(
        d.initial_depth,
        math::lerp(100_000.0, 200_000.0, factor) as i32
    );
    let b = u[2] as f32;
    assert_eq!(
        (d.has_beacon_station, d.is_beacon_active),
        (b < 0.5, b > 0.25)
    );
    // Empty seed: drawn from the stream as it was, before the reseed.
    let mut s = streams();
    let mut before = s.synced.clone();
    let mut rng = LevelRng::new(&mut s, "", false);
    let d = create_random(
        &c,
        &mut rng,
        &RandomRequest {
            params: Some(params),
            ..RandomRequest::default()
        },
        &mut w,
    )
    .unwrap();
    let seed = (before.next_double() * f64::from(i32::MAX)) as i32;
    assert_eq!(d.seed, seed.to_string());
}

#[test]
fn level_data_formulas() {
    assert_eq!(data::round_to(37_999.0, 2000.0), 36_000.0);
    assert_eq!(data::round_to(-3_999.0, 2000.0), -2_000.0);
    let c = content();
    let mut d = data(&c, "a", "smallbasic");
    d.initial_depth = 80_000;
    assert_eq!(d.crush_depth(), 270_000.0);
    assert_eq!(d.real_world_crush_depth(), 3500.0);
}

// ---- stage formulas --------------------------------------------------------------------

fn with_gen<R>(
    seed: &str,
    tweak: impl FnOnce(&mut LevelGenerationParams, &mut LevelData),
    f: impl FnOnce(&mut Gen<'_, '_>) -> R,
) -> R {
    let c = content();
    let mut d = data(&c, seed, "smallbasic");
    let mut p = (*d.params).clone();
    tweak(&mut p, &mut d);
    d.params = Arc::new(p);
    let caves = c.caves.clone();
    let inp = input(&d, &caves, false);
    let mut s = streams();
    let mut rng = LevelRng::new(&mut s, seed, false);
    let level = new_level(&inp).unwrap();
    let mut g = Gen {
        input: &inp,
        rng: &mut rng,
        level,
    };
    f(&mut g)
}

#[test]
fn positions_path_area_and_sub_width() {
    with_gen(
        "a",
        |_, _| {},
        |g| {
            g.start_state().unwrap();
            let l = &g.level;
            assert_eq!(l.min_main_path_width, 3000);
            assert_eq!(l.min_width, 500);
            // −min(min(6000, 16000), 7200), −min(6000, 4800)
            assert_eq!(l.path_borders, Rect::new(6000, 4800, 24000, 14400));
            // x = Lerp(3000, 33000, 0.1); y = Lerp(24000 − 9000, 3000, 0.1).
            assert_eq!(l.start, IPoint::new(6000, 13800));
            assert_eq!(l.end, IPoint::new(30000, 13800));
            assert_eq!(l.start_exit, IPoint::new(6000, 24000));
        },
    );
    // A 4000 × 1000 sub: inflated by (600, 150) → 5200 wide.
    let c = content();
    let d = data(&c, "a", "smallbasic");
    let mut inp = input(&d, &c.caves, false);
    inp.main_sub_borders = Some(Rect::new(0, 0, 4000, 1000));
    let mut s = streams();
    let mut rng = LevelRng::new(&mut s, "a", false);
    let level = new_level(&inp).unwrap();
    let mut g = Gen {
        input: &inp,
        rng: &mut rng,
        level,
    };
    g.start_state().unwrap();
    assert_eq!(g.level.min_width, 5200);
    assert_eq!(g.level.min_main_path_width, 5200);
}

#[test]
fn bottom_y_uses_the_integer_interval() {
    with_gen(
        "a",
        |_, _| {},
        |g| {
            g.level.width = 10_001;
            g.level.sea_floor = SeaFloor {
                points: vec![
                    IPoint::new(0, -100),
                    IPoint::new(5000, -200),
                    IPoint::new(10_001, -100),
                ],
                bottom_pos: -300,
                top_pos: -100,
            };
            // interval = 10001 ÷ 2 = 5000 (integer).
            assert_eq!(tunnels::bottom_y(&g.level, 2500.0), -150.0);
            assert_eq!(tunnels::bottom_y(&g.level, 7500.0), -150.0);
            // index 2 ≥ count − 1 → BottomPos.
            assert_eq!(tunnels::bottom_y(&g.level, 10_000.5), -300.0);
            assert_eq!(tunnels::bottom_y(&g.level, -1.0), -300.0);
        },
    );
}

#[test]
fn abyss_area_cases() {
    let run = |bottom: i32, initial_depth: i32| {
        with_gen(
            "a",
            |_, d| d.initial_depth = initial_depth,
            |g| {
                g.level.sea_floor.bottom_pos = bottom;
                g.abyss_area();
                g.level.abyss
            },
        )
    };
    // Height < 0: from 0 down to the floor.
    let a = run(-3000, 80_000);
    assert_eq!((a.start, a.end), (0, -3000));
    // Height > 30 000 without the crush-depth shift.
    let a = run(-300_000, 80_000);
    assert_eq!((a.start, a.end), (-5000, -105_000));
    assert_eq!(a.area, Rect::new(0, -105_000, 36_000, 100_000));
    // With the shift: crush depth 350 000 − 300 000 = 50 000.
    let a = run(-300_000, 300_000);
    assert_eq!((a.start, a.end), (-5000, -55_000));
    // Between 0 and 30 000: unchanged.
    let a = run(-30_000, 80_000);
    assert_eq!((a.start, a.end), (-5000, -29_000));
}

#[test]
fn sea_floor_draws() {
    with_gen(
        "testseed",
        |_, _| {},
        |g| {
            g.rng.enable_trace();
            g.sea_floor_positions().unwrap();
            let pts = &g.level.sea_floor.points;
            // 36 000 ÷ 2 = 18 000 → 9000 → 4500: two passes.
            let m = (pts.len() - 1) / 4 - 1;
            assert!((1..=2).contains(&m));
            let trace = g.rng.take_trace();
            assert_eq!(count(&trace, "floor.mountain_count"), 1);
            assert_eq!(count(&trace, "floor.mountain_height"), m);
            assert_eq!(count(&trace, "floor.subdivide"), pts.len() - m - 2);
            assert_eq!(pts[0], IPoint::new(0, -60_000));
            assert_eq!(*pts.last().unwrap(), IPoint::new(36_000, -60_000));
            // Mountains are among the original points (every fourth).
            for i in 1..=m {
                let p = pts[4 * i];
                assert_eq!(p.x, 36_000 / (m as i32 + 1) * i as i32);
                assert!((-58_000..=-55_000).contains(&p.y));
            }
            assert_eq!(
                g.level.sea_floor.top_pos,
                pts.iter().map(|p| p.y).max().unwrap()
            );
        },
    );
}

#[test]
fn path_nodes_rules() {
    for seed in ["a", "b", "c", "d", "e", "f"] {
        with_gen(
            seed,
            |_, _| {},
            |g| {
                g.start_state().unwrap();
                let (s, e) = (g.level.start, g.level.end);
                let pb = g.level.path_borders;
                let nodes = g.path_nodes(s, e, None, 0.5);
                assert_eq!(nodes[0], s);
                assert_eq!(*nodes.last().unwrap(), e);
                let generated = &nodes[1..nodes.len() - 1];
                assert!(!generated.is_empty());
                // Interval steps within [4000, 8000).
                assert_eq!(generated[0].x, s.x + 4000);
                for w in generated.windows(2) {
                    let dx = w[1].x - w[0].x;
                    assert!((4000..8000).contains(&dx), "{dx}");
                }
                // The first node heads away from the centre and stays in the area.
                let first = generated[0];
                assert!(first.y >= pb.y0() && first.y <= pb.y1());
                // Later nodes (from the third one) stay within the variance.
                let half = pb.h as f32 * 0.5 * 0.5;
                for i in 3..nodes.len() - 1 {
                    let dy = (nodes[i].y - nodes[i - 1].y).abs() as f32;
                    assert!(dy <= half + 1.0, "seed {seed}: {dy}");
                }
            },
        );
    }
}

#[test]
fn path_nodes_avoid_crossing_a_tunnel() {
    with_gen(
        "a",
        |_, _| {},
        |g| {
            g.start_state().unwrap();
            // A wide horizontal tunnel through the middle of the path area: no
            // generated node may sit within its width unless clamped to the area.
            let pb = g.level.path_borders;
            let y = pb.centre().y;
            g.level.tunnels.push(Tunnel {
                tunnel_type: TunnelType::SidePath,
                nodes: vec![IPoint::new(0, y), IPoint::new(36_000, y)],
                min_width: 2000,
                parent: None,
                cells: Vec::new(),
                waypoints: Vec::new(),
            });
            let s = IPoint::new(6000, pb.y1() - 100);
            let nodes = g.path_nodes(s, IPoint::new(30_000, pb.y1() - 100), Some(0), 2.0);
            for n in &nodes[1..nodes.len() - 1] {
                let moved_up = n.y == (y + 4000).min(pb.y1());
                let moved_down = n.y == (y - 4000).max(pb.y0());
                let far = (n.y - y).abs() > 2000;
                assert!(moved_up || moved_down || far, "{n:?}");
            }
        },
    );
}

#[test]
fn random_chunk_shape_and_draws() {
    let mut s = streams();
    let mut rng = LevelRng::new(&mut s, "a", false);
    let v = abyss::random_chunk(&mut rng, 16, 1000.0, 500.0, 0.0, "t");
    assert_eq!(v.len(), 16);
    assert_eq!(rng.draws, 16);
    assert_eq!(v[0], Vec2::new(500.0, 0.0));
    // A quarter turn: (cos, sin) of the accumulated float angle.
    assert!((v[4].x).abs() < 0.01 && (v[4].y - 250.0).abs() < 0.01);
}

// ---- the path walk (§12.1) --------------------------------------------------------------

/// A 3 × 2 grid of 1000 px square cells with edges right, up, left, down.
fn square_cells(short_right_of_first: bool) -> (Level, Vec<CellId>) {
    let c = content();
    let d = data(&c, "a", "smallbasic");
    let inp = input(&d, &c.caves, false);
    let mut level = new_level(&inp).unwrap();
    let mut geo = Geometry::default();
    let mut ids = Vec::new();
    for j in 0..2 {
        for i in 0..3 {
            let s = geo.add_site(DVec2::new(
                500.0 + 1000.0 * f64::from(i),
                500.0 + 1000.0 * f64::from(j),
            ));
            ids.push(geo.add_cell(s));
        }
    }
    let at = |i: usize, j: usize| ids[j * 3 + i];
    let link = |geo: &mut Geometry, a: CellId, b: CellId, short: bool| {
        let mut e = Edge::new(
            Vec2::new(0.0, 0.0),
            Vec2::new(if short { 100.0 } else { 1000.0 }, 0.0),
        );
        e.cell1 = Some(a);
        e.cell2 = Some(b);
        geo.add_edge(e)
    };
    let mut edges: Vec<Vec<(usize, EdgeId)>> = vec![Vec::new(); 6];
    for j in 0..2 {
        for i in 0..3 {
            if i + 1 < 3 {
                let short = short_right_of_first && i == 0 && j == 0;
                let e = link(&mut geo, at(i, j), at(i + 1, j), short);
                edges[at(i, j)].push((0, e));
                edges[at(i + 1, j)].push((2, e));
            }
            if j + 1 < 2 {
                let e = link(&mut geo, at(i, j), at(i, j + 1), false);
                edges[at(i, j)].push((1, e));
                edges[at(i, j + 1)].push((3, e));
            }
        }
    }
    for (cell, mut list) in edges.into_iter().enumerate() {
        list.sort_by_key(|(dir, _)| *dir);
        geo.cells[cell].edges = list.into_iter().map(|(_, e)| e).collect();
    }
    let mut grid = Grid::new(3000, 2000);
    for (k, &c) in ids.iter().enumerate() {
        grid.push(k % 3 / 2, 0, c);
    }
    level.geometry = geo;
    level.grid = grid;
    let targets = vec![at(0, 0), at(2, 0)];
    (level, targets)
}

#[test]
fn path_walk_scores_revisits_and_budget() {
    let (mut level, targets) = square_cells(false);
    let path = carve::generate_path(&mut level, &targets);
    // Budget 6 ÷ 2 = 3. The walk first heads for target 0 (where it
    // already is), returns to it (revisit penalty on the other cells), then
    // goes up because the cell to the right was visited once.
    assert_eq!(path, vec![0, 1, 0, 3]);
    assert!(
        path.iter()
            .all(|c| level.geometry.cells[*c].cell_type == CellType::Path)
    );
    // A short edge (< 150) multiplies the score by 10 ÷ visits: the first
    // step goes up instead of right.
    let (mut level, targets) = square_cells(true);
    let path = carve::generate_path(&mut level, &targets);
    assert_eq!(path[1], 3);
}

// ---- the whole pipeline ----------------------------------------------------------------

#[test]
fn generation_is_deterministic() {
    let (a, _) = generate("testseed", false);
    let (b, _) = generate("testseed", false);
    assert_eq!(a.checks, b.checks);
    assert_eq!(a.voronoi_sites, b.voronoi_sites);
    assert_eq!(a.geometry, b.geometry);
    assert_eq!(a.waypoints, b.waypoints);
    assert_eq!(a.positions_of_interest, b.positions_of_interest);
    let (c, _) = generate("other", false);
    assert_ne!(a.checks, c.checks);
}

#[test]
fn check_values_follow_the_resets_and_draw_counts() {
    for seed in ["a", "0", "testseed", "1537834231", "Xk3pQ9zLm2Aa"] {
        let (level, trace) = generate(seed, false);
        let ch = |s: CheckStage| level.checks.get(s);
        assert_eq!(
            ch(CheckStage::LevelGenParams),
            level.params.numeric_id as i32
        );
        assert_eq!(ch(CheckStage::Size), 36_000 ^ (24_000 << 16));
        // Stage 1–2: the first two draws after the start reset.
        assert_eq!(ch(CheckStage::GenStart), check_at(seed, 0), "{seed}");
        assert_eq!(ch(CheckStage::TunnelGen1), check_at(seed, 1), "{seed}");
        // Stage 3: mountain count, heights and subdivisions after the floor
        // reset; the abyss area draws nothing.
        let pts = level.sea_floor.points.len();
        let m = (pts - 1) / 4 - 1;
        let floor = 1 + m + (pts - m - 2);
        assert_eq!(ch(CheckStage::TunnelGen2), check_at(seed, floor), "{seed}");
        assert_eq!(
            ch(CheckStage::AbyssGen),
            check_at(seed, floor + 1),
            "{seed}"
        );
        // Stage 5: one cave: pick, size (2), jagged line (7), branch count,
        // per branch parent, start, end and 7 jag draws.
        let normal_caves: Vec<&Cave> = level.caves.iter().filter(|c| !c.is_abyss).collect();
        assert_eq!(normal_caves.len(), 1);
        let branches = normal_caves[0].tunnels.len() - 1;
        assert!((1..=2).contains(&branches));
        let cave_draws = 1 + 2 + 7 + 1 + branches * 10;
        assert_eq!(
            ch(CheckStage::CaveGen),
            check_at(seed, cave_draws),
            "{seed}"
        );
        // Stage 6: two jitter draws per grid point, the thinning draws and
        // two per cave sub-site.
        // gx = 1000, 3000, … < 35 000; gy = 1000, … < 23 000.
        let grid_points = 17 * 11;
        let offsets = check_offsets(&trace);
        assert_eq!(count(&trace, "sites.jitter"), 2 * grid_points);
        let site_draws =
            2 * grid_points + count(&trace, "sites.thin") + count(&trace, "sites.cave");
        assert_eq!(offsets[5], site_draws);
        assert_eq!(ch(CheckStage::VoronoiGen), check_at(seed, site_draws));
        // Stage 10: only the island picks draw.
        let islands = count(&trace, "islands.pick");
        assert!(islands == 0 || islands == 2);
        assert_eq!(
            ch(CheckStage::VoronoiGen2),
            check_at(seed, islands),
            "{seed}"
        );
        // Stages 12–13: ruin chance (count is fixed), then one draw per cave
        // tunnel cell without a position of interest.
        let mut destructible = 0;
        for cave in &level.caves {
            for &t in &cave.tunnels {
                for &c in &level.tunnels[t].cells {
                    if !level
                        .positions_of_interest
                        .iter()
                        .any(|p| level.geometry.contains(c, p.position.to_vec2()))
                    {
                        destructible += 1;
                    }
                }
            }
        }
        assert_eq!(count(&trace, "cave.destructible"), destructible);
        assert_eq!(
            ch(CheckStage::VoronoiGen3),
            check_at(seed, 1 + destructible),
            "{seed}"
        );
        // Later stages are not run by `generate_geometry`.
        assert_eq!(ch(CheckStage::Ruins), 0);
    }
}

/// The level of the whole pipeline on the fixtures (no outpost content, so
/// ruins and outposts are skipped after their resets), with the trace.
fn build(seed: &str, tweak: impl FnOnce(&mut LevelGenerationParams)) -> (Level, Vec<rng::Draw>) {
    let c = content();
    let mut d = data(&c, seed, "smallbasic");
    let mut p = (*d.params).clone();
    tweak(&mut p);
    d.params = Arc::new(p);
    let prefabs = abyssal_content::prefabs::MapPrefabs::default();
    let outposts = abyssal_content::outposts::OutpostContent::default();
    let rc = RoundContent {
        level: &c,
        prefabs: &prefabs,
        outposts: &outposts,
        unnamed_sub_name: "Unnamed",
        level_objects: None,
    };
    let mut req = RoundRequest::new(&d);
    req.client = false;
    let mut s = streams();
    let mut rng = LevelRng::new(&mut s, seed, false);
    rng.enable_trace();
    let built =
        round::build_level_with(&rc, &req, &mut abyssal_sim::World::new(), &mut rng).unwrap();
    let trace = rng.take_trace();
    (built.level, trace)
}

/// The value of `Check` drawn as the `k`-th draw after a reseed with
/// `hash`.
pub(super) fn check_after(hash: i32, k: usize) -> i32 {
    let mut mt = MtRandom::new(hash).unwrap();
    for _ in 0..k {
        mt.next_double();
    }
    (mt.next_double() * f64::from(i32::MAX)) as i32
}

#[test]
fn later_stages_follow_the_resets_and_draw_counts() {
    for seed in ["a", "testseed", "1537834231"] {
        let (level, trace) = build(seed, |p| {
            p.floating_ice_chunk_count = 2;
            p.ice_spire_count = 2;
        });
        let ch = |s: CheckStage| level.checks.get(s);
        let h = string_to_int(seed);
        // Stage 14: one reseed per ruin slot; no ruin parameters, so no
        // draws; `Ruins` is the first draw of the last slot's stream.
        let slots = level.ruin_positions.len();
        assert_eq!(slots, 1);
        assert_eq!(
            ch(CheckStage::Ruins),
            check_after(h.wrapping_add(0), 0),
            "{seed}"
        );
        // Stages 15–16 continue that stream: 11 draws per floating chunk,
        // then one per rounding point.
        let ice = count(&trace, "ice.pick");
        assert_eq!(count(&trace, "ice.chunk"), 8 * ice);
        assert_eq!(count(&trace, "ice.radius"), ice);
        assert_eq!(count(&trace, "ice.speed"), ice);
        assert_eq!(
            ch(CheckStage::FloatingIce),
            check_after(h, 1 + 11 * ice),
            "{seed}"
        );
        let round = count(&trace, "round.irregularity");
        assert!(round > 0, "rounding draws");
        assert_eq!(
            ch(CheckStage::LevelBodies),
            check_after(h, 2 + 11 * ice + round),
            "{seed}"
        );
        // Stage 17: reset, per spire a pick and four draws when an edge is
        // found.
        let spires = level
            .extra_walls
            .iter()
            .filter(|w| w.kind == ExtraWallKind::IceSpire)
            .count();
        let picks = count(&trace, "spire.target");
        assert_eq!(count(&trace, "spire.e1"), spires);
        assert_eq!(
            ch(CheckStage::IceSpires),
            check_after(h, picks + 4 * spires),
            "{seed}"
        );
        // Stages 18–23: each check right after its reset (no outposts,
        // wrecks, beacon or objects in the fixture); the resource stage draws
        // its path points even without resources: a distance each and a roll
        // where the chance is below 1.
        let points = count(&trace, "resources.path_distance");
        let rolls = count(&trace, "resources.path_roll");
        assert_eq!(level.contents.path_points.len(), points);
        assert!(points > rolls && rolls > 0);
        assert_eq!(ch(CheckStage::Outposts), check_after(h, 0));
        assert_eq!(ch(CheckStage::TopAndBottom), check_after(h, 0));
        assert_eq!(ch(CheckStage::PlaceLevelObjects), check_after(h, 0));
        assert_eq!(
            ch(CheckStage::GenerateItems),
            check_after(h, points + rolls)
        );
        assert_eq!(ch(CheckStage::Finish), check_after(h, points + rolls + 1));
        // The extra walls are in the §25 order and have bodies.
        let kinds: Vec<ExtraWallKind> = level.extra_walls.iter().map(|w| w.kind).collect();
        let mut sorted = kinds.clone();
        sorted.sort_by_key(|k| *k as u8);
        assert_eq!(kinds, sorted);
        assert_eq!(kinds.last(), Some(&ExtraWallKind::SeaFloor));
        for w in &level.extra_walls {
            assert!(w.body_id.is_some());
        }
    }
}

#[test]
fn bodies_and_meshes_are_consistent() {
    let (level, _) = build("testseed", |_| {});
    assert!(!level.batches.is_empty());
    for b in &level.batches {
        let body = &level.bodies[b.body];
        assert!(!body.dynamic && !body.allow_sleep);
        for f in &body.fixtures {
            let abyssal_sim::level_bodies::LevelShape::Polygon(p) = &f.shape else {
                panic!("wall fixtures are polygons");
            };
            let (a, b2, c) = (p[0], p[1], p[2]);
            let area =
                ((b2[0] - a[0]) * (c[1] - a[1]) - (b2[1] - a[1]) * (c[0] - a[0])).abs() / 2.0;
            assert!(area >= 1.0, "fixtures below 1 sim unit² are skipped");
        }
        for &c in &b.cells {
            let cell = &level.geometry.cells[c];
            assert!(cell.body_vertices.len() >= 3);
        }
    }
    // §18.4: solid edges are not in clockwise-negative order around the
    // cell centre, and edges point only at cells with bodies (or empty
    // cells).
    for &c in &level.solid_cells {
        let centre = level.geometry.untranslated_centre(c);
        for &e in &level.geometry.cells[c].edges {
            let e = &level.geometry.edges[e];
            // A shared edge is visited by both cells and may be swapped
            // twice; edges of one solid cell keep the order.
            if e.solid {
                assert_ne!(math::compare_ccw(e.p1, e.p2, centre), -1);
            }
            for o in [e.cell1, e.cell2].into_iter().flatten() {
                let oc = &level.geometry.cells[o];
                assert!(oc.body.is_some() || oc.cell_type == CellType::Empty);
            }
        }
    }
    // Server form: no meshes.
    assert!(level.meshes.is_empty());
    // Client form: one mesh per batch, cave batches after the main one.
    let c = content();
    let d = data(&c, "testseed", "smallbasic");
    let prefabs = abyssal_content::prefabs::MapPrefabs::default();
    let outposts = abyssal_content::outposts::OutpostContent::default();
    let rc = RoundContent {
        level: &c,
        prefabs: &prefabs,
        outposts: &outposts,
        unnamed_sub_name: "Unnamed",
        level_objects: None,
    };
    let req = RoundRequest::new(&d);
    let mut s = streams();
    let built = build_level(&rc, &req, &mut abyssal_sim::World::new(), &mut s).unwrap();
    let lvl = &built.level;
    assert_eq!(lvl.meshes.len(), lvl.batches.len());
    assert!(lvl.batches[0].cave.is_none());
    assert!(lvl.batches.iter().skip(1).all(|b| b.cave.is_some()));
    for m in &lvl.meshes {
        assert_eq!(m.wall.len() % 3, 0);
        assert_eq!(m.edge.len() % 3, 0);
        assert!(!m.fill.is_empty());
    }
    // Same check values in both forms (the meshes draw nothing).
    assert_eq!(lvl.checks, level.checks);
}

#[test]
fn level_invariants() {
    for seed in ["a", "0", "testseed"] {
        let (level, _) = generate(seed, false);
        check_invariants(&level);
    }
}

/// Invariants every generated level keeps (shared with the install test).
pub(super) fn check_invariants(level: &Level) {
    let geo = &level.geometry;
    // The cells of the main graph cover the level (checked unmirrored:
    // mirroring flips only the solid and path cells).
    assert!(!level.cells.is_empty());
    if !level.mirrored {
        let mut y = 500;
        while y < level.height {
            let mut x = 500;
            while x < level.width {
                let p = Vec2::new(x as f32, y as f32);
                // The cell of the nearest site contains the point. Border
                // cells are skipped: their site may lie outside (the inside
                // test walks to the site, across the border edge), and the
                // corner of their added border edges follows point 1 only
                // (§10.2 step 3), which can cut through the cell.
                let pd = DVec2::new(f64::from(p.x), f64::from(p.y));
                let nearest = level
                    .cells
                    .iter()
                    .copied()
                    .min_by(|a, b| {
                        geo.site_pos(*a)
                            .distance_squared(pd)
                            .total_cmp(&geo.site_pos(*b).distance_squared(pd))
                    })
                    .expect("cells");
                let border = geo.cells[nearest]
                    .edges
                    .iter()
                    .any(|e| geo.edges[*e].adjacent(nearest).is_none());
                if !border {
                    assert!(geo.contains(nearest, p), "{p:?} is not in its cell");
                }
                x += 1000;
            }
            y += 1000;
        }
    }
    // Solid and path cells are disjoint and typed.
    for &c in &level.solid_cells {
        assert_eq!(geo.cells[c].cell_type, CellType::Solid);
    }
    // Path cells are Path, or Removed by a cave passage (§16.1 can hit
    // them).
    for &c in &level.path_cells {
        assert!(matches!(
            geo.cells[c].cell_type,
            CellType::Path | CellType::Removed
        ));
        assert!(!level.solid_cells.contains(&c));
    }
    // The main path is open: its cells are not walls, except islands
    // (§12.4 may pick cells of a wandering walk).
    let main = level.main_path();
    assert!(!main.cells.is_empty());
    for c in &main.cells {
        let cell = &geo.cells[*c];
        assert!(cell.cell_type != CellType::Solid || cell.island);
    }
    // Waypoints: links are symmetric, tunnel chains are connected.
    for (i, wp) in level.waypoints.iter().enumerate() {
        for &l in &wp.links {
            assert!(level.waypoints[l].links.contains(&i));
        }
    }
    for t in &level.tunnels {
        if t.waypoints.len() < 2 {
            continue;
        }
        let reach = reachable(level, t.waypoints[0]);
        for wp in &t.waypoints {
            assert!(reach.contains(wp));
        }
    }
    // Every non-cave tunnel's waypoints reach the main path's.
    let main_reach = reachable(level, main.waypoints[0]);
    for t in &level.tunnels {
        if t.tunnel_type != TunnelType::Cave
            && let Some(w) = t.waypoints.first()
        {
            assert!(main_reach.contains(w));
        }
    }
    // Grid holds exactly the solid cells.
    let mut in_grid: Vec<CellId> = level.grid.all_cells().collect();
    in_grid.sort_unstable();
    let mut solid = level.solid_cells.clone();
    solid.sort_unstable();
    assert_eq!(in_grid, solid);
}

fn reachable(level: &Level, from: WaypointId) -> abyssal_core::collections::HashSet<WaypointId> {
    let mut seen = abyssal_core::collections::HashSet::default();
    let mut stack = vec![from];
    while let Some(w) = stack.pop() {
        if seen.insert(w) {
            stack.extend(level.waypoints[w].links.iter().copied());
        }
    }
    seen
}

#[test]
fn mirrored_level_matches_until_the_distance_field_differs() {
    let (a, _) = generate("testseed", false);
    let (b, _) = generate("testseed", true);
    assert!(b.mirrored);
    for s in [
        CheckStage::GenStart,
        CheckStage::TunnelGen1,
        CheckStage::TunnelGen2,
        CheckStage::AbyssGen,
        CheckStage::CaveGen,
    ] {
        assert_eq!(a.checks.get(s), b.checks.get(s), "{s:?}");
    }
    check_invariants(&b);
    // Floor points mirrored and reversed.
    let fa = &a.sea_floor.points;
    let fb = &b.sea_floor.points;
    assert_eq!(fa.len(), fb.len());
    for (p, q) in fa.iter().zip(fb.iter().rev()) {
        assert_eq!(q.x, a.width - p.x);
    }
}

#[test]
fn outpost_levels_are_never_mirrored_and_missions_force_caves() {
    let c = content();
    let mut d = data(&c, "a", "smallbasic");
    d.level_type = LevelType::Outpost;
    let mut p = (*d.params).clone();
    p.cave_count = 0;
    d.params = Arc::new(p);
    let mut inp = input(&d, &c.caves, true);
    inp.mission_requires_cave = true;
    let mut s = streams();
    let mut rng = LevelRng::new(&mut s, "a", false);
    let level = generate_geometry(&inp, &mut rng).unwrap();
    assert!(!level.mirrored);
    assert_eq!(level.caves.iter().filter(|c| !c.is_abyss).count(), 1);
}

#[test]
fn no_level_geometry_removes_every_cell() {
    let c = content();
    let mut d = data(&c, "a", "smallbasic");
    let mut p = (*d.params).clone();
    p.no_level_geometry = true;
    p.abyss_island_count = 0;
    d.params = Arc::new(p);
    let inp = input(&d, &c.caves, false);
    let mut s = streams();
    let mut rng = LevelRng::new(&mut s, "a", false);
    let level = generate_geometry(&inp, &mut rng).unwrap();
    assert!(level.solid_cells.is_empty());
    assert_eq!(level.grid.cell_count(), 0);
}

#[test]
fn bad_sizes_are_errors() {
    let c = content();
    let mut d = data(&c, "a", "smallbasic");
    d.size = (0, 24_000);
    let mut s = streams();
    let mut rng = LevelRng::new(&mut s, "a", false);
    assert_eq!(
        generate_geometry(&input(&d, &c.caves, false), &mut rng).unwrap_err(),
        LevelGenError::BadSize(0, 24_000)
    );
    assert_eq!(rng.draws, 0);
}

#[test]
fn debug_output_renders() {
    let (level, _) = generate("a", false);
    let svg = debug::to_svg(&level);
    assert!(svg.starts_with("<svg") && svg.trim_end().ends_with("</svg>"));
    assert!(debug::summary(&level).contains("smallbasic"));
}

#[test]
fn outpost_query_rules() {
    let q = OutpostQuery {
        mode_start_outpost_compatible: false,
        ..OutpostQuery::default()
    };
    assert!(!q.has_start_outpost(LevelType::LocationConnection));
    assert!(q.has_start_outpost(LevelType::Outpost));
    assert!(q.has_end_outpost(LevelType::LocationConnection));
    assert!(!q.has_end_outpost(LevelType::Outpost));
    let q = OutpostQuery {
        mode_start_outpost_compatible: true,
        start_location_has_outpost: Some(false),
        preselected_end: true,
        ..OutpostQuery::default()
    };
    assert!(!q.has_start_outpost(LevelType::LocationConnection));
    assert!(q.has_end_outpost(LevelType::Outpost));
}

#[test]
fn rng_counts_are_consistent() {
    let mut s = streams();
    let mut rng = LevelRng::new(&mut s, "a", false);
    rng.reset().unwrap();
    rng.next_double();
    assert_eq!(rng.draws, 1);
}

#[test]
fn rounding_draws_once_per_interior_point() {
    // A lone square cell, side 4000, every edge solid; subdivision 1000 →
    // 4 segments per edge, 3 interior points, 12 draws (also for points
    // that are rejected).
    let (draws, edges) = with_gen(
        "a",
        |p, _| {
            p.cell_subdivision_length = 1000.0;
            p.cell_rounding_amount = 1.0;
            p.cell_irregularity = 1.0;
        },
        |g| {
            let cell = g.level.geometry.cell_from_vertices(&[
                Vec2::new(10_000.0, 10_000.0),
                Vec2::new(14_000.0, 10_000.0),
                Vec2::new(14_000.0, 14_000.0),
                Vec2::new(10_000.0, 14_000.0),
            ]);
            g.level.solid_cells = vec![cell];
            g.solid_edges();
            let before = g.rng.draws;
            g.round_cells();
            (
                g.rng.draws - before,
                g.level.geometry.cells[cell].edges.len(),
            )
        },
    );
    assert_eq!(draws, 12);
    assert!((4..=16).contains(&edges), "{edges} edges");
    // No rounding or irregularity: nothing happens and nothing is drawn.
    let draws = with_gen(
        "a",
        |p, _| {
            p.cell_rounding_amount = 0.0;
            p.cell_irregularity = 0.0;
        },
        |g| {
            let cell = g.level.geometry.cell_from_vertices(&[
                Vec2::new(0.0, 0.0),
                Vec2::new(4000.0, 0.0),
                Vec2::new(4000.0, 4000.0),
            ]);
            g.level.solid_cells = vec![cell];
            g.solid_edges();
            let before = g.rng.draws;
            g.round_cells();
            g.rng.draws - before
        },
    );
    assert_eq!(draws, 0);
}

#[test]
fn sea_floor_wall_links_and_cells_near_rule() {
    let (level, _) = build("a", |_| {});
    let i = level.sea_floor_wall.expect("sea floor wall");
    let wall = &level.extra_walls[i];
    assert_eq!(wall.kind, ExtraWallKind::SeaFloor);
    assert_eq!(wall.cells.len(), level.sea_floor.points.len() - 1);
    let geo = &level.geometry;
    for (k, &c) in wall.cells.iter().enumerate() {
        let e = &geo.cells[c].edges;
        assert!(geo.edges[e[0]].solid);
        assert!(!geo.edges[e[1]].solid && !geo.edges[e[2]].solid && !geo.edges[e[3]].solid);
        // Matches the quirk: the side links start at the third cell.
        let linked = geo.edges[e[3]].cell2.is_some();
        assert_eq!(linked, k > 1, "cell {k}");
    }
    // Included near the floor, excluded far above it.
    let floor_top = level.sea_floor.top_pos as f32;
    let near = level.cells_near(Vec2::new(1000.0, floor_top + 1000.0), 1);
    assert!(wall.cells.iter().all(|c| near.contains(c)));
    let far = level.cells_near(Vec2::new(1000.0, floor_top + 50_000.0), 1);
    assert!(!wall.cells.iter().any(|c| far.contains(c)));
}

#[test]
fn level_objects_draw_seven_per_simple_placement() {
    // One wall prefab with one sprite and no clustering: per iteration the
    // prefab pick, the position pick, rotation, position along the edge,
    // depth, scale and the sprite index (`level-objects.md` §4.10); the
    // cave loop draws nothing (no cave override, commonness 0).
    let doc = Document::parse(
        r#"<levelobjects><rock identifier="rock" spawnpos="Wall" minsurfacewidth="10">
             <sprite texture="r.png" sourcerect="0,0,10,10"/></rock></levelobjects>"#,
    )
    .unwrap();
    let none = |_: &str| -> Option<std::path::PathBuf> { None };
    let reg = abyssal_content::level_objects::LevelObjectPrefabs::build(&[
        abyssal_content::level_objects::LevelObjectFile {
            root: &doc.root,
            priority: 0,
            resolve: &none,
        },
    ]);
    let c = content();
    let mut d = data(&c, "testseed", "smallbasic");
    let mut p = (*d.params).clone();
    p.level_object_amount = 10;
    d.params = Arc::new(p);
    let prefabs = abyssal_content::prefabs::MapPrefabs::default();
    let outposts = abyssal_content::outposts::OutpostContent::default();
    let rc = RoundContent {
        level: &c,
        prefabs: &prefabs,
        outposts: &outposts,
        unnamed_sub_name: "Unnamed",
        level_objects: Some(&reg),
    };
    let req = RoundRequest::new(&d);
    let mut s = streams();
    let built = build_level(&rc, &req, &mut abyssal_sim::World::new(), &mut s).unwrap();
    assert_eq!(built.level.objects.len(), 10);
    assert_eq!(
        built.level.checks.get(CheckStage::PlaceLevelObjects),
        check_after(string_to_int("testseed"), 70)
    );
    for o in &built.level.objects {
        assert_eq!(o.sprite_index, 0);
        assert!(o.position[2] >= 0.0 && o.position[2] <= 1.0);
    }
}

/// `level-objects.md` §4.9: nest objects stand on the cave's walls near the
/// nest, only of the kind for nests, up to its maximum; the seed alone
/// decides them.
#[test]
fn nest_objects_grow_near_the_nest() {
    let doc = Document::parse(
        r#"<levelobjects>
             <egg identifier="egg" spawnpos="NestWall" commonness="1" maxcount="4" minsurfacewidth="10">
               <sprite texture="r.png" sourcerect="0,0,10,10"/><trigger position="0,5"/></egg>
             <rock identifier="rock" spawnpos="Wall" commonness="9">
               <sprite texture="r.png" sourcerect="0,0,10,10"/></rock></levelobjects>"#,
    )
    .unwrap();
    let none = |_: &str| -> Option<std::path::PathBuf> { None };
    let reg = abyssal_content::level_objects::LevelObjectPrefabs::build(&[
        abyssal_content::level_objects::LevelObjectFile {
            root: &doc.root,
            priority: 0,
            resolve: &none,
        },
    ]);
    let (level, _) = build("testseed", |_| {});
    let cave = (0..level.caves.len())
        .find(|&c| !level.caves[c].tunnels.is_empty())
        .expect("a cave");
    let tunnel = &level.tunnels[level.caves[cave].tunnels[0]];
    let middle = &level.geometry.cells[tunnel.cells[tunnel.cells.len() / 2]];
    let centre = level.geometry.edges[middle.edges[0]].p1.trunc();
    let nest = |radius: f32, amount: i32| {
        let mut s = streams();
        let mut rng = LevelRng::new(&mut s, "testseed", false);
        level
            .nest_objects(&reg, cave, centre, radius, amount, &mut rng)
            .unwrap()
    };
    let eggs = nest(6000.0, 3);
    assert_eq!(eggs.len(), 3);
    for e in &eggs {
        assert_eq!(reg.prefabs[e.prefab].identifier, "egg");
        assert_eq!((e.parent_cave, e.triggers.len()), (None, 1));
        let p = Vec2::new(e.position[0], e.position[1]);
        // On an edge that comes within the radius (edges are short).
        assert!(p.distance(centre.to_vec2()) < 6000.0 + 3000.0, "{p:?}");
    }
    assert_eq!(nest(6000.0, 3), eggs);
    assert_eq!(nest(6000.0, 20).len(), 4, "the maximum count");
    assert!(nest(0.0, 5).is_empty(), "no wall that near");
}

/// `sonar-level-content.md` §4.2–§4.3 on a fixture level: from a main
/// path waypoint, the walls around it give near-face lines with line step
/// 350 and z step 3…6; every line's outward normal faces the source; the
/// top line appears only within range of the top.
#[test]
fn sonar_lines_draw_the_near_faces_of_level_walls() {
    let (level, _) = build("testseed", |_| {});
    let main = level.main_path();
    let wp = main.waypoints[main.waypoints.len() / 2];
    let q = level.waypoints[wp].position();
    let lines = sonar::sonar_lines(&level, q, 10_000.0, &|_| None);
    let walls: Vec<_> = lines.iter().filter(|l| l.line_step == 350.0).collect();
    assert!(!walls.is_empty(), "walls around the main path");
    for l in &walls {
        assert!((3.0..=6.0).contains(&l.z_step), "{l:?}");
        let (a, b) = (Vec2::new(l.a[0], l.a[1]), Vec2::new(l.b[0], l.b[1]));
        assert!(a.distance(b) > 0.0);
    }
    let h = level.height as f32;
    let top = lines.iter().any(|l| l.line_step == 250.0 && l.a[1] == h);
    assert_eq!(top, h - q.y < 10_000.0);
    // A source far above the level sees only the top line.
    let above = Vec2::new(q.x, h + 5000.0);
    let lines = sonar::sonar_lines(&level, above, 6000.0, &|_| None);
    assert!(lines.iter().any(|l| l.a[1] == h));
    // Destroyed live walls drop out (none are destructible here, so the
    // override only moves translations: same count).
    let moved = sonar::sonar_lines(&level, q, 10_000.0, &|_| Some((Vec2::ZERO, false)));
    assert!(!moved.is_empty());
}

/// `level-generation.md` §26: a submarine generation loads records the
/// number of level bodies created before it; a fixture level without
/// ruin or outpost content records none.
#[test]
fn generated_submarines_record_their_body_slot() {
    let (level, _) = build("testseed", |_| {});
    for &(_, slot) in &level.submarine_body_slots {
        assert!(slot <= level.bodies.len());
    }
    let order =
        abyssal_sim::level_bodies::body_order(1, level.bodies.len(), &level.submarine_body_slots);
    assert_eq!(order[0], abyssal_sim::level_bodies::BodyStep::Submarine(0));
    assert_eq!(order.len(), level.bodies.len() + 1);
}
