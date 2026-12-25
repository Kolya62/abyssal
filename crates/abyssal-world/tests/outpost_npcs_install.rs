// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Outpost NPCs in a New Game round on the install
//! (`docs/specs/outpost-generation.md` §18, `docs/specs/npc-interactions.md`
//! §15 install tests, `docs/specs/events.md` §4): the start outpost gets its
//! NPCs (a merchant whose store exists at the location, the HR manager and
//! others), deterministically; the outpost's event sets are selected; using
//! the merchant offers its store. The save goes to a temporary folder. Run
//! with `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-world
//! --test outpost_npcs_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr, clippy::unwrap_used)]

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::PackageOrigin;
use abyssal_l10n::{TextFile, TextStore};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::npcs::InteractionType;
use abyssal_world::flow::JobContext;
use abyssal_world::map::MapContent;
use abyssal_world::round::{BuiltRound, RoundContent, RoundTexts, start_campaign_round};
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

fn round(content: &RoundContent, run: usize) -> (BuiltRound, Scratch) {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let sub = CaseInsensitiveResolver::new()
        .resolve(&install.root.join("Content/Submarines/Humpback.sub"))
        .expect("Humpback")
        .path;
    let scratch = Scratch::new(&format!("outpost-npcs-{run}"));
    let setup = NewCampaignSetup {
        sub,
        save_path: scratch.0.join("New campaign.save"),
        seed: "abyssal".to_owned(),
        settings: abyssal_config::CampaignSettings::default(),
        appearance: Vec::new(),
        crew: vec![
            ("captain".to_owned(), "Ann".to_owned()),
            ("engineer".to_owned(), "Bo".to_owned()),
        ],
    };
    let session = GameSession::new_campaign(setup, content, 1).expect("session");
    let round = start_campaign_round(content, session, &JobContext::detached()).expect("round");
    (round, scratch)
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_new_game_outpost_has_its_merchant_and_npcs() {
    let content = content();
    let mut prints = Vec::new();
    for run in 0..2 {
        let (mut round, _scratch) = round(&content, run);
        assert!(
            round.info.friendly_outpost,
            "the first round is at an outpost"
        );
        let npcs = round.info.npcs.clone();
        {
            let session = round.session.as_ref().expect("session");
            let loc = &session.map.locations[session.map.current_location.unwrap()];
            eprintln!(
                "location {} ({}), population {} / {}, outpost {:?}, issues {:?}",
                loc.display_name,
                loc.location_type,
                loc.initial_population,
                loc.base_population,
                round.level.start_outpost_record().map(|r| r.params.clone()),
                round.info.issues
            );
        }
        eprintln!("{} NPCs:", npcs.len());
        let mut print = Vec::new();
        for (id, prefab) in &npcs {
            let info = round.sim.character_info(*id).expect("info");
            let v = round.sim.npc_view(*id).expect("view");
            eprintln!(
                "  {prefab:<28} {:<24} {:?} {} at {:?}",
                info.name,
                v.kind,
                v.merchant,
                round.sim.npc_position(*id)
            );
            print.push((prefab.clone(), info.name.clone(), v.kind));
        }
        // The first outpost is the tutorial outpost (`tutorialoutpost`: a
        // merchant, a manager, commoners, security).
        assert!(
            npcs.len() >= 4,
            "an outpost has its merchant and other NPCs"
        );
        assert!(
            npcs.iter().any(|(_, p)| p.starts_with("outpostmanager")),
            "a manager"
        );
        let merchant = npcs
            .iter()
            .map(|(id, _)| *id)
            .find(|id| {
                round
                    .sim
                    .npc_view(*id)
                    .is_some_and(|v| v.kind == InteractionType::Store)
            })
            .expect("a merchant");
        let key = round.sim.npc_view(merchant).unwrap().merchant;
        // The merchant's store exists at the start location.
        let session = round.session.as_ref().expect("session");
        let loc = &session.map.locations[session.map.current_location.unwrap()];
        assert!(
            loc.stores.get(&key).is_some(),
            "store {key} at {}",
            loc.display_name
        );
        assert!(loc.base_population >= npcs.len() as i32 - 1);
        let full_outpost = !loc.location_type.eq_ignore_ascii_case("tutorialoutpost");
        for kind in [InteractionType::Crew, InteractionType::MedicalClinic] {
            if !full_outpost {
                break;
            }
            assert!(
                npcs.iter()
                    .any(|(id, _)| round.sim.npc_view(*id).is_some_and(|v| v.kind == kind)),
                "{kind:?} NPC"
            );
        }
        // The outpost's event sets were selected.
        let (pending, active) = round.sim.event_round_debug();
        eprintln!("event sets {pending:?}, active {active:?}");
        // The first outpost forces its own set (`ForceAtVisitedNr`).
        assert!(!pending.is_empty() || !active.is_empty(), "outpost events");
        // A few seconds: the NPCs stand and the mission events start.
        for _ in 0..300 {
            round.sim.tick();
        }
        let (pending, active) = round.sim.event_round_debug();
        eprintln!("after 5 s: sets {pending:?}, active {active:?}");
        let talk: Vec<String> = npcs
            .iter()
            .filter(|(id, _)| {
                round
                    .sim
                    .npc_view(*id)
                    .is_some_and(|v| v.kind == InteractionType::Talk)
            })
            .map(|(_, p)| p.clone())
            .collect();
        eprintln!("offering Talk: {talk:?}");
        // The merchant is still a merchant and can be used by the crew.
        let me = round.info.controlled.expect("controlled");
        let v = round.sim.npc_view(merchant).expect("merchant");
        assert!(v.allowed && v.available, "{v:?}");
        let to_merchant = round.sim.npc_position(merchant).expect("pos");
        round
            .sim
            .teleport_character(me, [to_merchant[0] + 60.0, to_merchant[1]]);
        assert_eq!(
            round.sim.npc_interact(merchant, me),
            Some(InteractionType::Store)
        );
        prints.push(print);
    }
    assert_eq!(prints[0], prints[1], "the same NPCs from the same seed");
}

/// A city start location (the session moved there before the round): the
/// full service set of `npc-interactions.md` §10.1.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_city_outpost_has_every_service() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = content();
    let sub = CaseInsensitiveResolver::new()
        .resolve(&install.root.join("Content/Submarines/Humpback.sub"))
        .expect("Humpback")
        .path;
    let scratch = Scratch::new("outpost-npcs-city");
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
    // The on-load save of this test goes to the scratch folder.
    let mut round =
        start_campaign_round(&content, session, &JobContext::detached()).expect("round");
    // `ABYSSAL_NPC_SAVE_OUT=<file>`: keep a copy of the on-load save (a city
    // start for screenshots of the markers).
    if let Some(out) = std::env::var_os("ABYSSAL_NPC_SAVE_OUT") {
        std::fs::copy(scratch.0.join("New campaign.save"), &out).expect("copy the save");
    }
    let kinds: Vec<(String, InteractionType)> = round
        .info
        .npcs
        .iter()
        .map(|(id, p)| (p.clone(), round.sim.npc_view(*id).expect("view").kind))
        .collect();
    eprintln!("{} NPCs: {kinds:?}", kinds.len());
    for kind in [
        InteractionType::Store,
        InteractionType::Crew,
        InteractionType::Upgrade,
        InteractionType::PurchaseSub,
        InteractionType::MedicalClinic,
    ] {
        assert!(kinds.iter().any(|(_, k)| *k == kind), "{kind:?}");
    }
    for _ in 0..600 {
        round.sim.tick();
    }
    let (pending, active) = round.sim.event_round_debug();
    eprintln!("after 10 s: sets {pending:?}, active {active:?}");
    let talk: Vec<&String> = round
        .info
        .npcs
        .iter()
        .filter(|(id, _)| {
            round
                .sim
                .npc_view(*id)
                .is_some_and(|v| v.kind == InteractionType::Talk)
        })
        .map(|(_, p)| p)
        .collect();
    eprintln!("offering Talk: {talk:?}");
}

/// The outpost powers up at the end of level generation
/// (`outpost-generation.md` §17): its reactor runs with automatic
/// temperature from the first tick, the player's reactor stays as saved;
/// in a friendly outpost level nothing wears (`repair.md` §4.1).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn outpost_is_powered_from_the_first_tick() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = content();
    let sub = CaseInsensitiveResolver::new()
        .resolve(&install.root.join("Content/Submarines/Humpback.sub"))
        .expect("Humpback")
        .path;
    let scratch = Scratch::new("outpost-power");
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
    let round = start_campaign_round(&content, session, &JobContext::detached()).expect("round");
    let outpost = round.level.start_outpost.expect("a start outpost");
    let world = round.sim.world();
    let mut q = world
        .try_query::<(
            &abyssal_sim::sim::SubIndex,
            &abyssal_sim::sim::machines::reactor::ReactorState,
        )>()
        .expect("reactors");
    let mut outpost_reactors = 0;
    for (s, r) in q.iter(world) {
        if s.0 == outpost {
            outpost_reactors += 1;
            assert!(r.power_on && r.auto_temp, "outpost reactor switched on");
            assert!(r.fission_rate() > 0.0, "outpost reactor warmed up");
        } else {
            assert!(!r.power_on, "the Humpback's reactor stays off as saved");
        }
    }
    assert!(outpost_reactors > 0);
    assert!(round.sim.repair_config().friendly_outpost);
    // Lights from the first tick: (lit, all) per sub.
    let mut subs = std::collections::BTreeMap::<usize, (usize, usize)>::new();
    let mut ids = world
        .try_query::<(&abyssal_sim::sim::GameId, &abyssal_sim::sim::SubIndex)>()
        .expect("ids");
    let sub_of: abyssal_core::collections::HashMap<_, _> =
        ids.iter(world).map(|(id, s)| (id.0, s.0)).collect();
    for l in round.sim.item_lights() {
        let Some(&s) = sub_of.get(&l.item) else {
            continue;
        };
        let e = subs.entry(s).or_default();
        e.1 += 1;
        if l.enabled && l.brightness > 0.1 {
            e.0 += 1;
        }
    }
    eprintln!("lights per sub (lit, all): {subs:?}; outpost {outpost}");
    let (lit, all) = subs[&outpost];
    assert!(
        lit * 10 >= all * 8,
        "outpost lit from the start: {lit} of {all}"
    );
}

/// `ai-objectives.md` §17.4: the outpost's people refuel things from their
/// own stock. None of them comes aboard the docked submarine, and nothing
/// of it ends up with them (reported from play 2026-12-22).
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_people_leave_the_players_things_alone() {
    let content = content();
    let (mut r, _scratch) = round(&content, 9);
    let main = r.info.main_sub;
    let people: Vec<_> = r
        .sim
        .character_briefs()
        .into_iter()
        .filter(|b| b.team == abyssal_content::jobs::Team::FriendlyNpc)
        .map(|b| b.id)
        .collect();
    assert!(people.len() > 3, "{} people", people.len());
    let sub = |r: &BuiltRound, id| r.sim.member_state(id).and_then(|m| m.sub);
    assert!(people.iter().all(|&p| sub(&r, p) != Some(main)));
    // Without anything fresh at home they look around.
    let mut spent = 0;
    for tag in [
        "oxygensource",
        "weldingfuel",
        "weldingtoolfuel",
        "mobilebattery",
        "reactorfuel",
    ] {
        for i in r.sim.items_with_tag(tag) {
            if r.sim.submarine_of_item(i).is_some_and(|s| s != main) {
                assert!(r.sim.set_item_condition(i, 0.0));
                spent += 1;
            }
        }
    }
    eprintln!("{spent} things are used up, {} people", people.len());
    assert!(spent > 0);
    for second in 0..150 {
        for _ in 0..60 {
            r.sim.tick();
        }
        for &p in &people {
            assert_ne!(
                sub(&r, p),
                Some(main),
                "{second} s: {} comes aboard: {}",
                r.sim.member_state(p).map(|m| m.name).unwrap_or_default(),
                r.sim.ai_debug(p)
            );
        }
    }
}

/// `ai-human.md` §13.2 step 8: a resident who was washed aboard the docked
/// submarine does not stay there to idle but goes home (reported from play
/// 2026-12-22: an outpost under water).
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_resident_goes_home_from_the_players_submarine() {
    let content = content();
    let (mut r, _scratch) = round(&content, 9);
    let main = r.info.main_sub;
    let sub = |r: &BuiltRound, id| r.sim.member_state(id).and_then(|m| m.sub);
    let guest = r
        .sim
        .character_briefs()
        .into_iter()
        .filter(|b| b.team == abyssal_content::jobs::Team::FriendlyNpc)
        .map(|b| b.id)
        .find(|&p| {
            r.sim
                .member_state(p)
                .is_some_and(|m| m.job.as_deref() == Some("mechanic"))
        })
        .expect("a mechanic");
    let home = sub(&r, guest);
    let point = r
        .sim
        .waypoints()
        .iter()
        .find(|p| p.sub == main)
        .cloned()
        .expect("a point aboard");
    let at = r.sim.spawn_point_position(&point);
    assert!(r.sim.teleport_character(guest, at));
    r.sim.tick();
    assert_eq!(sub(&r, guest), Some(main));
    for second in 0..180 {
        for _ in 0..60 {
            r.sim.tick();
        }
        if sub(&r, guest) == home {
            eprintln!("home after {second} s");
            return;
        }
    }
    panic!("still aboard: {}", r.sim.ai_debug(guest));
}

/// `ai-objectives.md` §11.2 (user decision 2026-12-22): a resident aboard
/// the player's submarine finds none of its things to use; with the
/// original's rule it does. At home and for the crew nothing changes.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_resident_aboard_finds_nothing_to_take() {
    let content = content();
    let (mut r, _scratch) = round(&content, 9);
    let main = r.info.main_sub;
    let briefs = r.sim.character_briefs();
    let mechanic = |b: &&abyssal_sim::sim::campaign::CharacterBrief| {
        r.sim
            .member_state(b.id)
            .is_some_and(|m| m.job.as_deref() == Some("mechanic"))
    };
    let resident = |b: &&abyssal_sim::sim::campaign::CharacterBrief| {
        b.team == abyssal_content::jobs::Team::FriendlyNpc
    };
    let guest = briefs
        .iter()
        .filter(resident)
        .find(mechanic)
        .expect("a mechanic")
        .id;
    let own = briefs.iter().find(|b| !resident(b)).expect("a crew").id;
    let tags = ["diving", "oxygensource", "weapon", "weldingequipment"];
    let finds = |r: &mut BuiltRound, who| {
        tags.map(|t| r.sim.ai_find_item(who, t))
            .into_iter()
            .flatten()
            .count()
    };
    // The bots get their minds in the first updates.
    for _ in 0..60 {
        r.sim.tick();
    }
    assert!(finds(&mut r, guest) > 0, "nothing to use at home");
    let point = r
        .sim
        .waypoints()
        .iter()
        .find(|p| p.sub == main)
        .cloned()
        .expect("a point aboard");
    let at = r.sim.spawn_point_position(&point);
    assert!(r.sim.teleport_character(guest, at));
    assert!(r.sim.teleport_character(own, at));
    r.sim.tick();
    assert_eq!(r.sim.member_state(guest).and_then(|m| m.sub), Some(main));
    assert_eq!(finds(&mut r, guest), 0, "aboard the player's submarine");
    assert!(finds(&mut r, own) > 0, "the crew finds its things");
    r.sim.set_dwellers_leave_players_items(false);
    assert!(finds(&mut r, guest) > 0, "the original's rule");
}
