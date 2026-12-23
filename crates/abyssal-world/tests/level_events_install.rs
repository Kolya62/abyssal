// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The event manager in the levels between two locations: which monsters
//! the vanilla event sets choose, when and where they come in
//! (`docs/specs/events.md` §4, §5, §10; `docs/specs/level-creatures.md`).
//! Run with `ABYSSAL_GAME_DIR=<install> cargo test --release -p
//! abyssal-world --test level_events_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr, clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::time::Instant;

use abyssal_content::events::EventKind;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::EntityId;
use abyssal_sim::sim::events::round_start::PlannedEvent;
use abyssal_world::campaign::round_state::update;
use abyssal_world::flow::JobContext;
use abyssal_world::round::{BuiltRound, RoundContent, start_campaign_round};
use abyssal_world::session::{GameSession, NewCampaignSetup};

mod install;
use install::{Scratch, content};

fn session(content: &RoundContent, scratch: &Scratch, seed: &str) -> GameSession {
    let root = GameInstall::discover(None)
        .expect("set ABYSSAL_GAME_DIR")
        .root;
    let sub = CaseInsensitiveResolver::new()
        .resolve(&root.join("Content/Submarines/Humpback.sub"))
        .expect("Humpback")
        .path;
    let setup = NewCampaignSetup {
        sub,
        save_path: scratch.0.join("New campaign.save"),
        seed: seed.to_owned(),
        settings: abyssal_config::CampaignSettings::default(),
        appearance: Vec::new(),
        crew: vec![("captain".to_owned(), "Ann".to_owned())],
    };
    GameSession::new_campaign(setup, content, 1).expect("session")
}

/// A round on a connection of the map.
fn travel(content: &RoundContent, scratch: &Scratch, seed: &str, connection: usize) -> BuiltRound {
    let mut s = session(content, scratch, seed);
    let map = &mut s.map;
    let [a, b] = map.connections[connection].locations;
    let (from, to) = if map.locations[a].position[0] <= map.locations[b].position[0] {
        (a, b)
    } else {
        (b, a)
    };
    map.current_location = Some(from);
    map.selected_connection = Some(connection);
    map.selected_location = Some(to);
    for l in [from, to] {
        map.locations[l].missions.clear();
    }
    start_campaign_round(content, s, &JobContext::detached()).expect("round")
}

/// The connections with the lowest and highest difficulty of every biome.
fn samples(content: &RoundContent, scratch: &Scratch, seed: &str) -> Vec<(usize, String, f32)> {
    let s = session(content, scratch, seed);
    let mut by_biome: BTreeMap<String, Vec<(usize, f32)>> = BTreeMap::new();
    for (i, c) in s.map.connections.iter().enumerate() {
        if let Some(l) = &c.level {
            by_biome
                .entry(l.biome.clone())
                .or_default()
                .push((i, l.difficulty));
        }
    }
    let mut out = Vec::new();
    for (biome, mut list) in by_biome {
        list.sort_by(|a, b| a.1.total_cmp(&b.1));
        for (i, d) in [list[0], list[list.len() - 1]] {
            out.push((i, biome.clone(), d));
        }
    }
    out.sort_by(|a, b| a.2.total_cmp(&b.2));
    out
}

fn tick(round: &mut BuiltRound, content: &RoundContent) {
    round.sim.tick();
    update(&mut round.view(), content, 1.0 / 60.0);
}

fn position(round: &BuiltRound) -> [f32; 2] {
    round
        .sim
        .physics()
        .submarine_world_position(round.info.main_sub)
        .unwrap()
}

/// What the sets choose in every biome: the creatures exist from the first
/// tick on, in the plan's order, as many as the events say.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn every_biome_chooses_its_monsters() {
    let content = content();
    let scratch = Scratch::new("level-events");
    let mut total = 0;
    for (connection, biome, difficulty) in samples(&content, &scratch, "abyssal") {
        let mut round = travel(&content, &scratch, "abyssal", connection);
        let t = Instant::now();
        tick(&mut round, &content);
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        let (sets, _) = round.sim.event_round_debug();
        let plan = round.sim.event_plan();
        let level = round.level.level.clone().unwrap();
        eprintln!(
            "== {biome} {difficulty:.0}: {} ruins, {} caves, {} wrecks, hunting grounds {}; \
             {} sets pending, first tick {ms:.0} ms",
            level.ruins.len(),
            level.caves.len(),
            level.contents.wrecks.len(),
            round
                .campaign
                .level
                .data
                .as_ref()
                .unwrap()
                .has_hunting_grounds,
            sets.len(),
        );
        eprintln!("   pending {sets:?}");
        for l in round.sim.event_debug() {
            eprintln!("   active {l}");
        }
        let mut last = EntityId(0);
        let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
        for (set, prefab, monsters) in &plan {
            let event = &prefab.identifier;
            let EventKind::Monster(def) = &prefab.kind else {
                continue;
            };
            let n = monsters.len() as i32;
            assert!(
                (def.min_amount..=def.max_amount).contains(&n),
                "{event}: {n}"
            );
            assert!(
                prefab.biome.is_empty() || prefab.biome.eq_ignore_ascii_case(&biome),
                "{event} in {biome}"
            );
            for m in monsters {
                assert!(round.sim.is_held(*m), "nobody is there yet");
                assert!(last < *m, "ids follow the plan");
                last = *m;
            }
            *kinds.entry(def.species.to_lowercase()).or_default() += monsters.len();
            eprintln!(
                "   {set:<28} {event:<34} {n} × {} ({})",
                def.species, def.spawn_type
            );
        }
        eprintln!("   {kinds:?}");
        total += kinds.values().sum::<usize>();
        // The same level chooses the same events again.
        let mut again = travel(&content, &scratch, "abyssal", connection);
        tick(&mut again, &content);
        let names = |p: &[PlannedEvent]| -> Vec<String> {
            p.iter()
                .map(|(s, e, _)| format!("{s}/{}", e.identifier))
                .collect()
        };
        assert_eq!(names(&plan), names(&again.sim.event_plan()));
        assert!(!plan.is_empty(), "every level has something in it");
    }
    assert!(total > 50, "{total} creatures");
}

/// The main path of the level from the submarine's end on.
fn way(round: &BuiltRound) -> Vec<[f32; 2]> {
    let level = round.level.level.clone().unwrap();
    let mut path: Vec<[f32; 2]> = level
        .main_path()
        .nodes
        .iter()
        .map(|n| [n.x as f32, n.y as f32])
        .collect();
    let at = position(round);
    let d = |p: [f32; 2]| (p[0] - at[0]).hypot(p[1] - at[1]);
    if d(path[0]) > d(path[path.len() - 1]) {
        path.reverse();
    }
    path
}

/// Takes the submarine to a point of the way (0…1).
fn go(round: &mut BuiltRound, path: &[[f32; 2]], share: f32) {
    let k = share.min(0.999) * (path.len() - 1) as f32;
    let (i, f) = (k as usize, k.fract());
    let to: Vec<f32> = (0..2)
        .map(|c| path[i][c] + (path[i + 1][c] - path[i][c]) * f)
        .collect();
    let p = position(round);
    let main = round.info.main_sub;
    round.sim.move_submarine(main, [to[0] - p[0], to[1] - p[1]]);
}

/// Time this thread has worked and has waited for a processor so far (ms);
/// zeros where the system does not tell. A tick that only waited was held
/// up by other programs.
fn worked_and_waited() -> [f64; 2] {
    let text = std::fs::read_to_string("/proc/thread-self/schedstat").unwrap_or_default();
    let mut n = text
        .split_whitespace()
        .map(|v| v.parse::<f64>().unwrap_or(0.0) / 1e6);
    [n.next().unwrap_or(0.0), n.next().unwrap_or(0.0)]
}

/// A tick stays inside its 16.7 ms with a level full of creatures.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_full_level_stays_inside_the_budget() {
    let content = content();
    let scratch = Scratch::new("level-budget");
    let picks = samples(&content, &scratch, "abyssal");
    let mut round = travel(&content, &scratch, "abyssal", picks[4].0);
    let path = way(&round);
    let me = round.info.controlled.unwrap();
    let report = |round: &mut BuiltRound, what: &str, ticks: usize| {
        let mut all: Vec<f64> = Vec::new();
        for t in 0..ticks {
            if t % 60 == 0 {
                round.sim.revive_character(me, true);
            }
            let start = Instant::now();
            tick(round, &content);
            all.push(start.elapsed().as_secs_f64() * 1000.0);
        }
        let briefs = round.sim.character_briefs();
        let awake = briefs
            .iter()
            .filter(|b| round.sim.character(b.id).is_some_and(|c| c.0.enabled))
            .count();
        let mean = all.iter().sum::<f64>() / all.len() as f64;
        all.sort_by(f64::total_cmp);
        eprintln!(
            "{what:<24} {awake:>3} of {:>3} characters awake: mean {mean:.2} ms, 99 % {:.2} ms, most {:.2} ms",
            briefs.len(),
            all[all.len() * 99 / 100],
            all[all.len() - 1]
        );
        mean
    };
    report(&mut round, "start", 600);
    go(&mut round, &path, 0.18);
    report(&mut round, "first wave", 2400);
    go(&mut round, &path, 0.44);
    let mean = report(&mut round, "second wave", 3600);
    assert!(mean < 16.7, "{mean} ms");
}

/// A journey through levels of several difficulties: the submarine is taken
/// along the main path in seven minutes. Creatures of the open water come in
/// outside the sonar, waves wait for the way travelled, and the crew meets
/// some of them.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn monsters_come_on_the_way() {
    let content = content();
    let scratch = Scratch::new("level-journey");
    let picks = samples(&content, &scratch, "abyssal");
    let mut met = 0;
    // `ABYSSAL_JOURNEY` (0 to 2) takes one of them, to run them side by side.
    let only: Option<usize> = std::env::var("ABYSSAL_JOURNEY")
        .ok()
        .and_then(|v| v.parse().ok());
    let journeys = [&picks[1], &picks[4], &picks[picks.len() - 3]];
    let wanted = |i: &usize| only.is_none_or(|k| k == *i);
    let journeys = (0..journeys.len()).filter(wanted).map(|i| journeys[i]);
    for (connection, biome, difficulty) in journeys {
        let mut round = travel(&content, &scratch, "abyssal", *connection);
        let path = way(&round);
        eprintln!("== {biome} {difficulty:.0}");
        let me = round.info.controlled.unwrap();
        let mut here: BTreeMap<EntityId, String> = BTreeMap::new();
        let (mut slowest, mut spent) = (0.0f64, 0.0);
        const TICKS: usize = 24_000;
        // Ticks longer than a frame.
        const LONG: f64 = 16.7;
        let mut seen_travel = 0.0f32;
        for t in 0..TICKS {
            if t % 30 == 0 {
                go(&mut round, &path, t as f32 / TICKS as f32);
                // Washed out through a breach: the way is measured from the
                // player's character, so it goes on with the submarine.
                let main = round.info.main_sub;
                if round
                    .sim
                    .character_brief(me)
                    .is_some_and(|b| b.sub != Some(main))
                {
                    let at = position(&round);
                    round.sim.teleport_character(me, at);
                }
            }
            let (before, known) = (worked_and_waited(), round.sim.character_briefs().len());
            let start = Instant::now();
            tick(&mut round, &content);
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            if t > 10 {
                slowest = slowest.max(ms);
            }
            if ms > LONG {
                let after = worked_and_waited();
                let new = round.sim.character_briefs().len().saturating_sub(known);
                eprintln!(
                    "   tick {t}: {ms:.1} ms, worked {:.1}, waited {:.1}, {new} new characters",
                    after[0] - before[0],
                    after[1] - before[1]
                );
            }
            spent += ms;
            // The crew lives on: this is about who comes, not who wins.
            if t % 60 == 0 {
                round.sim.revive_character(me, true);
                let sub = position(&round);
                for b in round.sim.character_briefs() {
                    if b.species.eq_ignore_ascii_case("human") || here.contains_key(&b.id) {
                        continue;
                    }
                    let away = (b.position[0] - sub[0]).hypot(b.position[1] - sub[1]);
                    let [threshold, cooldown, travelled, age] = round.sim.event_pacing();
                    eprintln!(
                        "   {age:>4.0} s: {} at {away:.0} px (travelled {travelled:.2}, \
                         threshold {threshold:.2}, cooldown {cooldown:.0}, intensity {:.2})",
                        b.species,
                        round.sim.intensity().current
                    );
                    here.insert(b.id, b.species);
                }
            }
            seen_travel = seen_travel.max(round.sim.event_pacing()[2]);
        }
        eprintln!(
            "   {} creatures, tick {:.2} ms on average, {slowest:.1} ms at most",
            here.len(),
            spent / TICKS as f64
        );
        for line in round.sim.event_debug() {
            eprintln!("   {line}");
        }
        assert!(seen_travel > 0.8, "travelled {seen_travel}");
        met += here.len();
    }
    if only.is_none() {
        assert!(met > 5, "{met} creatures on three journeys");
    }
}

/// A number for the whole state: characters, item conditions, water and air
/// to the last bit. Two builds that differ only in speed print the same one.
fn state_digest(sim: &abyssal_sim::Simulation) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    let mut put = |v: f32| v.to_bits().hash(&mut h);
    for c in sim.drawn_characters() {
        for b in std::iter::once(&c.collider).chain(c.limbs.iter().map(|l| &l.body)) {
            for v in [b.position[0], b.position[1], b.rotation] {
                put(v);
            }
        }
    }
    for hull in sim.hull_snapshots() {
        for v in [hull.water, hull.oxygen] {
            put(v);
        }
    }
    let world = sim.world();
    for &e in &world.resource::<abyssal_sim::sim::EntityOrder>().items {
        if let Some(c) = world.get::<abyssal_sim::sim::ItemCondition>(e) {
            put(c.value);
        }
    }
    h.finish()
}

/// The first half of a journey with monsters, hurried: the time of a tick,
/// the longest ones, and the state after it (for changes that must only make
/// it faster).
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR; run with --release"]
fn a_hurried_journey_keeps_the_pace() {
    const TICKS: usize = 5000;
    let content = content();
    let scratch = Scratch::new("level-hurry");
    let picks = samples(&content, &scratch, "abyssal");
    let mut round = travel(&content, &scratch, "abyssal", picks[4].0);
    let path = way(&round);
    let me = round.info.controlled.unwrap();
    {
        use abyssal_sim::sim::items::ItemParts;
        let world = round.sim.world();
        let items = &world.resource::<abyssal_sim::sim::EntityOrder>().items;
        let mut parts: BTreeMap<String, usize> = BTreeMap::new();
        for p in items.iter().filter_map(|&e| world.get::<ItemParts>(e)) {
            for s in &p.slots {
                let name = format!("{:?}", s.part);
                *parts
                    .entry(name.split('(').next().unwrap_or("").to_owned())
                    .or_default() += 1;
            }
        }
        eprintln!("{} items, parts {parts:?}", items.len());
    }
    let mut times: Vec<(f64, usize)> = Vec::with_capacity(TICKS);
    for t in 0..TICKS {
        if t % 30 == 0 {
            go(&mut round, &path, t as f32 / (2 * TICKS) as f32);
        }
        if t % 60 == 0 {
            round.sim.revive_character(me, true);
        }
        let start = Instant::now();
        tick(&mut round, &content);
        times.push((start.elapsed().as_secs_f64() * 1000.0, t));
    }
    times.remove(0);
    let mean = times.iter().map(|t| t.0).sum::<f64>() / times.len() as f64;
    times.sort_by(|a, b| b.0.total_cmp(&a.0));
    let at = |q: f64| times[(times.len() as f64 * (1.0 - q)) as usize].0;
    eprintln!(
        "tick: mean {mean:.2} ms, median {:.2}, 99 % {:.2}, longest {:.1?}",
        at(0.5),
        at(0.99),
        &times[..8]
    );
    eprintln!("state after it: {:016x}", state_digest(&round.sim));
    assert!(
        cfg!(debug_assertions) || mean < 16.7,
        "{mean:.2} ms per tick"
    );
}
