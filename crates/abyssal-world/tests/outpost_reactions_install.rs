// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Outpost NPC reactions on the install (`docs/specs/ai-human.md` §6.5–§6.7):
//! in a city outpost the player attacks the merchant and the outpost's
//! guards (job `outpostsecurityofficer`) respond. Run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-world --test
//! outpost_reactions_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr, clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::PackageOrigin;
use abyssal_l10n::{TextFile, TextStore};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::ai::objectives::combat::Mode;
use abyssal_sim::sim::npcs::InteractionType;
use abyssal_world::flow::JobContext;
use abyssal_world::map::MapContent;
use abyssal_world::round::{RoundContent, RoundTexts, start_campaign_round};
use abyssal_world::session::{GameSession, NewCampaignSetup};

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
        game_version: abyssal_core::TARGET_GAME_VERSION,
        events: Some(Arc::new(abyssal_content::events::build_from_reports(
            &shipped, &reports,
        ))),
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

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn shooting_the_merchant_brings_the_guards() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = content();
    let sub = CaseInsensitiveResolver::new()
        .resolve(&install.root.join("Content/Submarines/Humpback.sub"))
        .expect("Humpback")
        .path;
    let scratch = Scratch::new("outpost-reactions-city");
    let setup = NewCampaignSetup {
        sub,
        save_path: scratch.0.join("New campaign.save"),
        seed: "abyssal".to_owned(),
        settings: abyssal_config::CampaignSettings::default(),
        appearance: Vec::new(),
        crew: vec![("captain".to_owned(), "Ann".to_owned())],
    };
    let mut session = GameSession::new_campaign(setup, &content, 1).expect("session");
    let city = session
        .map
        .locations
        .iter()
        .position(|l| l.location_type.eq_ignore_ascii_case("city") && l.level.is_some())
        .expect("a city");
    session.map.current_location = Some(city);
    session.map.selected_connection = None;
    let mut round =
        start_campaign_round(&content, session, &JobContext::detached()).expect("round");
    let merchant = round
        .info
        .npcs
        .iter()
        .find(|(id, _)| {
            round
                .sim
                .npc_view(*id)
                .is_some_and(|v| v.kind == InteractionType::Store)
        })
        .map(|(id, _)| *id)
        .expect("a merchant");
    let guards: Vec<_> = round
        .info
        .npcs
        .iter()
        .filter(|(_, p)| p.contains("security"))
        .map(|(id, _)| *id)
        .collect();
    eprintln!("{} guards", guards.len());
    assert!(!guards.is_empty(), "a city has guards");
    let me = round.sim.controlled().expect("a controlled character");
    for _ in 0..120 {
        round.sim.tick();
    }
    // Peaceful so far.
    for &g in &guards {
        assert_eq!(round.sim.ai_combat(g), None, "guard {g:?} at peace");
    }
    assert_eq!(round.sim.ai_friendly(merchant, me), Some(true));
    // The player walks up to the merchant and hits it hard.
    let at = round.sim.npc_position(merchant).expect("merchant position");
    round.sim.teleport_character(me, [at[0] - 60.0, at[1]]);
    for _ in 0..10 {
        round.sim.tick();
    }
    round.sim.ai_report_attack(merchant, Some(me), 30.0);
    for _ in 0..180 {
        round.sim.tick();
    }
    let answering: Vec<_> = guards
        .iter()
        .filter_map(|&g| round.sim.ai_combat(g).map(|c| (g, c)))
        .collect();
    eprintln!(
        "merchant: {:?}; guards: {answering:?}",
        round.sim.ai_combat(merchant)
    );
    assert!(round.sim.ai_criminal(me));
    assert!(
        answering.iter().any(
            |(_, (enemy, mode))| *enemy == me && matches!(mode, Mode::Offensive | Mode::Arrest)
        ),
        "a guard goes for the player"
    );
}

/// The notice board (`npc-interactions.md` §6.6, §7.3): the outpost's
/// flyers can only be used while an event waits for that; using them opens
/// the job offer.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_notice_board_offers_a_job() {
    use abyssal_sim::sim::events::{EventUi, Target};
    use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = content();
    let sub = CaseInsensitiveResolver::new()
        .resolve(&install.root.join("Content/Submarines/Humpback.sub"))
        .expect("Humpback")
        .path;
    let scratch = Scratch::new("outpost-notice-board");
    let setup = NewCampaignSetup {
        sub,
        save_path: scratch.0.join("New campaign.save"),
        seed: "abyssal".to_owned(),
        settings: abyssal_config::CampaignSettings::default(),
        appearance: Vec::new(),
        crew: vec![("captain".to_owned(), "Ann".to_owned())],
    };
    let mut session = GameSession::new_campaign(setup, &content, 1).expect("session");
    let city = session
        .map
        .locations
        .iter()
        .position(|l| l.location_type.eq_ignore_ascii_case("city") && l.level.is_some())
        .expect("a city");
    session.map.current_location = Some(city);
    session.map.selected_connection = None;
    let mut round =
        start_campaign_round(&content, session, &JobContext::detached()).expect("round");
    let sim = &mut round.sim;
    eprintln!("active events:");
    for line in sim.event_debug() {
        eprintln!("  {line}");
    }
    let me = sim.controlled().expect("a controlled character");
    sim.start_event("missionevent_clownoutbreak")
        .expect("event");
    for _ in 0..30 {
        sim.tick();
    }
    let boards = sim.event_targets("missionevent_clownoutbreak", "potentialflyers");
    eprintln!("{} usable boards", boards.len());
    let index = |t: &Target| match t {
        Target::Item(e) => sim.world().get::<abyssal_sim::sim::GameId>(*e).map(|g| g.0),
        _ => None,
    };
    let board = boards.iter().find_map(index).expect("a board in a city");
    assert!(sim.item_examinable(board));
    let (r, _) = sim.item_interaction_rects(board).expect("rect");
    let centre = [r[0] + r[2] / 2.0, r[1] - r[3] / 2.0];
    assert!(sim.set_character_input(
        me,
        Some(abyssal_sim::sim::characters::MovementInput::default())
    ));
    sim.teleport_character(me, centre);
    let _ = sim.take_event_ui();
    let mut opened = false;
    for t in 0..180 {
        sim.set_character_cursor(me, Some(centre));
        let mut input = InteractionInput::default();
        if t == 120 {
            assert_eq!(
                sim.interaction(me).and_then(|v| v.focused_item),
                Some(board),
                "the board is focused"
            );
            input.use_key = KeyState {
                held: true,
                hit: true,
            };
        }
        sim.set_interaction_input(me, input);
        sim.tick();
        let ui = sim.take_event_ui();
        if t >= 120 {
            opened |= ui.iter().any(|u| matches!(u, EventUi::Conversation { .. }));
        } else {
            assert!(!sim.event_snapshot().conversation_open, "not before use");
        }
    }
    assert!(opened, "using the board opens the offer");
    assert!(!sim.item_examinable(board), "the offer is taken");
}

/// Idle NPCs walk about the whole outpost, also between its floors
/// (`ai-human.md` §13.2–§13.3).
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn idle_npcs_use_the_ladders() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = content();
    let sub = CaseInsensitiveResolver::new()
        .resolve(&install.root.join("Content/Submarines/Humpback.sub"))
        .expect("Humpback")
        .path;
    let scratch = Scratch::new("outpost-idle");
    let setup = NewCampaignSetup {
        sub,
        save_path: scratch.0.join("New campaign.save"),
        seed: "abyssal".to_owned(),
        settings: abyssal_config::CampaignSettings::default(),
        appearance: Vec::new(),
        crew: vec![("captain".to_owned(), "Ann".to_owned())],
    };
    let mut session = GameSession::new_campaign(setup, &content, 1).expect("session");
    let city = session
        .map
        .locations
        .iter()
        .position(|l| l.location_type.eq_ignore_ascii_case("city") && l.level.is_some())
        .expect("a city");
    session.map.current_location = Some(city);
    session.map.selected_connection = None;
    let mut round =
        start_campaign_round(&content, session, &JobContext::detached()).expect("round");
    let npcs: Vec<_> = round.info.npcs.clone();
    let entity = |sim: &abyssal_sim::Simulation, id| {
        sim.world()
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(id)
    };
    let mut climbed = std::collections::BTreeSet::new();
    let mut rooms: std::collections::BTreeMap<u16, abyssal_core::collections::HashSet<_>> =
        std::collections::BTreeMap::new();
    let minutes = 4;
    for t in 0..60 * 60 * minutes {
        round.sim.tick();
        if t % 15 != 0 {
            continue;
        }
        for (id, _) in &npcs {
            let Some(e) = entity(&round.sim, *id) else {
                continue;
            };
            let w = round.sim.world();
            if let Some(rd) = w.get::<abyssal_sim::sim::characters::Ragdoll>(e) {
                if rd.anim.state.climbing() {
                    climbed.insert(id.0);
                }
                rooms.entry(id.0).or_default().extend(rd.hull);
            }
        }
    }
    let moved = rooms.values().filter(|r| r.len() > 1).count();
    eprintln!(
        "{} NPCs in {minutes} min: {moved} changed rooms, {} used a ladder",
        npcs.len(),
        climbed.len()
    );
    for (id, prefab) in &npcs {
        eprintln!(
            "  {prefab:<28} rooms {:>2} {}",
            rooms.get(&id.0).map_or(0, |r| r.len()),
            if climbed.contains(&id.0) {
                "ladder"
            } else {
                ""
            }
        );
    }
    assert!(!climbed.is_empty(), "nobody used a ladder");
}
