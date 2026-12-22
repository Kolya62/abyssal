// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What worn things and effects do to how a character looks, hears and is
//! called, on hand-written fixtures: lights in worn sprites
//! (`docs/specs/light-component.md` §6.5), hidden faces
//! (`character-info.md` §6), muffled hearing, terminal messages
//! (`signal-components.md` §25.1), heat (`character-hud.md` §13.6) and the
//! facts of the hints (`hints.md` §3).

mod weapon_support;

use abyssal_content::characters::CharacterPrefabs;
use abyssal_sim::sim::item_contacts::ItemContact;
use abyssal_sim::sim::signals::logic::Logic;
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;
use weapon_support::{characters, item_id, map_prefabs_with, walker};

const ITEMS: &str = r#"
  <Item identifier="headlamp"><Sprite texture="p.png" sourcerect="0,0,32,32"/>
    <Body width="20" height="20" density="10"/>
    <Wearable slots="Bag"><sprite texture="p.png" limb="Head" sourcerect="0,0,8,8">
      <LightComponent range="100" lightcolor="255,255,255,255" powerconsumption="0" IsOn="true"/>
    </sprite></Wearable></Item>
  <Item identifier="suitlamp"><Sprite texture="p.png" sourcerect="0,0,32,32"/>
    <Body width="20" height="20" density="10"/>
    <Wearable slots="Bag"><sprite texture="p.png" limb="Head" sourcerect="0,0,8,8">
      <LightComponent range="100" lightcolor="255,255,255,255" powerconsumption="10" IsOn="true">
        <StatusEffect type="OnWearing" target="This" Voltage="1.0" setvalue="true"/>
      </LightComponent>
    </sprite></Wearable></Item>
  <Item identifier="mask"><Sprite texture="p.png" sourcerect="0,0,32,32"/>
    <Body width="20" height="20" density="10"/>
    <Wearable slots="Bag"><sprite texture="p.png" limb="Head" sourcerect="0,0,8,8"/>
      <StatusEffect type="OnWearing" target="Character" HideFace="true" LowPassMultiplier="0.2"
        setvalue="true"/>
    </Wearable></Item>
  <Item identifier="console"><Sprite texture="p.png" sourcerect="0,0,32,32"/>
    <Terminal><StatusEffect type="Always" target="This" ShowMessage="hello" setvalue="true"/>
    </Terminal></Item>
  <Item identifier="floorlamp"><Sprite texture="p.png" sourcerect="0,0,32,32"/>
    <LightComponent range="100" castshadows="true" powerconsumption="0" IsOn="true"/></Item>"#;

fn room() -> (Simulation, CharacterPrefabs) {
    room_with_water(0.0)
}

fn room_with_water(water: f32) -> (Simulation, CharacterPrefabs) {
    let xml = format!(
        r#"<Submarine name="Room" gameversion="1.15.40.0">
      <Hull ID="1" rect="-1000,200,2000,400" water="{water}"/>
      <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
      <Item ID="4" name="" identifier="console" rect="0,0,32,32"/>
      <Item ID="5" name="" identifier="floorlamp" rect="100,0,32,32">
        <LightComponent range="350" castshadows="false" drawbehindsubs="true"/></Item>
    </Submarine>"#
    );
    let prefabs = map_prefabs_with(ITEMS);
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let sim = Simulation::new(&world, &prefabs, SimOptions::default());
    (sim, characters())
}

fn ticks(sim: &mut Simulation, n: usize) {
    for _ in 0..n {
        sim.tick();
    }
}

fn lit(sim: &Simulation, item: EntityId) -> bool {
    sim.item_lights()
        .into_iter()
        .any(|l| l.item == item && l.enabled && l.brightness > 0.5)
}

/// A lamp in a worn sprite shines on the wearer, with its own power or the
/// voltage its `OnWearing` effect gives it, and goes out on the floor.
#[test]
fn a_lamp_in_a_worn_sprite_follows_the_wearer() {
    for lamp in ["headlamp", "suitlamp"] {
        let (mut sim, chars) = room();
        let ch = walker(&mut sim, &chars, -300.0, true);
        let id = sim.spawn_item_in_inventory(ch, lamp).expect("lamp");
        ticks(&mut sim, 5);
        assert!(sim.equip_item(ch, id), "{lamp}");
        ticks(&mut sim, 60);
        assert!(lit(&sim, id), "{lamp} shines when worn");
        assert!(sim.drop_item(id, Some(ch)));
        ticks(&mut sim, 60);
        assert!(!lit(&sim, id), "{lamp} is dark on the floor");
    }
}

/// What a submarine saved with a lamp counts, not its prefab; a new lamp has
/// the prefab's values (`light-component.md` §3.1).
#[test]
fn a_saved_lamp_keeps_its_range() {
    let (mut sim, _) = room();
    let saved = item_id(&sim, "floorlamp");
    let new = sim
        .spawn_item_at("floorlamp", [0.0, 0.0], Some(0))
        .expect("lamp");
    ticks(&mut sim, 2);
    let of = |id: EntityId| {
        let all = sim.item_lights();
        let l = all.iter().find(|l| l.item == id).expect("a light");
        (l.range, l.cast_shadows, l.draw_behind_subs)
    };
    assert_eq!(of(saved), (350.0, false, true));
    assert_eq!(of(new), (100.0, true, false));
}

/// A mask hides the name and dulls the hearing until some time after it
/// came off.
#[test]
fn a_mask_hides_the_face_and_dulls_the_ears() {
    let (mut sim, chars) = room();
    let ch = walker(&mut sim, &chars, -300.0, true);
    assert!(!sim.face_hidden(ch));
    assert!((sim.hearing(ch) - 1.0).abs() < 1e-6);
    let mask = sim.spawn_item_in_inventory(ch, "mask").expect("mask");
    assert!(sim.equip_item(ch, mask));
    ticks(&mut sim, 10);
    assert!(sim.face_hidden(ch));
    assert!(sim.hearing(ch) < 0.4, "{}", sim.hearing(ch));
    assert!(sim.drop_item(mask, Some(ch)));
    ticks(&mut sim, 120);
    assert!(!sim.face_hidden(ch));
    assert!(sim.hearing(ch) > 0.9, "{}", sim.hearing(ch));
}

/// Effects write lines on a terminal.
#[test]
fn an_effect_writes_on_a_terminal() {
    let (mut sim, _) = room();
    ticks(&mut sim, 3);
    let parts = sim
        .signal_components(item_id(&sim, "console"))
        .expect("components");
    let last = parts.0.iter().find_map(|s| match &s.kind {
        Logic::Terminal(t) => t.history.last(),
        _ => None,
    });
    assert_eq!(last.map(|l| l.text.as_str()), Some("hello"));
}

/// Heavy limbs and the main limb are warm; hint facts list what is carried.
#[test]
fn heat_and_hint_facts() {
    let (mut sim, chars) = room();
    let ch = walker(&mut sim, &chars, -300.0, true);
    let spots = sim.heat_spots(ch);
    assert!(spots.iter().any(|(limb, _)| *limb == 0), "the torso");
    let torso = spots.iter().find(|(l, _)| *l == 0).expect("torso").1;
    assert_eq!(torso, [24.0, 64.0], "a capsule with its caps");
    assert!(sim.heat_spots(EntityId(999)).is_empty());
    let mask = sim.spawn_item_in_inventory(ch, "mask").expect("mask");
    let facts = sim.hint_facts(ch).expect("facts");
    assert!(facts.carried.iter().any(|(i, _)| *i == mask));
    assert!(!facts.empty_diving_gear && !facts.weak_suit && !facts.handcuffed);
    assert!(sim.hint_facts(EntityId(999)).is_none());
}

/// A dropped item reports the blow on the floor; one that falls into water
/// a splash at the surface, once.
#[test]
fn falling_items_report_blows_and_splashes() {
    let fall = |water: f32| {
        let (mut sim, _) = room_with_water(water);
        // Nothing is reported while a round settles.
        ticks(&mut sim, 61);
        let id = sim
            .spawn_item_at("headlamp", [0.0, 150.0], Some(0))
            .expect("item");
        let mut out = Vec::new();
        for _ in 0..180 {
            sim.tick();
            out.extend(sim.take_item_contacts());
        }
        (id, out)
    };
    let (id, dry) = fall(0.0);
    let hardest = dry.iter().filter_map(|c| match c {
        ItemContact::Impact { item, impact } if *item == id => Some(*impact),
        _ => None,
    });
    let hardest = hardest.fold(0.0, f32::max);
    // 350 px at 9.8 m/s²: a little over 8 m/s at the floor.
    assert!((5.0..12.0).contains(&hardest), "{hardest}");
    assert!(dry.iter().all(|c| !matches!(c, ItemContact::Splash { .. })));
    let (id, wet) = fall(400_000.0);
    let splashes: Vec<_> = wet
        .iter()
        .filter_map(|c| match c {
            ItemContact::Splash {
                item, at, velocity, ..
            } if *item == id => Some((at[1], velocity[1])),
            _ => None,
        })
        .collect();
    let [(y, speed)] = splashes.as_slice() else {
        panic!("one splash expected: {splashes:?}");
    };
    assert!(y.abs() < 30.0, "at the surface: {y}");
    assert!(*speed < -1.0, "falling: {speed}");
}
