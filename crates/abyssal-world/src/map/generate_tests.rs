// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Graph clean-up and type assignment on hand-built graphs, bypassing the
//! Voronoi step (campaign-map.md §15.1: §4.4, §4.7–§4.18).

use abyssal_xml::Document;

use super::*;
use abyssal_core::collections::HashSet;

use crate::map::content::{MapContentFiles, MapGenerationParams};
use crate::map::fixtures;
use crate::map::fixtures::advanced_by;
use crate::map::names::SimpleTexts;

fn opts() -> GenerationOptions {
    GenerationOptions::single_player("t")
}

fn new_gen<'a>(
    content: &'a MapContent,
    texts: &'a SimpleTexts,
    opts: &'a GenerationOptions,
    unsynced: &'a mut MtRandom,
) -> Gen<'a> {
    let p = &content.params;
    let gate_count = (0..=p.difficulty_zones)
        .map(|z| p.gate_count.get(z as usize).copied().unwrap_or(1))
        .collect();
    Gen {
        content,
        texts,
        opts,
        synced: MtRandom::from_u32(5),
        unsynced,
        locs: Vec::new(),
        list: Vec::new(),
        conns: Vec::new(),
        clist: Vec::new(),
        counts: Vec::new(),
        filled: Vec::new(),
        retype: Vec::new(),
        gate_count,
    }
}

fn loc(g: &mut Gen<'_>, x: f32, y: f32, ty: &str) -> usize {
    let mut l = Location::new(ty, [x, y]);
    l.name_identifier = format!("n{}", g.locs.len());
    g.locs.push(l);
    g.filled.push(false);
    g.list.push(g.locs.len() - 1);
    g.locs.len() - 1
}

fn conn(g: &mut Gen<'_>, a: usize, b: usize) -> usize {
    let c = g.new_conn(a, b);
    g.clist.push(c);
    c
}

fn ends(g: &Gen<'_>) -> Vec<[usize; 2]> {
    g.clist.iter().map(|c| g.conns[*c].ends).collect()
}

#[test]
fn short_connections_redirect_their_first_location() {
    let c = fixtures::content();
    let t = fixtures::texts();
    let o = opts();
    let mut u = MtRandom::from_u32(1);
    let mut g = new_gen(&c, &t, &o, &mut u);
    let a = loc(&mut g, 0.0, 0.0, "None");
    let b = loc(&mut g, 5.0, 0.0, "None");
    let d = loc(&mut g, 100.0, 0.0, "None");
    conn(&mut g, a, d);
    conn(&mut g, a, b);
    g.remove_short_connections();
    assert_eq!(ends(&g), vec![[b, d]]);
    // Exactly the minimum distance is removed too (kept only if greater).
    let mut u = MtRandom::from_u32(1);
    let mut g = new_gen(&c, &t, &o, &mut u);
    let a = loc(&mut g, 0.0, 0.0, "None");
    let b = loc(&mut g, 10.0, 0.0, "None");
    conn(&mut g, a, b);
    g.remove_short_connections();
    assert!(g.clist.is_empty());
}

#[test]
fn close_locations_merge_into_the_lower_index() {
    let c = fixtures::content();
    let t = fixtures::texts();
    let o = opts();
    let mut u = MtRandom::from_u32(1);
    let mut g = new_gen(&c, &t, &o, &mut u);
    let i = loc(&mut g, 0.0, 0.0, "None");
    let j = loc(&mut g, 20.0, 0.0, "None"); // distance² 400 = MinLocationDistance²
    let k = loc(&mut g, 200.0, 0.0, "None");
    let c0 = conn(&mut g, j, k);
    let c1 = conn(&mut g, i, j);
    g.register();
    g.merge_close_locations();
    assert_eq!(g.list, vec![i, k]);
    assert_eq!(ends(&g), vec![[i, k]]);
    assert_eq!(g.conns[c1].ends, [i, i], "collapsed, out of the list");
    assert_eq!(g.locs[i].connections, vec![c1, c0]);
    g.sort_connection_lists();
    assert_eq!(
        g.locs[i].connections,
        vec![c1, c0],
        "removed ones sort first"
    );
}

#[test]
fn duplicates_keep_the_later_connection() {
    let c = fixtures::content();
    let t = fixtures::texts();
    let o = opts();
    let mut u = MtRandom::from_u32(1);
    let mut g = new_gen(&c, &t, &o, &mut u);
    let a = loc(&mut g, 0.0, 0.0, "None");
    let b = loc(&mut g, 100.0, 0.0, "None");
    let d = loc(&mut g, 200.0, 0.0, "None");
    conn(&mut g, a, b);
    conn(&mut g, b, a);
    conn(&mut g, a, a);
    conn(&mut g, a, d);
    g.remove_duplicates();
    assert_eq!(ends(&g), vec![[b, a], [a, d]]);
}

/// Two zone-1 locations left of a border at x = 400 and three zone-2
/// locations right of it.
fn border_graph(g: &mut Gen<'_>, second_left: bool) -> (usize, usize, usize) {
    let l1 = loc(g, 100.0, 150.0, "None");
    let l2 = loc(g, 300.0, 100.0, "None");
    let l3 = loc(g, 300.0, 250.0, "Outpost");
    let r1 = loc(g, 500.0, 100.0, "None");
    let r2 = loc(g, 500.0, 160.0, "None");
    let r3 = loc(g, 700.0, 150.0, "None");
    conn(g, l1, l2);
    conn(g, l1, l3);
    let a = conn(g, l2, r1);
    let b = conn(g, if second_left { l3 } else { l2 }, r2);
    conn(g, r1, r3);
    conn(g, r2, r3);
    let far = loc(g, 900.0, 150.0, "None");
    let last = conn(g, r3, far);
    g.register();
    (a, b, last)
}

#[test]
fn one_gate_per_border_prefers_the_middle() {
    let c = fixtures::content();
    let t = fixtures::texts();
    let o = opts();
    let mut u = MtRandom::from_u32(1);
    let mut g = new_gen(&c, &t, &o, &mut u);
    let (_, b, last) = border_graph(&mut g, false);
    let gates = g.choose_gates();
    // Centre y 130 vs 125... the second gate's centre (300+500)/2, (100+160)/2 = 130
    // is closer to 150 than the first one's 100.
    assert_eq!(gates[1], vec![b]);
    // The crossing into the last zone (x ≥ 800) may be chosen but is never
    // removed, locked or a gate.
    g.remove_crossings(&gates);
    assert!(g.clist.contains(&last));
    assert!(!g.conns[last].locked);
    assert!(g.conns[b].locked);
    assert_eq!(g.clist.len(), 6, "the other crossing is removed");
    let l2 = g.conns[b].ends[0];
    assert!(g.locs[l2].is_gate_between_biomes);
    // Gate factions: primary factions in identifier order, by gate index.
    assert_eq!(g.locs[l2].faction.as_deref(), Some("alpha"));
    // `None` is not gate-capable: remembered for retyping.
    assert_eq!(g.retype, vec![l2]);
}

#[test]
fn two_gates_per_border_need_distinct_ends() {
    let docs =
        Document::parse(&fixtures::PARAMS.replace(r#"GateCount="1,1,1""#, r#"GateCount="1,2,1""#))
            .unwrap();
    let mut c = fixtures::content();
    c.params = MapGenerationParams::parse(&docs.root, &mut Vec::new());
    let t = fixtures::texts();
    let o = opts();
    let mut u = MtRandom::from_u32(1);
    let mut g = new_gen(&c, &t, &o, &mut u);
    let (a, b, _) = border_graph(&mut g, true);
    let mut gates = g.choose_gates();
    gates[1].sort_unstable();
    assert_eq!(gates[1], vec![a, b]);
    // Sharing an end: only one.
    let mut u = MtRandom::from_u32(1);
    let mut g = new_gen(&c, &t, &o, &mut u);
    border_graph(&mut g, false);
    let gates = g.choose_gates();
    assert_eq!(gates[1].len(), 1);
}

#[test]
fn dead_end_behind_a_gate_gets_a_connection() {
    let c = fixtures::content();
    let t = fixtures::texts();
    let o = opts();
    let mut u = MtRandom::from_u32(1);
    let mut g = new_gen(&c, &t, &o, &mut u);
    let l1 = loc(&mut g, 100.0, 150.0, "Outpost");
    let l2 = loc(&mut g, 300.0, 150.0, "Outpost");
    let r = loc(&mut g, 500.0, 150.0, "None");
    let near = loc(&mut g, 520.0, 150.0, "None");
    let far = loc(&mut g, 700.0, 150.0, "None");
    conn(&mut g, l1, l2);
    let gate = conn(&mut g, l2, r);
    conn(&mut g, near, far);
    g.register();
    g.conns[gate].locked = true;
    let before = g.synced.clone();
    g.fix_dead_ends().unwrap();
    assert_eq!(*ends(&g).last().unwrap(), [r, near]);
    // Client mode: crack-line draws for the new connection
    // (length 20 → iterations trunc(sqrt(2)) = 1 → one draw).
    assert!(advanced_by(&g.synced, &before, 1));
    // Orphans are removed afterwards.
    let orphan = loc(&mut g, 50.0, 50.0, "None");
    g.remove_orphans_and_assign_biomes().unwrap();
    assert!(!g.list.contains(&orphan));
    assert!(g.list.iter().all(|l| g.locs[*l].biome.is_some()));
    // Connections take the biome of their right end.
    let last = *g.clist.last().unwrap();
    assert_eq!(g.conns[last].biome.as_deref(), Some("deeps"));
}

fn tier_content() -> MapContent {
    let types = Document::parse(
        r#"<locationtypes>
  <A BiomeGate="Allow"><AreaSettings zone="1" count="1"/></A>
  <B BiomeGate="Allow"/>
  <C BiomeGate="Allow"><AreaSettings zone="2" commonness="1"/></C>
  <D BiomeGate="Deny"><AreaSettings zone="1" commonness="5"/></D>
  <F BiomeGate="Force" faction="beta"><AreaSettings zone="2" commonness="1"/></F>
</locationtypes>"#,
    )
    .unwrap();
    let docs = [
        Document::parse(fixtures::PARAMS).unwrap(),
        Document::parse(fixtures::LEVELS).unwrap(),
        Document::parse(fixtures::FACTIONS).unwrap(),
    ];
    MapContent::build(&MapContentFiles {
        map_params: vec![&docs[0].root],
        location_types: vec![&types.root],
        level_params: vec![&docs[1].root],
        cave_params: Vec::new(),
        factions: vec![&docs[2].root],
        outpost_configs: Vec::new(),
    })
}

#[test]
fn gate_retyping_tiers() {
    let c = tier_content();
    let t = SimpleTexts::default();
    let o = opts();
    let mut u = MtRandom::from_u32(1);
    let mut g = new_gen(&c, &t, &o, &mut u);
    let z2 = loc(&mut g, 500.0, 100.0, "D");
    let z1 = loc(&mut g, 100.0, 100.0, "D");
    let z3 = loc(&mut g, 1000.0, 100.0, "D");
    g.retype = vec![z2, z1, z3];
    g.retype_gates();
    // Zone 2: commonness > 0 → C or F (F is gate-capable: Force).
    assert!(["C", "F"].contains(&g.locs[z2].location_type.as_str()));
    // Zone 1: D has commonness but is Deny; A has a min count.
    assert_eq!(g.locs[z1].location_type, "A");
    // Zone 3: only B has neither commonness nor counts.
    assert_eq!(g.locs[z3].location_type, "B");
    // Names are not re-rolled.
    assert_eq!(g.locs[z1].name_identifier, "n1");
}

#[test]
fn forced_gate_types_need_a_matching_faction() {
    let c = tier_content();
    let t = SimpleTexts::default();
    let o = opts();
    let mut u = MtRandom::from_u32(1);
    let mut g = new_gen(&c, &t, &o, &mut u);
    let a = loc(&mut g, 500.0, 100.0, "C");
    let b = loc(&mut g, 600.0, 100.0, "C");
    g.locs[a].is_gate_between_biomes = true;
    g.locs[a].faction = Some("alpha".to_owned());
    g.locs[b].is_gate_between_biomes = true;
    g.locs[b].faction = Some("beta".to_owned());
    g.force_gate_types();
    assert_eq!(g.locs[a].location_type, "C");
    assert_eq!(g.locs[b].location_type, "F");
    assert!(g.filled[b] && !g.filled[a]);
}

#[test]
fn counted_types_have_an_exclusive_maximum() {
    let types = Document::parse(
        r#"<locationtypes>
  <A><AreaSettings zone="1" mincount="1" maxcount="3"/></A>
  <B><AreaSettings zone="2" count="2"/><AreaSettings biome="deeps" count="1"/><AreaSettings biome="nowhere" count="1"/></B>
</locationtypes>"#,
    )
    .unwrap();
    let docs = [
        Document::parse(fixtures::PARAMS).unwrap(),
        Document::parse(fixtures::LEVELS).unwrap(),
    ];
    let c = MapContent::build(&MapContentFiles {
        map_params: vec![&docs[0].root],
        location_types: vec![&types.root],
        level_params: vec![&docs[1].root],
        cave_params: Vec::new(),
        factions: Vec::new(),
        outpost_configs: Vec::new(),
    });
    let t = SimpleTexts::default();
    let o = opts();
    let mut seen = HashSet::default();
    for seed in 0..40 {
        let mut u = MtRandom::from_u32(1);
        let mut g = new_gen(&c, &t, &o, &mut u);
        g.synced = MtRandom::from_u32(seed);
        let start = g.synced.clone();
        g.count_types();
        // Three draws: A zone 1, B zone 2, B deeps (the missing biome is skipped).
        assert!(advanced_by(&g.synced, &start, 3));
        let a = &g
            .counts
            .iter()
            .find(|(t, _)| c.location_types[*t].identifier == "A")
            .unwrap()
            .1;
        seen.insert(a[0].amount);
        let b = &g
            .counts
            .iter()
            .find(|(t, _)| c.location_types[*t].identifier == "B")
            .unwrap()
            .1;
        assert_eq!(b.len(), 2);
        assert_eq!((b[0].zone, b[0].amount), (Some(2), 2));
        assert_eq!((b[1].biome.as_deref(), b[1].amount), (Some("deeps"), 1));
    }
    assert_eq!(seen, [1, 2].into_iter().collect());
}
