// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Wiring and circuit boxes on hand-written fixtures
//! (`docs/specs/wiring.md` §15, `docs/specs/circuit-box.md` §15): rewiring
//! updates the signal and power graphs, wire limits, locks, the shock roll,
//! a circuit box computing with its components, the full wire container
//! rule and the box save element.

use std::path::{Path, PathBuf};

use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::interaction::{InteractionInput, KeyState};
use abyssal_sim::sim::signals::logic::Logic;
use abyssal_sim::sim::wiring::circuit_box::{CircuitBoxError, End, IoKind};
use abyssal_sim::sim::wiring::{ReleaseOutcome, WiringEvent, WiringSettings};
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

const WALKER: &str = r#"<Character SpeciesName="Walker" humanoid="true" caninteract="true">
  <health vitality="100"/>
  <inventory slots="Card, RightHand, LeftHand, Any, Any" accessiblewhenalive="true"/>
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

const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" body="true" width="16" height="16"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
</prefabs>"#;

/// Test items (written for these tests).
const ITEMS: &str = r##"<Items>
  <Item identifier="wire" tags="wire" scale="0.5"><Sprite texture="w.png" sourcerect="0,0,4,4"/>
    <Wire/><Holdable slots="Any,RightHand,LeftHand"/></Item>
  <Item identifier="shortwire" name="Short wire" tags="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/>
    <Wire maxlength="100"/><Holdable slots="Any,RightHand,LeftHand"/></Item>
  <Item identifier="redwire" name="Red wire" tags="wire"><Sprite texture="w.png" sourcerect="0,0,4,4" color="255,0,0,255"/>
    <Wire/><Holdable slots="Any,RightHand,LeftHand"/></Item>
  <Item identifier="detector"><Sprite texture="d.png" sourcerect="0,0,16,16"/>
    <ConnectionPanel canbeselected="true" hudpriority="10"><output name="state_out"/></ConnectionPanel></Item>
  <Item identifier="screwdriver" tags="smallitem,tool"><Sprite texture="s.png" sourcerect="0,0,8,8"/>
    <Holdable slots="Any,RightHand,LeftHand"/></Item>
  <Item identifier="jbox"><Sprite texture="j.png" sourcerect="0,0,55,88"/>
    <ConnectionPanel selectkey="Action" canbeselected="true" hudpriority="10" msg="ItemMsgRewireScrewdriver">
      <RequiredItem items="screwdriver" type="Equipped"/>
      <output name="signal_out"/></ConnectionPanel>
    <Repairable selectkey="Action" RepairThreshold="80" fixDurationHighSkill="5" fixDurationLowSkill="25" hudpriority="10">
      <RequiredItem items="screwdriver" type="Equipped"/></Repairable></Item>
  <Item identifier="terminal"><Sprite texture="t.png" sourcerect="0,0,16,16"/><Terminal/>
    <ConnectionPanel canbeselected="true"><input name="signal_in"/><input name="set_state"/>
      <output name="signal_out" maxplayerconnectablewires="1"/></ConnectionPanel></Item>
  <Item identifier="jb" tags="junctionbox"><Sprite texture="j.png" sourcerect="0,0,16,16"/><PowerTransfer/>
    <ConnectionPanel canbeselected="true"><output name="power"/></ConnectionPanel></Item>
  <Item identifier="fan"><Sprite texture="f.png" sourcerect="0,0,16,16"/><Powered powerconsumption="10"/>
    <ConnectionPanel canbeselected="true"><input name="power_in"/></ConnectionPanel></Item>
  <Item identifier="hot"><Sprite texture="h.png" sourcerect="0,0,16,16"/>
    <ConnectionPanel canbeselected="true">
      <RequiredSkill identifier="electrical" level="55"/>
      <StatusEffect type="OnFailure" target="Character"/>
      <output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="hotunpowered"><Sprite texture="h.png" sourcerect="0,0,16,16"/><Powered powerconsumption="10"/>
    <ConnectionPanel canbeselected="true">
      <RequiredSkill identifier="electrical" level="55"/>
      <input name="power_in"/><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="fpgacircuit" tags="smallitem"><Sprite texture="c.png" sourcerect="0,0,8,8"/>
    <Holdable slots="Any,RightHand,LeftHand"/></Item>
  <Item identifier="andcomponent" name="And" tags="smallitem,circuitboxcomponent" signalcomponentcolor="#6c7dd5">
    <Sprite texture="c.png" sourcerect="0,0,8,8"/><AndComponent/>
    <Holdable slots="Any,RightHand,LeftHand"/>
    <ConnectionPanel><input name="signal_in1"/><input name="signal_in2"/><input name="set_output"/>
      <input name="set_falseoutput"/><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="notcomponent" name="Not" tags="smallitem,circuitboxcomponent">
    <Sprite texture="c.png" sourcerect="0,0,8,8"/><NotComponent/>
    <Holdable slots="Any,RightHand,LeftHand"/>
    <ConnectionPanel><input name="signal_in"/><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="circuitbox"><Sprite texture="b.png" sourcerect="0,0,32,32"/>
    <ConnectionPanel canbeselected="true" hudpriority="10">
      <input name="signal_in1"/><input name="signal_in2"/>
      <output name="signal_out1"/><output name="signal_out2"/>
      <input name="signal_in0" displayorderoverride="-1"/><output name="signal_out0" displayorderoverride="-1"/>
    </ConnectionPanel>
    <ItemContainer capacity="4" maxstacksize="1" canbeselected="false" drawinventory="false">
      <Containable items="circuitboxcomponent"/></ItemContainer>
    <ItemContainer capacity="1" maxstacksize="1" canbeselected="false" drawinventory="false">
      <Containable items="wire"/></ItemContainer>
    <CircuitBox canbeselected="true"/></Item>
</Items>"##;

fn items_doc() -> &'static Document {
    static DOC: std::sync::OnceLock<&'static Document> = std::sync::OnceLock::new();
    DOC.get_or_init(|| Box::leak(Box::new(Document::parse(ITEMS).expect("items"))))
}

fn map_prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let structures: &'static Document =
        Box::leak(Box::new(Document::parse(STRUCTURES).expect("structures")));
    let prefabs = MapPrefabs::build(&[
        PrefabFile {
            root: &structures.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind: PrefabKind::Structure,
        },
        PrefabFile {
            root: &items_doc().root,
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

const FLOOR: f32 = -200.0;

/// A submarine with a hull, a floor and `items` (raw item XML).
fn sim_with(items: &str) -> Simulation {
    let xml = format!(
        r#"<Submarine name="Wiring" gameversion="1.15.40.0"><Hull ID="1" rect="-1000,200,2000,400"/><Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>{items}</Submarine>"#
    );
    let prefabs = map_prefabs();
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, &prefabs, SimOptions::default())
}

/// A controlled walker standing at `x`.
fn walker(sim: &mut Simulation, x: f32) -> EntityId {
    let chars = characters();
    let ch = sim
        .spawn_character(&chars, "Walker", [x, FLOOR + 115.0])
        .expect("spawn");
    assert!(sim.create_character_inventory(&chars, ch, ""));
    assert!(sim.set_character_input(ch, Some(MovementInput::default())));
    for _ in 0..30 {
        sim.tick();
    }
    ch
}

/// Spawns a wire into the walker's inventory and equips it.
fn hold_wire(sim: &mut Simulation, ch: EntityId, identifier: &str) -> EntityId {
    let w = sim.spawn_item_in_inventory(ch, identifier).expect("wire");
    let held = sim.inventories().expect("inventories").held_items(ch);
    if !held.contains(&w) {
        assert!(sim.equip_item(ch, w));
    }
    assert!(sim.inventories().expect("inv").held_items(ch).contains(&w));
    w
}

fn terminal_lines(sim: &Simulation, id: u16) -> Vec<String> {
    let parts = sim.signal_components(EntityId(id)).expect("terminal");
    match &parts.0[0].kind {
        Logic::Terminal(t) => t.history.iter().map(|l| l.text.clone()).collect(),
        other => panic!("not a terminal: {other:?}"),
    }
}

fn exists(sim: &Simulation, id: EntityId) -> bool {
    sim.world()
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(id)
        .is_some()
}

fn wires_on(sim: &Simulation, item: u16, name: &str) -> usize {
    sim.power().connection_wire_count(EntityId(item), name)
}

/// The §13.1 sequence on a small fixture: detector 3 wired (wire 6) to
/// terminal 4; terminal 5 is the new target.
const REWIRE: &str = r#"
<Item name="" ID="3" identifier="detector" rect="-707,-100,22,21"><ConnectionPanel><output name="state_out"><link w="6" i="0"/></output></ConnectionPanel></Item>
<Item name="" ID="4" identifier="terminal" rect="-708,-50,24,60"><ConnectionPanel><input name="signal_in"><link w="6" i="1"/></input><input name="set_state"/><output name="signal_out"/></ConnectionPanel></Item>
<Item name="" ID="5" identifier="terminal" rect="-276,-50,24,60"><ConnectionPanel><input name="signal_in"/><input name="set_state"/><output name="signal_out"/></ConnectionPanel></Item>
<Item name="" ID="6" identifier="wire" rect="0,0,4,4"><Wire nodes="-696;-104;-696;-112"/></Item>
"#;

/// `wiring.md` §6.2–§6.5, §8, §13.1: disconnecting and connecting update
/// the signal recipients; nodes follow the rules.
#[test]
fn rewiring_updates_the_signal_graph() {
    let mut sim = sim_with(REWIRE);
    let ch = walker(&mut sim, -600.0);
    assert!(sim.send_signal(EntityId(3), "state_out", "a"));
    assert_eq!(terminal_lines(&sim, 4), vec!["a"]);
    // Release wire 6 in the empty area of the detector's panel: it hangs
    // there, still connected to terminal 4.
    let out = sim.rewire_elsewhere(ch, EntityId(3), EntityId(6));
    assert_eq!(out, ReleaseOutcome::Changed);
    assert_eq!(sim.hanging_wires(EntityId(3)), vec![EntityId(6)]);
    assert_eq!(wires_on(&sim, 3, "state_out"), 0);
    assert_eq!(wires_on(&sim, 4, "signal_in"), 1);
    assert!(sim.send_signal(EntityId(3), "state_out", "b"));
    assert_eq!(terminal_lines(&sim, 4), vec!["a"]);
    let events = sim.take_wiring_events();
    assert!(events.contains(&WiringEvent::Rewired { item: EntityId(3) }));
    // The hanging wire is saved as disconnected on the detector.
    let (panels, _) = sim.wiring_save();
    let det = panels.iter().find(|p| p.item == EntityId(3)).expect("det");
    assert_eq!(det.disconnected, vec![EntityId(6)]);
    // A new held wire: dropped on the detector's state_out, then on
    // terminal 5's signal_in (§6.5).
    let w = hold_wire(&mut sim, ch, "wire");
    let view = sim.panel_view(EntityId(3)).expect("panel");
    assert!(view.held.is_none(), "no user yet");
    assert_eq!(
        sim.rewire_on_connector(ch, EntityId(3), w, 0),
        ReleaseOutcome::Changed
    );
    let st = sim.wire_state(w).expect("wire");
    assert!(st.active, "held with one end");
    // Node at the detector's centre (−696, −110.5) rounded to the grid.
    assert_eq!(st.nodes, vec![[-696.0, -112.0]]);
    assert_eq!(
        sim.rewire_on_connector(ch, EntityId(5), w, 0),
        ReleaseOutcome::Changed
    );
    let st = sim.wire_state(w).expect("wire");
    assert!(!st.active);
    assert_eq!(st.nodes, vec![[-696.0, -112.0], [-264.0, -80.0]]);
    // Drop on connect: the wire left the hand.
    assert!(!sim.inventories().expect("inv").held_items(ch).contains(&w));
    assert_eq!(
        sim.wire_end_items(w),
        [Some((EntityId(3), 0)), Some((EntityId(5), 0))]
    );
    assert!(sim.send_signal(EntityId(3), "state_out", "c"));
    assert_eq!(terminal_lines(&sim, 5), vec!["c"]);
    assert_eq!(terminal_lines(&sim, 4), vec!["a"]);
    // Moving an end between two connectors of one panel keeps the nodes
    // and adds none.
    assert_eq!(
        sim.rewire_on_connector(ch, EntityId(5), w, 1),
        ReleaseOutcome::Changed
    );
    assert_eq!(sim.wire_state(w).expect("w").nodes.len(), 2);
    assert_eq!(wires_on(&sim, 5, "set_state"), 1);
    assert_eq!(wires_on(&sim, 5, "signal_in"), 0);
    // Saved links are sorted by wire id with their end.
    let (panels, wires) = sim.wiring_save();
    let t5 = panels.iter().find(|p| p.item == EntityId(5)).expect("t5");
    assert_eq!(t5.connections[1].links, vec![(w, 1)]);
    let ws = wires.iter().find(|x| x.item == w).expect("w");
    assert_eq!(ws.nodes_attr().as_deref(), Some("-696;-112;-264;-80"));
}

/// `wiring.md` §6.4, §7.1: taking a wire into the inventory clears it.
#[test]
fn equipping_a_wire_clears_it() {
    let mut sim = sim_with(REWIRE);
    let ch = walker(&mut sim, -600.0);
    assert!(!sim.can_take_off_wire(EntityId(4), EntityId(6), Some(0)));
    assert_eq!(
        sim.rewire_elsewhere(ch, EntityId(3), EntityId(6)),
        ReleaseOutcome::Changed
    );
    // Now free at the detector: it may leave terminal 4's panel.
    assert!(sim.can_take_off_wire(EntityId(4), EntityId(6), Some(0)));
    assert!(sim.put_in_character(ch, EntityId(6), None, Some(ch)));
    if !sim
        .inventories()
        .expect("inv")
        .held_items(ch)
        .contains(&EntityId(6))
    {
        assert!(sim.equip_item(ch, EntityId(6)));
    }
    assert_eq!(sim.wire_end_items(EntityId(6)), [None, None]);
    assert!(sim.wire_state(EntityId(6)).expect("w").nodes.is_empty());
    assert!(sim.hanging_wires(EntityId(3)).is_empty());
    assert_eq!(wires_on(&sim, 4, "signal_in"), 0);
}

/// `power.md` §3.5 through rewiring: the grid follows the wire.
#[test]
fn rewiring_updates_the_power_graph() {
    let mut sim = sim_with(
        r#"
<Item name="" ID="3" identifier="jb" rect="0,0,16,16"><ConnectionPanel><output name="power"><link w="5" i="0"/></output></ConnectionPanel></Item>
<Item name="" ID="4" identifier="fan" rect="100,0,16,16"><ConnectionPanel><input name="power_in"><link w="5" i="1"/></input></ConnectionPanel></Item>
<Item name="" ID="5" identifier="wire" rect="0,0,4,4"><Wire/></Item>
"#,
    );
    let ch = walker(&mut sim, 0.0);
    sim.tick();
    let pin = sim.power().connection_id(EntityId(4), 0).expect("pin");
    assert!(sim.power().grid_of(pin).is_some_and(|g| g.is_live()));
    let before = sim.power().grid_count();
    assert_eq!(before, 1);
    assert_eq!(
        sim.rewire_elsewhere(ch, EntityId(4), EntityId(5)),
        ReleaseOutcome::Changed
    );
    sim.tick();
    assert!(!sim.power().grid_of(pin).is_some_and(|g| g.is_live()));
    // Back onto the fan's power_in: one grid again.
    assert_eq!(
        sim.rewire_on_connector(ch, EntityId(4), EntityId(5), 0),
        ReleaseOutcome::Changed
    );
    sim.tick();
    assert!(sim.power().grid_of(pin).is_some_and(|g| g.is_live()));
    assert_eq!(sim.power().grid_count(), 1);
}

/// `wiring.md` §6.2: max player-connectable wires and full connections.
#[test]
fn connector_limits() {
    let mut sim = sim_with(
        r#"
<Item name="" ID="3" identifier="terminal" rect="0,0,16,16"/>
<Item name="" ID="4" identifier="detector" rect="100,0,16,16"/>
"#,
    );
    let ch = walker(&mut sim, 0.0);
    let a = hold_wire(&mut sim, ch, "wire");
    // Terminal output: maxplayerconnectablewires = 1.
    assert_eq!(
        sim.rewire_on_connector(ch, EntityId(3), a, 2),
        ReleaseOutcome::Changed
    );
    let b = hold_wire(&mut sim, ch, "redwire");
    assert_eq!(
        sim.rewire_on_connector(ch, EntityId(3), b, 2),
        ReleaseOutcome::Unchanged
    );
    // The same wire twice on one connection is refused too.
    assert_eq!(
        sim.rewire_on_connector(ch, EntityId(3), a, 2),
        ReleaseOutcome::Unchanged
    );
    // Five saved wires fill the detector's output (default max wires).
    let mut full = String::from(
        r#"<Item name="" ID="3" identifier="detector" rect="0,0,16,16"><ConnectionPanel><output name="state_out">"#,
    );
    for w in 4..9 {
        full.push_str(&format!(r#"<link w="{w}" i="0"/>"#));
    }
    full.push_str("</output></ConnectionPanel></Item>");
    for w in 4..9 {
        full.push_str(&format!(
            r#"<Item name="" ID="{w}" identifier="wire" rect="0,0,4,4"><Wire/></Item>"#
        ));
    }
    let mut sim = sim_with(&full);
    let ch = walker(&mut sim, 0.0);
    assert_eq!(wires_on(&sim, 3, "state_out"), 5);
    let extra = hold_wire(&mut sim, ch, "wire");
    assert_eq!(
        sim.rewire_on_connector(ch, EntityId(3), extra, 0),
        ReleaseOutcome::Unchanged
    );
}

/// `wiring.md` §7.4–§7.5: node placement limits, the length limit and the
/// snap at 1.5 × `MaxLength`.
#[test]
fn wire_length_limits() {
    let mut sim = sim_with(r#"<Item name="" ID="3" identifier="detector" rect="0,-150,16,16"/>"#);
    let ch = walker(&mut sim, 40.0);
    let w = hold_wire(&mut sim, ch, "shortwire");
    assert_eq!(
        sim.rewire_on_connector(ch, EntityId(3), w, 0),
        ReleaseOutcome::Changed
    );
    // Within the limit: nothing happens.
    sim.set_character_cursor(ch, Some([40.0, -150.0]));
    for _ in 0..10 {
        sim.tick();
    }
    assert!(sim.wire_end_items(w)[0].is_some());
    let next = sim.wire_state(w).expect("w").next_node;
    assert!(next.is_some(), "inside a hull the next node can be placed");
    // Far beyond 1.5 × 100 px: the wire snaps off.
    assert!(sim.teleport_character(ch, [600.0, FLOOR + 115.0]));
    for _ in 0..5 {
        sim.tick();
    }
    assert_eq!(sim.wire_end_items(w), [None, None]);
    assert!(
        sim.take_wiring_events()
            .contains(&WiringEvent::Snapped { wire: w })
    );
}

/// `wiring.md` §3.1, §6.1: a locked panel cannot be rewired.
#[test]
fn locked_panels_refuse_rewiring() {
    let mut sim = sim_with(REWIRE);
    let ch = walker(&mut sim, -600.0);
    assert!(sim.set_panel_locked(EntityId(4), true));
    // Locked at either end locks the wire (§3.3).
    assert!(!sim.can_drag_wire(EntityId(3), EntityId(6)));
    assert_eq!(
        sim.rewire_elsewhere(ch, EntityId(3), EntityId(6)),
        ReleaseOutcome::Unchanged
    );
    let view = sim.panel_view(EntityId(3)).expect("view");
    assert!(view.connections[0].wires[0].locked);
    assert!(sim.set_panel_locked(EntityId(4), false));
    assert!(sim.can_drag_wire(EntityId(3), EntityId(6)));
    // The sub editor ignores locks.
    assert!(sim.set_panel_locked(EntityId(4), true));
    sim.set_wiring_settings(WiringSettings {
        editor: true,
        ..WiringSettings::default()
    });
    assert!(sim.can_drag_wire(EntityId(3), EntityId(6)));
}

/// `wiring.md` §6.7: skill-gated panels shock with probability 1 − 2d;
/// an unpowered panel item never shocks.
#[test]
fn shock_roll() {
    let mut sim = sim_with(
        r#"
<Item name="" ID="3" identifier="hot" rect="0,0,16,16"/>
<Item name="" ID="4" identifier="hotunpowered" rect="40,0,16,16"/>
<Item name="" ID="5" identifier="terminal" rect="80,0,16,16"/>
"#,
    );
    let ch = walker(&mut sim, 0.0);
    let w = hold_wire(&mut sim, ch, "wire");
    let mut shocks = 0;
    let n = 400;
    for _ in 0..n {
        match sim.rewire_on_connector(ch, EntityId(3), w, 0) {
            ReleaseOutcome::Shocked => shocks += 1,
            ReleaseOutcome::Changed => {
                sim.disconnect_wire_from(w, EntityId(3));
            }
            ReleaseOutcome::Unchanged => panic!("refused"),
        }
    }
    // Skill 0 against 55: d = 0.225, failure 1 − 0.225/0.5 = 55 %.
    let rate = f64::from(shocks) / f64::from(n);
    assert!((0.45..0.65).contains(&rate), "shock rate {rate}");
    assert!(
        sim.take_wiring_events()
            .iter()
            .any(|e| matches!(e, WiringEvent::Shock { .. }))
    );
    // Unpowered (voltage < 0.1): never.
    for _ in 0..50 {
        assert_eq!(
            sim.rewire_on_connector(ch, EntityId(4), w, 1),
            ReleaseOutcome::Changed
        );
        sim.disconnect_wire_from(w, EntityId(4));
    }
    // No required skill: never.
    for _ in 0..50 {
        assert_eq!(
            sim.rewire_on_connector(ch, EntityId(5), w, 2),
            ReleaseOutcome::Changed
        );
        sim.disconnect_wire_from(w, EntityId(5));
    }
}

/// A circuit box at (0, −150), a terminal on its signal_out1 (wire 5), a
/// detector on its signal_in1 (wire 6).
const BOX: &str = r#"
<Item name="" ID="3" identifier="circuitbox" rect="0,-150,32,32"><ConnectionPanel>
  <input name="signal_in1"><link w="6" i="1"/></input><input name="signal_in2"/>
  <output name="signal_out1"><link w="5" i="0"/></output><output name="signal_out2"/>
  <input name="signal_in0"/><output name="signal_out0"/></ConnectionPanel></Item>
<Item name="" ID="4" identifier="terminal" rect="100,-150,16,16"><ConnectionPanel><input name="signal_in"><link w="5" i="1"/></input><input name="set_state"/><output name="signal_out"/></ConnectionPanel></Item>
<Item name="" ID="5" identifier="wire" rect="0,0,4,4"><Wire/></Item>
<Item name="" ID="6" identifier="wire" rect="0,0,4,4"><Wire/></Item>
<Item name="" ID="7" identifier="detector" rect="-100,-150,16,16"><ConnectionPanel><output name="state_out"><link w="6" i="0"/></output></ConnectionPanel></Item>
"#;

/// `circuit-box.md` §13.2 on a small box: placing an AND with its
/// resource, wiring pins and components, the box computing, deleting.
#[test]
fn circuit_box_computes_with_its_components() {
    let mut sim = sim_with(BOX);
    let ch = walker(&mut sim, 0.0);
    let view = sim.circuit_box_view(EntityId(3)).expect("box");
    // Pins in display order: the −1 overrides first.
    let names: Vec<&str> = view.inputs.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["signal_in0", "signal_in1", "signal_in2"]);
    assert_eq!((view.used, view.capacity), (0, 4));
    let and = sim.prefab_index("andcomponent").expect("and");
    // No resource: refused silently.
    assert_eq!(
        sim.circuit_box_add_component(Some(ch), EntityId(3), and, [0.0, 300.0]),
        Err(CircuitBoxError::NoResource)
    );
    // An fpga circuit and an AND: the exact prefab is used first.
    let fpga = sim
        .spawn_item_in_inventory(ch, "fpgacircuit")
        .expect("fpga");
    let and_item = sim
        .spawn_item_in_inventory(ch, "andcomponent")
        .expect("and");
    assert_eq!(sim.circuit_box_resource(ch, and), Some(and_item));
    let id = sim
        .circuit_box_add_component(Some(ch), EntityId(3), and, [0.0, 300.0])
        .expect("added");
    assert_eq!(id, 0);
    assert_eq!(sim.circuit_box_resource(ch, and), Some(fpga));
    let comp_item = sim.circuit_box(EntityId(3)).expect("box").components[0].item;
    // Pin → AND inputs, AND → output pin.
    let pin = |n: &str| End::Pin(n.into());
    let cin = |n: &str| End::Component { id, name: n.into() };
    assert_eq!(
        sim.circuit_box_add_wire(EntityId(3), pin("signal_in1"), cin("signal_in1"), "redwire"),
        Ok(0)
    );
    // Order does not matter: from = the source.
    assert_eq!(
        sim.circuit_box_add_wire(EntityId(3), cin("signal_in2"), pin("signal_in1"), "redwire"),
        Ok(1)
    );
    assert_eq!(
        sim.circuit_box_add_wire(
            EntityId(3),
            cin("signal_out"),
            pin("signal_out1"),
            "redwire"
        ),
        Ok(2)
    );
    // Two sinks are refused.
    assert_eq!(
        sim.circuit_box_add_wire(
            EntityId(3),
            cin("signal_in1"),
            pin("signal_out2"),
            "redwire"
        ),
        Err(CircuitBoxError::Roles)
    );
    // The detector sends "1" into the box's signal_in1 → both AND inputs.
    sim.set_signal_log(true);
    assert!(sim.send_signal(EntityId(7), "state_out", "1"));
    sim.tick();
    let log = sim.take_signal_log();
    let out: Vec<_> = log
        .iter()
        .filter(|s| s.item == EntityId(3) && s.connection == "signal_out1")
        .collect();
    assert!(!out.is_empty(), "{log:?}");
    // The AND's fresh signal is step 1 at its send; the box's send is 2.
    assert_eq!(out[0].step, 2);
    assert_eq!(out[0].value, "1");
    assert_eq!(
        terminal_lines(&sim, 4).first().map(String::as_str),
        Some("1")
    );
    // Save element (§9.1).
    let el = sim.circuit_box_element(EntityId(3)).expect("element");
    let comp = el
        .children
        .iter()
        .find(|c| c.name == "Component")
        .expect("c");
    assert_eq!(comp.attr("backingitemid"), Some("0,0"));
    assert_eq!(comp.attr("usedresource"), Some("andcomponent"));
    assert_eq!(comp.attr("position"), Some("0,300"));
    let wires: Vec<_> = el.children.iter().filter(|c| c.name == "Wire").collect();
    assert_eq!(wires.len(), 3);
    assert_eq!(wires[0].attr("backingitemid"), Some(""));
    let to = wires[0]
        .children
        .iter()
        .find(|c| c.name == "To")
        .expect("to");
    assert_eq!(to.attr("target"), Some("0"));
    // Deleting refunds the AND and removes its wires.
    sim.circuit_box_remove_components(Some(ch), EntityId(3), &[id])
        .expect("removed");
    let bx = sim.circuit_box(EntityId(3)).expect("box");
    assert!(bx.components.is_empty() && bx.wires.is_empty());
    assert!(!exists(&sim, comp_item), "backing item removed");
    assert!(sim.circuit_box_resource(ch, and).is_some_and(|r| r != fpga));
}

/// `circuit-box.md` §6.1, §17 decision 2: internal wires are items in the
/// wire container; when it is full no wire is created.
#[test]
fn internal_wires_and_the_full_wire_container() {
    let mut sim = sim_with(BOX);
    sim.set_wiring_settings(WiringSettings {
        editor: true,
        ..WiringSettings::default()
    });
    let and = sim.prefab_index("andcomponent").expect("and");
    let not = sim.prefab_index("notcomponent").expect("not");
    let a = sim
        .circuit_box_add_component(None, EntityId(3), and, [0.0, 0.0])
        .expect("and");
    let n = sim
        .circuit_box_add_component(None, EntityId(3), not, [300.0, 0.0])
        .expect("not");
    let out = |id: u16| End::Component {
        id,
        name: "signal_out".into(),
    };
    let input = |id: u16, s: &str| End::Component { id, name: s.into() };
    // Same component: refused.
    assert_eq!(
        sim.circuit_box_add_wire(EntityId(3), out(a), input(a, "signal_in1"), "redwire"),
        Err(CircuitBoxError::SameComponent)
    );
    let w = sim
        .circuit_box_add_wire(EntityId(3), out(a), input(n, "signal_in"), "redwire")
        .expect("internal wire");
    let bx = sim.circuit_box(EntityId(3)).expect("box").clone();
    let backing = bx.wires[0].backing.expect("backing item");
    assert_eq!(w, 0);
    let a_item = bx.components[0].item;
    let n_item = bx.components[1].item;
    assert_eq!(
        sim.wire_end_items(backing),
        [Some((a_item, 4)), Some((n_item, 0))]
    );
    assert!(!sim.wire_state(backing).expect("w").drop_on_connect);
    // The wire container (capacity 1) is full now: the next internal
    // wire is not created.
    assert_eq!(
        sim.circuit_box_add_wire(EntityId(3), out(n), input(a, "signal_in2"), "redwire"),
        Err(CircuitBoxError::ContainerFull)
    );
    assert_eq!(sim.circuit_box(EntityId(3)).expect("box").wires.len(), 1);
    // Removing the wire removes its item.
    sim.circuit_box_remove_wires(EntityId(3), &[w])
        .expect("removed");
    assert!(!exists(&sim, backing));
    assert_eq!(sim.power().connection_wire_count(a_item, "signal_out"), 0);
}

/// `circuit-box.md` §9.2, §4.2: a saved box with a pass-through wire and
/// overrides; pin renames reach the panel (§7.2); locked boxes refuse.
#[test]
fn circuit_box_loads_and_passes_through() {
    let saved = r##"<CircuitBox Locked="False">
  <InputNode pos="-626.6631,-42.155884"><ConnectionLabelOverride name="signal_in1" value="terminal_in"/></InputNode>
  <OutputNode pos="512,0"/>
  <Wire id="7" backingitemid="" prefab="redwire"><From name="signal_in1" target=""/><To name="signal_out1" target=""/></Wire>
  <Wire id="8" backingitemid="" prefab="nosuchwire"><From name="signal_in2" target=""/><To name="signal_out2" target=""/></Wire>
  <Label id="0" color="#7ED3E0" position="10,20" size="300,200" header="Head" body="Body"/>
</CircuitBox>"##;
    let items = BOX.replace(
        r#"<output name="signal_out0"/></ConnectionPanel></Item>"#,
        &format!(r#"<output name="signal_out0"/></ConnectionPanel>{saved}</Item>"#),
    );
    let mut sim = sim_with(&items);
    let bx = sim.circuit_box(EntityId(3)).expect("box").clone();
    assert_eq!(bx.input_node.position, [-626.6631, -42.155884]);
    assert_eq!(bx.wires.len(), 1, "the unknown prefab's wire is skipped");
    assert_eq!(bx.labels[0].color, [0x7E, 0xD3, 0xE0, 255]);
    let view = sim.panel_view(EntityId(3)).expect("panel");
    assert_eq!(
        view.connections[0].label_override.as_deref(),
        Some("terminal_in")
    );
    sim.set_signal_log(true);
    assert!(sim.send_signal(EntityId(7), "state_out", "x"));
    let log = sim.take_signal_log();
    let pass = log
        .iter()
        .find(|s| s.item == EntityId(3) && s.connection == "signal_out1")
        .expect("pass-through send");
    // Detector send step 1, the box's send step 2.
    assert_eq!(pass.step, 2);
    assert_eq!(terminal_lines(&sim, 4), vec!["x"]);
    // Save round trip keeps the label colour format and the empty target.
    let el = sim.circuit_box_element(EntityId(3)).expect("el");
    let label = el.children.iter().find(|c| c.name == "Label").expect("l");
    assert_eq!(label.attr("color"), Some("#7ED3E0"));
    // Rename: > 32 characters rejects the set, blank removes.
    assert_eq!(
        sim.circuit_box_rename_pins(
            EntityId(3),
            IoKind::Input,
            &[("signal_in2".into(), "x".repeat(33))]
        ),
        Err(CircuitBoxError::LabelTooLong)
    );
    sim.circuit_box_rename_pins(
        EntityId(3),
        IoKind::Input,
        &[("signal_in1".into(), " ".into())],
    )
    .expect("renamed");
    let view = sim.panel_view(EntityId(3)).expect("panel");
    assert_eq!(view.connections[0].label_override, None);
    // Locked: changes are refused, moves are not (quirk §3).
    sim.set_circuit_box_locked(EntityId(3), true).expect("lock");
    assert_eq!(
        sim.circuit_box_add_label(EntityId(3), [0.0; 2], [0, 0, 255, 255]),
        Err(CircuitBoxError::Locked)
    );
    assert!(
        sim.circuit_box_move(EntityId(3), &[], &[IoKind::Output], &[0], [8.0, 0.0])
            .is_ok()
    );
    assert_eq!(
        sim.circuit_box(EntityId(3))
            .expect("box")
            .output_node
            .position,
        [520.0, 0.0]
    );
}

/// `wiring.md` §4, `interaction.md` §6.3: the Use key with a screwdriver
/// selects the panel and makes the character its user; without one the
/// panel stays closed.
#[test]
fn screwdriver_opens_the_panel() {
    let mut sim = sim_with(r#"<Item name="" ID="3" identifier="jbox" rect="40,-110,55,88"/>"#);
    // The viewer's repair stand-in (no repair interface yet): selecting a
    // repairable starts a repair. On an intact item it must not, or the
    // finished "repair" deselects the item and closes the panel.
    let mut repair = sim.repair_config();
    repair.start_on_select = true;
    sim.set_repair_config(repair);
    let ch = walker(&mut sim, 0.0);
    let at = [67.0, -154.0];
    let press = |sim: &mut Simulation| {
        sim.set_character_cursor(ch, Some(at));
        let input = InteractionInput {
            use_key: KeyState {
                held: true,
                hit: true,
            },
            ..InteractionInput::default()
        };
        assert!(sim.set_interaction_input(ch, input));
        sim.tick();
        sim.set_interaction_input(ch, InteractionInput::default());
        sim.tick();
    };
    press(&mut sim);
    assert_eq!(sim.panel_in_use(ch), None, "no screwdriver");
    let s = sim
        .spawn_item_in_inventory(ch, "screwdriver")
        .expect("screwdriver");
    if !sim.inventories().expect("inv").held_items(ch).contains(&s) {
        assert!(sim.equip_item(ch, s));
    }
    press(&mut sim);
    eprintln!(
        "{:?}",
        sim.interaction(ch).map(|v| (v.selected, v.secondary))
    );
    assert_eq!(sim.panel_in_use(ch), Some(EntityId(3)));
    assert!(sim.panel_view(EntityId(3)).is_some());
    for _ in 0..10 {
        sim.tick();
    }
    assert_eq!(sim.panel_in_use(ch), Some(EntityId(3)), "the user stays");
}
