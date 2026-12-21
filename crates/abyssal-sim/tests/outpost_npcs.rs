// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Outpost NPCs on hand-written fixtures: spawning from a human prefab,
//! interaction types per game mode, hostility and availability, the NPC
//! interaction handler and its wait routine, the NPC table keys
//! (`docs/specs/npc-interactions.md` §15 items 1, 2, 4;
//! `docs/specs/outpost-generation.md` §18.4).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::jobs::{CrewContent, JobsFile, Team};
use abyssal_content::orders::OrderPrefabs;
use abyssal_content::outposts::npcs::HumanPrefab;
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::crew::OrderTarget;
use abyssal_sim::sim::npcs::{FactionReputation, InteractionType, NpcSpawn};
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

const HUMAN: &str = r#"<Character SpeciesName="Human" humanoid="true" caninteract="true" specifierTags="true">
  <health vitality="100"/>
  <inventory slots="Card, Head, InnerClothes, RightHand, LeftHand, Any, Any, Any, Any, Any" accessiblewhenalive="true"/>
  <Heads><Head tags="head1,male" sheetindex="0,0"/></Heads>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

const HUMAN_RAGDOLL: &str = r#"<Ragdoll limbscale="1" jointscale="1" colliderheightfromfloor="70" impacttolerance="8" mainlimb="Torso" spritesheetorientation="180">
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

const HUMAN_WALK: &str = r#"<HumanWalk animationtype="Walk" movementspeed="1.5" cyclespeed="3"
  stepsize="0.5,0.25" headposition="1.7" torsoposition="1.25" getupforce="1"
  headleanamount="0.05" torsoleanamount="0.05" footmovestrength="6" footangle="5"
  legbendtorque="15" handmoveamount="0.4,0.08" handclampy="-1" stepliftamount="3"
  stepliftoffset="-0.5" stepliftfrequency="2" headangle="0" torsoangle="-5"
  headtorque="60" torsotorque="100" foottorque="70" climbspeed="1.5" climbstepheight="30"
  climbbodymovedistance="0.2" climbbodymoveforce="10" climbhandmoveforce="10" climbfootmoveforce="10"/>"#;

const HUMAN_RUN: &str = r#"<HumanRun animationtype="Run" movementspeed="4" cyclespeed="2"
  stepsize="0.7,0.3" headposition="1.68" torsoposition="1.23" getupforce="0.7"
  headleanamount="0.1" torsoleanamount="0.07" footmovestrength="9" footangle="10"
  legbendtorque="50" handmoveamount="0.15,0" handclampy="-0.1" stepliftamount="5"
  stepliftoffset="-0.5" stepliftfrequency="2" headangle="0" torsoangle="-10"
  headtorque="60" torsotorque="200" foottorque="80"/>"#;

const HUMAN_CROUCH: &str = r#"<HumanCrouch animationtype="Crouch" movementspeed="1.2" cyclespeed="3.5"
  stepsize="0.45,0.25" headposition="1.4" torsoposition="1.0" getupforce="1"
  footmovestrength="8" footangle="5" legbendtorque="15" handclampy="-0.2"
  movedownamountwhenstationary="0.2" headangle="0" torsoangle="-10"
  headtorque="50" torsotorque="170" foottorque="25"/>"#;

const HUMAN_SWIM_SLOW: &str = r#"<HumanSwimSlow animationtype="SwimSlow" movementspeed="1.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="0.37" legcyclelength="8.2"
  footangle="65" handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20"
  torsoangle="0" headtorque="10" torsotorque="20" foottorque="1"/>"#;

const HUMAN_SWIM_FAST: &str = r#"<HumanSwimFast animationtype="SwimFast" movementspeed="2.5" cyclespeed="3.6"
  steertorque="2" legtorque="12" legmoveamount="1.7" legcyclelength="5.2"
  footangle="65" handmoveamount="0.53,0.06" handcyclespeed="4" headangle="20"
  torsoangle="0" headtorque="10" torsotorque="40" foottorque="5"/>"#;

fn characters() -> CharacterPrefabs {
    let dir = "/Content/Characters/Human";
    let files: Vec<(String, &str)> = vec![
        (format!("{dir}/Human.xml"), HUMAN),
        (
            format!("{dir}/Ragdolls/HumanDefaultRagdoll.xml"),
            HUMAN_RAGDOLL,
        ),
        (format!("{dir}/Animations/HumanWalk.xml"), HUMAN_WALK),
        (format!("{dir}/Animations/HumanRun.xml"), HUMAN_RUN),
        (format!("{dir}/Animations/HumanCrouch.xml"), HUMAN_CROUCH),
        (
            format!("{dir}/Animations/HumanSwimSlow.xml"),
            HUMAN_SWIM_SLOW,
        ),
        (
            format!("{dir}/Animations/HumanSwimFast.xml"),
            HUMAN_SWIM_FAST,
        ),
    ];
    let fs = MemFs(
        files
            .iter()
            .map(|(p, c)| (p.clone(), (*c).to_owned()))
            .collect(),
    );
    let doc: &'static Document = Box::leak(Box::new(Document::parse(HUMAN).expect("character")));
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

const ORDERS: &str = r#"<Orders>
  <Order identifier="dismissed" mustmanuallyassign="true"/>
  <Order identifier="wait" targetallcharacters="false"/>
  <Order identifier="follow"/>
  <Order identifier="fixleaks" category="maintenance" assignmentpriority="90"/>
  <Order identifier="reportfire" targetallcharacters="true" fadeouttime="20"/>
</Orders>"#;

const JOBS: &str = r#"<Jobs>
  <Job identifier="mechanic" initialcount="1">
    <Skills><Skill identifier="mechanical" level="40,50" primary="true"/></Skills>
  </Job>
</Jobs>"#;

fn map_prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let walls: &'static Document = Box::leak(Box::new(
        Document::parse(
            r#"<prefabs><wall identifier="wall" body="true" width="16" height="16"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall></prefabs>"#,
        )
        .expect("walls"),
    ));
    let items: &'static Document = Box::leak(Box::new(
        Document::parse(
            r#"<Items><Item identifier="headset" tags="smallitem"><Sprite texture="h.png" sourcerect="0,0,8,8"/>
              <Wearable slots="Head,Any"/>
              <WifiComponent range="35000" LinkToChat="true"/></Item></Items>"#,
        )
        .expect("items"),
    ));
    let prefabs = MapPrefabs::build(&[
        PrefabFile {
            root: &walls.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Structure,
        },
        PrefabFile {
            root: &items.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Item,
        },
    ]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

fn room() -> Simulation {
    let xml = r#"<Submarine name="Room" gameversion="1.15.40.0">
      <Hull ID="1" rect="-1000,200,2000,400"/>
      <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
      <WayPoint ID="3" x="400" y="-150" spawn="Human" tags="shop"/>
      <WayPoint ID="4" x="-400" y="-150" spawn="Path"/>
    </Submarine>"#;
    let prefabs = map_prefabs();
    let doc = Document::parse(xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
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
    let orders = Document::parse(ORDERS).expect("orders");
    let mut p = OrderPrefabs::default();
    p.add_file(&orders.root);
    sim.set_order_prefabs(Arc::new(p));
    sim
}

fn player(sim: &mut Simulation, chars: &CharacterPrefabs, name: &str, x: f32) -> EntityId {
    let job = sim
        .crew_content()
        .jobs
        .get("mechanic")
        .cloned()
        .expect("job");
    let mut info = sim.create_info(chars, "Human", Some((job, 0)), name);
    info.team = Team::Team1;
    sim.spawn_with_info(chars, info, [x, -100.0])
        .expect("spawn")
}

fn prefab(xml: &str) -> Arc<HumanPrefab> {
    let doc = Document::parse(xml).expect("npc");
    Arc::new(HumanPrefab::parse(&doc.root, "set"))
}

const MERCHANT: &str = r#"<npc identifier="merchantcity" job="mechanic" spawnpointtags="shop"
  campaigninteractiontype="Store" storeidentifier="merchantcity" behavior="StayInHull"
  faction="clowns" tags="merchant,shopkeeper">
  <itemset><item identifier="headset" equip="true"/></itemset>
</npc>"#;

const HR: &str = r#"<npc identifier="hrmanager" job="mechanic" spawnpointtags="hr"
  campaigninteractiontype="Crew" behavior="StayInHull"/>"#;

/// Spawns an NPC at the `shop` waypoint (or the fallback hull).
fn spawn(
    sim: &mut Simulation,
    chars: &CharacterPrefabs,
    xml: &str,
    name: &str,
    campaign: bool,
    at_point: bool,
) -> EntityId {
    let p = prefab(xml);
    let job = sim
        .crew_content()
        .jobs
        .get("mechanic")
        .cloned()
        .map(|j| (j, 0));
    let info = sim.create_info(chars, "Human", job, name);
    let point = at_point.then(|| {
        let sp = sim
            .waypoints()
            .iter()
            .find(|w| w.tags.iter().any(|t| t == "shop"))
            .cloned()
            .expect("shop point");
        let at = sim.spawn_point_position(&sp);
        (sp, at)
    });
    sim.spawn_outpost_npc(
        chars,
        NpcSpawn {
            prefab: p,
            info,
            point,
            hulls: vec![(EntityId(1), [-1000.0, 200.0, 2000.0, 400.0])],
            campaign,
            allow_stealing: false,
        },
    )
    .expect("npc spawns")
}

fn ticks(sim: &mut Simulation, n: u32) {
    for _ in 0..n {
        sim.tick();
    }
}

#[test]
fn a_campaign_merchant_offers_its_store() {
    let chars = characters();
    let mut sim = room();
    sim.set_npc_rules(true, true, None, Vec::new());
    let npc = spawn(&mut sim, &chars, MERCHANT, "Mira", true, true);
    let v = sim.npc_view(npc).expect("view");
    assert_eq!(v.kind, InteractionType::Store);
    assert_eq!(v.merchant, "merchantcity");
    assert_eq!(v.faction, "clowns");
    assert!(v.allowed && v.available && v.health_window_disabled);
    let info = sim.character_info(npc).expect("info");
    assert_eq!(info.team, Team::FriendlyNpc);
    // The item set's headset was equipped.
    let n = sim.outpost_npc(npc).expect("component");
    assert!(
        n.stay.is_some() && n.stay_pending,
        "the counter order waits for the AI"
    );
    // The AI creates the controller; the counter order is then given.
    ticks(&mut sim, 3);
    assert!(!sim.outpost_npc(npc).expect("component").stay_pending);
}

#[test]
fn outside_a_campaign_no_interaction_is_assigned() {
    let chars = characters();
    let mut sim = room();
    let npc = spawn(&mut sim, &chars, MERCHANT, "Mira", false, true);
    let v = sim.npc_view(npc).expect("an outpost NPC still has a view");
    assert_eq!(v.kind, InteractionType::None);
    assert!(!v.health_window_disabled);
    // The stay order is given in every mode (§2.1 step 5).
    assert!(sim.outpost_npc(npc).expect("component").stay_pending);
}

#[test]
fn hostile_factions_disable_services_but_not_stores() {
    let chars = characters();
    let mut sim = room();
    let rep = |v: f32| {
        vec![FactionReputation {
            identifier: "coalition".to_owned(),
            value: v,
            min: -100.0,
            max: 100.0,
        }]
    };
    sim.set_npc_rules(true, true, Some("coalition".to_owned()), rep(-70.0));
    let hr = spawn(&mut sim, &chars, HR, "Hank", true, false);
    let merchant = spawn(&mut sim, &chars, MERCHANT, "Mira", true, true);
    assert!(!sim.npc_view(hr).expect("hr").allowed, "−70 is below 0.2");
    // The merchant's own faction (clowns) has no standing: not hostile.
    assert!(sim.npc_view(merchant).expect("merchant").allowed);
    sim.set_npc_rules(true, true, Some("coalition".to_owned()), rep(-50.0));
    assert!(sim.npc_view(hr).expect("hr").allowed, "−50 is 0.25");
}

#[test]
fn using_a_merchant_holds_it_until_the_player_walks_away() {
    let chars = characters();
    let mut sim = room();
    sim.set_npc_rules(true, true, None, Vec::new());
    let npc = spawn(&mut sim, &chars, MERCHANT, "Mira", true, true);
    let me = player(&mut sim, &chars, "Player", 300.0);
    ticks(&mut sim, 5);
    // The counter order holds the merchant before the visit.
    assert!(matches!(
        sim.forced_order(npc),
        Some((ref id, OrderTarget::Position { .. })) if id == "wait"
    ));
    assert_eq!(sim.npc_interact(npc, me), Some(InteractionType::Store));
    assert_eq!(sim.npc_waiting_for(me), Some(npc));
    // While the routine runs the forced order waits on the merchant itself.
    assert_eq!(
        sim.forced_order(npc),
        Some(("wait".to_owned(), OrderTarget::Entity(npc)))
    );
    // A second use does not start a second routine.
    assert_eq!(sim.npc_interact(npc, me), Some(InteractionType::Store));
    ticks(&mut sim, 30);
    assert_eq!(sim.npc_waiting_for(me), Some(npc));
    assert!(sim.take_npc_waits_ended().is_empty());
    // Teleport the player away: the routine ends and the client is told.
    sim.teleport_character(me, [-900.0, -100.0]);
    ticks(&mut sim, 2);
    assert_eq!(sim.npc_waiting_for(me), None);
    assert_eq!(sim.take_npc_waits_ended(), vec![npc]);
    // The Abyssal switch sends the merchant back to its counter.
    assert!(matches!(
        sim.forced_order(npc),
        Some((ref id, OrderTarget::Position { .. })) if id == "wait"
    ));
}

#[test]
fn npcs_are_registered_under_their_table_keys() {
    let p = prefab(MERCHANT);
    assert_eq!(
        abyssal_sim::sim::npcs::table_keys(&p),
        vec!["outpostnpc", "merchantcity", "merchant", "shopkeeper"]
    );
    assert_eq!(abyssal_sim::sim::npcs::store_key(&p), "merchantcity");
    let chars = characters();
    let mut sim = room();
    let npc = spawn(&mut sim, &chars, MERCHANT, "Mira", true, true);
    let killed = sim.killed_outpost_npcs();
    assert!(killed.is_empty());
    let _ = npc;
}

/// The player's crew and outpost NPCs are friendly to each other
/// (`ai-human.md` §6.1 steps 5 and 10): the player team and friendly NPCs
/// are friendly teams. (User report 2026-12-21: at an outpost everybody ran
/// around attacking each other — every other team was treated as an enemy.)
/// An NPC of a hostile faction is aggressive, unless it offers a service
/// that hostility does not disable (the store) in a friendly outpost.
#[test]
fn crew_and_outpost_npcs_do_not_fight() {
    let chars = characters();
    let mut sim = room();
    sim.set_npc_rules(true, true, Some("coalition".to_owned()), Vec::new());
    let me = player(&mut sim, &chars, "Pat", -200.0);
    let mate = player(&mut sim, &chars, "Sam", -300.0);
    let hr = spawn(&mut sim, &chars, HR, "Hank", true, false);
    let merchant = spawn(&mut sim, &chars, MERCHANT, "Mira", true, true);
    for (a, b) in [
        (me, hr),
        (hr, me),
        (me, merchant),
        (merchant, me),
        (hr, merchant),
        (me, mate),
    ] {
        assert_eq!(sim.ai_friendly(a, b), Some(true), "{a:?} → {b:?}");
    }
    // Ten seconds together in one room: nobody gets hurt (no affliction:
    // the fixture's characters have no vitality data to compare).
    ticks(&mut sim, 600);
    for c in [me, mate, hr, merchant] {
        let n = sim
            .character_health(c)
            .map_or(0, |h| h.afflictions().count());
        assert_eq!(n, 0, "{c:?} was hurt");
    }
    // The outpost's faction turns hostile: the HR manager becomes aggressive
    // toward the player team; the merchant's store is not disabled by
    // hostility, and its own faction (clowns) has no standing.
    let rep = vec![FactionReputation {
        identifier: "coalition".to_owned(),
        value: -70.0,
        min: -100.0,
        max: 100.0,
    }];
    sim.set_npc_rules(true, true, Some("coalition".to_owned()), rep);
    assert_eq!(sim.ai_friendly(hr, me), Some(false));
    assert_eq!(sim.ai_friendly(merchant, me), Some(true));
}
