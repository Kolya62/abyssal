// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `cargo xtask net-round`: builds the round a captured `Startgame` describes and compares it with
//! what the server proved in `Startgamefinalize` (`docs/specs/net-round-start.md` §4.1), then says
//! what every entity id is. Needs `ABYSSAL_GAME_DIR`.
//!
//! The id table is what lets `net-decode` read the events of entities that were loaded with the
//! submarine or the level: the wire only carries their id.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;

use abyssal_net::bitstream::{BitReader, BitWriter};
use abyssal_net::bridge::missions::{class_of, limb_healths};
use abyssal_net::duel::LobbyRules;
use abyssal_net::finalize_tail::FinalizeTail;
use abyssal_net::item_events::ItemEvent;
use abyssal_net::mission_messages::MissionUpdate;
use abyssal_net::round_build::{Builder, build_round, read_tail};
use abyssal_net::server_settings::ServerSettings;
use abyssal_net::sub_list::SubList;
use abyssal_net::{
    EntityEvent, EntityEventBody, Layouts, RoundFinalize, RoundSource, SpawnerEvent, StartGame,
    level_checks_in_wire_order,
};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::EntityKind;
use abyssal_world::round::{MultiplayerRound, RoundContent, Side, load_round_content};
use anyhow::{Context, Result, anyhow, bail};

/// The names of the check values in wire order.
const STAGES: [&str; 19] = [
    "LevelGenParams",
    "Size",
    "GenStart",
    "TunnelGen1",
    "TunnelGen2",
    "AbyssGen",
    "CaveGen",
    "VoronoiGen",
    "VoronoiGen2",
    "VoronoiGen3",
    "Ruins",
    "Outposts",
    "FloatingIce",
    "LevelBodies",
    "IceSpires",
    "TopAndBottom",
    "PlaceLevelObjects",
    "GenerateItems",
    "Finish",
];

/// A rebuilt round with the content it was built from.
pub struct Rebuilt {
    /// The content.
    pub content: RoundContent,
    /// The round as a client builds it (no server spawns).
    pub round: MultiplayerRound,
}

/// Builds the round `start` describes as a client does; `finalize` tells what its missions brought.
pub fn rebuild(start: &StartGame, finalize: &RoundFinalize) -> Result<Rebuilt> {
    let RoundSource::Single(single) = &start.source else {
        bail!("only lobby rounds can be rebuilt from a capture (a campaign needs its save)");
    };
    let install = GameInstall::discover(None).context("set ABYSSAL_GAME_DIR")?;
    let content = load_round_content(&install).map_err(|e| anyhow!(e))?;
    let file = |name: &str| -> Result<PathBuf> {
        Ok(CaseInsensitiveResolver::new()
            .resolve(&install.root.join(format!("Content/Submarines/{name}.sub")))
            .with_context(|| format!("no submarine file for \"{name}\""))?
            .path)
    };
    let mut files = vec![file(&single.sub.name)?, file(&single.shuttle.name)?];
    if let Some(enemy) = &single.enemy_sub {
        files.push(file(&enemy.name)?);
    }
    let subs = SubList::read(&files);
    let mut start = StartGame {
        finalize: Some(finalize.clone()),
        ..start.clone()
    };
    if let RoundSource::Single(single) = &mut start.source {
        // Not in the capture's round start: the usual ones.
        single.rules = LobbyRules::of(&ServerSettings::default());
    }
    if let Some(problem) = tail_problem(&content, &start) {
        bail!("the end of the finalize message: {problem}");
    }
    let builder = Builder {
        side: Side::Client,
        players: 1,
        seed: 1,
    };
    let built = build_round(&content, &subs, &start, builder, None, &mut |_| {});
    Ok(Rebuilt {
        round: built.map_err(|e| anyhow!(e))?.round,
        content,
    })
}

/// What is wrong with how the end of the finalize message is read: it has to be read to its last
/// bits and give the same bytes when it is written again.
#[allow(clippy::print_stderr)] // xtask reports to the terminal.
fn tail_problem(content: &RoundContent, start: &StartGame) -> Option<String> {
    let bytes = &start.finalize.as_ref()?.tail;
    let (tail, shapes) = match read_tail(content, start) {
        Ok(read) => read,
        Err(why) => return Some(why),
    };
    for m in &tail.missions {
        let text = format!("{m:?}");
        let short: String = text.chars().take(300).collect();
        eprintln!(
            "mission data: {} items, {} characters: {short}",
            m.data.items().len(),
            m.data.characters().len()
        );
    }
    let limbs = limb_healths(content);
    let mut w = BitWriter::new();
    for (m, shape) in tail.missions.iter().zip(shapes) {
        if let Err(e) = m.write(shape, &limbs, &mut w) {
            return Some(e.to_string());
        }
    }
    FinalizeTail::write_end(
        tail.orders.as_deref().unwrap_or_default(),
        tail.apply_perks,
        &mut w,
    );
    let back = w.finish();
    let differing: u32 = std::iter::zip(&back, bytes)
        .map(|(a, b)| (a ^ b).count_ones())
        .sum();
    eprintln!(
        "finalize tail: {} bytes, {} written back, {differing} bits differ",
        bytes.len(),
        back.len()
    );
    (back.len() != bytes.len()).then(|| "it is written back with another length".to_owned())
}

impl Rebuilt {
    /// What every entity of the shared part of the round is.
    pub fn kinds(&self) -> BTreeMap<u16, String> {
        let mut out = BTreeMap::new();
        let round = &self.round.round;
        let prefabs = &self.content.prefabs;
        let item = |prefab: usize| format!("item:{}", prefabs.items[prefab].identifier);
        for sub in &round.records.submarines {
            out.insert(sub.id.0, format!("submarine:{}", sub.name));
            for e in &sub.entities {
                let kind = match &e.kind {
                    EntityKind::Structure(s) => {
                        format!("structure:{}", prefabs.structures[s.prefab].identifier)
                    }
                    EntityKind::Item(i) => item(i.prefab),
                    EntityKind::Hull(_) => "hull".to_owned(),
                    EntityKind::Gap(_) => "gap".to_owned(),
                    EntityKind::WayPoint(_) => "waypoint".to_owned(),
                    EntityKind::LinkedSub(_) => "linkedsub".to_owned(),
                };
                out.insert(e.id.0, kind);
            }
        }
        if let Some(level) = &round.level.level {
            if let Some(id) = level.entity_id {
                out.insert(id.0, "level".to_owned());
            }
            if let Some(id) = level.object_manager_id {
                out.insert(id.0, "levelobjectmanager".to_owned());
            }
            for w in level.waypoints.iter() {
                if let Some(id) = w.entity_id {
                    let what = match (w.tunnel, w.cave, w.ruin) {
                        (_, _, Some(_)) => "ruin",
                        (_, Some(_), _) => "cave",
                        (Some(_), _, _) => "tunnel",
                        _ => "plain",
                    };
                    let kind = format!("levelwaypoint-{what}-{:?}", w.spawn_type);
                    out.insert(
                        id.0,
                        if w.removed {
                            format!("{kind}-removed")
                        } else {
                            kind
                        },
                    );
                }
            }
            for i in &level.contents.items {
                out.insert(i.id.0, item(i.prefab));
            }
        }
        // What the missions brought.
        for i in round.sim.net_items() {
            out.entry(i.id.0).or_insert_with(|| item(i.prefab));
        }
        for id in round.sim.character_ids() {
            let species = round.sim.net_character(id).map(|c| c.species);
            out.entry(id.0)
                .or_insert_with(|| format!("character:{}", species.unwrap_or_default()));
        }
        out
    }

    /// Compares the level with the server's check values; returns a report and whether all match.
    pub fn compare(&self, finalize: &RoundFinalize) -> (String, bool) {
        let Some(level) = &self.round.round.level.level else {
            return ("no level was generated\n".to_owned(), false);
        };
        let ours = level_checks_in_wire_order(&level.checks);
        let mut out = String::new();
        let mut all = true;
        for ((name, ours), theirs) in STAGES.iter().zip(ours).zip(finalize.level_checks) {
            let same = ours == theirs;
            all &= same;
            let mark = if same { "ok" } else { "DIFFERS" };
            out.push_str(&format!("  {name:<18} {theirs:>11} {ours:>11}  {mark}\n"));
        }
        (out, all)
    }
}

/// Whether an event body reads to its end and writes back to the same bytes. The original drops the
/// fraction when it quantizes a float, so a value it read and sends again can lose a step; such a
/// body only has to keep its length and the bits around its floats.
fn event_ok(layouts: &Layouts, id: u16, body: &[u8]) -> Result<EntityEventBody, String> {
    let mut r = BitReader::new(body);
    let event = layouts.read(id, &mut r).map_err(|e| e.to_string())?;
    let left = r.bits_remaining();
    if left >= 8 {
        return Err(format!("{left} bits left after {event:?}"));
    }
    let mut w = BitWriter::new();
    layouts
        .write(id, &event, &mut w)
        .map_err(|e| e.to_string())?;
    let back = w.finish();
    let differing: u32 = std::iter::zip(&back, body)
        .map(|(a, b)| (a ^ b).count_ones())
        .sum();
    // One step down flips a run of low bits; eight is the longest run of an 8-bit float.
    if back.len() != body.len() || differing > 8 {
        return Err(format!("writes back differently: {event:?}"));
    }
    Ok(event)
}

/// Reads the `Mission` messages of the capture: every one has to give the same bytes back.
#[allow(clippy::print_stderr)] // xtask reports to the terminal.
fn check_mission_updates(rebuilt: &Rebuilt, bodies: &[Vec<u8>]) {
    let missions = &rebuilt.round.round.campaign.missions;
    let mut good = 0;
    for body in bodies {
        let class = |index| class_of(missions, index);
        match MissionUpdate::read(class, &mut BitReader::new(body)) {
            Ok(update) => {
                let mut w = BitWriter::new();
                update.write(&mut w);
                let same = w.finish() == *body;
                good += usize::from(same);
                eprintln!("mission message (same bytes back: {same}): {update:?}");
            }
            Err(e) => eprintln!("mission message {body:02x?}: {e}"),
        }
    }
    eprintln!("mission messages: {good} of {}", bodies.len());
}

/// Reads every event of the capture with the rebuilt round's id table and reports what fits.
#[allow(clippy::print_stderr)] // xtask reports to the terminal.
fn check_events(rebuilt: &Rebuilt, events: &[(u16, EntityEvent)]) {
    let kinds = rebuilt.kinds();
    let mut layouts = Layouts::of_round(&rebuilt.content, &rebuilt.round.round);
    let mut names: BTreeMap<u16, String> = kinds;
    let mut tally: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    let mut failures: Vec<String> = Vec::new();
    for (event_id, e) in events {
        let result = event_ok(&layouts, e.entity_id, &e.body);
        let group = match &result {
            Ok(EntityEventBody::Item(ItemEvent::Component { state, .. })) => {
                format!("item {}", variant_name(&format!("{state:?}")))
            }
            Ok(EntityEventBody::Item(i)) => format!("item {}", variant_name(&format!("{i:?}"))),
            Ok(EntityEventBody::Character(c)) => {
                format!("character {}", variant_name(&format!("{c:?}")))
            }
            Ok(other) => variant_name(&format!("{other:?}")).to_owned(),
            Err(_) => format!(
                "unread: {}",
                names
                    .get(&e.entity_id)
                    .map_or("unknown entity", |n| n.split(':').next().unwrap_or("?"))
            ),
        };
        let entry = tally.entry(group).or_default();
        match result {
            Ok(body) => {
                entry.0 += 1;
                if let EntityEventBody::Spawner(s) = &body {
                    layouts.follow(s);
                    match s {
                        SpawnerEvent::SpawnItem(i) => {
                            names.insert(i.entity_id, format!("item:{}", i.prefab_identifier));
                        }
                        SpawnerEvent::SpawnCharacter(c) => {
                            names.insert(c.entity_id, format!("character:{}", c.species_name));
                        }
                        SpawnerEvent::Remove { .. } => {}
                    }
                }
            }
            Err(why) => {
                entry.1 += 1;
                if failures.len() < 25 {
                    let hex: String = e.body.iter().map(|b| format!("{b:02x}")).collect();
                    failures.push(format!(
                        "event {event_id} for {} ({}): {why}; body {hex}",
                        e.entity_id,
                        names.get(&e.entity_id).map_or("?", String::as_str)
                    ));
                }
            }
        }
    }
    eprintln!("entity events (read and written back, failed):");
    for (group, (ok, bad)) in &tally {
        eprintln!("  {group:<34} {ok:>5} {bad:>5}");
    }
    let ok: usize = tally.values().map(|v| v.0).sum();
    eprintln!("  {ok} of {} events", events.len());
    for f in &failures {
        eprintln!("  - {f}");
    }
}

fn variant_name(debug: &str) -> &str {
    debug
        .split(|c: char| !c.is_alphanumeric())
        .next()
        .unwrap_or(debug)
}

/// Where the ids start to differ: for windows of the entities created after the main submarine,
/// how many events read when the server is `shift` entities behind.
#[allow(clippy::print_stderr)] // xtask reports to the terminal.
fn find_shift(rebuilt: &Rebuilt, events: &[(u16, EntityEvent)]) {
    let round = &rebuilt.round.round;
    let main: std::collections::BTreeSet<u16> = round.records.submarines[round.info.main_sub]
        .entities
        .iter()
        .map(|e| e.id.0)
        .collect();
    let layouts = Layouts::of_round(&rebuilt.content, round);
    let kinds = rebuilt.kinds();
    // Every entity takes the first free id, so ascending ids are the order of creation.
    let created: Vec<u16> = kinds
        .keys()
        .copied()
        .filter(|id| !main.contains(id) && *id < 65_000)
        .collect();
    let mut run: Option<(usize, usize, String)> = None;
    for (i, id) in created.iter().enumerate() {
        let sub = round
            .records
            .submarines
            .iter()
            .position(|s| s.entities.iter().any(|e| e.id.0 == *id));
        let kind = &kinds[id];
        let group = format!("{sub:?} {}", kind.split(':').next().unwrap_or(kind));
        match &mut run {
            Some((_, end, g)) if *g == group => *end = i,
            _ => {
                if let Some((a, b, g)) = run.take()
                    && (g.starts_with("None") || b - a > 40)
                {
                    eprintln!("ORDER #{a}..{b} {g}");
                }
                run = Some((i, i, group));
            }
        }
    }
    eprintln!("ORDER last {run:?} of {}", created.len());
    for (i, s) in round.records.submarines.iter().enumerate() {
        let at: Vec<usize> = s
            .entities
            .iter()
            .filter_map(|e| created.binary_search(&e.id.0).ok())
            .collect();
        eprintln!(
            "ORDER sub {i} {} ({}) id {} at #{:?}..{:?} n {}",
            s.name,
            s.sub_type,
            s.id.0,
            at.iter().min(),
            at.iter().max(),
            at.len()
        );
    }
    let mut bodies: BTreeMap<u16, Vec<&[u8]>> = BTreeMap::new();
    for (_, e) in events {
        bodies.entry(e.entity_id).or_default().push(&e.body);
    }
    for (i, id) in created.iter().enumerate() {
        let Some(bodies) = bodies.get(id) else {
            continue;
        };
        let fits: Vec<String> = (-8..=8_isize)
            .filter_map(|shift| Some((shift, *created.get(i.checked_add_signed(shift)?)?)))
            .filter(|(_, ours)| bodies.iter().all(|b| event_ok(&layouts, *ours, b).is_ok()))
            .map(|(shift, ours)| format!("{shift}={}", kinds[&ours]))
            .collect();
        eprintln!("SHIFT #{i} id {id} x{}: {}", bodies.len(), fits.join(" "));
    }
    // A whole submarine can be farther off than that.
    for (i, s) in round.records.submarines.iter().enumerate() {
        let at = |e: &abyssal_sim::MapEntity| created.binary_search(&e.id.0).ok();
        let heard: Vec<(usize, &Vec<&[u8]>)> = { s.entities.iter().filter_map(at) }
            .filter_map(|at| Some((at, bodies.get(&created[at])?)))
            .collect();
        let fits = |shift: isize| {
            let fits = |(at, bodies): &&(usize, &Vec<&[u8]>)| {
                let ours = at.checked_add_signed(shift).and_then(|k| created.get(k));
                ours.is_some_and(|id| bodies.iter().all(|b| event_ok(&layouts, *id, b).is_ok()))
            };
            heard.iter().filter(fits).count()
        };
        let best = (-FARTHEST..=FARTHEST).max_by_key(|&k| (fits(k), -k.abs()));
        if let Some(best) = best.filter(|_| !heard.is_empty()) {
            eprintln!(
                "BEST sub {i} {}: shift {best}, {} of {} fit ({} without)",
                s.name,
                fits(best),
                heard.len(),
                fits(0)
            );
        }
    }
}

/// How far off a submarine's numbers are looked for.
const FARTHEST: isize = 300;

/// Compares where people appeared with where the server then said they are. The first is a place in
/// the level, the second one in the space of a submarine: together they show whether that space is
/// the same here.
#[allow(clippy::print_stderr)] // xtask reports to the terminal.
fn check_people(rebuilt: &Rebuilt, people: &[(u16, [[f32; 2]; 2])]) {
    let round = &rebuilt.round.round;
    let height = { round.level.level.as_ref() }.map_or(0.0, |l| l.height as f32);
    let spaces =
        abyssal_sim::physics::hidden_positions(&round.records, &rebuilt.content.prefabs, height);
    for (s, [x, y]) in round.records.submarines.iter().zip(&spaces) {
        eprintln!("the space of {}: {x:.1}, {y:.1}", s.name);
    }
    for (id, [there, told]) in people {
        let told = told.map(|v| v * 100.0);
        let off = |i: usize| {
            let (at, space) = (round.records.submarines[i].position, spaces[i]);
            [0, 1].map(|k| told[k] - space[k] + at[k] - there[k])
        };
        let all = (0..spaces.len()).map(|i| (i, off(i)));
        let nearest = all.min_by(|a, b| {
            let far = |d: &[f32; 2]| d[0].hypot(d[1]);
            far(&a.1).total_cmp(&far(&b.1))
        });
        if let Some((i, [x, y])) = nearest {
            let name = &round.records.submarines[i].name;
            eprintln!("character {id} at {there:?}, told {told:?}: {name}, off by {x:.1}, {y:.1}");
        }
    }
}

/// `cargo xtask net-round --log <capture> [--round N] [--shift]`. `--round` picks one of the
/// capture's rounds (from 1). `--shift` also lists the order in which the
/// round's entities were made and which of ours each unread event would fit: with one entity too
/// many or too few, everything after it is off by one.
#[allow(clippy::print_stderr)] // xtask reports to the terminal.
pub fn run(args: &[&str]) -> Result<()> {
    let usage = "usage: cargo xtask net-round --log <capture from net-relay> [--round N] [--shift]";
    let (mut log, mut number, mut shift) = (None, 1, false);
    let mut args = args.iter();
    while let Some(&arg) = args.next() {
        match arg {
            "--shift" => shift = true,
            "--log" => log = args.next().map(PathBuf::from),
            "--round" => number = args.next().context(usage)?.parse().context(usage)?,
            _ => bail!(usage),
        }
    }
    let log = log.context(usage)?;
    let (start, finalize) = crate::net_decode::round_start(&log, number)?;
    let started = Instant::now();
    let rebuilt = rebuild(&start, &finalize)?;
    eprintln!("built in {:.1} s", started.elapsed().as_secs_f32());
    let (report, same) = rebuilt.compare(&finalize);
    eprint!("level check values (server, ours):\n{report}");
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for kind in rebuilt.kinds().values() {
        let group = kind.split(':').next().unwrap_or(kind).to_owned();
        *counts.entry(group).or_default() += 1;
    }
    eprintln!("entities: {counts:?}");
    // Whoever appears takes the first free one.
    let highest = { rebuilt.kinds().into_keys() }
        .filter(|id| *id < 65_000)
        .max();
    let people = crate::net_decode::people(&log, number)?;
    let first = people.iter().map(|p| p.0).min();
    eprintln!("the highest id is {highest:?}, the first character has {first:?}");
    for s in &rebuilt.round.round.records.submarines {
        let [x, y] = s.position;
        eprintln!(
            "submarine {}: {} ({}) at {x:.1}, {y:.1}",
            s.id.0, s.name, s.sub_type
        );
    }
    check_people(&rebuilt, &people);
    let updates = crate::net_decode::mission_bodies(&log, number)?;
    check_mission_updates(&rebuilt, &updates);
    let events = crate::net_decode::events(&log, number)?;
    check_events(&rebuilt, &events);
    if shift {
        find_shift(&rebuilt, &events);
    }
    if !same {
        bail!("the level differs from the server's");
    }
    Ok(())
}
