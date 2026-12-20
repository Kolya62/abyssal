// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The crew manager in the simulation (`docs/specs/crew-and-orders.md`
//! §2.3, §4.8, §9, §10; `docs/specs/chat.md` §4): crew membership, order
//! issuing with hearing, reports, speech and death. Hand-written fixtures
//! only.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::jobs::{CrewContent, JobsFile, Team};
use abyssal_content::orders::OrderPrefabs;
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::crew::{ChatEvent, ChatKind, CrewEvent, Order, OrderTarget};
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

const ORDERS: &str = r#"<Orders>
  <Order identifier="dismissed" mustmanuallyassign="true"/>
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

fn walker(sim: &mut Simulation, chars: &CharacterPrefabs, name: &str, x: f32) -> EntityId {
    let job = sim
        .crew_content()
        .jobs
        .get("mechanic")
        .cloned()
        .expect("job");
    let mut info = sim.create_info(chars, "Walker", Some((job, 0)), name);
    info.team = Team::Team1;
    sim.spawn_with_info(chars, info, [x, -100.0])
        .expect("spawn")
}

fn order(sim: &Simulation, id: &str, giver: EntityId) -> Order {
    let mut o = Order::new(sim.order_prefabs().get(id).expect("prefab").clone());
    o.giver = Some(giver);
    o
}

#[test]
fn crew_membership_orders_speech_and_death() {
    let mut sim = room();
    let chars = characters();
    let a = walker(&mut sim, &chars, "Alice", -100.0);
    let b = walker(&mut sim, &chars, "Bob", 100.0);
    assert!(sim.add_to_crew(a));
    assert!(sim.add_to_crew(b));
    sim.set_controlled(Some(a));
    let events = sim.take_crew_events();
    assert!(events.contains(&CrewEvent::Added(a)));
    assert!(events.contains(&CrewEvent::Added(b)));
    assert_eq!(sim.crew_members(), vec![a, b]);
    assert_eq!(sim.member_state(b).expect("state").list_index, -1);
    for _ in 0..5 {
        sim.tick();
    }
    assert!(sim.can_hear(b, a), "same room, close by");
    // A targeted order lands in the recipient's list and the giver speaks.
    let mut o = order(&sim, "fixleaks", a);
    o.manual_priority = sim.new_order_priority(Some(b), &o);
    assert_eq!(o.manual_priority, 3);
    assert!(sim.issue_order(Some(b), o, "Bob, start fixing leaks!", true));
    let list = sim.character_orders(b);
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].identifier(), "fixleaks");
    assert!(
        sim.take_crew_events()
            .iter()
            .any(|e| matches!(e, CrewEvent::OrdersChanged { character, .. } if *character == b))
    );
    sim.tick();
    let chat = sim.take_chat_events();
    let message = chat.iter().find_map(|e| match e {
        ChatEvent::Message(m) => Some(m.clone()),
        _ => None,
    });
    let message = message.expect("the giver's line");
    assert_eq!(message.kind, ChatKind::Default, "no radio: default type");
    assert_eq!(message.text, "Bob, start fixing leaks!", "C hears itself");
    assert_eq!(message.sender_name, "Alice");
    assert!(
        chat.iter()
            .any(|e| matches!(e, ChatEvent::Bubble { entity, .. } if *entity == a))
    );
    // A report becomes an active order on C's hull, spoken as Order.
    let hull = sim
        .member_state(a)
        .and_then(|m| m.hull)
        .expect("in the hull");
    let mut report = order(&sim, "reportfire", a);
    report.target = OrderTarget::Entity(hull);
    assert!(sim.issue_order(None, report, "Fire!", true));
    assert_eq!(sim.active_orders().len(), 1);
    sim.tick();
    let kinds: Vec<ChatKind> = sim
        .take_chat_events()
        .into_iter()
        .filter_map(|e| match e {
            ChatEvent::Message(m) => Some(m.kind),
            _ => None,
        })
        .collect();
    assert_eq!(kinds, vec![ChatKind::Order]);
    // The player types a line: not queued, sent at once.
    sim.send_player_chat("hello", "r; hello", true);
    let chat = sim.take_chat_events();
    assert!(chat.iter().any(
        |e| matches!(e, ChatEvent::Message(m) if m.text == "hello" && m.kind == ChatKind::Default)
    ));
    assert!(
        chat.iter()
            .any(|e| matches!(e, ChatEvent::Bubble { text, .. } if text == "r; hello"))
    );
    // Death: the member leaves the crew list, its index goes to the bottom.
    assert!(sim.kill_character(b));
    sim.tick();
    assert!(sim.take_crew_events().contains(&CrewEvent::Died(b)));
    assert_eq!(sim.crew_members(), vec![a]);
    assert_eq!(sim.member_state(b).expect("state").list_index, i32::MAX);
    assert!(!sim.add_to_crew(b), "dead characters are refused");
}

#[test]
fn orders_beyond_hearing_are_ignored() {
    let mut sim = room();
    let chars = characters();
    let a = walker(&mut sim, &chars, "Alice", -900.0);
    let b = walker(&mut sim, &chars, "Bob", 900.0);
    sim.add_to_crew(a);
    sim.add_to_crew(b);
    // Far beyond the 2200 speak range? 1800 apart is within: heard.
    sim.tick();
    assert!(sim.can_hear(b, a));
    let c = walker(&mut sim, &chars, "Carl", 900.0);
    sim.teleport_character(c, [5000.0, -100.0]);
    sim.add_to_crew(c);
    sim.tick();
    assert!(!sim.can_hear(c, a), "out of range without radio");
    let o = order(&sim, "fixleaks", a);
    assert!(!sim.issue_order(Some(c), o, "Carl!", true));
    assert!(sim.character_orders(c).is_empty());
    // Quick assignment picks someone who can hear.
    let o = order(&sim, "fixleaks", a);
    assert_eq!(sim.quick_assign(&o, a), b);
}

#[test]
fn radio_channel_and_presets() {
    let mut sim = room();
    let chars = characters();
    let a = walker(&mut sim, &chars, "Alice", -100.0);
    sim.add_to_crew(a);
    sim.set_controlled(Some(a));
    assert!(sim.chat_radio(a).is_none());
    let item = sim.spawn_item_in_inventory(a, "headset").expect("headset");
    assert!(sim.chat_radio(a).is_none(), "not equipped: in an Any slot");
    assert!(sim.equip_item(a, item));
    sim.tick();
    let radio = sim.chat_radio(a).expect("an equipped chat-linked radio");
    assert_eq!(radio.item, item);
    assert_eq!(radio.channel, 0);
    assert!(sim.can_use_radio(a));
    assert!(sim.set_radio_channel(item, 42));
    assert_eq!(sim.chat_radio(a).map(|r| r.channel), Some(42));
    assert!(sim.set_radio_channel(item, 20_000));
    assert_eq!(sim.chat_radio(a).map(|r| r.channel), Some(10_000));
    assert!(sim.set_radio_preset(item, 3, 77));
    assert_eq!(sim.chat_radio(a).map(|r| r.memory[3]), Some(77));
    // Nothing selected: no HUD hiding.
    let c = sim.hud_conditions(a);
    assert!(!c.hide_hud && !c.locked && !c.focus && c.selected.is_none());
}
