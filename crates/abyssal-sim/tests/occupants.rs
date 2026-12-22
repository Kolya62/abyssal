// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! People in machines, and what a machine or a door tells somebody it does
//! not obey, on hand-written fixtures. Rules: `docs/specs/fabricators.md`
//! §4.9, `docs/specs/interaction.md` §3.8, §6.1, §9.2, `docs/specs/doors.md`
//! §5.3.

mod weapon_support;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_sim::sim::interaction::{Force, InteractionEvent, Tone};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;
use weapon_support::{characters, item_id, map_prefabs_with, walker};

const THINGS: &str = r#"
  <Item identifier="body" health="100"><Sprite texture="p.png" sourcerect="0,0,20,20"/>
    <LinkedControllerCharacterComponent MaxDeconstructTimeMultiplier="0.25">
      <SpriteOverride speciesname="walker"><Sprite texture="walker.png" sourcerect="0,0,64,64"/></SpriteOverride>
      <StatusEffect type="OnDeconstructing" target="Limb" disabledeltatime="true" interval="0.5">
        <Affliction identifier="lacerations" amount="4"/></StatusEffect>
      <StatusEffect type="OnNotContained" target="This"><Remove/></StatusEffect>
    </LinkedControllerCharacterComponent>
    <Pickable slots="Any"/><Deconstruct time="4" timeinoutposts="6"/></Item>
  <Item identifier="coin" health="100"><Sprite texture="p.png" sourcerect="0,0,20,20"/><Pickable slots="Any,RightHand,LeftHand"/></Item>
  <Item identifier="grinder" health="100" interactdistance="200" interactthroughwalls="true"><Sprite texture="p.png" sourcerect="0,0,100,100"/>
    <Deconstructor canbeselected="true" powerconsumption="0"/>
    <ItemContainer capacity="1" canbeselected="true"/><ItemContainer capacity="5" canbeselected="true"/>
    <Controller canbeselectedbycharacters="false" allowputtinginothercharacters="true"
      msg="Plain" kickoutcharactermsg="TakeOut" putothercharactermsg="PutIn"
      selectingkickscharacterout="true" spawnitemonselected="body" canbeselected="true"
      selectkey="Use" forceusertostayattached="true"/></Item>
  <Item identifier="hatch" health="100" interactdistance="200" interactthroughwalls="true"><Sprite texture="p.png" sourcerect="0,0,20,100"/>
    <Door canbeselected="true" canbepicked="true" pickkey="Use" selectkey="Select" hasintegratedbuttons="true">
      <RequiredItem items="key" type="Picked" optional="true"/><RequiredItem items="coin" type="Equipped" optional="true"/></Door></Item>
  <Item identifier="gate" health="100" interactdistance="200" interactthroughwalls="true"><Sprite texture="p.png" sourcerect="0,0,20,100"/>
    <Door canbeselected="true" canbepicked="true" pickkey="Use" selectkey="Select"><RequiredItem items="key" type="Picked"/></Door></Item>
  <Item identifier="safe" health="100" interactdistance="200" interactthroughwalls="true"><Sprite texture="p.png" sourcerect="0,0,40,40"/>
    <ItemContainer capacity="4" canbeselected="true" msg="Open"><RequiredItem items="key" type="Picked" optional="true" msg="NoKey"/>
      <RequiredItem items="master" type="Picked" optional="true" msg="NoMaster"/></ItemContainer></Item>
  <Item identifier="console" health="100" interactdistance="200" interactthroughwalls="true"><Sprite texture="p.png" sourcerect="0,0,40,40"/>
    <CustomInterface canbeselected="true"><RequiredSkill identifier="electrical" level="50"/></CustomInterface></Item>
  <Item identifier="key" health="100"><Sprite texture="p.png" sourcerect="0,0,20,20"/><Pickable slots="Any,RightHand,LeftHand"/></Item>"#;

fn room(prefabs: &MapPrefabs, kind: &str, extra: &str) -> Simulation {
    let xml = format!(
        r#"<Submarine name="Room" gameversion="1.15.40.0">
          <Hull ID="1" rect="-400,200,800,400"/>
          <Structure ID="2" name="" identifier="wall" rect="-416,-200,832,32"/>
          <Item ID="9" name="" identifier="{kind}" rect="-50,-100,100,100"/>{extra}
        </Submarine>"#
    );
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, prefabs, SimOptions::default())
}

fn seconds(sim: &mut Simulation, s: f32) {
    for _ in 0..(s * 60.0) as usize {
        sim.tick();
    }
}

fn contents(sim: &Simulation, id: EntityId, container: usize) -> Vec<EntityId> {
    let store = sim.inventories().expect("inventories");
    let inv = store.owned_by(id)[container];
    store.get(inv).expect("container").all_items()
}

/// Two walkers, the second helpless, at the grinder; the first drags it.
fn grinder(prefabs: &MapPrefabs) -> (Simulation, [EntityId; 3]) {
    let chars = characters();
    let mut sim = room(prefabs, "grinder", "");
    let machine = item_id(&sim, "grinder");
    let guard = walker(&mut sim, &chars, -60.0, true);
    let captive = walker(&mut sim, &chars, 60.0, false);
    assert!(sim.set_character_stun(captive, 60.0, false));
    seconds(&mut sim, 0.1);
    assert!(sim.set_selected_character(guard, Some(captive)));
    (sim, [machine, guard, captive])
}

#[test]
fn a_person_in_a_deconstructor_is_taken_apart() {
    let prefabs = map_prefabs_with(THINGS);
    let (mut sim, [machine, guard, captive]) = grinder(&prefabs);
    let coin = sim.spawn_item_in_inventory(captive, "coin").expect("coin");
    let prompt = |sim: &Simulation| {
        let all = sim.interaction_prompts(guard, machine);
        all.last().map(|p| (p.msg.clone(), p.visible))
    };
    assert_eq!(prompt(&sim), Some(("PutIn".to_owned(), true)));
    sim.try_interact(guard, machine, Force::Use);
    seconds(&mut sim, 0.2);
    let inside = contents(&sim, machine, 0);
    assert_eq!(inside.len(), 1);
    assert_eq!(sim.occupant(inside[0]), Some(captive));
    let picture = sim.occupant_picture(inside[0]).expect("picture");
    assert_eq!(picture.attr("texture"), Some("walker.png"));
    assert_eq!(prompt(&sim), Some(("TakeOut".to_owned(), true)));
    // Nothing happens until somebody switches it on.
    seconds(&mut sim, 1.0);
    let vitality = |sim: &Simulation| sim.character_health(captive).map(|h| h.vitality);
    let before = vitality(&sim).expect("alive");
    sim.set_deconstructor_active(machine, true, Some(guard));
    seconds(&mut sim, 2.0);
    let hurt = vitality(&sim).expect("alive");
    assert!(hurt < before - 5.0, "{before} -> {hurt}");
    assert!(sim.character_alive(captive));
    seconds(&mut sim, 3.0);
    // Gone, with everything it carried in the output.
    assert!(sim.character_brief(captive).is_none(), "the person is gone");
    assert_eq!(contents(&sim, machine, 1), [coin]);
    assert!(contents(&sim, machine, 0).is_empty());
    assert!(!sim.deconstructor(machine).expect("machine").active);
}

#[test]
fn whoever_gets_out_in_time_lives() {
    let prefabs = map_prefabs_with(THINGS);
    let (mut sim, [machine, guard, captive]) = grinder(&prefabs);
    sim.try_interact(guard, machine, Force::Use);
    seconds(&mut sim, 0.2);
    sim.set_deconstructor_active(machine, true, Some(guard));
    seconds(&mut sim, 1.0);
    sim.try_interact(guard, machine, Force::Use);
    seconds(&mut sim, 6.0);
    assert!(sim.character_alive(captive));
    assert!(contents(&sim, machine, 0).is_empty());
}

/// The item of somebody who was in a machine when the game was saved means
/// nothing after loading.
#[test]
fn nobodys_item_goes() {
    let prefabs = map_prefabs_with(THINGS);
    let mut sim = room(
        &prefabs,
        "safe",
        r#"<Item ID="12" name="" identifier="body" rect="0,0,20,20"/>"#,
    );
    assert!(sim.has_entity(EntityId(4)));
    sim.tick();
    assert!(!sim.has_entity(EntityId(4)));
}

/// What a walker without anything is told when it tries `kind`.
fn told(kind: &str, force: Force, carried: &[&str], broken: bool) -> Vec<(String, Tone)> {
    let prefabs = map_prefabs_with(THINGS);
    let mut sim = room(&prefabs, kind, "");
    let item = item_id(&sim, kind);
    let who = walker(&mut sim, &characters(), -20.0, true);
    for c in carried {
        let c = sim.spawn_item_in_inventory(who, c).expect("item");
        sim.equip_item(who, c);
    }
    if broken {
        sim.set_item_condition(item, 0.0);
        sim.tick();
    }
    sim.take_interaction_events();
    sim.try_interact(who, item, force);
    let events = sim.take_interaction_events();
    let refused = events.into_iter().filter_map(|e| match e {
        InteractionEvent::Refused { notice, .. } => Some((notice.text, notice.tone)),
        InteractionEvent::InsufficientSkills { skill, level, .. } => {
            Some((format!("{skill} {level}"), Tone::Styled))
        }
        _ => None,
    });
    refused.collect()
}

#[test]
fn closed_things_say_why() {
    let line = |text: &str, tone| vec![(text.to_owned(), tone)];
    // A door with buttons of its own, and one that hangs on others.
    for key in [Force::Use, Force::Select] {
        assert_eq!(
            told("hatch", key, &[], false),
            line("AccessDenied", Tone::Plain)
        );
        let text = line("DoorMsgCannotOpen", Tone::Plain);
        assert_eq!(told("gate", key, &[], false), text);
    }
    assert!(told("gate", Force::Select, &[], true).is_empty(), "broken");
    // The tool alone does not give access: the other red.
    let denied = line("AccessDenied", Tone::Styled);
    assert_eq!(told("hatch", Force::Select, &["coin"], false), denied);
    // The right thing in the pocket.
    assert!(told("hatch", Force::Select, &["key"], false).is_empty());
    assert!(told("gate", Force::Select, &["key"], false).is_empty());
    // The first rule with words speaks, optional or not.
    assert_eq!(
        told("safe", Force::Select, &[], false),
        line("NoKey", Tone::Plain)
    );
    assert!(told("safe", Force::Select, &["key"], false).is_empty());
    // Only the component the key is for.
    assert!(told("safe", Force::Use, &[], false).is_empty());
}

#[test]
fn a_machine_tells_what_it_lacks() {
    let text = "electrical 50".to_owned();
    assert_eq!(
        told("console", Force::Select, &[], false),
        [(text, Tone::Styled)]
    );
}

#[test]
fn a_full_machine_takes_nobody() {
    let prefabs = map_prefabs_with(THINGS);
    let (mut sim, [machine, guard, _]) = grinder(&prefabs);
    let coin = sim.spawn_item_in_container(machine, 0, "coin");
    assert!(coin.is_some());
    sim.take_interaction_events();
    sim.try_interact(guard, machine, Force::Use);
    let notices: Vec<_> = sim
        .take_interaction_events()
        .into_iter()
        .filter_map(|e| match e {
            InteractionEvent::Refused { notice, .. } => Some((notice.text, notice.tone)),
            _ => None,
        })
        .collect();
    let full = "ItemMsgNotEnoughSpaceCharacterFail".to_owned();
    assert_eq!(notices, [(full, Tone::PickFail)]);
}
