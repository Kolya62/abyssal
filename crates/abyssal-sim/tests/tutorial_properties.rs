// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The properties the vanilla tutorials read and write
//! (`docs/specs/tutorial-runtime.md` §3.3), through the real path: event
//! conditionals and status effects on hand-written items and a character.
//! Character job tests and `Anim`; item `WorldPositionX`; docking
//! `AnotherPortInProximity`, `AtEndExit`; sonar `CurrentMode`,
//! `UseDirectionalPing`, `UseAutoDocking`; water detector `WaterDetected`;
//! reactor `IsInfographicVisible`, `TriggerInfographic`; fabricator
//! `SelectedItemIdentifier`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::events::{EventContent, EventSource};
use abyssal_content::jobs::{CrewContent, JobsFile, Team};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::events::{EventSpawnContent, MetaValue};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

/// In-memory character files; lookups ignore case.
struct MemFs(Vec<(String, String)>);

impl CharacterFs for MemFs {
    fn resolve(&self, _package: usize, raw: &str) -> Option<PathBuf> {
        let wanted = format!("/{}", raw.replace('\\', "/").trim_end_matches('/')).to_lowercase();
        for (path, _) in &self.0 {
            let lower = path.to_lowercase();
            if lower == wanted {
                return Some(PathBuf::from(path));
            }
            if lower.starts_with(&format!("{wanted}/")) {
                return Some(PathBuf::from(&path[..wanted.len()]));
            }
        }
        None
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
            .map(|(_, c)| c)
            .ok_or_else(|| format!("{} not found", path.display()))?;
        Document::parse(text).map_err(|e| e.to_string())
    }
}

const WALKER: &str = r#"<Character SpeciesName="Walker" humanoid="true" caninteract="true" specifierTags="true">
  <health vitality="100"/>
  <inventory slots="Card, Head, InnerClothes, RightHand, LeftHand, Any, Any, Any, Any, Any" accessiblewhenalive="true"/>
  <Heads><Head tags="head1,male" sheetindex="0,0"/></Heads>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

const WALKER_RAGDOLL: &str = r#"<Ragdoll limbscale="1" jointscale="1" colliderheightfromfloor="70" impacttolerance="8" mainlimb="Torso" spritesheetorientation="180">
  <collider radius="15" height="50"/>
  <collider radius="15" height="20"/>
  <limb id="0" type="Torso" radius="12" height="40" density="10"/>
  <limb id="1" type="Head" radius="12" density="10"/>
  <limb id="2" type="Waist" radius="10" density="10"/>
  <limb id="3" type="LeftThigh" width="14" height="40" density="10"/>
  <limb id="4" type="LeftLeg" width="12" height="40" density="10"/>
  <limb id="5" type="LeftFoot" width="20" height="8" density="10" pullpos="6,0"/>
  <limb id="6" type="RightThigh" width="14" height="40" density="10"/>
  <limb id="7" type="RightLeg" width="12" height="40" density="10"/>
  <limb id="8" type="RightFoot" width="20" height="8" density="10" pullpos="6,0"/>
  <limb id="9" type="LeftArm" width="15" height="30" density="12"/>
  <limb id="10" type="LeftForearm" width="13" height="28" density="12"/>
  <limb id="11" type="LeftHand" width="13" height="20" density="12"/>
  <limb id="12" type="RightArm" width="15" height="30" density="12"/>
  <limb id="13" type="RightForearm" width="13" height="28" density="12"/>
  <limb id="14" type="RightHand" width="13" height="20" density="12"/>
  <joint limb1="0" limb2="1" limb1anchor="0,35" limb2anchor="0,-12" lowerlimit="-20" upperlimit="45"/>
  <joint limb1="0" limb2="2" limb1anchor="0,-30" limb2anchor="0,0" lowerlimit="-20" upperlimit="20"/>
  <joint limb1="2" limb2="3" limb1anchor="0,-5" limb2anchor="0,20" lowerlimit="-30" upperlimit="90"/>
  <joint limb1="3" limb2="4" limb1anchor="0,-20" limb2anchor="0,20" lowerlimit="-140" upperlimit="-2"/>
  <joint limb1="4" limb2="5" limb1anchor="0,-20" limb2anchor="-4,2" lowerlimit="-40" upperlimit="40"/>
  <joint limb1="2" limb2="6" limb1anchor="0,-5" limb2anchor="0,20" lowerlimit="-30" upperlimit="90"/>
  <joint limb1="6" limb2="7" limb1anchor="0,-20" limb2anchor="0,20" lowerlimit="-140" upperlimit="-2"/>
  <joint limb1="7" limb2="8" limb1anchor="0,-20" limb2anchor="-4,2" lowerlimit="-40" upperlimit="40"/>
  <joint limb1="0" limb2="9" limb1anchor="0,25" limb2anchor="0,13" limitenabled="false"/>
  <joint limb1="9" limb2="10" limb1anchor="0,-13" limb2anchor="0,12" lowerlimit="5" upperlimit="150"/>
  <joint limb1="10" limb2="11" limb1anchor="0,-12" limb2anchor="0,4" lowerlimit="-30" upperlimit="10"/>
  <joint limb1="0" limb2="12" limb1anchor="0,25" limb2anchor="0,13" limitenabled="false"/>
  <joint limb1="12" limb2="13" limb1anchor="0,-13" limb2anchor="0,12" lowerlimit="5" upperlimit="150"/>
  <joint limb1="13" limb2="14" limb1anchor="0,-12" limb2anchor="0,4" lowerlimit="-30" upperlimit="10"/>
</Ragdoll>"#;

const WALKER_WALK: &str = r#"<WalkerWalk animationtype="Walk" movementspeed="1.5" cyclespeed="3"
  stepsize="0.5,0.25" headposition="1.7" torsoposition="1.25" getupforce="1"
  headleanamount="0.05" torsoleanamount="0.05" footmovestrength="6" footangle="5"
  legbendtorque="15" handmoveamount="0.4,0.08" handclampy="-1" stepliftamount="3"
  stepliftoffset="-0.5" stepliftfrequency="2" headangle="0" torsoangle="-5"
  headtorque="60" torsotorque="100" foottorque="70" climbspeed="1.5" climbstepheight="30"
  climbbodymovedistance="0.2" climbbodymoveforce="10" climbhandmoveforce="10" climbfootmoveforce="10"/>"#;

const WALKER_RUN: &str = r#"<WalkerRun animationtype="Run" movementspeed="4" cyclespeed="2"
  stepsize="0.7,0.3" headposition="1.68" torsoposition="1.23" getupforce="0.7"
  headleanamount="0.1" torsoleanamount="0.07" footmovestrength="9" footangle="10"
  legbendtorque="50" handmoveamount="0.15,0" handclampy="-0.1" stepliftamount="5"
  stepliftoffset="-0.5" stepliftfrequency="2" headangle="0" torsoangle="-10"
  headtorque="60" torsotorque="200" foottorque="80"/>"#;

const WALKER_CROUCH: &str = r#"<WalkerCrouch animationtype="Crouch" movementspeed="1.2" cyclespeed="3.5"
  stepsize="0.45,0.25" headposition="1.4" torsoposition="1.0" getupforce="1"
  footmovestrength="8" footangle="5" legbendtorque="15" handclampy="-0.2"
  movedownamountwhenstationary="0.2" headangle="0" torsoangle="-10"
  headtorque="50" torsotorque="170" foottorque="25"/>"#;

const WALKER_SWIM_SLOW: &str = r#"<WalkerSwimSlow animationtype="SwimSlow" movementspeed="1.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="0.37" legcyclelength="8.2"
  footangle="65" handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20"
  torsoangle="0" headtorque="10" torsotorque="20" foottorque="1"/>"#;

const WALKER_SWIM_FAST: &str = r#"<WalkerSwimFast animationtype="SwimFast" movementspeed="2.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="1.7" legcyclelength="5.2"
  footangle="65" handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20"
  torsoangle="0" headtorque="10" torsotorque="40" foottorque="5"/>"#;

fn characters() -> CharacterPrefabs {
    let dir = "/Content/Characters/Walker";
    let files: Vec<(String, &str)> = vec![
        (format!("{dir}/Walker.xml"), WALKER),
        (
            format!("{dir}/Ragdolls/WalkerDefaultRagdoll.xml"),
            WALKER_RAGDOLL,
        ),
        (format!("{dir}/Animations/WalkerWalk.xml"), WALKER_WALK),
        (format!("{dir}/Animations/WalkerRun.xml"), WALKER_RUN),
        (format!("{dir}/Animations/WalkerCrouch.xml"), WALKER_CROUCH),
        (
            format!("{dir}/Animations/WalkerSwimSlow.xml"),
            WALKER_SWIM_SLOW,
        ),
        (
            format!("{dir}/Animations/WalkerSwimFast.xml"),
            WALKER_SWIM_FAST,
        ),
    ];
    let fs = MemFs(
        files
            .iter()
            .map(|(p, c)| (p.clone(), (*c).to_owned()))
            .collect(),
    );
    let doc: &'static Document = Box::leak(Box::new(Document::parse(WALKER).expect("character")));
    let list = vec![CharacterFile {
        root: &doc.root,
        priority: 0,
        package: "Test",
        file: files[0].0.trim_start_matches('/').to_owned(),
        path: PathBuf::from(&files[0].0),
        vanilla: true,
    }];
    let prefabs = CharacterPrefabs::build(&list, &fs);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

const JOBS: &str = r#"<Jobs>
  <Job identifier="medicaldoctor"><Skills><Skill identifier="medical" level="40,50"/></Skills></Job>
  <Job identifier="captain"><Skills><Skill identifier="helm" level="40,50"/></Skills></Job>
</Jobs>"#;

const ITEMS: &str = r#"<Items>
  <Item identifier="hatchport" tags="dock" scale="0.5" linkable="true">
    <Sprite texture="p.png" sourcerect="0,0,256,224"/>
    <DockingPort IsHorizontal="false" DistanceTolerance="64,200" DockedDistance="172"/>
    <ConnectionPanel><input name="toggle"/><output name="proximity_sensor"/></ConnectionPanel>
  </Item>
  <Item identifier="navterminal" tags="navterminal"><Sprite texture="n.png" sourcerect="0,0,8,8"/>
    <Steering IsActive="true"/>
    <Sonar/>
    <ConnectionPanel><input name="velocity_in"/><input name="transducer_in"/></ConnectionPanel>
  </Item>
  <Item identifier="det" tags="leaksensor"><Sprite texture="d.png" sourcerect="0,0,8,8"/>
    <WaterDetector/>
    <ConnectionPanel><output name="signal_out"/><output name="water_%"/><output name="high_pressure"/></ConnectionPanel>
  </Item>
  <Item identifier="reactor" tags="reactor"><Sprite texture="r.png" sourcerect="0,0,8,8"/>
    <Reactor maxpoweroutput="5000"/>
    <ConnectionPanel><output name="power_out"/></ConnectionPanel>
  </Item>
  <Item identifier="fab" tags="medfab"><Sprite texture="f.png" sourcerect="0,0,8,8"/>
    <Fabricator canbeselected="true" powerconsumption="0"/>
    <ItemContainer capacity="5"/>
    <ItemContainer capacity="1"/>
  </Item>
</Items>"#;

/// Two subs with a docking port each, close enough to be adjacent
/// (`docking-port.md` §3); the upper one also holds the machines.
fn subs() -> (String, String) {
    let upper = r#"<Submarine name="Upper" gameversion="1.15.40.0">
  <Hull ID="1" rect="-400,300,800,400"/>
  <Item ID="4" name="" identifier="hatchport" rect="-64,-44,128,112"/>
  <Item ID="5" name="" identifier="navterminal" rect="100,200,8,8"/>
  <Item ID="6" name="" identifier="det" rect="-300,200,8,8"/>
  <Item ID="7" name="" identifier="reactor" rect="200,200,8,8"/>
  <Item ID="8" name="" identifier="fab" rect="300,200,8,8"/>
</Submarine>"#;
    let lower = r#"<Submarine name="Lower" gameversion="1.15.40.0">
  <Hull ID="1" rect="-200,100,400,200"/>
  <Item ID="4" name="" identifier="hatchport" rect="-64,156,128,112"/>
</Submarine>"#;
    (upper.to_owned(), lower.to_owned())
}

fn map_prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let items: &'static Document = Box::leak(Box::new(Document::parse(ITEMS).expect("items")));
    let prefabs = MapPrefabs::build(&[PrefabFile {
        root: &items.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Item,
    }]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

struct Scene {
    sim: Simulation,
    player: EntityId,
}

fn scene(job: &str, events: &str) -> Scene {
    let prefabs = map_prefabs();
    let (a, b) = subs();
    let a = Document::parse(&a).expect("upper");
    let b = Document::parse(&b).expect("lower");
    let mut world = World::new();
    world
        .load_submarine(&a.root, &prefabs, [0.0; 2])
        .expect("upper loads");
    world
        .load_submarine(&b.root, &prefabs, [0.0, -386.0])
        .expect("lower loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let jobs = Document::parse(JOBS).expect("jobs");
    let content = CrewContent::build(
        &[JobsFile {
            root: &jobs.root,
            package: 0,
        }],
        &[],
        &[],
    );
    sim.set_crew_content(Arc::new(content), false, false);
    let chars = characters();
    let job = sim.crew_content().jobs.get(job).cloned().expect("job");
    let mut info = sim.create_info(&chars, "Walker", Some((job, 0)), "Pat");
    info.team = Team::Team1;
    let player = sim
        .spawn_with_info(&chars, info, [0.0, 150.0])
        .expect("spawn");
    sim.set_controlled(Some(player));
    let xml = format!("<RandomEvents><EventPrefabs>{events}</EventPrefabs></RandomEvents>");
    let ev = Document::parse(&xml).expect("events");
    let content = EventContent::build(
        &[EventSource {
            root: &ev.root,
            priority: 0,
            package: "Test",
            path: "e.xml",
            core: true,
        }],
        &[],
    );
    assert!(content.errors.is_empty(), "{:?}", content.errors);
    sim.set_event_content(Arc::new(content), None, EventSpawnContent::default());
    sim.set_event_campaign(true);
    Scene { sim, player }
}

/// One conditional per line: `(key, check attributes)`; the event sets
/// the campaign flag `key` when the check succeeds.
fn checks(lines: &[(&str, &str)]) -> String {
    let mut out = String::from(
        r#"<ScriptedEvent identifier="t">
  <TagAction criteria="player" tag="player"/>
  <TagAction criteria="itemtag:navterminal" tag="nav"/>
  <TagAction criteria="itemtag:leaksensor" tag="det"/>
  <TagAction criteria="itemtag:reactor" tag="reactor"/>
  <TagAction criteria="itemtag:medfab" tag="fab"/>
  <TagAction criteria="itemtag:dock" tag="dock"/>"#,
    );
    for (key, check) in lines {
        out.push_str(&format!(
            r#"<CheckConditionalAction {check}><Success><SetDataAction identifier="{key}" value="true"/></Success></CheckConditionalAction>"#
        ));
    }
    out.push_str("</ScriptedEvent>");
    out
}

fn flag(sim: &Simulation, key: &str) -> bool {
    sim.event_metadata(key) == Some(MetaValue::Bool(true))
}

fn run(sim: &mut Simulation) {
    sim.start_event("t").expect("starts");
    for _ in 0..30 {
        sim.tick();
        sim.take_event_ui();
    }
}

/// The reactor, or the fabricator (the item after it in the sub file).
fn item(sim: &Simulation, identifier: &str) -> EntityId {
    let reactor = sim.snapshot().reactors[0].id;
    match identifier {
        "reactor" => reactor,
        _ => EntityId(reactor.0 + 1),
    }
}

#[test]
fn job_tests_and_the_animation_state() {
    let events = checks(&[
        ("medic", r#"targettag="player" IsMedic="true""#),
        ("captain", r#"targettag="player" IsCaptain="true""#),
        ("notcaptain", r#"targettag="player" IsCaptain="false""#),
        ("assistant", r#"targettag="player" IsAssistant="true""#),
        ("idle", r#"targettag="player" Anim="None""#),
        ("cpr", r#"targettag="player" Anim="CPR""#),
    ]);
    let mut s = scene("medicaldoctor", &events);
    run(&mut s.sim);
    assert!(flag(&s.sim, "medic"));
    assert!(!flag(&s.sim, "captain"));
    assert!(flag(&s.sim, "notcaptain"));
    assert!(!flag(&s.sim, "assistant"));
    assert!(
        flag(&s.sim, "idle"),
        "a standing character has no animation state"
    );
    assert!(!flag(&s.sim, "cpr"));
    let _ = s.player;

    let mut s = scene("captain", &events);
    run(&mut s.sim);
    assert!(flag(&s.sim, "captain") && !flag(&s.sim, "medic"));
}

#[test]
fn positions_and_docking_ports() {
    let events = checks(&[
        ("east", r#"targettag="nav" WorldPositionX="gt 50""#),
        ("far_east", r#"targettag="nav" WorldPositionX="gt 5000""#),
        (
            "near",
            r#"targettag="dock" targetitemcomponent="DockingPort" AnotherPortInProximity="true""#,
        ),
        (
            "end",
            r#"targettag="dock" targetitemcomponent="DockingPort" AtEndExit="true""#,
        ),
    ]);
    let mut s = scene("captain", &events);
    run(&mut s.sim);
    assert!(flag(&s.sim, "east") && !flag(&s.sim, "far_east"));
    assert!(flag(&s.sim, "near"), "the two ports are within tolerance");
    assert!(!flag(&s.sim, "end"), "no level: no end outpost");

    // Docked to the sub named as the end outpost.
    let mut s = scene("captain", &events);
    let ports = s.sim.docking_ports();
    let (a, b) = (ports[0].id, ports[1].id);
    assert!(s.sim.dock_ports(b, a));
    s.sim.set_end_outpost(Some(1));
    run(&mut s.sim);
    assert!(flag(&s.sim, "end"));
}

#[test]
fn sonar_and_water_detector() {
    let check = |extra: &str| {
        checks(&[
            (
                "passive",
                r#"targettag="nav" targetitemcomponent="Sonar" CurrentMode="Passive""#,
            ),
            (
                "active",
                r#"targettag="nav" targetitemcomponent="Sonar" CurrentMode="Active""#,
            ),
            (
                "directional",
                r#"targettag="nav" targetitemcomponent="Sonar" UseDirectionalPing="true""#,
            ),
            (
                "dry",
                r#"targettag="det" targetitemcomponent="WaterDetector" WaterDetected="false""#,
            ),
        ])
        .replace("</ScriptedEvent>", &format!("{extra}</ScriptedEvent>"))
    };
    let mut s = scene("captain", &check(""));
    run(&mut s.sim);
    assert!(flag(&s.sim, "passive") && !flag(&s.sim, "active"));
    assert!(!flag(&s.sim, "directional"));
    assert!(flag(&s.sim, "dry"));
    // Written by a status effect first (`CurrentMode`, `UseDirectionalPing`,
    // and the unmodelled `UseAutoDocking`), then read back.
    let write = r#"<StatusEffectAction targettag="nav"><StatusEffect target="This" targetitemcomponent="Sonar" CurrentMode="Active" UseDirectionalPing="true" UseAutoDocking="true" setvalue="true"/></StatusEffectAction>"#;
    let events = check("").replacen(
        r#"<TagAction criteria="itemtag:dock" tag="dock"/>"#,
        &format!(r#"<TagAction criteria="itemtag:dock" tag="dock"/>{write}"#),
        1,
    );
    let events = events.replace(
        "</ScriptedEvent>",
        r#"<CheckConditionalAction targettag="nav" targetitemcomponent="Sonar" UseAutoDocking="true"><Success><SetDataAction identifier="auto" value="true"/></Success></CheckConditionalAction></ScriptedEvent>"#,
    );
    let mut s = scene("captain", &events);
    run(&mut s.sim);
    assert!(flag(&s.sim, "active") && !flag(&s.sim, "passive"));
    assert!(flag(&s.sim, "directional"));
    assert!(flag(&s.sim, "auto"));
}

#[test]
fn client_states_of_the_reactor_and_the_fabricator() {
    let events = checks(&[
        (
            "hidden",
            r#"targettag="reactor" targetitemcomponent="Reactor" IsInfographicVisible="false""#,
        ),
        (
            "antinarc",
            r#"targettag="fab" targetitemcomponent="Fabricator" SelectedItemIdentifier="antinarc""#,
        ),
    ]);
    let mut s = scene("captain", &events);
    run(&mut s.sim);
    assert!(flag(&s.sim, "hidden"));
    assert!(!flag(&s.sim, "antinarc"));

    let mut s = scene("captain", &events);
    let reactor = item(&s.sim, "reactor");
    let fab = item(&s.sim, "fab");
    s.sim.set_reactor_infographic_visible(reactor, true);
    s.sim.set_fabricator_selection(fab, Some("antinarc"));
    run(&mut s.sim);
    assert!(!flag(&s.sim, "hidden"));
    assert!(flag(&s.sim, "antinarc"));

    // `TriggerInfographic` written by an effect reaches the client once.
    let events = r#"<ScriptedEvent identifier="t">
  <TagAction criteria="itemtag:reactor" tag="reactor"/>
  <StatusEffectAction targettag="reactor"><StatusEffect target="This" setvalue="true" triggerinfographic="true"/></StatusEffectAction>
</ScriptedEvent>"#;
    let mut s = scene("captain", events);
    let reactor = item(&s.sim, "reactor");
    assert!(!s.sim.take_infographic_trigger(reactor));
    run(&mut s.sim);
    assert!(s.sim.take_infographic_trigger(reactor));
    assert!(!s.sim.take_infographic_trigger(reactor), "taken once");
}
