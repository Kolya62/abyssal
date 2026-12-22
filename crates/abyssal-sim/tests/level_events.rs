// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Monster, artifact and malfunction events and the pacing of event sets on
//! hand-written fixtures (`docs/specs/events.md` §4.5, §5, §7, §8, §10,
//! test plan §19 items 5–8 and 10).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::events::{EventContent, EventSource};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::events::EventSpawnContent;
use abyssal_sim::sim::events::level::{Area, EventLevel, LevelPlace, place};
use abyssal_sim::sim::events::round_start::{LevelFacts, RoundEventInput};
use abyssal_sim::sim::level::{LevelInfo, LevelSetup};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

struct MemFs(Vec<(&'static str, &'static str)>);

impl CharacterFs for MemFs {
    fn resolve(&self, _package: usize, raw: &str) -> Option<PathBuf> {
        let wanted = format!("/{}", raw.trim_matches('/')).to_lowercase();
        self.0.iter().find_map(|(path, _)| {
            let lower = path.to_lowercase();
            (lower == wanted || lower.starts_with(&format!("{wanted}/")))
                .then(|| PathBuf::from(&path[..wanted.len()]))
        })
    }

    fn list_files(&self, dir: &Path) -> Vec<PathBuf> {
        self.0
            .iter()
            .map(|(p, _)| PathBuf::from(p))
            .filter(|p| p.parent() == Some(dir))
            .collect()
    }

    fn load(&self, path: &Path) -> Result<Document, String> {
        let text = self
            .0
            .iter()
            .find(|(p, _)| Path::new(p) == path)
            .map(|(_, c)| *c)
            .ok_or("not found")?;
        Document::parse(text).map_err(|e| e.to_string())
    }
}

const FISH: &str = r#"<Character SpeciesName="Fish" humanoid="false" disabledistance="20000">
  <health vitality="100"/><ragdolls folder="default"/><animations folder="default"/>
  <Inventory slots="Any,Any" accessiblewhenalive="false"><Item identifier="roe" amount="2"/></Inventory>
  <ai combatstrength="100"/>
</Character>"#;
const RAGDOLL: &str = r#"<Ragdoll canwalk="false" mainlimb="Torso">
  <collider radius="25" height="60"/><limb id="0" type="Torso" radius="20" density="10"/></Ragdoll>"#;
const SWIM: &str = r#"<FishSwimSlow animationtype="SwimSlow" movementspeed="3" steertorque="20"/>"#;

fn characters() -> Arc<CharacterPrefabs> {
    let files = vec![
        ("/C/Fish/Fish.xml", FISH),
        ("/C/Fish/Ragdolls/FishDefaultRagdoll.xml", RAGDOLL),
        ("/C/Fish/Animations/FishSwimSlow.xml", SWIM),
    ];
    let doc = Document::parse(FISH).expect("species");
    Arc::new(CharacterPrefabs::build(
        &[CharacterFile {
            root: &doc.root,
            priority: 0,
            package: "Test",
            file: "C/Fish/Fish.xml".to_owned(),
            path: PathBuf::from("/C/Fish/Fish.xml"),
            vanilla: false,
        }],
        &MemFs(files),
    ))
}

fn prefabs() -> MapPrefabs {
    let doc = Document::parse(
        r#"<Items><Item identifier="roe" tags="roe"><Sprite texture="a.png" sourcerect="0,0,20,20"/>
             <Body width="20" height="20" density="15"/><Holdable slots="Any"/></Item>
           <Item identifier="idol" tags="idol"><Sprite texture="a.png" sourcerect="0,0,20,20"/>
             <Body width="20" height="20" density="15"/><Holdable slots="Any"/></Item>
           <Item identifier="lamp" tags="lamp" health="100"><Sprite texture="a.png" sourcerect="0,0,20,20"/></Item></Items>"#,
    )
    .expect("items");
    let none = |_: &str| -> Option<PathBuf> { None };
    let p = MapPrefabs::build(&[PrefabFile {
        root: &doc.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Item,
    }]);
    assert!(p.errors.is_empty(), "{:?}", p.errors);
    p
}

/// A 200 000 px long level with the submarine at x = 10 000.
fn sim() -> Simulation {
    let prefabs = prefabs();
    let load = |world: &mut World, xml: &str, at: [f32; 2]| {
        let doc = Document::parse(xml).expect("sub");
        world
            .load_submarine(&doc.root, &prefabs, at)
            .expect("loads")
    };
    let mut world = World::new();
    load(
        &mut world,
        r#"<Submarine name="Sub" type="Player" gameversion="1.15.40.0"><Hull ID="1" rect="-200,200,400,400"/>
           <Item name="" identifier="lamp" ID="2" rect="0,0,20,20" condition="100"/></Submarine>"#,
        [10_000.0, 8000.0],
    );
    load(
        &mut world,
        r#"<Submarine name="Hulk" type="Wreck" gameversion="1.15.40.0" layerhiddenbydefault="nest"><Hull ID="1" rect="-200,200,400,400"/>
           <Item name="" identifier="roe" ID="4" rect="0,0,20,20" condition="100" layer="Nest"/>
           <WayPoint ID="3" x="100" y="0" spawn="Enemy" tags="den"/></Submarine>"#,
        [150_000.0, 8000.0],
    );
    Simulation::with_level(
        &world,
        &prefabs,
        SimOptions::default(),
        Some(LevelSetup {
            info: LevelInfo {
                width: 200_000.0,
                height: 20_000.0,
                params_height: 20_000.0,
                bottom: -5000.0,
                initial_depth: None,
            },
            bodies: &[],
            submarine_slots: &[],
            waypoints: &[],
        }),
    )
}

fn at(x: f32, kind: u32) -> LevelPlace {
    LevelPlace {
        position: [x, 8000.0],
        kind,
        sub: (kind == place::WRECK).then_some(1),
        ruin: None,
        cave: (kind == place::CAVE).then_some(usize::from(x > 100_000.0)),
    }
}

fn level() -> EventLevel {
    let cave = |x: f32| Area {
        min: [x - 1000.0, 7000.0],
        max: [x + 1000.0, 9000.0],
    };
    EventLevel {
        seed: "s".to_owned(),
        start: [[0.0, 8000.0], [-20_000.0, 8000.0]],
        end: [[200_000.0, 8000.0], [220_000.0, 8000.0]],
        places: vec![
            at(5000.0, place::MAIN_PATH),
            at(22_000.0, place::MAIN_PATH),
            at(60_000.0, place::MAIN_PATH),
            at(80_000.0, place::CAVE),
            at(120_000.0, place::CAVE),
            at(150_000.0, place::WRECK),
            LevelPlace {
                position: [100_000.0, -30_000.0],
                ..at(0.0, place::ABYSS)
            },
        ],
        caves: vec![cave(80_000.0), cave(120_000.0)],
        wrecks: vec![(1, false)],
        ..EventLevel::default()
    }
}

/// Starts a round with these event sets.
fn start(sets: &str) -> Simulation {
    let mut sim = sim();
    sim.set_event_level(level());
    let xml = format!("<RandomEvents>{sets}</RandomEvents>");
    let doc = Document::parse(&xml).expect("events");
    let settings = Document::parse(
        r#"<EventManagerSettings><Calm eventcooldown="2" defaulteventthreshold="0.2" eventthresholdincrease="0.01"
             freezedurationwhencrewaway="100"/></EventManagerSettings>"#,
    )
    .expect("settings");
    let source = |root| EventSource {
        root,
        priority: 0,
        package: "Test",
        path: "e.xml",
        core: true,
    };
    let content = EventContent::build(&[source(&doc.root)], &[source(&settings.root)]);
    assert!(content.errors.is_empty(), "{:?}", content.errors);
    sim.set_event_content(
        Arc::new(content),
        None,
        EventSpawnContent {
            characters: Some(characters()),
            outposts: None,
        },
    );
    sim.start_round_events(RoundEventInput {
        level: Some(LevelFacts {
            seed: "s".to_owned(),
            difficulty: 30.0,
            ..LevelFacts::default()
        }),
        ..RoundEventInput::default()
    });
    sim
}

fn run(sim: &mut Simulation, ticks: usize) {
    for _ in 0..ticks {
        sim.tick();
    }
}

fn fish(sim: &Simulation) -> Vec<(EntityId, [f32; 2])> {
    sim.character_briefs()
        .into_iter()
        .map(|b| (b.id, b.position))
        .collect()
}

fn move_to(sim: &mut Simulation, x: f32) {
    let p = sim.physics().submarine_world_position(0).expect("sub");
    sim.move_submarine(0, [x - p[0], 0.0]);
}

/// `LayerAction` (`event-actions.md` §10.10): what a layer hides is not
/// drawn and has no body until an event shows it.
#[test]
fn a_layer_is_switched_on() {
    let script = |action: &str| {
        format!(
            r#"<EventSet identifier="s" allowatstart="true"><ScriptedEvent identifier="e">{action}</ScriptedEvent></EventSet>"#
        )
    };
    let eggs = |sim: &Simulation| {
        let hidden: Vec<EntityId> = sim
            .items_with_tag("roe")
            .into_iter()
            .filter(|&i| sim.hidden_by_layer(i))
            .collect();
        (
            hidden.len(),
            hidden.iter().all(|&i| sim.item_draw_state(i).is_none()),
        )
    };
    let mut sim = start(&script(
        r#"<LayerAction layer="nest" enabled="true" submarinetype="player"/>"#,
    ));
    run(&mut sim, 5);
    assert_eq!(eggs(&sim), (1, true), "another kind of submarine");
    let mut sim = start(&script(r#"<LayerAction layer="NEST" enabled="true"/>"#));
    assert_eq!(eggs(&sim), (1, true));
    run(&mut sim, 5);
    assert_eq!(eggs(&sim).0, 0);
    let shown = sim.item_draw_states();
    let egg = shown.iter().find(|i| i.sub == 1).expect("drawn");
    assert!(egg.body.is_some(), "it lies there: {egg:?}");
}

/// The creatures exist from the first tick with their belongings, but take
/// part only when the event lets them in: on the path, ahead of the
/// submarine, outside its sonar.
#[test]
fn creatures_wait_and_come_in_ahead() {
    let mut sim = start(
        r#"<EventSet identifier="r" allowatstart="true"><MonsterEvent characterfile="Fish"
             amount="3" spawntype="MainPath" scatter="100" delaybetweenspawns="0.1"/></EventSet>"#,
    );
    run(&mut sim, 1);
    let plan = sim.event_plan();
    let monsters = plan[0].2.clone();
    assert_eq!(monsters.len(), 3);
    assert!(monsters.windows(2).all(|w| w[0] < w[1]));
    assert!(monsters.iter().all(|m| sim.is_held(*m)));
    assert!(fish(&sim).is_empty(), "nobody sees them");
    assert_eq!(sim.carried_items(monsters[0]).len(), 2, "what they carry");
    run(&mut sim, 30);
    let here = fish(&sim);
    assert_eq!(here.len(), 3);
    for (_, p) in &here {
        // 5000 is behind and in sonar range, 60000 farther away.
        assert!((p[0] - 22_000.0).abs() < 400.0, "{p:?}");
    }
    // They are gone when nobody is near, and their corpses go.
    move_to(&mut sim, 60_000.0);
    run(&mut sim, 2);
    let enabled = |sim: &Simulation, m| sim.character(m).is_some_and(|c| c.0.enabled);
    assert!(monsters.iter().all(|m| !enabled(&sim, *m)));
    let roe = sim.carried_items(monsters[0]);
    sim.kill_character(monsters[0]);
    run(&mut sim, 2);
    assert!(sim.character(monsters[0]).is_none());
    assert!(roe.iter().all(|i| sim.mission_item(*i).is_none()));
    move_to(&mut sim, 30_000.0);
    run(&mut sim, 2);
    assert!(enabled(&sim, monsters[1]));
}

/// One pack per cave, each in its own cave, when the submarine is near.
#[test]
fn every_cave_gets_its_own() {
    let mut sim = start(
        r#"<EventSet identifier="r" allowatstart="true" percave="true"><MonsterEvent characterfile="Fish"
             spawntype="Cave" scatter="0"/></EventSet>"#,
    );
    run(&mut sim, 30);
    assert_eq!(sim.event_plan().len(), 2);
    assert!(fish(&sim).is_empty(), "too far away");
    move_to(&mut sim, 74_000.0);
    run(&mut sim, 10);
    let here = fish(&sim);
    assert_eq!(here.len(), 1);
    assert!((here[0].1[0] - 80_000.0).abs() < 200.0);
    move_to(&mut sim, 114_000.0);
    run(&mut sim, 10);
    assert!(
        fish(&sim)
            .iter()
            .any(|f| (f.1[0] - 120_000.0).abs() < 200.0)
    );
}

/// In a wreck they come in at a spawn point with the tag, not before the
/// submarine's eyes; without such a point the event is over.
#[test]
fn a_wreck_needs_its_spawn_point() {
    let set = |tag: &str| {
        format!(
            r#"<EventSet identifier="r" allowatstart="true" perwreck="true"><MonsterEvent characterfile="Fish"
                 spawntype="Wreck" spawnpointtag="{tag}" spawndistance="1000000"/></EventSet>"#
        )
    };
    let mut sim = start(&set("den"));
    run(&mut sim, 3);
    // Nothing blocks the view in this wreck: it waits.
    assert!(sim.event_debug()[0].contains("waiting"));
    let mut sim = start(&set("lair"));
    run(&mut sim, 3);
    assert!(sim.event_debug()[0].contains("disallowed"));
}

/// Abyss creatures wait until the submarine is below the level.
#[test]
fn the_abyss_waits() {
    let mut sim = start(
        r#"<EventSet identifier="r" allowatstart="true"><MonsterEvent characterfile="Fish"
             spawntype="Abyss" scatter="0"/></EventSet>"#,
    );
    run(&mut sim, 30);
    assert!(fish(&sim).is_empty());
    sim.move_submarine(0, [0.0, -9000.0]);
    run(&mut sim, 5);
    assert_eq!(fish(&sim).len(), 1);
}

/// Sets start in turn: one waits for the ends of the level, one for the
/// distance or the time, and all for the cooldown.
#[test]
fn sets_wait_for_their_turn() {
    let set = |id: &str, attrs: &str| {
        format!(
            r#"<EventSet identifier="{id}" {attrs}><MonsterEvent characterfile="Fish" minamount="0" maxamount="0"
                 spawntype="MainPath"/></EventSet>"#
        )
    };
    let xml = format!(
        r#"<EventSet identifier="r" allowatstart="true">{}{}{}</EventSet>"#,
        set("far", r#"mindistancetraveled="0.3" minmissiontime="1000""#),
        set("timed", r#"mindistancetraveled="1" minmissiontime="1""#),
        set("inland", r#"allowatstart="false""#),
    );
    let mut sim = start(&xml);
    let pending = |sim: &Simulation| sim.event_round_debug().0;
    // At x = 10 000 the submarine is 100 m from the way in: far enough.
    run(&mut sim, 1);
    assert_eq!(pending(&sim), ["far", "timed"]);
    assert!((sim.event_pacing()[1] - 2.0).abs() < 1e-3, "the cooldown");
    // One second is over, but the cooldown is not.
    run(&mut sim, 90);
    assert_eq!(pending(&sim), ["far", "timed"]);
    run(&mut sim, 40);
    assert_eq!(pending(&sim), ["far"]);
    move_to(&mut sim, 100_000.0);
    run(&mut sim, 400);
    assert!((sim.event_pacing()[2] - 0.5).abs() < 0.01);
    assert!(pending(&sim).is_empty());

    // A set that may not start at the ends waits for 50 m.
    let mut sim = start(&set("inland", ""));
    move_to(&mut sim, 4000.0);
    run(&mut sim, 5);
    assert_eq!(pending(&sim), ["inland"]);
    move_to(&mut sim, 5100.0);
    run(&mut sim, 5);
    assert!(pending(&sim).is_empty());
}

/// Dead creatures bring the set back after its reset time with new ones; a
/// limit per level counts the living and the dead.
#[test]
fn sets_come_back_and_limits_hold() {
    let mut sim = start(
        r#"<EventSet identifier="r" allowatstart="true" resettime="1"><MonsterEvent characterfile="Fish"
             spawntype="MainPath" scatter="0" triggereventcooldown="false"/></EventSet>"#,
    );
    run(&mut sim, 10);
    let first = fish(&sim)[0].0;
    sim.kill_character(first);
    run(&mut sim, 50);
    assert_eq!(fish(&sim).len(), 1, "the reset time runs");
    run(&mut sim, 30);
    let now = fish(&sim);
    assert_eq!(now.len(), 2, "{now:?}");
    assert_ne!(now[1].0, first);

    let mut sim = start(
        r#"<EventSet identifier="r" allowatstart="true"><MonsterEvent characterfile="Fish"
             spawntype="MainPath" maxamountperlevel="1"/><MonsterEvent characterfile="Fish"
             spawntype="MainPath" maxamountperlevel="1"/></EventSet>"#,
    );
    run(&mut sim, 10);
    // Both chose their place before either came in: only a later event
    // sees the first one's creature.
    assert_eq!(fish(&sim).len(), 2);
    let id = sim.event_plan()[0].1.identifier.clone();
    sim.start_event(&id).expect("event");
    run(&mut sim, 10);
    assert_eq!(fish(&sim).len(), 2);
    assert!(
        sim.event_debug()
            .last()
            .is_some_and(|l| l.contains("disallowed"))
    );
}

/// An artifact appears in the level; a failing device breaks slowly.
#[test]
fn artifacts_and_malfunctions() {
    let mut sim = start(
        r#"<EventSet identifier="r" allowatstart="true"><ArtifactEvent itemidentifier="idol"/>
             <MalfunctionEvent minitemamount="1" maxitemamount="2" decreaseconditionamount="60" duration="1"
               itemidentifiers="lamp"/></EventSet>"#,
    );
    let prefab = |sim: &Simulation, tag: &str| {
        sim.items_with_tag(tag)
            .into_iter()
            .map(|i| (i, sim.mission_item(i).map_or(0.0, |s| s.condition)))
            .collect::<Vec<_>>()
    };
    assert!(prefab(&sim, "idol").is_empty());
    run(&mut sim, 30);
    assert_eq!(prefab(&sim, "idol").len(), 1);
    let half = prefab(&sim, "lamp")[0].1;
    assert!((60.0..80.0).contains(&half), "{half}");
    run(&mut sim, 60);
    let done = prefab(&sim, "lamp")[0].1;
    assert!((done - 40.0).abs() < 2.0, "{done}");
}

/// What the round leaves behind (§8).
#[test]
fn the_record_of_a_round() {
    let mut sim = start(
        r#"<EventSet identifier="r" allowatstart="true" exhaustible="true">
             <ScriptedEvent identifier="talk"><WaitAction time="0.1"/></ScriptedEvent>
             <EventSet identifier="late" minmissiontime="1000" mindistancetraveled="2">
               <ScriptedEvent identifier="never"><WaitAction time="0.1"/></ScriptedEvent></EventSet></EventSet>"#,
    );
    run(&mut sim, 30);
    let r = sim.event_record();
    assert_eq!(r.finished, ["talk"]);
    assert_eq!(
        (&r.finished_sets[..], &r.exhausted[..]),
        (&["r".to_owned()][..], &["r".to_owned()][..])
    );
    assert_eq!(r.selected, ["talk", "never"]);
}
