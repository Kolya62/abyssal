// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The vanilla tutorial events (`docs/specs/tutorial-runtime.md` §3.3):
//! every one of the 148 events of `TutorialEvents.xml` loads; per event,
//! the action types Abyssal does not run yet and the conditional and
//! status-effect properties that no entity of the tutorial submarines can
//! read are reported; `tutorial_basic_1` starts on the Basics submarines.
//! Ignored by default; run with `ABYSSAL_GAME_DIR=<install> cargo test
//! --release -p abyssal-sim --test events_install -- --ignored --nocapture`.

use abyssal_core::collections::HashMap;
use std::collections::BTreeMap;
use std::sync::Arc;

use abyssal_content::events::actions::{ActionKind, Check};
use abyssal_content::events::{ActionDef, ActionSupport, EventContent};
use abyssal_content::status_effects::{Comparison, ConditionKind};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::events::EventSpawnContent;
use abyssal_sim::{SimOptions, Simulation, World};

struct Loaded {
    prefabs: abyssal_content::prefabs::MapPrefabs,
    events: Arc<EventContent>,
    afflictions: abyssal_content::afflictions::AfflictionPrefabs,
    characters: abyssal_content::characters::CharacterPrefabs,
    crew: abyssal_content::jobs::CrewContent,
    outposts: abyssal_content::outposts::OutpostContent,
}

fn load(install: &GameInstall) -> Loaded {
    let discovery = abyssal_content::discover(install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| {
            matches!(
                p.origin,
                abyssal_content::PackageOrigin::Vanilla | abyssal_content::PackageOrigin::Dlc
            )
        })
        .cloned()
        .collect();
    shipped.sort_by_key(|p| !p.is_core);
    let resolver = CaseInsensitiveResolver::new();
    let reports = abyssal_content::load_package_files(
        &shipped,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let characters = abyssal_content::characters::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let crew = abyssal_content::jobs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
        &characters,
    );
    Loaded {
        prefabs: abyssal_content::prefabs::build_from_reports(
            &shipped,
            &reports,
            &discovery.packages,
            &install.root,
            &resolver,
        ),
        events: Arc::new(abyssal_content::events::build_from_reports(
            &shipped, &reports,
        )),
        afflictions: abyssal_content::afflictions::build_from_reports(&reports),
        outposts: abyssal_content::outposts::build_from_reports(&reports),
        characters,
        crew,
    }
}

/// The tutorial event identifiers in file order.
fn tutorial_ids(install: &GameInstall) -> Vec<String> {
    let resolver = CaseInsensitiveResolver::new();
    let path = resolver
        .resolve(&install.root.join("Content/Tutorials/TutorialEvents.xml"))
        .expect("TutorialEvents.xml")
        .path;
    let doc = abyssal_xml::Document::parse_bytes(&std::fs::read(path).expect("read")).expect("xml");
    let mut out = Vec::new();
    fn walk(el: &abyssal_xml::Element, out: &mut Vec<String>) {
        if el.is("scriptedevent") {
            out.push(el.attr("identifier").unwrap_or("").to_owned());
            return;
        }
        for c in &el.children {
            walk(c, out);
        }
    }
    walk(&doc.root, &mut out);
    out
}

fn sim_with(l: &Loaded, install: &GameInstall, subs: &[&str]) -> Simulation {
    let resolver = CaseInsensitiveResolver::new();
    let mut world = World::new();
    for (i, s) in subs.iter().enumerate() {
        let path = resolver.resolve(&install.root.join(s)).expect("sub").path;
        let doc = abyssal_formats::sub_file::read_submarine_file(&path).expect("readable");
        world
            .load_submarine(&doc.root, &l.prefabs, [i as f32 * 20000.0, 0.0])
            .expect("loads");
    }
    let mut sim = Simulation::new(&world, &l.prefabs, SimOptions::default());
    sim.set_crew_content(Arc::new(l.crew.clone()), false, false);
    sim.init_test_crew(&l.characters, 0);
    sim.set_event_content(
        Arc::clone(&l.events),
        None,
        EventSpawnContent {
            characters: Some(Arc::new(l.characters.clone())),
            outposts: Some(Arc::new(l.outposts.clone())),
        },
    );
    sim
}

#[derive(Default)]
struct Uses {
    unsupported: Vec<String>,
    conditionals: Vec<String>,
    written: Vec<String>,
}

fn comparisons(list: &[Comparison], out: &mut Vec<String>) {
    for c in list {
        if c.kind == ConditionKind::PropertyValueOrAffliction {
            out.push(c.name.clone());
        }
    }
}

fn collect(actions: &[Arc<ActionDef>], u: &mut Uses) {
    let mut all = Vec::new();
    for a in actions {
        a.walk(1, &mut all);
    }
    for (a, _) in all {
        if a.support() == ActionSupport::Unsupported {
            u.unsupported.push(a.name.clone());
        }
        match &a.kind {
            ActionKind::Binary { check, .. } => match check {
                Check::Conditional { conditionals, .. } => {
                    comparisons(conditionals, &mut u.conditionals)
                }
                Check::Item(d) => comparisons(&d.conditionals, &mut u.conditionals),
                Check::CountTargets(d) => comparisons(&d.conditionals, &mut u.conditionals),
                _ => {}
            },
            ActionKind::StatusEffect { effects, .. } => {
                for e in effects {
                    comparisons(&e.conditionals, &mut u.conditionals);
                    // `setvalue` and `targetitemcomponent` are classified as
                    // property writes too (status-effects.md §2.4) but no
                    // target has such a property: not a gap.
                    u.written.extend(
                        e.property_effects
                            .iter()
                            .map(|p| p.name.clone())
                            .filter(|n| n != "setvalue" && n != "targetitemcomponent"),
                    );
                }
            }
            ActionKind::OnRoundEnd { group } => collect(group, u),
            _ => {}
        }
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn tutorial_events_report() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR to a game install");
    let l = load(&install);
    let ids = tutorial_ids(&install);
    assert_eq!(
        ids.len(),
        148,
        "TutorialEvents.xml defines 148 scripted events"
    );
    let basics = sim_with(
        &l,
        &install,
        &[
            "Content/Submarines/Selkie.sub",
            "Content/Tutorials/BasicsTutorial.sub",
        ],
    );
    let roles = sim_with(
        &l,
        &install,
        &[
            "Content/Tutorials/Dugong_Tutorial.sub",
            "Content/Tutorials/TutorialOutpost.sub",
        ],
    );
    let mut readable: HashMap<String, bool> = HashMap::default();
    let mut readable_on = |name: &str| -> bool {
        *readable.entry(name.to_owned()).or_insert_with(|| {
            l.afflictions.get(name).is_some()
                || basics.property_readable_somewhere(name)
                || roles.property_readable_somewhere(name)
        })
    };
    let mut totals: BTreeMap<String, usize> = BTreeMap::new();
    let mut clean = 0;
    for id in &ids {
        let prefab = l
            .events
            .prefab(id)
            .unwrap_or_else(|| panic!("event {id} missing"));
        let def = prefab.scripted().expect("scripted");
        let mut u = Uses::default();
        collect(&def.actions, &mut u);
        if let Some(r) = &def.on_round_end
            && let ActionKind::OnRoundEnd { group } = &r.kind
        {
            collect(group, &mut u);
        }
        let mut gaps: Vec<String> = u
            .unsupported
            .iter()
            .map(|n| format!("action {n}"))
            .collect();
        for n in &u.conditionals {
            if !readable_on(n) {
                gaps.push(format!("reads {n}"));
            }
        }
        for n in &u.written {
            if !readable_on(n) {
                gaps.push(format!("writes {n}"));
            }
        }
        gaps.sort();
        gaps.dedup();
        if gaps.is_empty() {
            clean += 1;
        } else {
            eprintln!("{id}: {}", gaps.join(", "));
            for g in gaps {
                *totals.entry(g).or_default() += 1;
            }
        }
    }
    eprintln!("{clean} of {} tutorial events have no known gap", ids.len());
    eprintln!("gaps over all tutorial events (events using it):");
    for (g, n) in &totals {
        eprintln!("  {g}: {n}");
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn basics_tutorial_starts() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR to a game install");
    let l = load(&install);
    let mut sim = sim_with(
        &l,
        &install,
        &[
            "Content/Submarines/Selkie.sub",
            "Content/Tutorials/BasicsTutorial.sub",
        ],
    );
    sim.start_event("tutorial_basic_1").expect("starts");
    let mut ui = Vec::new();
    for _ in 0..240 {
        sim.tick();
        ui.extend(sim.take_event_ui());
    }
    for line in sim.event_debug() {
        eprintln!("{line}");
    }
    for u in &ui {
        eprintln!("{u:?}");
    }
    // The instructor spawned (tag) and the first conversation opened.
    assert!(
        ui.iter()
            .any(|u| matches!(u, abyssal_sim::sim::events::EventUi::Conversation { .. })),
        "no conversation: {:?}",
        sim.event_debug()
    );
}

/// Regression guard for a reported freeze while viewing the tutorial
/// (2026-12-21; not reproduced): the Basics tutorial runs two minutes of
/// game time with every conversation answered, and no tick takes long (an
/// action loop without a wait would hang here or blow the per-tick limit).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn basics_tutorial_runs_two_minutes_without_stalling() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR to a game install");
    let l = load(&install);
    let mut sim = sim_with(&l, &install, &["Content/Tutorials/BasicsTutorial.sub"]);
    sim.start_event("tutorial_basic_1").expect("starts");
    let mut answered = 0;
    let mut slowest = std::time::Duration::ZERO;
    for _ in 0..7200 {
        let t = std::time::Instant::now();
        sim.tick();
        slowest = slowest.max(t.elapsed());
        for u in sim.take_event_ui() {
            if let abyssal_sim::sim::events::EventUi::Conversation { id, .. } = u {
                sim.event_conversation_response(id, 0);
                answered += 1;
            }
        }
    }
    assert!(answered >= 4, "the instructor's dialog was answered");
    assert!(
        slowest < std::time::Duration::from_secs(1),
        "a tick took {slowest:?}"
    );
}

/// Writing on the wall of a ruin starts its event and is its target.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn alien_writing_starts_its_event() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR to a game install");
    let l = load(&install);
    let mut sim = sim_with(&l, &install, &["Content/Tutorials/BasicsTutorial.sub"]);
    let item = sim
        .spawn_item_at("alienwriting_alienwriting2", [0.0, 0.0], Some(0))
        .expect("the writing");
    for _ in 0..30 {
        sim.tick();
    }
    assert!(sim.event_state("alienwriting2").is_some());
    let targets = sim.event_targets("alienwriting2", "alienwriting2");
    assert_eq!(targets.len(), 1, "item {}", item.0);
}
