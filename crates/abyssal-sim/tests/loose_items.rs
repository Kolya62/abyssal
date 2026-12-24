// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Loose items on hand-written submarines: water, currents, going out of a
//! submarine and into one, blows, what a dead hand lets go, and submarines
//! that hit each other. Rules: `docs/specs/physics.md` §6.6, §6.7.6,
//! §6.7.7, §6.7.10, §6.9; `docs/specs/repair.md` §5.6.

mod weapon_support;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_physics::Vec2;
use abyssal_sim::sim::components::NO_SUB;
use abyssal_sim::sim::interaction::Force;
use abyssal_sim::sim::level::{LevelInfo, LevelSetup};
use abyssal_sim::sim::{EntityIndex, ItemCondition, Physics};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;
use weapon_support::{characters, map_prefabs_with, walker};

const THINGS: &str = r#"
  <Item identifier="cork" health="100"><Sprite texture="p.png" sourcerect="0,0,20,20"/>
    <Body width="20" height="20" density="3"/><Pickable slots="Any,RightHand,LeftHand"/></Item>
  <Item identifier="ingot" health="100"><Sprite texture="p.png" sourcerect="0,0,20,20"/>
    <Body width="20" height="20" density="30"/><Pickable slots="Any,RightHand,LeftHand"/></Item>
  <Item identifier="flask" health="100" impacttolerance="6"><Sprite texture="p.png" sourcerect="0,0,20,20"/>
    <Body width="20" height="20" density="15"/><Pickable slots="Any,RightHand,LeftHand">
      <StatusEffect type="OnImpact" target="This" Condition="0" setvalue="true"/></Pickable></Item>
  <Item identifier="vase" health="100" impacttolerance="2" impactdamage="5"><Sprite texture="p.png" sourcerect="0,0,20,20"/>
    <Body width="20" height="20" density="15"/></Item>
  <Item identifier="lucky" health="100" impacttolerance="2" impactdamage="5" impactdamageprobability="0"><Sprite texture="p.png" sourcerect="0,0,20,20"/>
    <Body width="20" height="20" density="15"/></Item>
  <Item identifier="box" health="100"><Sprite texture="p.png" sourcerect="0,0,40,40"/>
    <Body width="40" height="40" density="15"/><ItemContainer capacity="4" hideitems="true"/></Item>
  <Item identifier="weakpipe" health="100" impacttolerance="6.5" impactdamage="2" receivesubmarineimpacts="true"><Sprite texture="p.png" sourcerect="0,0,20,20"/></Item>
  <Item identifier="grinder" health="100" interactdistance="200" interactthroughwalls="true"><Sprite texture="p.png" sourcerect="0,0,100,100"/>
    <Controller canbeselectedbycharacters="false" allowputtinginothercharacters="true"
      selectingkickscharacterout="true" spawnitemonselected="ingot" canbeselected="true"
      selectkey="Use" forceusertostayattached="true"/>
    <ItemContainer capacity="1" canbeselected="true"/></Item>
  <Item identifier="puff" health="100"><Sprite texture="p.png" sourcerect="0,0,4,4"/>
    <Body width="4" height="4" density="15"/></Item>
  <Item identifier="deafpipe" health="100" impacttolerance="6.5" impactdamage="2"><Sprite texture="p.png" sourcerect="0,0,20,20"/></Item>"#;

fn info() -> LevelInfo {
    LevelInfo {
        width: 100_000.0,
        height: 100_000.0,
        params_height: 100_000.0,
        bottom: -50_000.0,
        initial_depth: None,
    }
}

/// Submarines at world places in the open water of a level without walls.
fn sea(prefabs: &MapPrefabs, subs: &[(&str, [f32; 2])]) -> Simulation {
    let mut world = World::new();
    for (xml, at) in subs {
        let doc = Document::parse(xml).expect("sub");
        world
            .load_submarine(&doc.root, prefabs, *at)
            .expect("loads");
    }
    Simulation::with_level(
        &world,
        prefabs,
        SimOptions::default(),
        Some(LevelSetup {
            info: info(),
            bodies: &[],
            submarine_slots: &[],
            waypoints: &[],
        }),
    )
}

/// A room x −400…400, y −200…200 with a floor and no walls.
fn room(water: f32) -> String {
    format!(
        r#"<Submarine name="Room" gameversion="1.15.40.0">
          <Hull ID="1" rect="-400,200,800,400" water="{water}"/>
          <Structure ID="2" name="" identifier="wall" rect="-416,-200,832,32"/>
        </Submarine>"#
    )
}

const AT: [f32; 2] = [50_000.0, 50_000.0];

fn world_at(sim: &Simulation, id: EntityId) -> [f32; 2] {
    let s = sim.item_draw_state(id).expect("item");
    let o = if s.sub == NO_SUB {
        [0.0; 2]
    } else {
        sim.physics()
            .submarine_world_position(s.sub)
            .expect("submarine")
    };
    let p = s.body.map_or_else(|| s.rect.center(), |b| b.position);
    [o[0] + p[0], o[1] + p[1]]
}

/// The first item of a kind.
fn find(sim: &Simulation, kind: &str) -> EntityId {
    let prefab = sim.prefab_index(kind).expect("prefab");
    sim.item_draw_states()
        .iter()
        .find(|s| s.prefab == prefab)
        .map(|s| s.id)
        .expect("item")
}

fn sub_of(sim: &Simulation, id: EntityId) -> usize {
    sim.item_draw_state(id).expect("item").sub
}

fn condition(sim: &Simulation, id: EntityId) -> f32 {
    let world = sim.world();
    let e = world.resource::<EntityIndex>().get(id).expect("item");
    world.get::<ItemCondition>(e).expect("condition").value
}

fn velocity(sim: &Simulation, id: EntityId) -> Vec2 {
    let p = sim.physics();
    p.solver()
        .body(p.body(id).expect("body"))
        .expect("body")
        .linear_velocity()
}

fn throw(sim: &mut Simulation, id: EntityId, v: [f32; 2]) {
    let mut p = sim.world_mut().resource_mut::<Physics>();
    let body = p.0.body(id).expect("body");
    p.0.solver_mut()
        .set_linear_velocity(body, Vec2::new(v[0], v[1]))
        .expect("velocity");
}

fn contents(sim: &Simulation, container: EntityId) -> Vec<EntityId> {
    let store = sim.inventories().expect("inventories");
    store
        .owned_by(container)
        .iter()
        .filter_map(|&i| store.get(i))
        .flat_map(|i| i.all_items())
        .collect()
}

fn ticks(sim: &mut Simulation, n: usize) {
    for _ in 0..n {
        sim.tick();
    }
}

/// §6.6: light things rise to the surface and stay there, heavy ones sink,
/// slower than they would fall.
#[test]
fn light_things_float_and_heavy_ones_sink() {
    let prefabs = map_prefabs_with(THINGS);
    // Half full: the surface is at local y 0.
    let mut sim = sea(&prefabs, &[(&room(160_000.0), AT)]);
    let cork = sim
        .spawn_item_at("cork", [AT[0] - 100.0, AT[1] - 150.0], Some(0))
        .expect("cork");
    let ingot = sim
        .spawn_item_at("ingot", [AT[0] + 100.0, AT[1] - 40.0], Some(0))
        .expect("ingot");
    ticks(&mut sim, 30);
    let fallen = AT[1] - 40.0 - world_at(&sim, ingot)[1];
    // Freely: 122 px in half a second.
    assert!((5.0..100.0).contains(&fallen), "{fallen}");
    ticks(&mut sim, 600);
    let (c, i) = (
        world_at(&sim, cork)[1] - AT[1],
        world_at(&sim, ingot)[1] - AT[1],
    );
    assert!(c.abs() < 25.0, "at the surface: {c}");
    assert!((-200.0..-180.0).contains(&i), "on the floor: {i}");
    assert_eq!((sub_of(&sim, cork), sub_of(&sim, ingot)), (0, 0));
}

#[test]
fn items_read_in_parts_are_all_items() {
    let prefabs = map_prefabs_with(THINGS);
    let mut sim = sea(&prefabs, &[(&room(0.0), AT)]);
    for k in 0..7u8 {
        let at = [AT[0] + 40.0 * f32::from(k), AT[1]];
        sim.spawn_item_at("cork", at, Some(0)).expect("cork");
    }
    let all = sim.item_draw_states();
    assert_eq!(all.len(), sim.item_count());
    // The last part reaches beyond the end; there may be too many parts.
    for parts in 1..=9 {
        let part = sim.item_count().div_ceil(parts);
        let read = (0..parts).flat_map(|k| sim.item_draw_states_of(k * part..(k + 1) * part, &[]));
        assert_eq!(read.collect::<Vec<_>>(), all, "{parts} parts");
    }
    // A submarine nobody sees is left out.
    assert_eq!(sim.item_draw_states_of(0..usize::MAX, &[false]), all);
    assert!(sim.item_draw_states_of(0..usize::MAX, &[true]).is_empty());
}

/// §6.9.1: water that rises over a thing at rest lifts it.
#[test]
fn rising_water_lifts_what_lies_on_the_floor() {
    let prefabs = map_prefabs_with(THINGS);
    let mut sim = sea(&prefabs, &[(&room(0.0), AT)]);
    let cork = sim
        .spawn_item_at("cork", [AT[0], AT[1] - 150.0], Some(0))
        .expect("cork");
    ticks(&mut sim, 240);
    let low = world_at(&sim, cork)[1] - AT[1];
    assert!(low < -180.0, "on the floor: {low}");
    assert!(sim.edit_water(AT, 160_000.0));
    ticks(&mut sim, 600);
    let high = world_at(&sim, cork)[1] - AT[1];
    assert!(high > low + 100.0, "{low} -> {high}");
}

/// §6.9.2: water that streams from a full room into an empty one carries
/// light things along, against nothing else.
#[test]
fn a_current_carries_things_through_the_gap() {
    let prefabs = map_prefabs_with(THINGS);
    let rooms = r#"<Submarine name="Rooms" gameversion="1.15.40.0">
      <Hull ID="1" rect="-816,200,800,400" water="300000"/>
      <Hull ID="2" rect="16,200,800,400"/>
      <Structure ID="3" name="" identifier="wall" rect="-832,-200,1664,32"/>
      <Gap ID="4" rect="-24,200,48,400" horizontal="true" open="1"/>
    </Submarine>"#;
    let mut sim = sea(&prefabs, &[(rooms, AT)]);
    let near = sim
        .spawn_item_at("cork", [AT[0] - 80.0, AT[1] - 60.0], Some(0))
        .expect("cork");
    let far = sim
        .spawn_item_at("cork", [AT[0] - 700.0, AT[1] - 60.0], Some(0))
        .expect("cork");
    let start = [world_at(&sim, near)[0], world_at(&sim, far)[0]];
    ticks(&mut sim, 90);
    let moved = [
        world_at(&sim, near)[0] - start[0],
        world_at(&sim, far)[0] - start[1],
    ];
    assert!(moved[0] > 40.0, "carried along: {moved:?}");
    assert!(
        moved[1].abs() < moved[0] / 4.0,
        "far from the gap: {moved:?}"
    );
}

/// §6.5, §6.9.3: a thing that leaves the last hull goes on in the open
/// water from the same place, with what it contains, and sinks there; one
/// thrown at an open side fast enough gets in.
#[test]
fn things_leave_and_enter_a_submarine() {
    let prefabs = map_prefabs_with(THINGS);
    // The right side is a hatch: things leave through openings only.
    let hatch = r#"<Gap ID="3" rect="395,200,10,400" horizontal="true"/></Submarine>"#;
    let xml = room(0.0).replace("</Submarine>", hatch);
    let mut sim = sea(&prefabs, &[(&xml, AT)]);
    let hold = sim
        .spawn_item_at("box", [AT[0] + 300.0, AT[1]], Some(0))
        .expect("box");
    let inner = sim
        .spawn_item_in_container(hold, 0, "ingot")
        .expect("contents");
    throw(&mut sim, hold, [12.0, 2.0]);
    let mut last = world_at(&sim, hold);
    let mut left = None;
    for t in 0..240 {
        sim.tick();
        let now = world_at(&sim, hold);
        let step = (now[0] - last[0]).hypot(now[1] - last[1]);
        assert!(step < 30.0, "tick {t}: a jump of {step} px");
        last = now;
        if left.is_none() && sub_of(&sim, hold) == NO_SUB {
            left = Some(t);
        }
    }
    let left = left.expect("out of the submarine");
    assert!(left < 30, "{left}");
    assert_eq!(sub_of(&sim, inner), NO_SUB, "the contents came along");
    assert!(last[0] > AT[0] + 400.0 && last[1] < AT[1], "{last:?}");
    // Back in: thrown at the open right side.
    let flying = sim
        .spawn_item_at("ingot", [AT[0] + 440.0, AT[1] + 50.0], None)
        .expect("ingot");
    assert_eq!(sub_of(&sim, flying), NO_SUB);
    throw(&mut sim, flying, [-15.0, 0.0]);
    ticks(&mut sim, 12);
    assert_eq!(sub_of(&sim, flying), 0, "{:?}", world_at(&sim, flying));
    // A slow one is held at the edge.
    let slow = sim
        .spawn_item_at("ingot", [AT[0] + 440.0, AT[1] + 50.0], None)
        .expect("ingot");
    throw(&mut sim, slow, [-1.0, 0.0]);
    ticks(&mut sim, 30);
    assert_eq!(sub_of(&sim, slow), NO_SUB);
}

/// §6.5: between two submarines the offsets of both count.
#[test]
fn things_go_from_one_submarine_into_another() {
    let prefabs = map_prefabs_with(THINGS);
    let other = [AT[0] + 800.0, AT[1]];
    let mut sim = sea(&prefabs, &[(&room(0.0), AT), (&room(0.0), other)]);
    let id = sim
        .spawn_item_at("ingot", [AT[0] + 380.0, AT[1] + 100.0], Some(0))
        .expect("ingot");
    let before = world_at(&sim, id);
    throw(&mut sim, id, [15.0, 0.0]);
    ticks(&mut sim, 10);
    let after = world_at(&sim, id);
    assert_eq!(sub_of(&sim, id), 1, "{after:?}");
    let moved = after[0] - before[0];
    assert!((100.0..260.0).contains(&moved), "{moved}");
}

/// §6.9.5: what was picked up inside and is let go outside lies outside,
/// where the hand is, at rest.
#[test]
fn what_is_dropped_outside_stays_outside() {
    let prefabs = map_prefabs_with(THINGS);
    let chars = characters();
    let mut sim = sea(&prefabs, &[(&room(0.0), AT)]);
    let id = sim
        .spawn_item_at("ingot", [AT[0], AT[1] - 100.0], Some(0))
        .expect("ingot");
    ticks(&mut sim, 20);
    let diver = sim
        .spawn_character(&chars, "Walker", [AT[0] + 1500.0, AT[1] + 300.0])
        .expect("diver");
    assert!(sim.create_character_inventory(&chars, diver, ""));
    ticks(&mut sim, 5);
    assert!(sim.pick_item(diver, id) || sim.hold_item(diver, id));
    ticks(&mut sim, 5);
    assert!(sim.drop_item(id, Some(diver)));
    let at = world_at(&sim, id);
    assert_eq!(sub_of(&sim, id), NO_SUB);
    assert!((at[0] - AT[0] - 1500.0).abs() < 150.0, "{at:?}");
    assert!(velocity(&sim, id).length() < 0.01);
    ticks(&mut sim, 60);
    let later = world_at(&sim, id);
    assert_eq!(sub_of(&sim, id), NO_SUB);
    assert!(later[1] < at[1] - 20.0, "it sinks: {at:?} {later:?}");
}

/// `repair.md` §5.6, `physics.md` §6.9.4: hard falls break fragile things,
/// also in a box; soft ones and those in the first second do not.
#[test]
fn hard_falls_break_fragile_things() {
    let prefabs = map_prefabs_with(THINGS);
    let fall = |kind: &str, height: f32, wait: usize| {
        let mut sim = sea(&prefabs, &[(&room(0.0), AT)]);
        ticks(&mut sim, wait);
        let id = sim
            .spawn_item_at(kind, [AT[0], AT[1] - 190.0 + height], Some(0))
            .expect("item");
        ticks(&mut sim, 120);
        condition(&sim, id)
    };
    assert_eq!(fall("flask", 350.0, 61), 0.0, "8 m/s against 6");
    assert_eq!(fall("flask", 60.0, 61), 100.0, "3.4 m/s against 6");
    let vase = fall("vase", 350.0, 61);
    // ~8 m/s × 5 for every blow.
    assert!((0.0..70.0).contains(&vase), "{vase}");
    assert_eq!(fall("lucky", 350.0, 61), 100.0, "probability 0");
    // The flask lands 40 ticks after the round's start.
    assert_eq!(fall("flask", 350.0, 0), 100.0, "the round settles");

    let mut sim = sea(&prefabs, &[(&room(0.0), AT)]);
    ticks(&mut sim, 61);
    let hold = sim
        .spawn_item_at("box", [AT[0], AT[1] + 170.0], Some(0))
        .expect("box");
    let inner = sim
        .spawn_item_in_container(hold, 0, "flask")
        .expect("contents");
    ticks(&mut sim, 120);
    assert_eq!(condition(&sim, hold), 100.0);
    assert_eq!(condition(&sim, inner), 0.0, "in the box");
}

/// `character-health.md`: a dead hand lets go.
#[test]
fn the_dead_drop_what_they_hold() {
    let prefabs = map_prefabs_with(THINGS);
    let chars = characters();
    let mut sim = sea(&prefabs, &[(&room(0.0), AT)]);
    let ch = sim
        .spawn_character(&chars, "Walker", [AT[0], AT[1] - 85.0])
        .expect("walker");
    assert!(sim.create_character_inventory(&chars, ch, ""));
    ticks(&mut sim, 30);
    let held = sim.spawn_item_in_inventory(ch, "gun").expect("gun");
    assert!(sim.equip_item(ch, held));
    let kept = sim.spawn_item_in_inventory(ch, "ingot").expect("ingot");
    ticks(&mut sim, 10);
    assert!(sim.held_and_worn_items(ch).contains(&held));
    sim.kill_silently(ch);
    ticks(&mut sim, 3);
    let store = sim.inventories().expect("inventories");
    assert!(store.parent(held).is_none(), "let go");
    assert!(store.parent(kept).is_some(), "kept in the pocket");
    assert_eq!(sub_of(&sim, held), 0);
}

/// §6.7.10, §6.7.7 step 5: a submarine rammed by a heavier one throws its
/// light things toward it and hurts the pipe that feels such blows, once.
#[test]
fn submarines_that_collide_shake_their_things() {
    let prefabs = map_prefabs_with(THINGS);
    let rammed = r#"<Submarine name="Small" gameversion="1.15.40.0">
      <Hull ID="1" rect="-400,200,800,400"/>
      <Structure ID="2" name="" identifier="wall" rect="-416,-200,832,32"/>
      <Item ID="5" name="" identifier="weakpipe" rect="0,0,20,20"/>
      <Item ID="6" name="" identifier="deafpipe" rect="40,0,20,20"/>
    </Submarine>"#;
    let heavy = r#"<Submarine name="Big" gameversion="1.15.40.0">
      <Hull ID="1" rect="-2000,1000,4000,2000"/>
    </Submarine>"#;
    let left = [AT[0] - 2460.0, AT[1]];
    let mut sim = sea(&prefabs, &[(rammed, AT), (heavy, left)]);
    let (feels, deaf) = (find(&sim, "weakpipe"), find(&sim, "deafpipe"));
    let light = sim
        .spawn_item_at("cork", [AT[0], AT[1] + 150.0], Some(0))
        .expect("cork");
    {
        let mut p = sim.world_mut().resource_mut::<Physics>();
        p.0.set_submarine_velocity(1, Vec2::new(20.0, 0.0));
    }
    let mut pushed = 0.0f32;
    for _ in 0..60 {
        sim.tick();
        pushed = pushed.min(velocity(&sim, light).x);
    }
    assert!(pushed < -5.0, "thrown toward the blow: {pushed}");
    let hurt = condition(&sim, feels);
    assert!((50.0..90.0).contains(&hurt), "{hurt}");
    assert_eq!(condition(&sim, deaf), 100.0);
}

/// A walker in the room keeps what it holds as long as it lives.
#[test]
fn the_living_keep_what_they_hold() {
    let prefabs = map_prefabs_with(THINGS);
    let chars = characters();
    let mut sim = sea(&prefabs, &[(&room(0.0), [0.0, 0.0])]);
    let ch = walker(&mut sim, &chars, 0.0, true);
    let held = sim.spawn_item_in_inventory(ch, "gun").expect("gun");
    assert!(sim.equip_item(ch, held));
    ticks(&mut sim, 120);
    assert!(sim.held_and_worn_items(ch).contains(&held));
}

/// `interaction.md` §9.2 step 3, §9.4: a stunned one that is dragged goes
/// into the machine, with the item that stands for it, stays there and
/// comes out again.
#[test]
fn the_helpless_are_put_into_machines() {
    let prefabs = map_prefabs_with(THINGS);
    let chars = characters();
    let xml = room(0.0).replace(
        "</Submarine>",
        r#"<Item ID="9" name="" identifier="grinder" rect="-50,-100,100,100"/></Submarine>"#,
    );
    let mut sim = sea(&prefabs, &[(&xml, [0.0, 0.0])]);
    let grinder = find(&sim, "grinder");
    let guard = walker(&mut sim, &chars, -60.0, true);
    let captive = walker(&mut sim, &chars, 60.0, false);
    let put = |sim: &mut Simulation| {
        sim.set_selected_character(guard, Some(captive));
        sim.try_interact(guard, grinder, Force::Use);
        sim.tick();
    };
    // Somebody on their feet does not go in.
    put(&mut sim);
    assert!(contents(&sim, grinder).is_empty());
    assert!(sim.set_character_stun(captive, 20.0, false));
    ticks(&mut sim, 2);
    put(&mut sim);
    ticks(&mut sim, 30);
    let at = |sim: &Simulation| {
        let c = sim.snapshot().characters;
        let c = c.iter().find(|c| c.id == captive).expect("captive");
        c.collider.position
    };
    let p = at(&sim);
    assert!(
        p[0].abs() < 5.0 && (p[1] + 150.0).abs() < 5.0,
        "in the machine: {p:?}"
    );
    assert_eq!(contents(&sim, grinder).len(), 1);
    assert_eq!(sim.selected_by(captive), None, "nobody holds it");
    // Selected again: out, and the item goes with it.
    sim.try_interact(guard, grinder, Force::Use);
    ticks(&mut sim, 60);
    assert!(contents(&sim, grinder).is_empty());
    let q = at(&sim);
    assert!(q[1] < p[1] - 1.0 || (q[0] - p[0]).abs() > 1.0, "{q:?}");
}

/// §6.9.3: things dropped every 8 px along a floor, its section seams
/// included, stay on it, also the smallest ones in a room that ends where
/// the floor begins (they sink deeper than their own size in one step).
#[test]
fn things_stay_on_the_floor_at_every_seam() {
    let prefabs = map_prefabs_with(THINGS);
    let out = |kind: &str, half: f32, depth: i32| {
        let xml = format!(
            r#"<Submarine name="Long" gameversion="1.15.40.0">
              <Hull ID="1" rect="-1000,200,2000,{}"/>
              <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
            </Submarine>"#,
            400 + depth
        );
        let mut sim = sea(&prefabs, &[(&xml, AT)]);
        let o = sim.physics().submarine_world_position(0).expect("room");
        let mut all = Vec::new();
        // Far from the open ends, where things can roll out.
        for n in 0..200 {
            // Different heights: different depths in the step of the landing.
            let p = [
                o[0] - 796.0 + 8.0 * n as f32,
                o[1] + 170.0 - (n % 13) as f32 * 3.0,
            ];
            all.push(sim.spawn_item_at(kind, p, Some(0)).expect("item"));
        }
        ticks(&mut sim, 360);
        let mut lost = 0;
        for &id in &all {
            if sub_of(&sim, id) == NO_SUB {
                lost += 1;
                continue;
            }
            let y = world_at(&sim, id)[1] - o[1] + 200.0;
            assert!(y > half - 4.0, "{kind} in the floor: {y}");
        }
        lost
    };
    assert_eq!(out("puff", 2.0, 16), 0);
    assert_eq!(out("box", 20.0, 0), 0);
    assert_eq!(out("puff", 2.0, 0), 0);
}

/// §6.9.3: a hole in the floor still lets things out, the floor beside it
/// does not.
#[test]
fn things_fall_out_through_a_hole() {
    let prefabs = map_prefabs_with(THINGS);
    let xml = r#"<Submarine name="Holed" gameversion="1.15.40.0">
      <Hull ID="1" rect="-1000,200,2000,400"/>
      <Structure ID="2" name="" identifier="wall" rect="-1016,-200,816,32"/>
      <Structure ID="3" name="" identifier="wall" rect="200,-200,816,32"/>
      <Gap ID="4" rect="-200,-195,400,10" horizontal="false"/>
    </Submarine>"#;
    let mut sim = sea(&prefabs, &[(xml, AT)]);
    let o = sim.physics().submarine_world_position(0).expect("room");
    let drop = |sim: &mut Simulation, x: f32| {
        sim.spawn_item_at("puff", [o[0] + x, o[1] - 100.0], Some(0))
            .expect("item")
    };
    let through: Vec<_> = (-3..=3).map(|n| drop(&mut sim, 40.0 * n as f32)).collect();
    let beside: Vec<_> = (0..20)
        .map(|n| drop(&mut sim, 300.0 + 8.0 * n as f32))
        .collect();
    // Fast, before the water that comes in carries them back.
    for &id in &through {
        throw(&mut sim, id, [0.0, -15.0]);
    }
    ticks(&mut sim, 10);
    for &id in &through {
        assert_eq!(sub_of(&sim, id), NO_SUB, "{:?}", world_at(&sim, id));
    }
    ticks(&mut sim, 230);
    for &id in &beside {
        assert_eq!(sub_of(&sim, id), 0, "{:?}", world_at(&sim, id));
    }
}
