// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The round flow on the install and the user's own save
//! (`docs/specs/round-flow.md` §23.2 items 1–2): the save is copied to a
//! temporary folder (never written in place), loaded through the flow's
//! `LoadSave` command on the build thread, shown, and ticked headless; a new
//! campaign starts its first round and writes its on-load save into the
//! temporary folder. Run with
//! `ABYSSAL_GAME_DIR=<install> ABYSSAL_SAVE_DIR=<save folder> cargo test -p abyssal-world --test round_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr, clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use abyssal_content::PackageOrigin;
use abyssal_formats::save::list_saves;
use abyssal_l10n::{TextFile, TextStore};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_world::flow::{FlowCommand, FlowState, JobMode, RoundFlow, RoundMode};
use abyssal_world::map::MapContent;
use abyssal_world::round::{RoundBuilderImpl, RoundContent, RoundTexts};
use abyssal_world::session::NewCampaignSetup;

/// Vanilla content (and the DLC) as the round builder reads it.
fn content() -> RoundContent {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let discovery = abyssal_content::discover(&install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| matches!(p.origin, PackageOrigin::Vanilla | PackageOrigin::Dlc))
        .cloned()
        .collect();
    shipped.sort_by_key(|p| !p.is_core);
    let resolver = CaseInsensitiveResolver::new();
    let installed = &discovery.packages;
    let reports =
        abyssal_content::load_package_files(&shipped, installed, &install.root, &resolver);
    let mut texts = Vec::new();
    let mut item_files = Vec::new();
    for report in &reports {
        for (entry, result) in &report.files {
            let Ok(f) = result else { continue };
            let Some(doc) = &f.document else { continue };
            if entry.kind.eq_ignore_ascii_case("text") {
                texts.push(TextFile::from_element(&doc.root));
            } else if entry.kind.eq_ignore_ascii_case("startitems") {
                item_files.push((
                    report.package,
                    abyssal_content::crew::read_start_item_file(&doc.root),
                ));
            }
        }
    }
    let prefabs = abyssal_content::prefabs::build_from_reports(
        &shipped,
        &reports,
        installed,
        &install.root,
        &resolver,
    );
    let characters = abyssal_content::characters::build_from_reports(
        &shipped,
        &reports,
        installed,
        &install.root,
        &resolver,
    );
    let crew = abyssal_content::jobs::build_from_reports(
        &shipped,
        &reports,
        installed,
        &install.root,
        &resolver,
        &characters,
    );
    let outposts = abyssal_content::outposts::build_from_reports(&reports);
    let map = MapContent::from_reports(&reports);
    let presets = std::fs::read(install.root.join("Data/campaignsettings.xml"))
        .ok()
        .and_then(|b| abyssal_xml::Document::parse_bytes(&b).ok())
        .map(|d| abyssal_config::campaign::CampaignPresets::parse(&d.root))
        .expect("Data/campaignsettings.xml");
    RoundContent {
        events: None,
        prefabs: Arc::new(prefabs),
        characters: Arc::new(characters),
        crew: Arc::new(crew),
        outposts: Arc::new(outposts),
        map: Arc::new(map),
        item_sets: Arc::new(abyssal_content::crew::merge_start_item_files(&item_files)),
        presets: Arc::new(presets),
        texts: Arc::new(RoundTexts {
            english: TextStore::build(&texts, "English"),
            current: TextStore::build(&texts, "English"),
        }),
        content_packages: shipped.iter().map(|p| p.name.clone()).collect(),
        level_objects: Some(Arc::new(
            abyssal_content::level_objects::LevelObjectPrefabs::build_from_reports(
                &shipped,
                &reports,
                installed,
                &install.root,
                &resolver,
            ),
        )),
    }
}

/// A scratch folder that is removed at the end.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("abyssal-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn wait_ready(flow: &mut RoundFlow<RoundBuilderImpl>) {
    let started = Instant::now();
    loop {
        flow.poll();
        match flow.state() {
            FlowState::LoadingRound { ready: true, .. } => return,
            FlowState::MainMenu => panic!("the build failed: {:?}", flow.take_events()),
            _ => {}
        }
        assert!(
            started.elapsed() < Duration::from_secs(600),
            "the round build did not finish"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The user's save (a copy) loads through the flow up to a running round.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR and ABYSSAL_SAVE_DIR"]
fn the_users_save_loads_to_a_running_round() {
    let Some(dir) = std::env::var_os("ABYSSAL_SAVE_DIR").map(PathBuf::from) else {
        eprintln!("ABYSSAL_SAVE_DIR not set; skipped");
        return;
    };
    let Some(save) = list_saves(std::slice::from_ref(&dir)).into_iter().next() else {
        eprintln!("no save in {}; skipped", dir.display());
        return;
    };
    let scratch = Scratch::new("round-load");
    let copy = scratch.0.join("copy.save");
    std::fs::copy(&save, &copy).unwrap();
    let before = std::fs::read(&copy).unwrap();
    let started = Instant::now();
    let content = Arc::new(content());
    eprintln!("content in {:.1} s", started.elapsed().as_secs_f32());
    let mut flow = RoundFlow::new(Arc::new(RoundBuilderImpl::new(content)), JobMode::Thread);
    let started = Instant::now();
    flow.command(FlowCommand::LoadSave {
        load: copy.clone(),
        save: copy.clone(),
    })
    .unwrap();
    wait_ready(&mut flow);
    eprintln!("round built in {:.1} s", started.elapsed().as_secs_f32());
    flow.command(FlowCommand::RoundShown).unwrap();
    assert_eq!(
        flow.state(),
        FlowState::Running {
            mode: RoundMode::Campaign
        }
    );
    let mut round = flow.take_round().expect("live round");
    eprintln!("{:#?}", round.info);
    let session = round.session.as_ref().expect("session");
    let records = session
        .campaign()
        .map(|c| c.crew.characters.len())
        .unwrap_or(0);
    assert!(records > 0, "the save has a crew");
    assert_eq!(round.info.crew.len(), round.sim.crew_members().len());
    assert!(!round.info.crew.is_empty(), "the crew spawned");
    assert!(round.info.controlled.is_some());
    for &id in &round.info.crew {
        let info = round.sim.character_info(id).expect("info");
        eprintln!(
            "crew: {} ({})",
            info.name,
            info.job.as_ref().map_or("-", |j| j.identifier())
        );
    }
    let c = round.info.controlled.unwrap();
    eprintln!("controlled: {:?}", round.sim.hud_conditions(c));
    // The round runs.
    for _ in 0..120 {
        round.sim.tick();
    }
    eprintln!("after 120 ticks: {:?}", round.sim.hud_conditions(c));
    assert_eq!(round.sim.ticks(), 120);
    flow.return_round(round);
    flow.command(FlowCommand::Quit).unwrap();
    flow.shutdown();
    assert_eq!(
        std::fs::read(&copy).unwrap(),
        before,
        "loading never writes"
    );
}

/// A new campaign starts its first round and writes its on-load save
/// (round-flow §5.4 step 3c) without a backup; that save loads again.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_new_campaign_starts_and_its_on_load_save_loads() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let scratch = Scratch::new("round-new");
    let save = scratch.0.join("New campaign.save");
    let content = Arc::new(content());
    let sub = CaseInsensitiveResolver::new()
        .resolve(&install.root.join("Content/Submarines/Humpback.sub"))
        .expect("Humpback")
        .path;
    let mut flow = RoundFlow::new(
        Arc::new(RoundBuilderImpl::new(Arc::clone(&content))),
        JobMode::Thread,
    );
    flow.set_seed_source(Box::new(|| 1));
    flow.command(FlowCommand::NewCampaign(NewCampaignSetup {
        sub,
        save_path: save.clone(),
        seed: "abyssal".to_owned(),
        settings: abyssal_config::CampaignSettings::default(),
        appearance: Vec::new(),
        crew: vec![
            ("captain".to_owned(), "Ann".to_owned()),
            ("engineer".to_owned(), "Bo".to_owned()),
            ("mechanic".to_owned(), "Cy".to_owned()),
        ],
    }))
    .unwrap();
    wait_ready(&mut flow);
    flow.command(FlowCommand::RoundShown).unwrap();
    let round = flow.take_round().expect("round");
    eprintln!("{:#?}", round.info);
    assert_eq!(round.info.crew.len(), 3);
    let names: Vec<String> = round
        .info
        .crew
        .iter()
        .map(|&id| round.sim.character_info(id).expect("info").name.clone())
        .collect();
    assert_eq!(names, ["Ann", "Bo", "Cy"]);
    assert!(save.exists(), "on-load save written");
    let backups = abyssal_formats::save::backup_files(&save);
    assert!(backups.is_empty(), "no backup for an on-load save");
    flow.return_round(round);
    flow.command(FlowCommand::Quit).unwrap();
    // The on-load save loads: crew records without inventories.
    flow.command(FlowCommand::LoadSave {
        load: save.clone(),
        save: save.clone(),
    })
    .unwrap();
    wait_ready(&mut flow);
    flow.command(FlowCommand::RoundShown).unwrap();
    let round = flow.take_round().expect("round");
    let session = round.session.as_ref().expect("session");
    let crew = &session.campaign().expect("campaign").crew.characters;
    assert_eq!(crew.len(), 3);
    assert!(crew.iter().all(|c| c.inventory.is_none()));
    assert_eq!(round.info.crew.len(), 3);
    flow.return_round(round);
    flow.shutdown();
}

// ---- the round's level (`level-generation.md`, round-flow §5.1 step 7) ----

use abyssal_world::flow::JobContext;
use abyssal_world::level::{CheckStage, Vec2};
use abyssal_world::round::{BuiltRound, TestLevel, TestSetup, start_campaign_round};
use abyssal_world::session::GameSession;

/// World points of every hull of submarine `sub` (corners inset by 2 px and
/// the centre) at its body position now.
fn hull_points(round: &BuiltRound, sub: usize) -> Vec<Vec2> {
    let at = round
        .sim
        .physics()
        .submarine_world_position(sub)
        .unwrap_or(round.records.submarines[sub].position);
    let mut out = Vec::new();
    for e in &round.records.submarines[sub].entities {
        if !matches!(e.kind, abyssal_sim::EntityKind::Hull(_)) {
            continue;
        }
        let r = e.rect;
        let (x0, x1) = (r.x as f32 + 2.0, (r.x + r.w) as f32 - 2.0);
        let (y1, y0) = (r.y as f32 - 2.0, (r.y - r.h) as f32 + 2.0);
        for (x, y) in [
            (x0, y0),
            (x0, y1),
            (x1, y0),
            (x1, y1),
            ((x0 + x1) / 2.0, (y0 + y1) / 2.0),
        ] {
            out.push(Vec2::new(at[0] + x, at[1] + y));
        }
    }
    out
}

/// The round has a generated level installed in its simulation, the main
/// sub lies inside the level and outside every wall, and stays so for
/// `ticks` ticks. Returns a fingerprint for determinism checks.
fn check_level_round(round: &mut BuiltRound, ticks: u32) -> (Vec<i32>, Vec<u32>, Vec<[i32; 2]>) {
    let level = round.level.level.clone().expect("a generated level");
    let main = round.info.main_sub;
    eprintln!(
        "level {} ({}): {}×{}, {} bodies, start outpost {:?}, end outpost {:?}, placement {:?}",
        level.params.identifier,
        level.biome,
        level.width,
        level.height,
        level.bodies.len(),
        round.level.start_outpost,
        round.level.end_outpost,
        round.level.placement
    );
    let info = *round.sim.level().expect("level installed");
    assert_eq!(info.width, level.width as f32);
    assert_eq!(
        round.sim.level_bodies().len(),
        level.bodies.len(),
        "one handle per body description"
    );
    let created = round.sim.level_bodies().iter().flatten().count();
    let enabled = level.bodies.iter().filter(|b| b.enabled).count();
    assert_eq!(created, enabled, "every enabled level body exists");
    let at = round
        .sim
        .physics()
        .submarine_world_position(main)
        .expect("main sub body");
    assert!(
        info.within_bounds(at),
        "main sub at {at:?} outside the level"
    );
    let depth = round.sim.submarine_depth(main).expect("depth");
    eprintln!("main sub at {at:?}, real-world depth {depth:.0} m");
    assert!(depth > 0.0);
    let inside = |round: &BuiltRound| {
        hull_points(round, main)
            .into_iter()
            .filter(|p| level.is_inside_wall(*p))
            .count()
    };
    assert_eq!(
        inside(round),
        0,
        "main sub hulls inside level walls at start"
    );
    for t in 0..ticks {
        round.sim.tick();
        if t % 60 == 59 {
            assert_eq!(
                inside(round),
                0,
                "main sub inside level walls after {t} ticks"
            );
        }
    }
    let end = round.sim.physics().submarine_world_position(main).unwrap();
    eprintln!("after {ticks} ticks: main sub at {end:?}");
    let checks = CheckStage::ALL
        .iter()
        .map(|s| level.checks.get(*s))
        .collect();
    let mut ids: Vec<u32> = round
        .records
        .submarines
        .iter()
        .flat_map(|s| s.entities.iter().map(|e| e.id.0.into()))
        .chain(
            level
                .waypoints
                .iter()
                .filter_map(|w| w.entity_id.map(|i| i.0.into())),
        )
        .collect();
    ids.sort_unstable();
    let positions = round
        .records
        .submarines
        .iter()
        .map(|s| [s.position[0] as i32, s.position[1] as i32])
        .collect();
    (checks, ids, positions)
}

/// The user's save (a copy) starts its round inside the generated
/// connection level (round-flow §4 step 1), deterministically.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR and ABYSSAL_SAVE_DIR"]
fn the_users_save_round_is_in_its_level() {
    let Some(dir) = std::env::var_os("ABYSSAL_SAVE_DIR").map(PathBuf::from) else {
        eprintln!("ABYSSAL_SAVE_DIR not set; skipped");
        return;
    };
    let Some(save) = list_saves(std::slice::from_ref(&dir)).into_iter().next() else {
        eprintln!("no save in {}; skipped", dir.display());
        return;
    };
    let scratch = Scratch::new("round-level-load");
    let copy = scratch.0.join("copy.save");
    std::fs::copy(&save, &copy).unwrap();
    let before = std::fs::read(&copy).unwrap();
    let content = content();
    let mut prints = Vec::new();
    for run in 0..2 {
        let started = Instant::now();
        let session = GameSession::load(&copy, &copy, &content, 5).expect("session");
        let mut round =
            start_campaign_round(&content, session, &JobContext::detached()).expect("round");
        eprintln!(
            "run {run}: built in {:.1} s",
            started.elapsed().as_secs_f32()
        );
        prints.push(check_level_round(
            &mut round,
            if run == 0 { 600 } else { 0 },
        ));
    }
    assert_eq!(prints[0].0, prints[1].0, "same check values");
    assert_eq!(prints[0].1, prints[1].1, "same entity ids");
    assert_eq!(prints[0].2, prints[1].2, "same submarine positions");
    assert_eq!(
        std::fs::read(&copy).unwrap(),
        before,
        "loading never writes"
    );
}

/// A new campaign's first round (an outpost level) has its level with the
/// sub docked to the start outpost, deterministically.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_new_campaign_round_is_in_its_level() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = content();
    let sub = CaseInsensitiveResolver::new()
        .resolve(&install.root.join("Content/Submarines/Humpback.sub"))
        .expect("Humpback")
        .path;
    let mut prints = Vec::new();
    for run in 0..2 {
        let scratch = Scratch::new(&format!("round-level-new-{run}"));
        let setup = NewCampaignSetup {
            sub: sub.clone(),
            save_path: scratch.0.join("New campaign.save"),
            seed: "abyssal".to_owned(),
            settings: abyssal_config::CampaignSettings::default(),
            appearance: Vec::new(),
            crew: vec![
                ("captain".to_owned(), "Ann".to_owned()),
                ("engineer".to_owned(), "Bo".to_owned()),
            ],
        };
        let session = GameSession::new_campaign(setup, &content, 1).expect("session");
        let mut round =
            start_campaign_round(&content, session, &JobContext::detached()).expect("round");
        assert!(round.level.start_outpost.is_some(), "a start outpost");
        assert!(
            matches!(
                round.level.placement,
                Some(abyssal_sim::outpost::dock::Placement::Docked(..))
            ),
            "docked: {:?}",
            round.level.placement
        );
        assert!(round.info.friendly_outpost);
        prints.push(check_level_round(
            &mut round,
            if run == 0 { 600 } else { 0 },
        ));
    }
    assert_eq!(prints[0], prints[1], "deterministic");
}

/// `play --sub Humpback --level <seed>`: the test round in a generated
/// connection level, at the start, outside the walls.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_test_round_with_a_level_is_in_its_level() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = content();
    let sub = CaseInsensitiveResolver::new()
        .resolve(&install.root.join("Content/Submarines/Humpback.sub"))
        .expect("Humpback")
        .path;
    for (seed, params) in [("abyssal", Some("coldcavernsbasic")), ("7", None)] {
        let setup = TestSetup {
            sub: sub.clone(),
            reactor_on: true,
            supplies: None,
            supplies_seed: None,
            start_item_set: String::new(),
            unsynced_seed: 3,
            outpost: None,
            level: Some(TestLevel {
                seed: seed.to_owned(),
                params: params.map(str::to_owned),
                difficulty: Some(40.0),
                mirror: false,
            }),
        };
        let mut round = abyssal_world::round::test_round::build_test_round(
            &content,
            setup,
            &JobContext::detached(),
        )
        .expect("test round");
        check_level_round(&mut round, 300);
    }
}

// ---- the docking corridor between the main sub and the start outpost ----
// (`docking-port.md` §2.4, §7, §8; `outpost-generation.md` §16.2–§16.3)

/// World rects (left, top, right, bottom) of every hull of the round: the
/// loaded hulls of every sub and the docking hulls the locks created, at
/// the subs' body positions now.
fn hull_world_rects(round: &BuiltRound) -> Vec<[f32; 4]> {
    let at = |sub: usize| {
        round
            .sim
            .physics()
            .submarine_world_position(sub)
            .unwrap_or(round.records.submarines[sub].position)
    };
    let world_rect = |sub: usize, r: abyssal_sim::Rect| {
        let o = at(sub);
        [
            o[0] + r.x as f32,
            o[1] + r.y as f32,
            o[0] + (r.x + r.w) as f32,
            o[1] + r.bottom() as f32,
        ]
    };
    let mut out = Vec::new();
    for (i, sub) in round.records.submarines.iter().enumerate() {
        for e in &sub.entities {
            if matches!(e.kind, abyssal_sim::EntityKind::Hull(_)) {
                out.push(world_rect(i, e.rect));
            }
        }
    }
    for port in round.sim.docking_ports() {
        for (sub, r) in &port.hulls {
            out.push(world_rect(*sub, *r));
        }
    }
    out
}

/// World centre of a port item now.
fn port_center(round: &BuiltRound, id: abyssal_sim::EntityId) -> [f32; 2] {
    for (i, sub) in round.records.submarines.iter().enumerate() {
        if let Some(e) = sub.entity(id) {
            let o = round
                .sim
                .physics()
                .submarine_world_position(i)
                .unwrap_or(sub.position);
            let c = e.rect.center();
            return [o[0] + c[0], o[1] + c[1]];
        }
    }
    panic!("no port {id:?}");
}

/// The chain of docked ports from the main sub's docked port up to the
/// outpost: `[(port, partner)]`, sub ↔ extension first, then extension ↔
/// outpost.
fn docked_chain(
    round: &BuiltRound,
) -> Vec<(
    abyssal_sim::sim::docking::DockingPortView,
    abyssal_sim::sim::docking::DockingPortView,
)> {
    let Some((_, sp)) = round.records.submarines[round.info.main_sub].docked_at_load else {
        panic!("not docked: {:?}", round.level.placement);
    };
    let ports = round.sim.docking_ports();
    let by_id = |id| ports.iter().find(|p| p.id == id).cloned().expect("port");
    let mut chain = Vec::new();
    let mut seen_subs = vec![round.info.main_sub];
    let mut cur = by_id(sp);
    loop {
        let partner = by_id(cur.partner.expect("docked port has a partner"));
        let next_sub = partner.sub.expect("partner sub");
        seen_subs.push(next_sub);
        chain.push((cur.clone(), partner.clone()));
        // Another docked port of the partner's sub leading further on.
        let Some(next) = ports.iter().find(|p| {
            p.sub == Some(next_sub)
                && p.id != partner.id
                && p.docked
                && p.partner
                    .and_then(|q| ports.iter().find(|x| x.id == q))
                    .and_then(|q| q.sub)
                    .is_some_and(|s| !seen_subs.contains(&s))
        }) else {
            break;
        };
        cur = next.clone();
    }
    chain
}

/// Checks the docking corridor of a docked round: every port pair of the
/// chain is docked and locked with docking hulls and a linked gap, every
/// point on the line between the main sub's port and the outpost's port
/// is inside a hull, and a character standing in each docking corridor is
/// in a hull (no pressure) for `ticks` ticks.
fn check_docking_corridor(round: &mut BuiltRound, ticks: u32) {
    let chain = docked_chain(round);
    eprintln!("docking chain: {} pair(s)", chain.len());
    for (p, q) in &chain {
        eprintln!(
            "  port {:?} (sub {:?}) ↔ {:?} (sub {:?}): docked {} locked {}, hulls {:?} / {:?}, gap {:?} linked {}",
            p.id,
            p.sub,
            q.id,
            q.sub,
            p.docked,
            p.locked || q.locked,
            p.hulls,
            q.hulls,
            p.gap.or(q.gap),
            p.gap_linked || q.gap_linked
        );
        // Locked ports keep exactly the docked offset between their
        // centres (`docking-port.md` §4.2, §2.4 step 5; vanilla 172 × 0.5).
        let (a, b) = (port_center(round, p.id), port_center(round, q.id));
        let d = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt();
        eprintln!("    port centres {a:?} / {b:?}: {d:.2} px apart");
        assert!((d - 86.0).abs() < 1.0, "ports {d} px apart, not 86");
        assert!(p.docked && q.docked, "pair docked");
        assert!(p.locked || q.locked, "pair locked");
        assert_eq!(p.hulls.len() + q.hulls.len(), 2, "two docking hulls");
        assert!(p.gap_linked || q.gap_linked, "docking gap linked");
    }
    assert!(
        round.sim.docking_messages().is_empty(),
        "docking messages: {:?}",
        round.sim.docking_messages()
    );
    let first = port_center(round, chain[0].0.id);
    let last = port_center(round, chain.last().expect("chain").1.id);
    eprintln!("corridor from {first:?} to {last:?}");
    let rects = hull_world_rects(round);
    let inside = |p: [f32; 2]| {
        rects
            .iter()
            .any(|r| p[0] >= r[0] && p[0] <= r[2] && p[1] <= r[1] && p[1] >= r[3])
    };
    let steps = 200;
    let outside: Vec<[f32; 2]> = (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            [
                first[0] + (last[0] - first[0]) * t,
                first[1] + (last[1] - first[1]) * t,
            ]
        })
        .filter(|p| !inside(*p))
        .collect();
    assert!(
        outside.is_empty(),
        "{} corridor points outside every hull, e.g. {:?}",
        outside.len(),
        &outside[..outside.len().min(5)]
    );
    // A character standing in each docking corridor (between the two
    // ports of a pair, a bit above the lower one).
    let c = round.info.controlled.expect("controlled character");
    for (p, q) in &chain {
        let a = port_center(round, p.id);
        let b = port_center(round, q.id);
        let lower = if a[1] < b[1] { a } else { b };
        let spot = [(a[0] + b[0]) / 2.0, lower[1] + 10.0];
        assert!(round.sim.teleport_character(c, spot));
        for t in 0..ticks {
            round.sim.tick();
            let snap = round.sim.snapshot();
            let s = snap
                .characters
                .iter()
                .find(|s| s.id == c)
                .expect("character");
            assert!(
                s.hull.is_some(),
                "character at {spot:?} in no hull after {t} ticks (collider at {:?})",
                s.collider.position
            );
        }
        let h = round.sim.character_health(c).expect("health");
        assert_eq!(h.pressure_timer, 0.0, "no pressure in the corridor");
        // The vanilla hatch lights: red while not docked, green while
        // docked (`docking-port.md` §14).
        for port in [p.id, q.id] {
            let lights: Vec<_> = (0..2).filter_map(|n| round.sim.light(port, n)).collect();
            eprintln!("    port {port:?} lights (active, colour): {lights:?}");
            if let [red, green] = lights[..] {
                assert!(!red.0 && green.0, "docked port {port:?} lights {lights:?}");
            }
        }
    }
}

/// New Game: the main sub docks to the start outpost through the
/// docking-port extension, and the corridor between them is inside hulls.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_new_campaign_docking_corridor_is_inside_hulls() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = content();
    // Comma lists to survey more subs and campaign seeds.
    let subs = std::env::var("ABYSSAL_CORRIDOR_SUBS").unwrap_or_else(|_| "Humpback".to_owned());
    let seeds = std::env::var("ABYSSAL_CORRIDOR_SEEDS").unwrap_or_else(|_| "abyssal".to_owned());
    for (name, seed) in subs
        .split(',')
        .flat_map(|n| seeds.split(',').map(move |s| (n, s)))
    {
        eprintln!("== {name}, seed {seed}");
        let sub = CaseInsensitiveResolver::new()
            .resolve(&install.root.join(format!("Content/Submarines/{name}.sub")))
            .expect("sub file")
            .path;
        let scratch = Scratch::new(&format!("round-corridor-{name}"));
        let setup = NewCampaignSetup {
            sub,
            save_path: scratch.0.join("New campaign.save"),
            seed: seed.to_owned(),
            settings: abyssal_config::CampaignSettings::default(),
            appearance: Vec::new(),
            crew: vec![("captain".to_owned(), "Ann".to_owned())],
        };
        let session = GameSession::new_campaign(setup, &content, 1).expect("session");
        let mut round =
            start_campaign_round(&content, session, &JobContext::detached()).expect("round");
        eprintln!("placement {:?}", round.level.placement);
        check_docking_corridor(&mut round, 60);
    }
}

/// `play --sub X --outpost`: the test round docks to its generated outpost
/// with the same corridor.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_test_round_docking_corridor_is_inside_hulls() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = content();
    let sub = CaseInsensitiveResolver::new()
        .resolve(&install.root.join("Content/Submarines/Humpback.sub"))
        .expect("Humpback")
        .path;
    let setup = TestSetup {
        sub,
        reactor_on: true,
        supplies: None,
        supplies_seed: None,
        start_item_set: String::new(),
        unsynced_seed: 3,
        outpost: Some(abyssal_world::round::outpost::OutpostOptions {
            seed: 1,
            params: None,
            location_type: "outpost".to_owned(),
        }),
        level: None,
    };
    let mut round = abyssal_world::round::test_round::build_test_round(
        &content,
        setup,
        &JobContext::detached(),
    )
    .expect("test round");
    check_docking_corridor(&mut round, 60);
}

fn wait_summary_ready(flow: &mut RoundFlow<RoundBuilderImpl>) {
    let started = Instant::now();
    loop {
        flow.poll();
        match flow.state() {
            FlowState::Summary { ready: true } => return,
            FlowState::MainMenu | FlowState::GameOver => {
                panic!("the next round failed: {:?}", flow.take_events())
            }
            _ => {}
        }
        assert!(
            started.elapsed() < Duration::from_secs(900),
            "the next round build did not finish"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Campaign chain step 1b on the user's save (a copy): the loaded round
/// reaches the level's end exit, the round ends with a transition (summary,
/// map effects, world steps, round-end save with a backup), the next round
/// builds behind the summary screen and runs; the written save loads and
/// builds the same round twice (`round-flow.md` §8–§11).
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR and ABYSSAL_SAVE_DIR"]
fn the_users_campaign_continues_into_the_next_round() {
    use abyssal_world::campaign::round_state::refresh_transition;
    use abyssal_world::campaign::transition::TransitionKind;
    use abyssal_world::flow::{JobContext, RoundBuilder};
    use abyssal_world::session::GameSession;
    let Some(dir) = std::env::var_os("ABYSSAL_SAVE_DIR").map(PathBuf::from) else {
        eprintln!("ABYSSAL_SAVE_DIR not set; skipped");
        return;
    };
    let Some(save) = list_saves(std::slice::from_ref(&dir)).into_iter().next() else {
        eprintln!("no save in {}; skipped", dir.display());
        return;
    };
    let original = std::fs::read(&save).unwrap();
    let scratch = Scratch::new("campaign-next");
    let copy = scratch.0.join("copy.save");
    std::fs::copy(&save, &copy).unwrap();
    let content = Arc::new(content());
    let builder = Arc::new(RoundBuilderImpl::new(Arc::clone(&content)));
    let mut flow = RoundFlow::new(Arc::clone(&builder), JobMode::Thread);
    flow.set_seed_source(Box::new(|| 3));
    flow.command(FlowCommand::LoadSave {
        load: copy.clone(),
        save: copy.clone(),
    })
    .unwrap();
    wait_ready(&mut flow);
    flow.command(FlowCommand::RoundShown).unwrap();
    let mut round = flow.take_round().expect("live round");
    let level = round.campaign.level.clone();
    let data = level.data.clone().expect("a level");
    eprintln!(
        "round 1: {} {:?} start {:?} end {:?}",
        data.seed, data.level_type, level.start, level.end
    );
    for _ in 0..60 {
        round.sim.tick();
    }
    // Drive the main sub to the level's end exit.
    let main = round.info.main_sub;
    let lvl = round.level.level.clone().expect("generated level");
    let pos = round.sim.physics().submarine_world_position(main).unwrap();
    // An outpost there: stop below it (the exit is its centre) and go in.
    let outpost = round.level.end_outpost;
    let below = if outpost.is_some() { 3000.0 } else { 0.0 };
    let target = [lvl.end_exit.x as f32, lvl.end_exit.y as f32 - below];
    round
        .sim
        .move_submarine(main, [target[0] - pos[0], target[1] - pos[1]]);
    if let Some(outpost) = outpost {
        let me = round.info.controlled.expect("controlled");
        let points: Vec<[f32; 2]> = round
            .sim
            .waypoints()
            .iter()
            .filter(|w| w.sub == outpost)
            .map(|w| round.sim.spawn_point_position(w))
            .collect();
        let inside = points.into_iter().any(|at| {
            round.sim.teleport_character(me, at);
            round.sim.tick();
            round
                .sim
                .character_brief(me)
                .is_some_and(|b| b.sub == Some(outpost))
        });
        assert!(inside, "the player is in the end outpost");
    }
    refresh_transition(&mut round.view(), &content);
    // An outpost level without a destination: the map's choice (here the
    // first unlocked neighbour) makes "leave" available.
    if round.campaign.available.next.is_none()
        && data.level_type == abyssal_world::map::LevelType::Outpost
    {
        let s = round.session.as_mut().unwrap();
        let cur = s.map.current_location.unwrap();
        let to = s.map.locations[cur]
            .connections
            .iter()
            .map(|&c| &s.map.connections[c])
            .find(|c| !c.locked)
            .map(|c| c.other(cur))
            .expect("a neighbour");
        abyssal_world::campaign::transition::select_location(&mut s.map, to);
        eprintln!("destination chosen: {to}");
        refresh_transition(&mut round.view(), &content);
    }
    let available = round.campaign.available.clone();
    eprintln!(
        "available: {} next {:?} button {:?}",
        available.kind.name(),
        available.next.as_ref().map(|n| &n.seed),
        round.campaign.button
    );
    assert_ne!(available.kind, TransitionKind::None, "at the end exit");
    assert!(available.next.is_some(), "a next level");
    let kind = available.kind;
    let destination = if kind == TransitionKind::Leave {
        round.session.as_ref().unwrap().map.selected_location
    } else {
        level.end
    };
    flow.return_round(round);
    flow.command(FlowCommand::EndRound(kind)).unwrap();
    let summary = flow.summary().cloned().expect("summary");
    eprintln!(
        "summary: {} [{}] steps {} crew {:?}",
        summary.header.key,
        summary.header.location,
        summary.world_steps,
        summary
            .crew
            .iter()
            .map(|c| (&c.name, c.status.text_key()))
            .collect::<Vec<_>>()
    );
    assert!(!summary.crew.is_empty());
    wait_summary_ready(&mut flow);
    flow.command(FlowCommand::RoundShown).unwrap();
    let mut next = flow.take_round().expect("next round");
    let next_data = next.campaign.level.data.clone().expect("next level");
    eprintln!(
        "round 2: {} {:?} start {:?} end {:?}",
        next_data.seed, next_data.level_type, next.campaign.level.start, next.campaign.level.end
    );
    assert_ne!(next_data.seed, data.seed, "a different level");
    match kind {
        TransitionKind::Next => assert_eq!(next.campaign.level.start, destination, "arrived"),
        TransitionKind::Leave => {
            assert_eq!(next.campaign.level.start, level.start, "left from here");
            assert_eq!(next.campaign.level.end, destination, "towards the choice");
        }
        _ => {}
    }
    assert!(!next.info.crew.is_empty());
    for _ in 0..60 {
        next.sim.tick();
    }
    flow.return_round(next);
    flow.command(FlowCommand::Quit).unwrap();
    flow.shutdown();
    // The round-end save went to the copy, with a backup of the old copy.
    let written = std::fs::read(&copy).unwrap();
    assert_ne!(written, original, "the round-end save was written");
    let backups: Vec<_> = std::fs::read_dir(&scratch.0)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(".copy.save.bk"))
        .collect();
    assert!(!backups.is_empty(), "backup made: {backups:?}");
    assert_eq!(
        std::fs::read(&save).unwrap(),
        original,
        "the user's save is untouched"
    );
    // The written save loads and builds the same round twice.
    let a = GameSession::load(&copy, &copy, &content, 9).unwrap();
    let b = GameSession::load(&copy, &copy, &content, 9).unwrap();
    assert_eq!(a.map.current_location, b.map.current_location);
    if kind == TransitionKind::Next {
        assert_eq!(a.map.current_location, destination);
    }
    let ids = |s: GameSession| {
        let r = builder.start_round(s, &JobContext::detached()).unwrap();
        (
            r.records
                .submarines
                .iter()
                .map(|s| s.entities.iter().map(|e| e.id.0).collect::<Vec<_>>())
                .collect::<Vec<_>>(),
            r.info.crew.clone(),
            r.campaign.level.data.as_ref().map(|d| d.seed.clone()),
        )
    };
    let (ia, ib) = (ids(a), ids(b));
    assert_eq!(ia, ib, "deterministic build from the round-end save");
    eprintln!("loaded round level: {:?}", ia.2);
}
