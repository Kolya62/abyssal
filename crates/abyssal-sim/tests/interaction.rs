// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Character–item interaction on hand-written fixtures
//! (`docs/specs/interaction.md` §18): a button wired to a door, a door
//! with integrated buttons, ladders (grab, climb, let go), a controller
//! (select, walk to the user position, deselect), containers and picking.

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};

use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::characters::{CharacterEvent, MovementInput};
use abyssal_sim::sim::interaction::{InteractionEvent, InteractionInput, KeyState};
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

/// Test items; connection order matters (saved links match by index).
const ITEMS: &str = r#"<Items>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/></Item>
  <Item identifier="idcard" tags="smallitem"><Sprite texture="i.png" sourcerect="0,0,8,8"/>
    <IdCard slots="Any,Card"/></Item>
  <Item identifier="crowbar" tags="smallitem,tool"><Sprite texture="c.png" sourcerect="0,0,8,8"/>
    <Holdable slots="Any,RightHand,LeftHand"/></Item>
  <Item identifier="button"><Sprite texture="b.png" sourcerect="0,0,16,16"/>
    <Controller direction="None" canbepicked="true">
      <RequiredItem items="idcard" type="Picked"/>
    </Controller>
    <ConnectionPanel><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="fxbutton"><Sprite texture="b.png" sourcerect="0,0,16,16"/>
    <Controller direction="None" canbepicked="true">
      <StatusEffect type="OnUse" target="This" Condition="-10"/>
    </Controller>
    <ConnectionPanel><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="door" tags="door"><Sprite texture="d.png" sourcerect="0,0,24,208"/>
    <Door canbeselected="true" canbepicked="true" pickkey="Action" PickingTime="0.5">
      <Sprite texture="d.png" sourcerect="0,0,24,208"/>
      <RequiredItem items="crowbar" type="Equipped"/>
    </Door>
    <ConnectionPanel><input name="toggle"/><input name="set_state"/><output name="state_out"/>
      <output name="activate_out"/></ConnectionPanel></Item>
  <Item identifier="doorwbuttons" tags="door" requirebodyinsidetrigger="false"><Sprite texture="d.png" sourcerect="0,0,24,208"/>
    <Door canbeselected="true" canbepicked="true" pickkey="Action" PickingTime="7.5" hasintegratedbuttons="true">
      <Sprite texture="d.png" sourcerect="0,0,24,208"/>
      <RequiredItem items="crowbar" type="Equipped" optional="true"/>
      <RequiredItem items="idcard" type="Picked" optional="true"/>
    </Door>
    <trigger x="-60" y="-140" width="170" height="85"/>
    <ConnectionPanel><input name="toggle"/><input name="set_state"/><output name="state_out"/>
      <output name="activate_out"/></ConnectionPanel></Item>
  <Item identifier="ladder" tags="ladder" scale="0.5"><Sprite texture="l.png" sourcerect="0,0,22,240"/>
    <Ladder canbeselected="true"/>
    <trigger x="-40" y="20" width="90"/></Item>
  <Item identifier="periscope" isshootable="true" requireaimtouse="false" requireaimtosecondaryuse="false"
      disableitemusagewhenselected="true" scale="0.5"><Sprite texture="p.png" sourcerect="0,0,134,203"/>
    <Controller UserPos="-35.0, -50.0" direction="Right" canbeselected="true" AllowSelectingWhenSelectedByOther="false">
      <limbposition limb="Head" position="-10,-135"/>
      <limbposition limb="Torso" position="-10,-200"/>
      <limbposition limb="LeftHand" position="67,-170"/>
      <limbposition limb="RightHand" position="67,-170"/>
    </Controller>
    <ConnectionPanel><output name="position_out"/><output name="trigger_out"/></ConnectionPanel></Item>
  <Item identifier="gun" focusonselected="true" offsetonselected="750"><Sprite texture="g.png" sourcerect="0,0,32,32"/>
    <ConnectionPanel><input name="position_in"/><input name="trigger_in"/></ConnectionPanel></Item>
  <Item identifier="radio"><Sprite texture="r.png" sourcerect="0,0,16,16"/>
    <WifiComponent range="20000" channel="7"/>
    <ConnectionPanel><input name="signal_in"/><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="bracket" tags="container"><Sprite texture="x.png" sourcerect="0,0,30,40"/>
    <ItemContainer capacity="1" canbeselected="true" autointeractwithcontained="true">
      <Containable items="tool"/>
    </ItemContainer></Item>
  <Item identifier="cabinet" tags="container"><Sprite texture="x.png" sourcerect="0,0,60,80"/>
    <ItemContainer capacity="4" canbeselected="true"><Containable items="smallitem"/></ItemContainer></Item>
  <Item identifier="wrench" tags="smallitem,tool"><Sprite texture="r.png" sourcerect="0,0,16,8"/>
    <Body width="16" height="8"/><Holdable slots="Any,RightHand,LeftHand"/></Item>
  <Item identifier="valve" tags="smallitem"><Sprite texture="v.png" sourcerect="0,0,16,16"/>
    <Holdable slots="Any,RightHand,LeftHand" pickingtime="0.5"/></Item>
</Items>"#;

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

/// Connection names per identifier, in panel order.
fn connection_names() -> HashMap<String, Vec<String>> {
    items_doc()
        .root
        .children
        .iter()
        .filter_map(|item| {
            let id = item.attr("identifier")?.to_owned();
            let names = item
                .child("connectionpanel")
                .map(|p| {
                    p.children
                        .iter()
                        .filter_map(|c| c.attr("name").map(str::to_owned))
                        .collect()
                })
                .unwrap_or_default();
            Some((id, names))
        })
        .collect()
}

/// One room x −1000…1000, y −200…200 with a floor at y = −200; items get
/// ids from 3 (1 = hull, 2 = floor), wires after them.
struct Fixture {
    items: Vec<(u16, &'static str, String, String)>,
    links: HashMap<(u16, usize), Vec<(u16, u8)>>,
    wires: u16,
}

impl Fixture {
    fn new() -> Self {
        Self {
            items: Vec::new(),
            links: HashMap::default(),
            wires: 0,
        }
    }

    fn item(&mut self, identifier: &'static str, rect: &str, saved: &str) -> EntityId {
        let id = self.items.len() as u16 + 3;
        self.items
            .push((id, identifier, saved.to_owned(), rect.to_owned()));
        EntityId(id)
    }

    fn wire(&mut self, a: (EntityId, &str), b: (EntityId, &str)) {
        self.wires += 1;
        let names = connection_names();
        for (end, (id, name)) in [a, b].into_iter().enumerate() {
            let identifier = self.items[usize::from(id.0) - 3].1;
            let k = names[identifier]
                .iter()
                .position(|n| n == name)
                .unwrap_or_else(|| panic!("{identifier} has no {name}"));
            self.links
                .entry((id.0, k))
                .or_default()
                .push((self.wires, end as u8));
        }
    }

    fn build(self) -> Simulation {
        let names = connection_names();
        let first_wire = self.items.len() as u16 + 3;
        let mut body = String::from(
            r#"<Hull ID="1" rect="-1000,200,2000,400"/><Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>"#,
        );
        for (id, identifier, saved, rect) in &self.items {
            let mut panel = String::new();
            if !names[*identifier].is_empty() {
                panel.push_str("<ConnectionPanel>");
                for k in 0..names[*identifier].len() {
                    panel.push_str("<input name=\"x\">");
                    for &(w, end) in self.links.get(&(*id, k)).map_or(&[][..], Vec::as_slice) {
                        let wid = first_wire + w - 1;
                        panel.push_str(&format!(r#"<link w="{wid}" i="{end}"/>"#));
                    }
                    panel.push_str("</input>");
                }
                panel.push_str("</ConnectionPanel>");
            }
            body.push_str(&format!(
                r#"<Item ID="{id}" name="" identifier="{identifier}" rect="{rect}">{saved}{panel}</Item>"#
            ));
        }
        for w in 0..self.wires {
            let wid = first_wire + w;
            body.push_str(&format!(
                r#"<Item ID="{wid}" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>"#
            ));
        }
        let xml = format!(r#"<Submarine name="Room" gameversion="1.15.40.0">{body}</Submarine>"#);
        let prefabs = map_prefabs();
        let doc = Document::parse(&xml).expect("sub");
        let mut world = World::new();
        world
            .load_submarine(&doc.root, &prefabs, [0.0; 2])
            .expect("loads");
        assert!(
            world.submarines[0].issues.is_empty(),
            "{:?}",
            world.submarines[0].issues
        );
        Simulation::new(&world, &prefabs, SimOptions::default())
    }
}

const FLOOR: f32 = -200.0;

/// A controlled walker standing at `x` (settled), with an inventory.
fn walker(sim: &mut Simulation, x: f32, id_card: bool) -> EntityId {
    let chars = characters();
    let ch = sim
        .spawn_character(&chars, "Walker", [x, FLOOR + 115.0])
        .expect("spawn");
    assert!(sim.create_character_inventory(&chars, ch, ""));
    if id_card {
        assert!(sim.spawn_item_in_inventory(ch, "idcard").is_some());
    }
    assert!(sim.set_character_input(ch, Some(MovementInput::default())));
    for _ in 0..60 {
        sim.tick();
    }
    ch
}

fn hit() -> KeyState {
    KeyState {
        held: true,
        hit: true,
    }
}

/// One tick with these inputs (hits count once) and the cursor at `at`.
fn press(sim: &mut Simulation, ch: EntityId, at: [f32; 2], f: impl FnOnce(&mut InteractionInput)) {
    let mut input = InteractionInput::default();
    f(&mut input);
    sim.set_character_cursor(ch, Some(at));
    assert!(sim.set_interaction_input(ch, input));
    sim.tick();
    sim.set_interaction_input(ch, InteractionInput::default());
}

/// Rests the cursor on `at` long enough for a focus refresh (every
/// 0.05 s, §4.1).
fn hover(sim: &mut Simulation, ch: EntityId, at: [f32; 2]) {
    for _ in 0..4 {
        press(sim, ch, at, |_| {});
    }
}

fn door_open(sim: &Simulation, id: EntityId) -> bool {
    sim.snapshot()
        .doors
        .iter()
        .find(|d| d.id == id)
        .expect("door")
        .open
}

fn collider(sim: &Simulation, ch: EntityId) -> [f32; 2] {
    sim.snapshot()
        .characters
        .iter()
        .find(|c| c.id == ch)
        .expect("character")
        .collider
        .position
}

fn run(sim: &mut Simulation, ticks: usize) {
    for _ in 0..ticks {
        sim.tick();
    }
}

/// §6.3, §9.3: pressing (Select) a button wired to a door's `toggle`
/// opens the door; without the ID card the button refuses.
#[test]
fn button_toggles_a_door() {
    let mut f = Fixture::new();
    let button = f.item("button", "40,-100,16,16", "");
    let door = f.item("door", "300,8,24,208", "");
    f.wire((button, "signal_out"), (door, "toggle"));
    let mut sim = f.build();
    let ch = walker(&mut sim, 0.0, false);
    let at = [48.0, -108.0];
    // Focus first (the cursor rests on the button).
    hover(&mut sim, ch, at);
    let view = sim.interaction(ch).expect("interactor");
    assert_eq!(view.focused_item, Some(button), "{view:?}");
    // No ID card: the required item is missing, nothing happens.
    press(&mut sim, ch, at, |i| i.select = hit());
    assert!(!door_open(&sim, door));
    // With the card the press sends "1" to the door.
    assert!(sim.spawn_item_in_inventory(ch, "idcard").is_some());
    press(&mut sim, ch, at, |i| i.select = hit());
    assert!(door_open(&sim, door), "the button opened the door");
    let events = sim.take_interaction_events();
    assert!(
        events.iter().any(|e| matches!(
            e,
            InteractionEvent::Used {
                secondary: false,
                ..
            }
        )),
        "OnUse hook of the button: {events:?}"
    );
    // A button is picked, never selected.
    assert_eq!(sim.interaction(ch).expect("view").selected, None);
    // Pressing again within the door's cooldown by the same user closes it.
    press(&mut sim, ch, at, |i| i.select = hit());
    assert!(!door_open(&sim, door));
}

/// `doors.md` §9: a door closing on somebody pushes all of them out to the
/// side they stand on, stuns them briefly and reports one hit; somebody
/// beside the door is left alone.
#[test]
fn a_closing_door_pushes_out_of_the_doorway() {
    let mut f = Fixture::new();
    let door = f.item("door", "0,8,24,208", "");
    let mut sim = f.build();
    assert_eq!(sim.set_all_doors(true), 1);
    run(&mut sim, 40);
    let inside = walker(&mut sim, 16.0, false);
    let beside = walker(&mut sim, 400.0, false);
    let at = collider(&sim, inside);
    assert!((at[0] - 12.0).abs() < 12.0, "in the doorway: {at:?}");
    let far = collider(&sim, beside);
    sim.take_character_events();
    sim.set_all_doors(false);
    let mut stunned = false;
    for _ in 0..30 {
        sim.tick();
        stunned |= sim
            .character(inside)
            .is_some_and(|(c, _)| c.stun_value() > 0.0);
    }
    assert!(!door_open(&sim, door));
    let hits = sim
        .take_character_events()
        .iter()
        .filter(
            |e| matches!(e, CharacterEvent::PushedByDoor { character, .. } if *character == inside),
        )
        .count();
    assert_eq!(hits, 1, "one sound within half a second");
    assert!(stunned);
    run(&mut sim, 60);
    let after = collider(&sim, inside);
    assert!(after[0] > 24.0, "pushed to the right: {at:?} -> {after:?}");
    let (_, rd) = sim.character(inside).expect("character");
    assert!(rd.limbs.len() > 1);
    for l in sim
        .snapshot()
        .characters
        .iter()
        .find(|c| c.id == inside)
        .expect("it")
        .limbs
        .iter()
    {
        assert!(
            l.body.position[0] > 0.0,
            "no limb is left behind: {:?}",
            l.body.position
        );
    }
    let still = collider(&sim, beside);
    assert!((still[0] - far[0]).abs() < 1.0, "{far:?} -> {still:?}");
}

/// `doors.md` §5.3: a door with integrated buttons toggles when clicked
/// with an ID card; the trigger lets the body stand beside it.
#[test]
fn door_with_buttons_opens_on_click() {
    let mut f = Fixture::new();
    let door = f.item("doorwbuttons", "100,8,24,208", "");
    let mut sim = f.build();
    let ch = walker(&mut sim, 60.0, false);
    let at = [112.0, -100.0];
    press(&mut sim, ch, at, |i| i.select = hit());
    assert!(!door_open(&sim, door), "no card, no crowbar: no access");
    assert!(sim.spawn_item_in_inventory(ch, "idcard").is_some());
    hover(&mut sim, ch, at);
    press(&mut sim, ch, at, |i| i.select = hit());
    assert!(door_open(&sim, door));
    assert_eq!(
        sim.interaction(ch).expect("view").selected,
        None,
        "doors are never selected"
    );
    // Use (E) is the forcing key: with access nothing is forced.
    press(&mut sim, ch, at, |i| i.use_key = hit());
    assert!(door_open(&sim, door));
}

/// `doors.md` §5.3: a plain door has no rule that gives access, so clicking
/// never opens it, with the crowbar in the hand neither; it can be forced.
#[test]
fn plain_door_needs_its_required_item() {
    let mut f = Fixture::new();
    let door = f.item("door", "100,8,24,208", "");
    let mut sim = f.build();
    let ch = walker(&mut sim, 60.0, true);
    let at = [112.0, -100.0];
    hover(&mut sim, ch, at);
    press(&mut sim, ch, at, |i| i.select = hit());
    assert!(!door_open(&sim, door));
    let crowbar = sim.spawn_item_in_inventory(ch, "crowbar").expect("crowbar");
    // In a pocket it does not count (an `Equipped` rule).
    press(&mut sim, ch, at, |i| i.select = hit());
    assert!(
        !door_open(&sim, door),
        "a crowbar in a pocket is not equipped"
    );
    assert!(sim.equip_item(ch, crowbar));
    let inv = sim.inventories().expect("inventories");
    let types = sim.character_slot_types(ch);
    let slot = inv
        .get(inv.character_inventory(ch).expect("inventory"))
        .and_then(|i| i.find(crowbar))
        .expect("in the inventory");
    let hands = abyssal_content::prefabs::inventory::slot::RIGHT_HAND
        | abyssal_content::prefabs::inventory::slot::LEFT_HAND;
    assert!(types[slot] & hands != 0, "held");
    press(&mut sim, ch, at, |i| i.select = hit());
    assert!(!door_open(&sim, door), "a crowbar is no permission");
}

/// §8: standing in a ladder's trigger and holding Up grabs it; climbing
/// raises the character; Deselect does not let go; Right does.
#[test]
fn ladder_grab_climb_and_let_go() {
    let mut f = Fixture::new();
    let ladder = f.item("ladder", "100,150,11,350", "");
    let mut sim = f.build();
    let ch = walker(&mut sim, 95.0, false);
    // The trigger (80…125 strict) holds the body; the scan highlights it.
    press(&mut sim, ch, [0.0, 0.0], |_| {});
    let view = sim.interaction(ch).expect("view");
    assert_eq!(view.ladder_candidate, Some(ladder), "{view:?}");
    assert_eq!(view.secondary, None);
    let start = collider(&sim, ch)[1];
    let up = MovementInput {
        up: true,
        ..MovementInput::default()
    };
    assert!(sim.set_character_input(ch, Some(up)));
    press(&mut sim, ch, [0.0, 0.0], |_| {});
    assert_eq!(sim.interaction(ch).expect("view").secondary, Some(ladder));
    let (_, rd) = sim.character(ch).expect("character");
    assert!(rd.anim.state.climbing());
    let grip = rd.anim.ladder.expect("grip");
    assert_eq!(
        (grip.left, grip.top, grip.width, grip.height),
        (100.0, 150.0, 11.0, 350.0)
    );
    run(&mut sim, 120);
    let top = collider(&sim, ch)[1];
    assert!(top > start + 40.0, "climbed from {start} to {top}");
    // Deselect never releases a ladder (§5 step 5.7).
    assert!(sim.set_character_input(ch, Some(MovementInput::default())));
    press(&mut sim, ch, [0.0, 0.0], |i| i.deselect = hit());
    assert_eq!(sim.interaction(ch).expect("view").secondary, Some(ladder));
    // Right without Up/Down lets go (§8.5).
    let right = MovementInput {
        right: true,
        ..MovementInput::default()
    };
    assert!(sim.set_character_input(ch, Some(right)));
    press(&mut sim, ch, [0.0, 0.0], |_| {});
    assert_eq!(sim.interaction(ch).expect("view").secondary, None);
    let (_, rd) = sim.character(ch).expect("character");
    assert!(!rd.anim.state.climbing());
}

/// §8.4: stacked ladders join one level (first match in list order).
#[test]
fn stacked_ladders_extend_the_grip() {
    let mut f = Fixture::new();
    let upper = f.item("ladder", "100,150,11,150", "");
    let _lower = f.item("ladder", "102,10,11,150", "");
    let _lowest = f.item("ladder", "101,-130,11,60", "");
    let mut sim = f.build();
    let ch = walker(&mut sim, 95.0, false);
    let grip = sim.ladder_grip(ch, upper).expect("grip");
    // Joined with the second ladder only: 150 − (10 − 150) = 290.
    assert_eq!(grip.height, 290.0);
}

/// §9: selecting a periscope makes the character its user; the controller
/// walks it to the user position and poses it; Deselect lets go and the
/// controller stops using at its next update.
#[test]
fn controller_select_walk_and_deselect() {
    let mut f = Fixture::new();
    let scope = f.item("periscope", "200,-80,67,101", "");
    let gun = f.item("gun", "250,150,32,32", "");
    f.wire((scope, "position_out"), (gun, "position_in"));
    let mut sim = f.build();
    let ch = walker(&mut sim, 150.0, false);
    let at = [233.0, -130.0];
    hover(&mut sim, ch, at);
    assert_eq!(sim.interaction(ch).expect("view").focused_item, Some(scope));
    press(&mut sim, ch, at, |i| i.select = hit());
    let view = sim.interaction(ch).expect("view");
    assert_eq!(view.selected, Some(scope), "{view:?}");
    // Walks to x = centre 233.5 − 35 = 198.5 (within 10 px).
    run(&mut sim, 180);
    let x = collider(&sim, ch)[0];
    assert!((x - 198.5).abs() <= 12.0, "user at {x}");
    let (_, rd) = sim.character(ch).expect("character");
    assert!(rd.anim.state.using_item(), "{:?}", rd.anim.state);
    // The secondary use runs every tick: the gun is the view target.
    hover(&mut sim, ch, at);
    let view = sim.interaction(ch).expect("view");
    assert_eq!(view.view_target, Some(gun), "{view:?}");
    assert!(view.camera.is_some_and(|(_, offset)| offset == 750.0));
    // Deselect (RMB) clears the selection; the next item update stops
    // using.
    press(&mut sim, ch, at, |i| i.deselect = hit());
    assert_eq!(sim.interaction(ch).expect("view").selected, None);
    run(&mut sim, 2);
    let (_, rd) = sim.character(ch).expect("character");
    assert!(!rd.anim.state.using_item());
    assert_eq!(sim.interaction(ch).expect("view").view_target, None);
}

/// §9.5 step 1: the view goes to the last thing the aim signal has reached, by radio too. Reported from
/// play: at the remote control of a drone the camera stayed on the submarine.
#[test]
fn the_view_follows_the_aim_signal_over_the_radio() {
    let mut f = Fixture::new();
    let scope = f.item("periscope", "200,-80,67,101", "");
    let gun = f.item("gun", "250,150,32,32", "");
    let here = f.item("radio", "300,-80,16,16", "");
    let there = f.item("radio", "-300,150,16,16", "");
    f.wire((scope, "position_out"), (here, "signal_in"));
    f.wire((there, "signal_out"), (gun, "position_in"));
    let mut sim = f.build();
    let ch = walker(&mut sim, 150.0, false);
    let at = [233.0, -130.0];
    hover(&mut sim, ch, at);
    press(&mut sim, ch, at, |i| i.select = hit());
    run(&mut sim, 180);
    hover(&mut sim, ch, at);
    let view = sim.interaction(ch).expect("view");
    assert_eq!(view.selected, Some(scope), "{view:?}");
    assert_eq!(view.view_target, Some(gun), "{view:?}");
}

/// `lua-mods.md` §5: the patches of a controller's update are called while somebody uses it, not for
/// every chair of the submarine in every tick.
#[test]
fn mods_hear_only_of_consoles_that_are_used() {
    use abyssal_sim::sim::scripting::{Arg, Args, CONTROLLER_UPDATE, Method, ModHost, Mods};
    use bevy_ecs::world::World;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[derive(Default)]
    struct Counts(AtomicUsize);
    impl ModHost for Counts {
        fn hears(&self, _: &World, _: &str) -> bool {
            false
        }
        fn event(&self, _: &mut World, _: &str, _: Vec<Arg>) -> Arg {
            Arg::Nil
        }
        fn patched(&self, _: &World, of: &str, method: &str) -> bool {
            (of, method) == (CONTROLLER_UPDATE.of, CONTROLLER_UPDATE.name)
        }
        fn before(&self, _: &mut World, _: Method, _: Arg, _: &mut Args) -> Option<Arg> {
            self.0.fetch_add(1, Ordering::Relaxed);
            None
        }
        fn after(&self, _: &mut World, _: Method, _: Arg, _: &Args, _: Arg) -> Option<Arg> {
            None
        }
    }

    let mut f = Fixture::new();
    let scope = f.item("periscope", "200,-80,67,101", "");
    let gun = f.item("gun", "250,150,32,32", "");
    f.wire((scope, "position_out"), (gun, "position_in"));
    let mut sim = f.build();
    let counts = std::sync::Arc::new(Counts::default());
    sim.world_mut().insert_resource(Mods(counts.clone()));
    let ch = walker(&mut sim, 150.0, false);
    // It is active when it is made, and rests when it finds that nobody uses it.
    run(&mut sim, 5);
    counts.0.store(0, Ordering::Relaxed);
    run(&mut sim, 30);
    assert_eq!(counts.0.load(Ordering::Relaxed), 0, "nobody uses it");
    let at = [233.0, -130.0];
    hover(&mut sim, ch, at);
    press(&mut sim, ch, at, |i| i.select = hit());
    assert_eq!(sim.interaction(ch).expect("view").selected, Some(scope));
    counts.0.store(0, Ordering::Relaxed);
    run(&mut sim, 30);
    assert_eq!(counts.0.load(Ordering::Relaxed), 30, "once in every tick");
}

/// §11.1, `item-containers.md` §11.2: clicking a bracket that
/// auto-interacts picks the contained tool instead of opening the bracket;
/// a cabinet becomes the selection; a loose wrench is picked up; a timed
/// pick takes its time.
#[test]
fn picking_from_containers_and_the_floor() {
    let mut f = Fixture::new();
    let bracket = f.item(
        "bracket",
        "40,-60,30,40",
        r#"<ItemContainer contained="5"/>"#,
    );
    let cabinet = f.item("cabinet", "-80,-60,60,80", "");
    let tool = f.item("wrench", "40,-60,16,8", "");
    let loose = f.item("wrench", "20,-185,16,8", "");
    let valve = f.item("valve", "-20,-150,16,16", "");
    let mut sim = f.build();
    assert_eq!(tool, EntityId(5));
    let ch = walker(&mut sim, 10.0, false);
    let held = |sim: &Simulation, item: EntityId| {
        let inv = sim.inventories().expect("inventories");
        inv.parent(item) == inv.character_inventory(ch)
    };
    // The bracket: the wrench inside is picked, the bracket not selected.
    let at = [55.0, -80.0];
    hover(&mut sim, ch, at);
    press(&mut sim, ch, at, |i| i.select = hit());
    assert!(held(&sim, tool), "auto-interaction picked the tool");
    assert_eq!(sim.interaction(ch).expect("view").selected, None);
    let _ = bracket;
    // The cabinet is selected; clicking it again deselects it.
    let at = [-50.0, -100.0];
    hover(&mut sim, ch, at);
    press(&mut sim, ch, at, |i| i.select = hit());
    assert_eq!(sim.interaction(ch).expect("view").selected, Some(cabinet));
    press(&mut sim, ch, at, |i| i.select = hit());
    assert_eq!(sim.interaction(ch).expect("view").selected, None);
    // The loose wrench on the floor (with a body).
    run(&mut sim, 30);
    let (rect, _) = sim.item_interaction_rects(loose).expect("rects");
    let at = [rect[0] + rect[2] / 2.0, rect[1] - rect[3] / 2.0];
    hover(&mut sim, ch, at);
    press(&mut sim, ch, at, |i| i.select = hit());
    assert!(held(&sim, loose), "picked up from the floor");
    // Its picker hears it (reported from play 2026-12-23: silence).
    let taken = |sim: &mut Simulation| {
        sim.take_interaction_events()
            .iter()
            .filter(|e| matches!(e, InteractionEvent::Taken { .. }))
            .count()
    };
    assert!(taken(&mut sim) > 0, "taking the wrench is reported");
    // A timed pick: not at once, done after 0.5 s.
    let at = [-12.0, -158.0];
    hover(&mut sim, ch, at);
    press(&mut sim, ch, at, |i| i.select = hit());
    assert!(!held(&sim, valve));
    assert!(sim.interaction(ch).expect("view").picking.is_some());
    run(&mut sim, 40);
    assert!(held(&sim, valve), "timed pick finished");
    assert_eq!(taken(&mut sim), 1);
}

/// §6.1: holding Aim blocks interaction with everything but ladders.
#[test]
fn aim_blocks_interaction() {
    let mut f = Fixture::new();
    let cabinet = f.item("cabinet", "-80,-60,60,80", "");
    let mut sim = f.build();
    let ch = walker(&mut sim, 10.0, false);
    let at = [-50.0, -100.0];
    hover(&mut sim, ch, at);
    press(&mut sim, ch, at, |i| {
        i.select = hit();
        i.aim = KeyState {
            held: true,
            hit: false,
        };
    });
    assert_eq!(sim.interaction(ch).expect("view").selected, None);
    press(&mut sim, ch, at, |i| i.select = hit());
    assert_eq!(sim.interaction(ch).expect("view").selected, Some(cabinet));
    // Walking away out of reach deselects (must-deselect, §7.2).
    let right = MovementInput {
        right: true,
        ..MovementInput::default()
    };
    sim.set_character_input(ch, Some(right));
    run(&mut sim, 240);
    assert_eq!(sim.interaction(ch).expect("view").selected, None);
}

/// The trigger points apply status effects: a button's `OnUse` effect
/// (dt 1.0, §9.3) lowers its condition by 10 per press.
#[test]
fn pressing_applies_on_use_effects() {
    let mut f = Fixture::new();
    let button = f.item("fxbutton", "40,-100,16,16", "");
    let mut sim = f.build();
    let ch = walker(&mut sim, 0.0, false);
    let at = [48.0, -108.0];
    hover(&mut sim, ch, at);
    let condition = |sim: &Simulation| {
        let e = sim
            .world()
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(button)
            .expect("button");
        sim.world()
            .get::<abyssal_sim::sim::ItemCondition>(e)
            .expect("condition")
            .value
    };
    let before = condition(&sim);
    press(&mut sim, ch, at, |i| i.select = hit());
    let after = condition(&sim);
    assert!((before - after - 10.0).abs() < 1e-3, "{before} → {after}");
}

/// `doors.md` §5.2, §5.3 (audit R3, R7): a crowbar forces a door in its
/// time and reports it as forced; a signal that moves the door meanwhile
/// ends that work.
#[test]
fn a_signal_ends_the_crowbar_work() {
    use abyssal_sim::sim::interaction::InteractionEvent;
    let mut f = Fixture::new();
    let door = f.item("door", "100,8,24,208", "");
    let button = f.item("button", "-500,0,16,16", "");
    f.wire((button, "signal_out"), (door, "toggle"));
    let mut sim = f.build();
    let ch = walker(&mut sim, 60.0, false);
    let crowbar = sim.spawn_item_in_inventory(ch, "crowbar").expect("crowbar");
    assert!(sim.equip_item(ch, crowbar));
    let at = [112.0, -100.0];
    hover(&mut sim, ch, at);
    let work = |sim: &mut Simulation, ticks: usize| {
        for i in 0..ticks {
            press(sim, ch, at, |input| {
                input.use_key = KeyState {
                    held: true,
                    hit: i == 0,
                };
            });
        }
    };
    work(&mut sim, 15);
    let picking = |sim: &Simulation| sim.interaction(ch).expect("view").picking;
    assert_eq!(picking(&sim).map(|p| p.0), Some(door));
    assert!(sim.deliver_signal(door, "toggle", "1"));
    assert!(door_open(&sim, door));
    assert_eq!(picking(&sim), None);
    // Undisturbed it opens after its 0.5 s.
    assert!(sim.deliver_signal(door, "set_state", "0"));
    run(&mut sim, 60);
    sim.take_interaction_events();
    hover(&mut sim, ch, at);
    work(&mut sim, 45);
    assert!(door_open(&sim, door));
    let forced = sim.take_interaction_events().into_iter().any(|e| {
        matches!(
            e,
            InteractionEvent::DoorToggled {
                open: true,
                forced: true,
                ..
            }
        )
    });
    assert!(forced);
}

/// `animation.md` §12.1: the hands reach for what takes time to pick up, and
/// hold on to an opened cabinet until the character walks.
#[test]
fn hands_reach_for_the_item() {
    use abyssal_content::characters::LimbType;
    let mut f = Fixture::new();
    let cabinet = f.item("cabinet", "-80,-60,60,80", "");
    f.item("valve", "-20,-150,16,16", "");
    let mut sim = f.build();
    let ch = walker(&mut sim, 10.0, false);
    // Distance of the nearer hand (px).
    let hand = |sim: &Simulation, p: [f32; 2]| {
        let (_, rd) = sim.character(ch).expect("walker");
        rd.limbs
            .iter()
            .filter(|l| matches!(l.limb_type, LimbType::LeftHand | LimbType::RightHand))
            .filter_map(|l| sim.physics().solver().body(l.body))
            .map(|b| (b.position().x * 100.0 - p[0]).hypot(b.position().y * 100.0 - p[1]))
            .fold(f32::MAX, f32::min)
    };
    let works = |sim: &Simulation| sim.character(ch).expect("walker").1.anim.state.using_item();
    let valve = [-12.0, -158.0];
    hover(&mut sim, ch, valve);
    let before = hand(&sim, valve);
    press(&mut sim, ch, valve, |i| i.select = hit());
    run(&mut sim, 25);
    assert!(works(&sim), "reaches while it picks");
    assert!(
        hand(&sim, valve) < before - 10.0,
        "{before} → {}",
        hand(&sim, valve)
    );
    run(&mut sim, 60);
    assert!(!works(&sim), "done");
    let at = [-50.0, -100.0];
    hover(&mut sim, ch, at);
    press(&mut sim, ch, at, |i| i.select = hit());
    assert_eq!(sim.interaction(ch).expect("view").selected, Some(cabinet));
    run(&mut sim, 20);
    assert!(works(&sim), "holds the cabinet");
    let left = MovementInput {
        left: true,
        ..MovementInput::default()
    };
    sim.set_character_input(ch, Some(left));
    run(&mut sim, 10);
    assert_eq!(sim.interaction(ch).expect("view").selected, Some(cabinet));
    assert!(!works(&sim), "lets go to walk");
}
