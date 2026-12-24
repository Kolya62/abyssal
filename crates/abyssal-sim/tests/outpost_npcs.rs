// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Outpost NPCs on hand-written fixtures: spawning from a human prefab,
//! interaction types per game mode, hostility and availability, the NPC
//! interaction handler and its wait routine, the NPC table keys
//! (`docs/specs/npc-interactions.md` §15 items 1, 2, 4;
//! `docs/specs/outpost-generation.md` §18.4); reactions to attacks, kills
//! and thefts (`docs/specs/ai-human.md` §6.5–§6.8).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::afflictions::{AfflictionFile, AfflictionPrefabs};
use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::events::{EventContent, EventSource};
use abyssal_content::jobs::{CrewContent, JobsFile, Team};
use abyssal_content::orders::OrderPrefabs;
use abyssal_content::outposts::npcs::HumanPrefab;
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::ai::objectives::combat::Mode;
use abyssal_sim::sim::campaign::CampaignEvent;
use abyssal_sim::sim::crew::OrderTarget;
use abyssal_sim::sim::events::{EventSpawnContent, MetaValue};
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

/// Hand-written afflictions (not the game's values) for the kill test.
const AFFLICTIONS: &str = r#"<Afflictions>
  <Affliction identifier="internaldamage" type="damage" limbspecific="true" maxstrength="1000">
    <Effect minstrength="0" maxstrength="1000" maxvitalitydecrease="1000"/>
  </Affliction>
  <Bleeding identifier="bleeding" type="bleeding" limbspecific="true" maxstrength="100"/>
  <Affliction identifier="burn" type="burn" limbspecific="true" maxstrength="100"/>
  <Affliction identifier="oxygenlow" type="oxygenlow" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" minvitalitydecrease="0" maxvitalitydecrease="200"/>
  </Affliction>
  <Affliction identifier="bloodloss" type="bloodloss" maxstrength="100"/>
  <Affliction identifier="stun" type="stun" maxstrength="30"/>
  <Affliction identifier="pressure" type="pressure" maxstrength="1"/>
</Afflictions>"#;

fn characters() -> CharacterPrefabs {
    characters_with(false)
}

fn characters_with(health: bool) -> CharacterPrefabs {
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
    let prefabs = if health {
        let aff: &'static Document =
            Box::leak(Box::new(Document::parse(AFFLICTIONS).expect("afflictions")));
        let reg = AfflictionPrefabs::build(&[AfflictionFile {
            root: &aff.root,
            priority: 0,
            file: "afflictions.xml".to_owned(),
        }]);
        assert!(reg.errors.is_empty(), "{:?}", reg.errors);
        CharacterPrefabs::build_with_afflictions(&list, &fs, reg)
    } else {
        CharacterPrefabs::build(&list, &fs)
    };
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
  <Job identifier="securityofficer"/>
  <Job identifier="outpostsecurityofficer">
    <Skills><Skill identifier="weapons" level="40,50" primary="true"/></Skills>
  </Job>
</Jobs>"#;

/// Hand-written items: a headset, an ID card, doors with integrated
/// buttons (one for any card, one for captains only), cabinets (open and
/// captain-only).
const ITEMS: &str = r#"<Items>
  <Item identifier="headset" tags="smallitem"><Sprite texture="h.png" sourcerect="0,0,8,8"/>
    <Wearable slots="Head,Any"/>
    <WifiComponent range="35000" LinkToChat="true"/></Item>
  <Item identifier="idcard" tags="smallitem,identitycard"><Sprite texture="i.png" sourcerect="0,0,8,8"/>
    <IdCard slots="Any,Card"/></Item>
  <Item identifier="carddoor" tags="door" requirebodyinsidetrigger="false"><Sprite texture="d.png" sourcerect="0,0,24,208"/>
    <Door canbeselected="true" canbepicked="true" pickkey="Action" PickingTime="7.5" hasintegratedbuttons="true">
      <Sprite texture="d.png" sourcerect="0,0,24,208"/>
      <RequiredItem items="crowbar" type="Equipped" optional="true"/>
      <RequiredItem items="idcard" type="Picked" optional="true"/>
    </Door>
    <trigger x="-60" y="-140" width="170" height="85"/>
    <ConnectionPanel><input name="toggle"/><input name="set_state"/><output name="state_out"/>
      <output name="activate_out"/></ConnectionPanel></Item>
  <Item identifier="buttondoor" tags="door" requirebodyinsidetrigger="false"><Sprite texture="d.png" sourcerect="0,0,24,208"/>
    <Door canbeselected="false" canbepicked="false"><Sprite texture="d.png" sourcerect="0,0,24,208"/></Door></Item>
  <Item identifier="button" interactdistance="150"><Sprite texture="b.png" sourcerect="0,0,20,20"/>
    <Controller canbeselected="true" istoggle="false"/></Item>
  <Item identifier="captaindoor" tags="door" requirebodyinsidetrigger="false"><Sprite texture="d.png" sourcerect="0,0,24,208"/>
    <Door canbeselected="true" canbepicked="true" pickkey="Action" PickingTime="7.5" hasintegratedbuttons="true">
      <Sprite texture="d.png" sourcerect="0,0,24,208"/>
      <RequiredItem items="crowbar" type="Equipped" optional="true"/>
      <RequiredItem items="id_captain" type="Picked" optional="true"/>
    </Door>
    <trigger x="-60" y="-140" width="170" height="85"/>
    <ConnectionPanel><input name="toggle"/><input name="set_state"/><output name="state_out"/>
      <output name="activate_out"/></ConnectionPanel></Item>
  <Item identifier="cabinet" tags="container"><Sprite texture="c.png" sourcerect="0,0,40,40"/>
    <ItemContainer capacity="4" canbeselected="true"/></Item>
  <Item identifier="securecabinet" tags="container"><Sprite texture="c.png" sourcerect="0,0,40,40"/>
    <ItemContainer capacity="4" canbeselected="true">
      <RequiredItem items="id_captain" type="Picked"/>
    </ItemContainer></Item>
  <Item identifier="cuffs" tags="handlocker,smallitem"><Sprite texture="g.png" sourcerect="0,0,20,20"/>
    <Holdable slots="Any,RightHand+LeftHand"/></Item>
  <Item identifier="popgun" tags="weapon,smallitem" scale="0.5"><Sprite texture="g.png" sourcerect="0,0,76,41"/>
    <Body width="72" height="40" density="5"/>
    <Holdable slots="Any,RightHand,LeftHand" aimpos="70,5" controlpose="true"/>
    <RangedWeapon barrelpos="29,11" reload="0.3" spread="0" unskilledspread="0" combatpriority="60">
      <RequiredItems items="pellet" type="Contained"/>
    </RangedWeapon>
    <ItemContainer capacity="1" maxstacksize="1" hideitems="true"><Containable items="pellet"/></ItemContainer></Item>
  <Item identifier="pellet" tags="smallitem"><Sprite texture="g.png" sourcerect="0,0,20,20"/>
    <Body width="10" height="10" density="25"/>
    <Pickable slots="Any"/>
    <Projectile launchimpulse="10"><Attack><Affliction identifier="internaldamage" strength="10"/></Attack></Projectile></Item>
  <Item identifier="club" tags="weapon,smallitem"><Sprite texture="g.png" sourcerect="0,0,60,12"/>
    <Body width="60" height="12" density="10"/>
    <MeleeWeapon slots="Any,RightHand,LeftHand" aimpos="40,5" range="100" reload="0.5" combatpriority="20">
      <Attack><Affliction identifier="internaldamage" strength="10"/></Attack>
    </MeleeWeapon></Item>
</Items>"#;

fn map_prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let walls: &'static Document = Box::leak(Box::new(
        Document::parse(
            r#"<prefabs><wall identifier="wall" body="true" castshadow="true" width="16" height="16"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall></prefabs>"#,
        )
        .expect("walls"),
    ));
    let items: &'static Document = Box::leak(Box::new(Document::parse(ITEMS).expect("items")));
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
    room_of("")
}

/// The same room as a submarine of a type.
fn room_of(kind: &str) -> Simulation {
    let xml = r#"<Submarine name="Room" type="KIND" gameversion="1.15.40.0">
      <Hull ID="1" rect="-1000,200,2000,400"/>
      <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
      <WayPoint ID="3" x="400" y="-150" spawn="Human" tags="shop"/>
      <WayPoint ID="4" x="-400" y="-150" spawn="Path"/>
    </Submarine>"#
        .replace("KIND", kind);
    let prefabs = map_prefabs();
    let doc = Document::parse(&xml).expect("sub");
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
    spawn_job(sim, chars, xml, name, "mechanic", campaign, at_point)
}

/// [`spawn`] with a job.
fn spawn_job(
    sim: &mut Simulation,
    chars: &CharacterPrefabs,
    xml: &str,
    name: &str,
    job: &str,
    campaign: bool,
    at_point: bool,
) -> EntityId {
    let p = prefab(xml);
    let job = sim.crew_content().jobs.get(job).cloned().map(|j| (j, 0));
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

const GUARD: &str = r#"<npc identifier="securitynpc" job="outpostsecurityofficer"
  spawnpointtags="security" behavior="Patrol" tags="securitynpc"/>"#;

/// A campaign outpost room with the controlled player at x = −200, the
/// merchant at its counter (x = 400) and a guard at x = 700.
fn outpost(chars: &CharacterPrefabs) -> (Simulation, EntityId, EntityId, EntityId) {
    outpost_in(chars, room())
}

fn outpost_in(
    chars: &CharacterPrefabs,
    mut sim: Simulation,
) -> (Simulation, EntityId, EntityId, EntityId) {
    sim.set_npc_rules(true, true, None, Vec::new());
    let me = player(&mut sim, chars, "Pat", -200.0);
    sim.set_controlled(Some(me));
    let merchant = spawn(&mut sim, chars, MERCHANT, "Mira", true, true);
    let guard = spawn_job(
        &mut sim,
        chars,
        GUARD,
        "Gus",
        "outpostsecurityofficer",
        true,
        false,
    );
    sim.teleport_character(guard, [700.0, -100.0]);
    ticks(&mut sim, 5);
    (sim, me, merchant, guard)
}

fn lines(sim: &mut Simulation) -> Vec<String> {
    sim.take_ai_lines()
        .into_iter()
        .map(|l| l.identifier)
        .collect()
}

/// `ai-human.md` §6.5–§6.6: the player shoots the merchant hard (above
/// the major threshold 20): the merchant defends itself, the guard in the
/// same room (a witness) attacks, and the player becomes a criminal. (User
/// report 2026-12-21: guards did not react — the security check knew only
/// the crew's `securityofficer` job, not `outpostsecurityofficer`.)
#[test]
fn shooting_an_npc_brings_the_guard() {
    let chars = characters();
    let (mut sim, me, merchant, guard) = outpost(&chars);
    lines(&mut sim);
    sim.ai_report_attack(merchant, Some(me), 25.0);
    ticks(&mut sim, 90);
    assert_eq!(sim.ai_combat(merchant), Some((me, Mode::Defensive)));
    assert_eq!(sim.ai_combat(guard), Some((me, Mode::Offensive)));
    assert!(sim.ai_criminal(me));
    assert!(
        lines(&mut sim)
            .iter()
            .any(|l| l == "DialogAttackedByFriendly")
    );
    // The reputation hook got the attack.
    assert!(sim.take_campaign_events().iter().any(|e| matches!(
        e,
        CampaignEvent::NpcAttacked { npc, attacker, .. } if *npc == merchant && *attacker == me
    )));
}

/// §6.5.1 step 8: damage between the thresholds (5 < d ≤ 20): the guard
/// arrests, the merchant retreats; no criminal mark.
#[test]
fn a_minor_attack_gets_the_attacker_arrested() {
    let chars = characters();
    let (mut sim, me, merchant, guard) = outpost(&chars);
    sim.ai_report_attack(merchant, Some(me), 8.0);
    ticks(&mut sim, 90);
    assert_eq!(sim.ai_combat(merchant), Some((me, Mode::Retreat)));
    assert_eq!(sim.ai_combat(guard), Some((me, Mode::Arrest)));
    assert!(!sim.ai_criminal(me));
}

/// §6.5: a hit that stays below the minor threshold (5) with the memory of
/// it (step 8: it counts twice) gets no reaction, and
/// a crew bot's hit is accidental: only the NPC itself steps away.
#[test]
fn small_and_accidental_hits_are_tolerated() {
    let chars = characters();
    let (mut sim, me, merchant, guard) = outpost(&chars);
    sim.ai_report_attack(merchant, Some(me), 2.0);
    ticks(&mut sim, 90);
    assert_eq!(sim.ai_combat(merchant), None);
    assert_eq!(sim.ai_combat(guard), None);
    let mate = player(&mut sim, &chars, "Sam", -300.0);
    assert!(sim.add_to_crew(mate), "a crew bot");
    ticks(&mut sim, 5);
    sim.ai_report_attack(merchant, Some(mate), 30.0);
    ticks(&mut sim, 90);
    assert_eq!(sim.ai_combat(merchant), Some((mate, Mode::Retreat)));
    assert_eq!(sim.ai_combat(guard), None);
    assert!(!sim.ai_criminal(mate));
}

/// §6.8: an NPC killed by the player marks the player team hostile in its
/// own list (and only there: the other NPCs answer through their combat
/// reactions, as in the original).
#[test]
fn a_killed_npc_marks_the_killers_team_hostile() {
    let chars = characters_with(true);
    let (mut sim, me, merchant, guard) = outpost(&chars);
    let damage = sim
        .affliction_prefabs()
        .and_then(|r| r.index("internaldamage"))
        .expect("affliction");
    sim.damage_character(
        merchant,
        abyssal_sim::sim::characters::health::DamageTarget::Limb(0),
        &[abyssal_sim::sim::characters::health::AttackAffliction::new(
            damage, 500.0,
        )],
        0.0,
        1.0,
        Some(me),
    );
    ticks(&mut sim, 10);
    assert!(!sim.character_alive(merchant), "the merchant died");
    assert_eq!(sim.ai_hostile_teams(merchant), vec![Team::Team1]);
    assert_eq!(sim.ai_friendly(merchant, me), Some(false));
    assert!(sim.ai_hostile_teams(guard).is_empty());
}

/// §5.1 step 5 (audit A13): a guard who sees the player drag the body of
/// an NPC the player killed speaks up and arrests; a body somebody else
/// killed is nobody's business.
#[test]
fn dragging_a_victim_brings_the_guard() {
    let chars = characters_with(true);
    for (by_player, reacts) in [(true, true), (false, false)] {
        let (mut sim, me, merchant, guard) = outpost(&chars);
        sim.sub_access_mut().0[0].outpost = true;
        sim.sub_access_mut().0[0].team = Team::FriendlyNpc;
        let damage = sim
            .affliction_prefabs()
            .and_then(|r| r.index("internaldamage"))
            .expect("affliction");
        // Nobody sees it happen, so that only the body tells.
        sim.set_crew_ai_enabled(false);
        sim.damage_character(
            merchant,
            abyssal_sim::sim::characters::health::DamageTarget::Limb(0),
            &[abyssal_sim::sim::characters::health::AttackAffliction::new(
                damage, 500.0,
            )],
            0.0,
            1.0,
            by_player.then_some(me),
        );
        ticks(&mut sim, 10);
        assert!(!sim.character_alive(merchant), "the merchant died");
        sim.set_crew_ai_enabled(true);
        sim.world_mut()
            .get_resource_or_init::<abyssal_sim::sim::ai::HumanAttacked>()
            .0
            .clear();
        lines(&mut sim);
        let body = sim.npc_position(merchant).expect("body");
        sim.teleport_character(me, [body[0] - 40.0, body[1] + 40.0]);
        ticks(&mut sim, 30);
        assert!(sim.set_selected_character(me, Some(merchant)));
        ticks(&mut sim, 120);
        let said = lines(&mut sim);
        let spoke = said
            .iter()
            .any(|l| l == "dialogdraggingcorpsereactionsecurity");
        assert_eq!(spoke, reacts, "{said:?}");
        let arrest = sim.ai_combat(guard) == Some((me, Mode::Arrest));
        assert_eq!(arrest, reacts, "{:?}", sim.ai_combat(guard));
    }
}

/// §6.7 item theft: an illegitimate item taken in view of the guard (within
/// 1000 px): a warning, an arrest with hold fire, the theft noticed; the
/// thief drops the item → the arrest aborts and the guard fetches it.
#[test]
fn a_theft_in_view_is_noticed_and_answered() {
    let chars = characters();
    let (mut sim, me, _merchant, guard) = outpost(&chars);
    let item = sim
        .spawn_item_at("headset", [-150.0, -150.0], Some(0))
        .expect("item");
    sim.set_illegitimate_items([item]);
    lines(&mut sim);
    sim.take_campaign_events();
    assert!(sim.put_in_character(me, item, None, Some(me)));
    ticks(&mut sim, 30);
    assert_eq!(sim.ai_combat(guard), Some((me, Mode::Arrest)));
    assert!(lines(&mut sim).iter().any(|l| l == "dialogstealwarning"));
    assert!(sim.item_stolen(item));
    assert!(sim.take_campaign_events().iter().any(|e| matches!(
        e,
        CampaignEvent::ItemStolen { item: i, noticed: true, .. } if *i == item
    )));
    // The thief gives up the item: the arrest is abandoned and the guard
    // goes for the item.
    assert!(sim.drop_item(item, Some(me)));
    ticks(&mut sim, 120);
    assert_eq!(sim.ai_combat(guard), None);
    assert_eq!(
        sim.ai_objective(guard).map(|o| o.identifier),
        Some("getitem".to_owned())
    );
}

/// §6.7: a theft nobody sees (the guard is farther than 1000 px) is not
/// noticed: no warning, no arrest; the item is still stolen.
#[test]
fn an_unseen_theft_is_not_noticed() {
    let chars = characters();
    let (mut sim, me, merchant, guard) = outpost(&chars);
    sim.teleport_character(merchant, [-950.0, -100.0]);
    sim.teleport_character(guard, [-950.0, -100.0]);
    sim.teleport_character(me, [900.0, -100.0]);
    ticks(&mut sim, 5);
    let item = sim
        .spawn_item_at("headset", [900.0, -150.0], Some(0))
        .expect("item");
    sim.set_illegitimate_items([item]);
    lines(&mut sim);
    sim.take_campaign_events();
    assert!(sim.put_in_character(me, item, None, Some(me)));
    ticks(&mut sim, 30);
    assert_eq!(sim.ai_combat(guard), None);
    assert!(!lines(&mut sim).iter().any(|l| l == "dialogstealwarning"));
    assert!(sim.item_stolen(item));
    assert!(sim.take_campaign_events().iter().any(|e| matches!(
        e,
        CampaignEvent::ItemStolen { item: i, noticed: false, .. } if *i == item
    )));
}

/// A legitimate item taken in view is no theft at all.
#[test]
fn taking_a_legitimate_item_is_fine() {
    let chars = characters();
    let (mut sim, me, _merchant, guard) = outpost(&chars);
    let item = sim
        .spawn_item_at("headset", [-150.0, -150.0], Some(0))
        .expect("item");
    lines(&mut sim);
    assert!(sim.put_in_character(me, item, None, Some(me)));
    ticks(&mut sim, 30);
    assert_eq!(sim.ai_combat(guard), None);
    assert!(!lines(&mut sim).iter().any(|l| l == "dialogstealwarning"));
}

/// Two rooms joined by a door with integrated buttons (`door` is its
/// identifier); waypoints from 10 (left room) over 11 (door) to 12
/// (right room), less than 2 m apart round the door: with longer gaps a bot
/// paces there (the original's rule for the first waypoint).
fn two_rooms(door: &str) -> Simulation {
    two_rooms_with(door, false)
}

/// [`two_rooms`] with the door's initial state.
fn two_rooms_with(door: &str, open: bool) -> Simulation {
    let xml = format!(
        r#"<Submarine name="Rooms" gameversion="1.15.40.0">
      <Hull ID="1" rect="-800,200,788,400"/>
      <Hull ID="2" rect="12,200,788,400"/>
      <Structure ID="3" name="" identifier="wall" rect="-816,-200,1632,32"/>
      <Structure ID="4" name="" identifier="wall" rect="-12,200,24,192"/>
      <Gap ID="5" rect="-12,8,24,208" horizontal="true"/>
      <Item ID="6" name="" identifier="{door}" rect="-12,8,24,208" linked="5"><Door IsOpen="{open}"/></Item>
      <WayPoint ID="10" x="-408" y="-142" spawn="Path" linkedto0="15"/>
      <WayPoint ID="15" x="-300" y="-142" spawn="Path" linkedto0="10" linkedto1="13"/>
      <WayPoint ID="13" x="-160" y="-142" spawn="Path" linkedto0="15" linkedto1="11"/>
      <WayPoint ID="11" x="-26" y="-142" spawn="Path" gap="5" linkedto0="13" linkedto1="14"/>
      <WayPoint ID="14" x="110" y="-142" spawn="Path" linkedto0="11" linkedto1="16"/>
      <WayPoint ID="16" x="250" y="-142" spawn="Path" linkedto0="14" linkedto1="12"/>
      <WayPoint ID="12" x="392" y="-142" spawn="Path" linkedto0="16"/>
    </Submarine>"#
    );
    let prefabs = map_prefabs();
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    // The crew's own submarine: bots close its doors behind them.
    sim.world_mut()
        .resource_mut::<abyssal_sim::sim::info::SubAccess>()
        .0[0]
        .team = Team::Team1;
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

/// A crew bot in the left room ordered to wait in the right room.
fn send_across(sim: &mut Simulation, chars: &CharacterPrefabs, card: bool) -> EntityId {
    let bot = player(sim, chars, "Bo", -400.0);
    assert!(sim.add_to_crew(bot));
    if card {
        assert!(sim.spawn_item_in_inventory(bot, "idcard").is_some());
    }
    ticks(sim, 5);
    let prefab = sim.order_prefabs().get("wait").expect("wait").clone();
    let mut order = abyssal_sim::sim::crew::Order::new(prefab);
    order.target = OrderTarget::Position {
        pos: [400.0, -150.0],
        hull: Some(EntityId(2)),
    };
    assert!(sim.set_character_order(bot, order, true));
    bot
}

fn door_entity(sim: &Simulation) -> bevy_ecs::entity::Entity {
    sim.world()
        .get_resource::<abyssal_sim::sim::EntityIndex>()
        .and_then(|i| i.get(EntityId(6)))
        .expect("door")
}

fn door_open(sim: &Simulation) -> bool {
    let door = door_entity(sim);
    sim.world()
        .get::<abyssal_sim::sim::doors::DoorState>(door)
        .is_some_and(|d| d.open)
}

/// `ai-pathfinding.md` §4.8 and §7.3 (user report 2026-12-21: bots walked
/// into ID-card doors at outposts and kept pressing them): a door the bot
/// has no access to (captains only) is impassable for the path and is
/// never pressed; the bot stays in its room.
#[test]
fn bots_do_not_walk_into_doors_they_cannot_open() {
    let chars = characters();
    let mut sim = two_rooms("captaindoor");
    let bot = send_across(&mut sim, &chars, true);
    for _ in 0..600 {
        sim.tick();
        assert!(!door_open(&sim), "the door never opens");
    }
    let x = sim.npc_position(bot).expect("position")[0];
    assert!(x < 0.0, "stays in the left room: {x}");
    // The door was open when the path was planned and closes on the way:
    // the bot does not press it (no access) and gives the path up.
    let mut sim = two_rooms_with("captaindoor", true);
    let bot = send_across(&mut sim, &chars, true);
    ticks(&mut sim, 40);
    let door = door_entity(&sim);
    if let Some(mut d) = sim
        .world_mut()
        .get_mut::<abyssal_sim::sim::doors::DoorState>(door)
    {
        d.open = false;
    }
    for _ in 0..600 {
        sim.tick();
        assert!(!door_open(&sim), "the bot never reopens the door");
    }
    let x = sim.npc_position(bot).expect("position")[0];
    assert!(x < 0.0, "stays in the left room: {x}");
}

/// The same trip through a door any ID card opens: the bot opens it and
/// gets across.
#[test]
fn bots_open_doors_they_have_access_to() {
    let chars = characters();
    let mut sim = two_rooms("carddoor");
    let bot = send_across(&mut sim, &chars, true);
    let mut opened = false;
    for _ in 0..900 {
        sim.tick();
        opened |= door_open(&sim);
    }
    assert!(opened, "the bot opened the door");
    let x = sim.npc_position(bot).expect("position")[0];
    assert!(x > 100.0, "crossed to the right room: {x}");
}

/// `ai-objectives.md` §11.1–§11.2 (user report 2026-12-21: bots tried to
/// take items from containers they could not open): a get-item search
/// skips a captain-only cabinet and picks the item in the open cabinet,
/// although it is farther; with only the locked one there is nothing.
#[test]
fn get_item_skips_locked_containers() {
    let chars = characters();
    let mut sim = two_rooms("carddoor");
    let bot = player(&mut sim, &chars, "Bo", -400.0);
    assert!(sim.add_to_crew(bot));
    assert!(sim.spawn_item_in_inventory(bot, "idcard").is_some());
    let secure = sim
        .spawn_item_at("securecabinet", [-300.0, -150.0], Some(0))
        .expect("cabinet");
    let locked = sim
        .spawn_item_in_container(secure, 0, "headset")
        .expect("in the locked cabinet");
    ticks(&mut sim, 5);
    assert_eq!(sim.ai_find_item(bot, "headset"), None);
    let open = sim
        .spawn_item_at("cabinet", [-700.0, -150.0], Some(0))
        .expect("cabinet");
    let free = sim
        .spawn_item_in_container(open, 0, "headset")
        .expect("in the open cabinet");
    assert_eq!(sim.ai_find_item(bot, "headset"), Some(free));
    let _ = locked;
}

/// §11.2: illegitimate (stolen-marked) items are not candidates for
/// player-team bots.
#[test]
fn get_item_skips_illegitimate_items() {
    let chars = characters();
    let mut sim = two_rooms("carddoor");
    let bot = player(&mut sim, &chars, "Bo", -400.0);
    assert!(sim.add_to_crew(bot));
    let item = sim
        .spawn_item_at("headset", [-300.0, -150.0], Some(0))
        .expect("item");
    ticks(&mut sim, 5);
    assert_eq!(sim.ai_find_item(bot, "headset"), Some(item));
    sim.set_illegitimate_items([item]);
    assert_eq!(sim.ai_find_item(bot, "headset"), None);
}

/// The crew's room with waypoints all along its floor.
fn deck() -> Simulation {
    let points: String = (0..9)
        .map(|i| {
            let link = |k: usize, to: i32| format!(r#" linkedto{k}="{to}""#);
            let mut links = String::new();
            if i > 0 {
                links += &link(0, 9 + i);
            }
            if i < 8 {
                links += &link(1, 11 + i);
            }
            let (id, x) = (10 + i, i * 200 - 800);
            format!(r#"<WayPoint ID="{id}" x="{x}" y="-142" spawn="Path"{links}/>"#)
        })
        .collect();
    crew_sub(&format!(
        r#"<Submarine name="Deck" gameversion="1.15.40.0">
      <Hull ID="1" rect="-1000,200,2000,400"/>
      <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
      {points}
    </Submarine>"#
    ))
}

/// A submarine of the crew's team with jobs and orders.
fn crew_sub(xml: &str) -> Simulation {
    let prefabs = map_prefabs();
    let doc = Document::parse(xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    sim.world_mut()
        .resource_mut::<abyssal_sim::sim::info::SubAccess>()
        .0[0]
        .team = Team::Team1;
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

/// A security officer of the crew on [`deck`], attacked by somebody of
/// another team who stands still 500 px away.
fn fight(items: &[&str]) -> (Simulation, EntityId, EntityId) {
    let chars = characters();
    let mut sim = deck();
    let job = sim
        .crew_content()
        .jobs
        .get("securityofficer")
        .cloned()
        .expect("job");
    let mut info = sim.create_info(&chars, "Human", Some((job, 0)), "Bo");
    info.team = Team::Team1;
    let bot = sim
        .spawn_with_info(&chars, info, [-300.0, -100.0])
        .expect("spawn");
    assert!(sim.add_to_crew(bot));
    let foe = player(&mut sim, &chars, "Foe", 200.0);
    sim.set_controlled(Some(foe));
    set_team(&mut sim, foe, Team::Team2);
    for i in items {
        assert!(sim.spawn_item_in_inventory(bot, i).is_some(), "{i}");
    }
    ticks(&mut sim, 30);
    sim.ai_report_attack(bot, Some(foe), 25.0);
    (sim, bot, foe)
}

fn set_team(sim: &mut Simulation, id: EntityId, team: Team) {
    let e = entity(sim, id);
    sim.world_mut()
        .get_mut::<abyssal_sim::sim::info::Info>(e)
        .expect("info")
        .0
        .team = team;
}

fn entity(sim: &Simulation, id: EntityId) -> bevy_ecs::entity::Entity {
    sim.world()
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(id)
        .expect("entity")
}

/// The combat objective of a bot.
fn combat(
    sim: &Simulation,
    id: EntityId,
) -> Option<abyssal_sim::sim::ai::objectives::combat::Combat> {
    let e = entity(sim, id);
    let ai = sim
        .world()
        .get_resource::<abyssal_sim::sim::ai::HumanAis>()?;
    ai.0.get(&e)?
        .manager
        .objectives
        .iter()
        .find_map(|o| match &o.kind {
            abyssal_sim::sim::ai::objective::Kind::Combat(c) => Some((**c).clone()),
            _ => None,
        })
}

/// Shots (launched pellets) seen while running `n` ticks.
fn shots(sim: &mut Simulation, n: u32) -> usize {
    let mut seen = abyssal_core::collections::HashSet::default();
    for _ in 0..n {
        sim.tick();
        let world = sim.world();
        for &e in &world.resource::<abyssal_sim::sim::EntityOrder>().items {
            let flying = world
                .get::<abyssal_sim::sim::weapons::Weapon>(e)
                .and_then(|w| w.projectile.as_ref())
                .is_some_and(|p| p.active);
            if flying {
                seen.insert(e);
            }
        }
    }
    seen.len()
}

/// `ai-objectives.md` §10.12 (audit A7): the better weapon is empty; the bot
/// loads it from its inventory, pellet by pellet, and shoots.
#[test]
fn a_bot_loads_its_gun_and_shoots() {
    let (mut sim, bot, _) = fight(&["club", "popgun", "pellet", "pellet"]);
    let fired = shots(&mut sim, 600);
    let c = combat(&sim, bot);
    assert_eq!(fired, 2, "{c:?}\n{}", sim.ai_debug(bot));
}

/// §10.8 step 9 (A7): with a friend in the line of fire it holds its fire
/// and moves closer.
#[test]
fn a_bot_does_not_shoot_through_a_friend() {
    let (mut sim, bot, _) = fight(&["popgun", "pellet", "pellet"]);
    let chars = characters();
    let friend = player(&mut sim, &chars, "Fay", 0.0);
    let mut blocked = false;
    for _ in 0..240 {
        assert_eq!(shots(&mut sim, 1), 0, "it shot through its friend");
        let at = sim.npc_position(friend).expect("friend")[0];
        assert!((at - 0.0).abs() < 60.0);
        blocked |= combat(&sim, bot).is_some_and(|c| c.blocked);
        if sim.npc_position(bot).expect("bot")[0] > -120.0 {
            break;
        }
    }
    assert!(blocked, "the friend blocks the shot");
}

/// §10.6 step 4 (A7): unarmed in its own submarine, the bot takes the weapon
/// from the cabinet.
#[test]
fn an_unarmed_bot_fetches_a_weapon() {
    let (mut sim, bot, _) = fight(&[]);
    let cabinet = sim
        .spawn_item_at("cabinet", [-600.0, -150.0], Some(0))
        .expect("cabinet");
    let club = sim
        .spawn_item_in_container(cabinet, 0, "club")
        .expect("club");
    // On the offensive (as with the order to fight intruders).
    let started = (0..120).any(|_| {
        sim.tick();
        combat(&sim, bot).is_some()
    });
    assert!(started);
    let e = entity(&sim, bot);
    let mut ai = sim
        .world_mut()
        .resource_mut::<abyssal_sim::sim::ai::HumanAis>();
    for o in &mut ai.0.get_mut(&e).expect("ai").manager.objectives {
        if let abyssal_sim::sim::ai::objective::Kind::Combat(c) = &mut o.kind {
            **c = abyssal_sim::sim::ai::objectives::combat::Combat::new(c.enemy, Mode::Offensive);
        }
    }
    let mut armed = false;
    for _ in 0..900 {
        sim.tick();
        armed |= combat(&sim, bot)
            .and_then(|c| c.weapon)
            .is_some_and(|w| w.item == entity(&sim, club));
    }
    assert!(armed, "{:?}\n{}", combat(&sim, bot), sim.ai_debug(bot));
}

/// Orders `bot` to follow `leader`.
fn follow(sim: &mut Simulation, bot: EntityId, leader: EntityId) {
    let prefab = sim.order_prefabs().get("follow").expect("follow").clone();
    let mut order = abyssal_sim::sim::crew::Order::new(prefab);
    order.giver = Some(leader);
    assert!(sim.set_character_order(bot, order, true));
}

/// `ai-objectives.md` §15.3 (audit N6): 80 px from the leader but behind a
/// closed door the follower has not arrived: it opens the door and comes in.
#[test]
fn a_follower_must_see_its_leader() {
    let chars = characters();
    let mut sim = two_rooms("carddoor");
    let leader = player(&mut sim, &chars, "Lea", 45.0);
    sim.set_controlled(Some(leader));
    let bot = player(&mut sim, &chars, "Bo", -45.0);
    assert!(sim.add_to_crew(bot));
    assert!(sim.spawn_item_in_inventory(bot, "idcard").is_some());
    ticks(&mut sim, 5);
    follow(&mut sim, bot, leader);
    let opened = (0..900).any(|_| {
        sim.tick();
        door_open(&sim)
    });
    assert!(opened, "stays behind the door:\n{}", sim.ai_debug(bot));
}

/// `ai-human.md` §15.1 (audit N7): each further follower keeps a greater
/// distance.
#[test]
fn followers_spread_out() {
    let chars = characters();
    let mut sim = deck();
    let leader = player(&mut sim, &chars, "Lea", 700.0);
    sim.set_controlled(Some(leader));
    let bots: Vec<EntityId> = [-300.0, -200.0, -100.0]
        .iter()
        .map(|&x| player(&mut sim, &chars, "Bo", x))
        .collect();
    for &b in &bots {
        assert!(sim.add_to_crew(b));
    }
    ticks(&mut sim, 5);
    for &b in &bots {
        follow(&mut sim, b, leader);
        ticks(&mut sim, 2);
    }
    ticks(&mut sim, 900);
    let mut d: Vec<f32> = bots
        .iter()
        .map(|&b| 700.0 - sim.npc_position(b).expect("bot")[0])
        .collect();
    d.sort_by(f32::total_cmp);
    assert!(d[0] < 105.0, "{d:?}");
    assert!(d[2] > 170.0, "{d:?}");
}

/// §15.2 (audit N39): nobody follows a dead leader.
#[test]
fn a_dead_leader_is_not_followed() {
    let chars = characters_with(true);
    let mut sim = room();
    let leader = player(&mut sim, &chars, "Lea", 600.0);
    let bot = player(&mut sim, &chars, "Bo", -300.0);
    assert!(sim.add_to_crew(bot));
    ticks(&mut sim, 5);
    follow(&mut sim, bot, leader);
    ticks(&mut sim, 30);
    assert_eq!(
        sim.ai_objective(bot).map(|o| o.identifier),
        Some("follow".to_owned())
    );
    let damage = sim
        .affliction_prefabs()
        .and_then(|r| r.index("internaldamage"))
        .expect("affliction");
    sim.damage_character(
        leader,
        abyssal_sim::sim::characters::health::DamageTarget::Limb(0),
        &[abyssal_sim::sim::characters::health::AttackAffliction::new(
            damage, 500.0,
        )],
        0.0,
        1.0,
        None,
    );
    ticks(&mut sim, 90);
    assert!(!sim.character_alive(leader));
    assert_ne!(
        sim.ai_objective(bot).map(|o| o.identifier),
        Some("follow".to_owned())
    );
}

/// The crew's submarine in open water: a dry room with a breach in its left
/// wall, and a wall standing free on the way to it from the left.
fn breached() -> Simulation {
    let xml = r#"<Submarine name="Breached" gameversion="1.15.40.0">
      <Hull ID="1" rect="0,200,800,400"/>
      <Structure ID="2" name="" identifier="wall" rect="-16,-200,832,32"/>
      <Structure ID="3" name="" identifier="wall" rect="-16,216,832,16"/>
      <Structure ID="4" name="" identifier="wall" rect="-16,200,16,140"/>
      <Structure ID="5" name="" identifier="wall" rect="-16,-100,16,100"/>
      <Structure ID="8" name="" identifier="wall" rect="-500,120,16,240"/>
      <Gap ID="6" rect="-16,60,16,160" horizontal="true"/>
      <WayPoint ID="10" x="400" y="-142" spawn="Path" linkedto0="11"/>
      <WayPoint ID="11" x="-8" y="-20" spawn="Path" gap="6" linkedto0="10" linkedto1="12"/>
      <WayPoint ID="12" x="-200" y="-20" spawn="Path" linkedto0="11"/>
    </Submarine>"#;
    crew_sub(xml)
}

/// `ai-pathfinding.md` §6.4, §8.2 and `ai-objectives.md` §14 (audit N2, N3,
/// N8, N9): a bot that drifted out finds its way round an obstacle and back
/// in by itself.
#[test]
fn a_bot_outside_comes_back_in() {
    let chars = characters();
    let mut sim = breached();
    let bot = player(&mut sim, &chars, "Bo", -900.0);
    assert!(sim.add_to_crew(bot));
    sim.teleport_character(bot, [-900.0, 0.0]);
    ticks(&mut sim, 5);
    let inside = (0..3600).any(|_| {
        sim.tick();
        sim.npc_position(bot).is_some_and(|p| p[0] > 40.0)
    });
    assert!(
        inside,
        "still outside at {:?}\n{}",
        sim.npc_position(bot),
        sim.ai_debug(bot)
    );
}

/// `ai-pathfinding.md` §3.2 (audit N31): the waypoint over an open floor gap
/// is not walkable while the gap is fully open.
#[test]
fn an_open_floor_gap_closes_its_waypoint() {
    let xml = r#"<Submarine name="Floors" gameversion="1.15.40.0">
      <Hull ID="1" rect="-400,400,800,390"/>
      <Hull ID="2" rect="-400,0,800,400"/>
      <Gap ID="5" rect="-60,10,120,10" horizontal="false"/>
      <WayPoint ID="10" x="-200" y="60" spawn="Path" linkedto0="11"/>
      <WayPoint ID="11" x="0" y="60" spawn="Path" linkedto0="10" linkedto1="12"/>
      <WayPoint ID="12" x="200" y="60" spawn="Path" linkedto0="11"/>
    </Submarine>"#;
    let mut sim = crew_sub(xml);
    // Quirk: only an opening that appears tells the waypoints.
    for open in [0.0, 1.0] {
        let e = sim.world().resource::<abyssal_sim::sim::EntityOrder>().gaps[0];
        sim.world_mut()
            .get_mut::<abyssal_sim::sim::water::GapState>(e)
            .expect("gap")
            .open = open;
        ticks(&mut sim, 2);
    }
    let g = sim.waypoint_graph().expect("graph");
    let open: Vec<bool> = g.nodes.iter().map(|n| !n.open_gaps.is_empty()).collect();
    assert_eq!(open, [false, true, false]);
}

/// `ai-pathfinding.md` §7.3 (audit N27): the door behind the bot stays open
/// while a conscious friend is in view, else the bot closes it.
#[test]
fn a_door_is_not_closed_on_a_friend() {
    for friend in [false, true] {
        let chars = characters();
        let mut sim = two_rooms("carddoor");
        if friend {
            player(&mut sim, &chars, "Fay", 600.0);
        }
        let bot = send_across(&mut sim, &chars, true);
        ticks(&mut sim, 1200);
        assert!(sim.npc_position(bot).expect("bot")[0] > 100.0);
        assert_eq!(door_open(&sim), friend, "friend: {friend}");
    }
}

/// `ai-pathfinding.md` §7.3 (submarine audit R5): doors marked for it stay
/// open behind a bot.
#[test]
fn marked_doors_stay_open() {
    let chars = characters();
    let mut sim = two_rooms("carddoor");
    let door = door_entity(&sim);
    sim.world_mut()
        .get_mut::<abyssal_sim::sim::DoorState>(door)
        .expect("door")
        .bots_keep_open = true;
    let bot = send_across(&mut sim, &chars, true);
    ticks(&mut sim, 1200);
    assert!(sim.npc_position(bot).expect("bot")[0] > 100.0);
    assert!(door_open(&sim));
}

/// `ai-human.md` §6.9 and `doors.md` §11 (submarine audit R6): witnesses look
/// through the window of a closed door and through glass; anybody else is
/// stopped by both.
#[test]
fn witnesses_look_through_glass() {
    use abyssal_sim::sim::ai::conduct::{sees, witnesses};
    let chars = characters();
    let mut sim = two_rooms("carddoor");
    let a = player(&mut sim, &chars, "Ann", -200.0);
    let b = player(&mut sim, &chars, "Ben", 200.0);
    ticks(&mut sim, 30);
    let (a, b) = (entity(&sim, a), entity(&sim, b));
    assert!(!witnesses(sim.world(), a, b), "a door without a window");
    let door = door_entity(&sim);
    let mut look = |window: [f32; 4]| {
        sim.world_mut()
            .get_mut::<abyssal_sim::sim::DoorState>(door)
            .expect("door")
            .window = Some(window);
        (witnesses(sim.world(), a, b), sees(sim.world(), a, b))
    };
    // The door's upper edge lies at y = 8, the heads at about −50.
    assert_eq!(look([0.0, -160.0, 24.0, 150.0]), (true, false));
    assert_eq!(look([0.0, -8.0, 24.0, 8.0]), (false, false), "too high");
    // A wall of glass instead of the door.
    let wall = r#"<Submarine name="Glass" gameversion="1.15.40.0">
      <Hull ID="1" rect="-800,200,1600,400"/>
      <Structure ID="3" name="" identifier="wall" rect="-816,-200,1632,32"/>
      <Structure ID="4" name="" identifier="wall" rect="-12,200,24,400"/>
    </Submarine>"#;
    let mut sim = crew_sub(wall);
    let a = player(&mut sim, &chars, "Ann", -200.0);
    let b = player(&mut sim, &chars, "Ben", 200.0);
    ticks(&mut sim, 30);
    let (a, b) = (entity(&sim, a), entity(&sim, b));
    assert!(!witnesses(sim.world(), a, b));
    let world = sim.world_mut();
    let mut walls = world.query::<&mut abyssal_sim::sim::WallState>();
    for mut w in walls.iter_mut(world) {
        w.casts_shadow = false;
    }
    assert!(witnesses(sim.world(), a, b));
    assert!(!sees(sim.world(), a, b));
}

/// `ai-human.md` §4.2 (audit N40): a handcuffed enemy is no threat to a
/// room.
#[test]
fn a_handcuffed_enemy_is_no_threat() {
    use abyssal_sim::sim::ai::hulls::{enemies_in, threats_in};
    let (mut sim, bot, foe) = fight(&[]);
    let (me, hull) = (entity(&sim, bot), entity(&sim, EntityId(1)));
    let count = |sim: &Simulation| {
        let w = sim.world();
        (enemies_in(w, me, hull).len(), threats_in(w, me, hull).len())
    };
    assert_eq!(count(&sim), (1, 1));
    let cuffs = sim.spawn_item_in_inventory(foe, "cuffs").expect("cuffs");
    assert!(sim.equip_item(foe, cuffs));
    assert_eq!(count(&sim), (1, 0));
}

/// `ai-core.md` §4.7.1 (audit N25): a player who chats is heard farther.
#[test]
fn talking_makes_noise() {
    let chars = characters();
    let mut sim = deck();
    let me = player(&mut sim, &chars, "Pat", 0.0);
    sim.set_controlled(Some(me));
    ticks(&mut sim, 300);
    let quiet = sim.ai_target(me).expect("target").sound;
    sim.send_player_chat("Over here!", "Over here!", false);
    let mut loud = 0.0f32;
    for _ in 0..30 {
        sim.tick();
        loud = loud.max(sim.ai_target(me).expect("target").sound);
    }
    assert!(loud > quiet + 200.0, "{quiet} → {loud}");
}

/// `doors.md` §9 with `ai-pathfinding.md` §7.3: a closing door pushes and
/// stuns whoever stands in it, and bots close doors behind themselves. Two
/// bots that keep crossing get through every time and are not caught by
/// their own door.
#[test]
fn bots_are_not_caught_in_their_doors() {
    let chars = characters();
    // Waypoints as dense as a real submarine's: a node within 2 m is always
    // the start of a path (§4.3), so sparse ones send a bot back to the door.
    let xs = [-400, -280, -160, -26, 100, 220, 340, 440];
    let points: String = (0..xs.len())
        .map(|i| {
            let links: String = [i.checked_sub(1), (i + 1 < xs.len()).then_some(i + 1)]
                .into_iter()
                .flatten()
                .enumerate()
                .map(|(k, n)| format!(r#" linkedto{k}="{}""#, 10 + n))
                .collect();
            let gap = if i == 3 { r#" gap="5""# } else { "" };
            format!(
                r#"<WayPoint ID="{}" x="{}" y="-142" spawn="Path"{gap}{links}/>"#,
                10 + i,
                xs[i]
            )
        })
        .collect();
    let mut sim = crew_sub(&format!(
        r#"<Submarine name="Rooms" gameversion="1.15.40.0">
      <Hull ID="1" rect="-800,200,788,400"/>
      <Hull ID="2" rect="12,200,788,400"/>
      <Structure ID="3" name="" identifier="wall" rect="-816,-200,1632,32"/>
      <Structure ID="4" name="" identifier="wall" rect="-12,200,24,192"/>
      <Gap ID="5" rect="-12,8,24,208" horizontal="true"/>
      <Item ID="6" name="" identifier="carddoor" rect="-12,8,24,208" linked="5"><Door IsOpen="False"/></Item>
      {points}
    </Submarine>"#
    ));
    let bots = ["Bo", "Fay"].map(|n| {
        let b = player(&mut sim, &chars, n, -400.0);
        assert!(sim.add_to_crew(b));
        assert!(sim.spawn_item_in_inventory(b, "idcard").is_some());
        b
    });
    ticks(&mut sim, 5);
    let mut caught = [0u32; 2];
    for trip in 0..8 {
        // The second one sets off later and meets the door as it closes.
        for (k, &b) in bots.iter().enumerate() {
            let right = trip % 2 == 0;
            let prefab = sim.order_prefabs().get("wait").expect("wait").clone();
            let mut order = abyssal_sim::sim::crew::Order::new(prefab);
            order.target = OrderTarget::Position {
                pos: [if right { 400.0 } else { -400.0 }, -150.0],
                hull: Some(EntityId(if right { 2 } else { 1 })),
            };
            assert!(sim.set_character_order(b, order, true));
            ticks(&mut sim, 60 * k as u32 + 20);
        }
        let mut arrived = [false; 2];
        for _ in 0..1200 {
            sim.tick();
            for (k, &b) in bots.iter().enumerate() {
                let x = sim.npc_position(b).expect("bot")[0];
                arrived[k] |= if trip % 2 == 0 { x > 150.0 } else { x < -150.0 };
                let (c, _) = sim.character(b).expect("bot");
                caught[k] += u32::from(c.stun > 0.0);
            }
            if arrived == [true; 2] {
                break;
            }
        }
        assert_eq!(arrived, [true; 2], "trip {trip}, stunned {caught:?} ticks");
    }
    assert!(caught.iter().all(|&n| n < 60), "{caught:?}");
}

/// `ai-pathfinding.md` §4.8 (audit N21): a path goes through a door only when
/// one of its buttons is on the bot's side.
#[test]
fn a_button_on_the_far_side_opens_no_way() {
    for (x, open) in [(-80, true), (60, false)] {
        let xml = format!(
            r#"<Submarine name="Rooms" gameversion="1.15.40.0">
      <Hull ID="1" rect="-800,200,788,400"/>
      <Hull ID="2" rect="12,200,788,400"/>
      <Structure ID="3" name="" identifier="wall" rect="-816,-200,1632,32"/>
      <Structure ID="4" name="" identifier="wall" rect="-12,200,24,192"/>
      <Gap ID="5" rect="-12,8,24,208" horizontal="true"/>
      <Item ID="6" name="" identifier="buttondoor" rect="-12,8,24,208" linked="5,7"><Door IsOpen="False"/></Item>
      <Item ID="7" name="" identifier="button" rect="{x},-80,20,20" linked="6"/>
      <WayPoint ID="10" x="-408" y="-142" spawn="Path" linkedto0="11"/>
      <WayPoint ID="11" x="-26" y="-142" spawn="Path" gap="5" linkedto0="10" linkedto1="12"/>
      <WayPoint ID="12" x="392" y="-142" spawn="Path" linkedto0="11"/>
    </Submarine>"#
        );
        let chars = characters();
        let mut sim = crew_sub(&xml);
        let bot = send_across(&mut sim, &chars, false);
        let mut crosses = false;
        // (A new bot waits up to 2 s before its first path.)
        for _ in 0..240 {
            sim.tick();
            crosses |= sim.ai_path(bot).iter().any(|p| p[0] > 100.0);
        }
        assert_eq!(crosses, open, "button at {x}");
    }
}

/// §6.7: damaging the outpost's walls first earns a warning, then an
/// arrest, then deadly force, and at last the outpost turns on the crew.
/// A witness counts no more than 20 per second.
#[test]
fn damaging_the_outpost_brings_the_guard() {
    let chars = characters();
    let (mut sim, me, merchant, guard) = outpost_in(&chars, room_of("Outpost"));
    let events = Document::parse(
        r#"<RandomEvents><EventPrefabs><ScriptedEvent identifier="told" tags="crewhostileannouncement" commonness="0">
          <SetDataAction identifier="told" value="1" operation="Add"/></ScriptedEvent></EventPrefabs></RandomEvents>"#,
    )
    .expect("events");
    let events = EventContent::build(
        &[EventSource {
            root: &events.root,
            priority: 0,
            package: "Test",
            path: "e.xml",
            core: true,
        }],
        &[],
    );
    sim.set_event_content(Arc::new(events), None, EventSpawnContent::default());
    sim.set_event_campaign(true);
    let wall = EntityId(2);
    ticks(&mut sim, 60);
    lines(&mut sim);
    let hit = |sim: &mut Simulation, damage: f32| {
        assert!(sim.damage_wall_section(wall, 1, damage, Some(me)));
        ticks(sim, 1);
    };
    hit(&mut sim, 4.0);
    ticks(&mut sim, 90);
    assert_eq!(sim.ai_combat(guard), None);
    assert!(lines(&mut sim).is_empty(), "a scratch is no matter");
    hit(&mut sim, 6.0);
    ticks(&mut sim, 90);
    let said = lines(&mut sim);
    let warnings = said.iter().filter(|l| *l == "dialogdamagewallswarning");
    assert_eq!(warnings.count(), 1, "{said:?}");
    assert_eq!(sim.ai_combat(guard), None);
    assert!(sim.take_campaign_events().iter().any(|e| matches!(
        e,
        CampaignEvent::StructureDamaged { sub: 0, damage } if *damage == 6.0
    )));
    hit(&mut sim, 15.0);
    ticks(&mut sim, 90);
    assert_eq!(sim.ai_combat(guard), Some((me, Mode::Arrest)));
    assert_eq!(sim.ai_combat(merchant), None);
    assert!(!sim.ai_criminal(me));
    // 20 per second at the most: a big hole alone is not a crime yet.
    hit(&mut sim, 60.0);
    assert!(!sim.ai_criminal(me));
    ticks(&mut sim, 70);
    hit(&mut sim, 60.0);
    assert!(sim.ai_criminal(me));
    assert!(!sim.is_team_hostile(guard, Team::Team1));
    for _ in 0..7 {
        ticks(&mut sim, 70);
        hit(&mut sim, 30.0);
        sim.damage_wall_section(wall, 1, -30.0, None);
    }
    assert!(sim.is_team_hostile(guard, Team::Team1));
    assert_eq!(
        sim.event_metadata("told"),
        Some(MetaValue::Float(1.0)),
        "the outpost announces it once"
    );
}

/// `round-flow.md` §9.1 step 1: at the end of a round the crew drops the
/// stolen goods it still carries about in the outpost; its own things stay.
#[test]
fn stolen_goods_stay_in_the_outpost() {
    let chars = characters();
    let (mut sim, me, _, _) = outpost_in(&chars, room_of("Outpost"));
    sim.add_to_crew(me);
    let [stolen, own] = [-150.0, -120.0].map(|x| {
        sim.spawn_item_at("headset", [x, -150.0], Some(0))
            .expect("item")
    });
    sim.set_illegitimate_items([stolen]);
    for i in [stolen, own] {
        assert!(sim.put_in_character(me, i, None, Some(me)));
    }
    assert_eq!(sim.drop_stolen_goods(), [stolen]);
    let store = sim.inventories().expect("inventories");
    assert_eq!(store.parent(stolen), None);
    assert!(store.parent(own).is_some());
}
