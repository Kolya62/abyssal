// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Population, spawn point search and NPC info determinism
//! (`outpost-generation.md` §18.2–§18.3, §18.7, §22).

use abyssal_content::jobs::JobsFile;
use abyssal_xml::Document;

use super::*;

fn point(id: u16, x: f32, spawn: &str, tags: &[&str]) -> EventWayPoint {
    EventWayPoint {
        id: EntityId(id),
        sub: Some(1),
        local: [x, -100.0],
        spawn: spawn_flags(spawn),
        tags: tags.iter().map(|t| (*t).to_owned()).collect(),
        disabled: false,
        door_or_ladder: false,
    }
}

/// Two hulls side by side: 10 (shop module) and 11 (airlock).
fn hulls() -> Vec<(EntityId, [f32; 4])> {
    vec![
        (EntityId(10), [0.0, 0.0, 1000.0, 300.0]),
        (EntityId(11), [1000.0, 0.0, 1000.0, 300.0]),
    ]
}

fn module_tags() -> Vec<(EntityId, Vec<String>)> {
    vec![
        (EntityId(10), vec!["shopmodule".to_owned()]),
        (EntityId(11), vec!["airlock".to_owned()]),
    ]
}

fn search(points: &[EventWayPoint], flags: &[&str], tags: &[&str], required: bool) -> Option<u16> {
    let flags: Vec<String> = flags.iter().map(|s| (*s).to_owned()).collect();
    let tags: Vec<String> = tags.iter().map(|s| (*s).to_owned()).collect();
    let mut rng = MtRandom::from_u32(7);
    find_spawn_point(
        points,
        &|p: &EventWayPoint| p.local,
        &hulls(),
        &module_tags(),
        &[1],
        &flags,
        &tags,
        required,
        &mut rng,
    )
    .map(|id| id.0)
}

#[test]
fn spawn_points_prefer_tags_humans_and_flagged_modules() {
    let points = vec![
        point(1, 100.0, "Path", &[]),
        point(2, 200.0, "Human", &["shop"]),
        point(3, 1500.0, "Human", &[]),
        point(4, 300.0, "Human", &[]),
    ];
    // The tag wins.
    assert_eq!(search(&points, &[], &["shop"], false), Some(2));
    // A missing optional tag: untagged points, airlock module avoided.
    assert_eq!(search(&points, &[], &["armory"], false), Some(4));
    // A missing required tag: nothing.
    assert_eq!(search(&points, &[], &["armory"], true), None);
    // Module flags keep the flagged module's points.
    assert_eq!(search(&points, &["airlock"], &[], false), Some(3));
    // Points of other subs are never used.
    let mut other = point(5, 100.0, "Human", &["shop"]);
    other.sub = Some(0);
    assert_eq!(search(&[other], &[], &["shop"], false), None);
}

#[test]
fn population_counts_recent_deaths_only() {
    let mut loc = Location::new("outpost", [0.0; 2]);
    let p = Population {
        replace_after: 5,
        threshold: 0.25,
    };
    assert_eq!(p.population(&loc), -1, "unknown passes through");
    assert!(!p.below_threshold(&loc));
    loc.initial_population = 8;
    loc.base_population = 8;
    for (i, steps) in [1, 2, 3, 4, 6, 7, 1].iter().enumerate() {
        loc.killed_characters.push(KilledCharacter {
            id: i.to_string(),
            world_steps_since_killed: *steps,
        });
    }
    assert_eq!(p.population(&loc), 3, "five of seven are recent");
    assert!(!p.below_threshold(&loc), "3 / 8 = 0.375");
    loc.killed_characters.push(KilledCharacter {
        id: "x".to_owned(),
        world_steps_since_killed: 0,
    });
    assert!(!p.below_threshold(&loc), "2 / 8 = 0.25 is not below 0.25");
    loc.killed_characters.push(KilledCharacter {
        id: "y".to_owned(),
        world_steps_since_killed: 0,
    });
    assert!(p.below_threshold(&loc), "1 / 8");
}

fn crew() -> CrewContent {
    let jobs = Document::parse(
        r#"<Jobs>
          <Job identifier="watchman"><Skills>
            <Skill identifier="weapons" level="20,60"/><Skill identifier="helm" level="10,30"/>
          </Skills></Job>
          <Job identifier="mechanic"><Skills>
            <Skill identifier="mechanical" level="40,70"/>
          </Skills></Job>
        </Jobs>"#,
    )
    .expect("jobs");
    CrewContent::build(
        &[JobsFile {
            root: &jobs.root,
            package: 0,
        }],
        &[],
        &[],
    )
}

fn prefab(xml: &str) -> HumanPrefab {
    HumanPrefab::parse(&Document::parse(xml).expect("npc").root, "s")
}

#[test]
fn npc_infos_are_deterministic_on_the_synced_stream() {
    // Without a human character prefab the info has no head and no job
    // (`character-info.md` §5); the draws (the job pick of `any`) still
    // happen on the given stream, and the same seed leaves the same state.
    let crew = crew();
    let chars = CharacterPrefabs::default();
    let any = prefab(r#"<npc identifier="commoner" job="any" basesalary="100"/>"#);
    let run = |seed: u32| {
        let mut rng = MtRandom::from_u32(seed);
        let mut ids = InfoIdCounter::default();
        let mut issues = Vec::new();
        for _ in 0..3 {
            let _ = create_npc_info(&any, &chars, &crew, &mut ids, &mut rng, &mut issues);
        }
        assert!(issues.is_empty(), "{issues:?}");
        rng.next_double()
    };
    assert_eq!(run(11).to_bits(), run(11).to_bits());
    // `any` draws (the job pick), a named job does not.
    let named = prefab(r#"<npc identifier="guard" job="watchman"/>"#);
    let mut a = MtRandom::from_u32(5);
    let mut b = MtRandom::from_u32(5);
    let _ = create_npc_info(
        &named,
        &chars,
        &crew,
        &mut InfoIdCounter::default(),
        &mut a,
        &mut Vec::new(),
    );
    let _ = create_npc_info(
        &any,
        &chars,
        &crew,
        &mut InfoIdCounter::default(),
        &mut b,
        &mut Vec::new(),
    );
    assert_ne!(a.next_double().to_bits(), b.next_double().to_bits());
    // An unknown job is reported.
    let bad = prefab(r#"<npc identifier="x" job="nosuchjob"/>"#);
    let mut issues = Vec::new();
    let _ = create_npc_info(
        &bad,
        &chars,
        &crew,
        &mut InfoIdCounter::default(),
        &mut a,
        &mut issues,
    );
    assert_eq!(issues.len(), 1);
}
