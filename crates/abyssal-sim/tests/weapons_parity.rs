// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The weapon differences of the parity audit
//! (`docs/audits/2026-12-22-parity-submarine.md` §9, entries X1–X21) on
//! hand-written fixtures. Rules: `docs/specs/projectiles.md`,
//! `handheld-weapons.md`, `attacks-and-explosions.md`, `turrets.md`,
//! `status-effects.md` §10.1, `signal-components.md` §21.

mod weapon_support;

use std::f32::consts::PI;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use abyssal_core::random::MtRandom;
use abyssal_physics::{BodyHandle, Vec2};
use abyssal_sim::level_bodies::{
    LEVEL_CELL_TAG, LEVEL_WALL_TAG, LevelBodySpec, LevelFixtureSpec, LevelShape,
};
use abyssal_sim::physics::PhysicsScene;
use abyssal_sim::sim::interaction::{Force, InteractionInput};
use abyssal_sim::sim::level::{LevelInfo, LevelRuntime, LevelSetup};
use abyssal_sim::sim::sub_level::LevelSound;
use abyssal_sim::sim::weapons::projectile::{Launch, internal_launch, shoot as shoot_projectile};
use abyssal_sim::sim::weapons::{Weapon, WeaponEvent, attack::HitKind, to_space};
use abyssal_sim::sim::{EntityIndex, ItemCondition, LocalRect, Physics, SubIndex};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;
use bevy_ecs::prelude::Entity;
use weapon_support::*;

/// Items only these tests need.
const MORE: &str = r#"
  <Item identifier="bomb"><Sprite texture="b.png" sourcerect="0,0,40,10"/>
    <Body width="40" height="10" density="20"/>
    <Projectile characterusable="false" launchimpulse="20">
      <Attack structuredamage="1"/>
      <StatusEffect type="OnActive" target="This" Condition="-100" disabledeltatime="true" delay="0.2" stackable="false"/>
      <StatusEffect type="OnBroken" target="This">
        <SpawnItem identifier="splinter" spawnposition="This" count="12" aimspread="40" rotationtype="Collider"/>
        <SpawnItem identifier="scrap" spawnposition="This" impulse="2" rotationtype="Collider"/>
        <Explosion range="100" structuredamage="1" force="0"/>
        <RemoveItem/>
      </StatusEffect>
    </Projectile></Item>
  <Item identifier="fusebolt"><Sprite texture="b.png" sourcerect="0,0,40,10"/>
    <Body width="40" height="10" density="20"/>
    <Pickable slots="Any"/>
    <Projectile characterusable="false" launchimpulse="20">
      <Attack structuredamage="1"/>
      <StatusEffect type="OnBroken" target="This"><Explosion range="50" structuredamage="1"/><RemoveItem/></StatusEffect>
      <MotionSensor range="150" ignoredead="true" minimumvelocity="0" updateinterval="0.025" target="Monster" detectownmotion="false">
        <StatusEffect type="OnNotContained" target="This" condition="-100" disabledeltatime="true" stackable="false" checkconditionalalways="true">
          <Conditional targetitemcomponent="MotionSensor" MotionDetected="eq true"/>
        </StatusEffect>
      </MotionSensor>
    </Projectile></Item>
  <Item identifier="splinter"><Sprite texture="b.png" sourcerect="0,0,10,4"/>
    <Body width="10" height="4" density="20"/>
    <Projectile characterusable="false" launchimpulse="15" damageuser="true">
      <Attack structuredamage="1"><Affliction identifier="gunshotwound" strength="1"/></Attack>
    </Projectile></Item>
  <Item identifier="scrap"><Sprite texture="b.png" sourcerect="0,0,10,10"/>
    <Body width="10" height="10" density="20"/></Item>
  <Item identifier="charge"><Sprite texture="b.png" sourcerect="0,0,10,10"/>
    <Body width="10" height="10" density="20"/>
    <Pickable slots="Any">
      <StatusEffect type="OnBroken" target="This"><Explosion range="50" structuredamage="1"/></StatusEffect>
    </Pickable></Item>
  <Item identifier="carrier"><Sprite texture="b.png" sourcerect="0,0,100,20"/>
    <Body width="100" height="20" density="20"/>
    <Projectile characterusable="false" launchimpulse="20"><Attack structuredamage="1"/></Projectile>
    <ItemContainer capacity="1" itempos="50,-10"><Containable items="charge"/></ItemContainer></Item>
  <Item identifier="grenade"><Sprite texture="b.png" sourcerect="0,0,20,20"/>
    <Body radius="10" density="10"/>
    <Throwable slots="Any,RightHand,LeftHand" throwforce="3" aimpos="35,-10">
      <StatusEffect type="OnSecondaryUse" target="This" Condition="-100" disabledeltatime="true" delay="0.3" stackable="false"/>
      <StatusEffect type="OnBroken" target="This"><Explosion range="50" structuredamage="1"/><RemoveItem/></StatusEffect>
    </Throwable></Item>
  <Item identifier="harpoon" tags="smallitem"><Sprite texture="s.png" sourcerect="0,0,80,6"/>
    <Body width="80" height="6" density="12"/>
    <Pickable slots="Any"/>
    <Projectile characterusable="false" launchimpulse="25" sticktocharacters="true" sticktostructures="true" sticktolighttargets="true" sticktodeflective="true">
      <Attack structuredamage="1" targetforce="20"><Affliction identifier="gunshotwound" strength="1"/></Attack>
      <StatusEffect type="OnActive" target="UseTarget,This" disabledeltatime="true" setvalue="true">
        <Affliction identifier="stun" strength="0.5"/>
      </StatusEffect>
    </Projectile></Item>
  <Item identifier="sticky"><Sprite texture="s.png" sourcerect="0,0,40,6"/>
    <Body width="40" height="6" density="12"/>
    <Pickable slots="Any"/>
    <Projectile characterusable="false" launchimpulse="25" sticktocharacters="true" sticktolighttargets="true">
      <Attack><Affliction identifier="gunshotwound" strength="1"/></Attack></Projectile></Item>
  <Item identifier="peel"><Sprite texture="x.png" sourcerect="0,0,16,16"/><Body width="20" height="10" density="12"/>
    <MotionSensor range="5" target="Human,Monster" minimumvelocity="1" detectownmotion="false">
      <StatusEffect type="OnUse" target="This" Condition="-100.0" disabledeltatime="true" conditionalcomparison="And">
        <Conditional Speed="lt 0.1"/><Conditional IsContained="false"/>
      </StatusEffect></MotionSensor></Item>
  <Item identifier="syringe"><Sprite texture="x.png" sourcerect="0,0,8,40"/><Body width="8" height="40" density="20"/>
    <Projectile characterusable="false" launchimpulse="10" launchrotation="-90"/></Item>
  <Item identifier="screw" scale="0.5"><Sprite texture="x.png" sourcerect="0,0,80,80"/>
    <Engine minvoltage="0" powerconsumption="0" maxforce="300" propellerpos="-100,0">
      <propellerdamage damagerange="200" targetforce="50"><Affliction identifier="lacerations" strength="5"/></propellerdamage></Engine>
    <ConnectionPanel><input name="set_force"/></ConnectionPanel></Item>
  <Item identifier="vase" health="100" damagedbyexplosions="true"><Sprite texture="x.png" sourcerect="0,0,16,16"/><Body width="10" height="10" density="10"/></Item>
  <Item identifier="shield" tags="shield"><Sprite texture="x.png" sourcerect="0,0,20,150"/><Body width="20" height="150" density="10"/>
    <Holdable slots="RightHand,LeftHand" holdpos="40,0" aimpos="40,0" blocksplayers="true"/></Item>
  <Item identifier="beam"><Sprite texture="x.png" sourcerect="0,0,16,16"/><Body width="10" height="10" density="10"/>
    <Projectile hitscan="true" removeonhit="true" launchimpulse="20"><Attack structuredamage="5" levelwalldamage="1"/></Projectile></Item>
  <Item identifier="piercer"><Sprite texture="s.png" sourcerect="0,0,40,6"/>
    <Body width="40" height="6" density="30"/>
    <Projectile characterusable="false" launchimpulse="40" maxtargetstohit="20">
      <Attack structuredamage="1" levelwalldamage="70"/></Projectile></Item>
  <Item identifier="outerdevice"><Sprite texture="t.png" sourcerect="0,0,100,100"/>
    <StaticBody width="100" height="100"/></Item>
  <Item identifier="selfturret"><Sprite texture="t.png" sourcerect="0,0,100,100"/>
    <Turret barrelpos="50,50" firingoffset="0,-60" reload="0.25" launchimpulse="40" rotationlimits="0,360" powerconsumption="0"/>
    <ItemContainer capacity="1"><Containable items="bolt"/>
      <StatusEffect type="OnUse" target="This"><SpawnItem identifier="bolt" spawnposition="ThisInventory"/></StatusEffect>
    </ItemContainer>
    <ConnectionPanel><input name="power_in"/><input name="position_in"/><input name="trigger_in"/></ConnectionPanel></Item>
  <Item identifier="chargeturret"><Sprite texture="t.png" sourcerect="0,0,100,100"/>
    <Turret barrelpos="50,50" firingoffset="0,-60" reload="0.25" launchimpulse="40" rotationlimits="0,360" powerconsumption="0" maxchargetime="1"/>
    <ConnectionPanel><input name="power_in"/><input name="position_in"/><input name="trigger_in"/></ConnectionPanel></Item>
  <Item identifier="ammobox"><Sprite texture="t.png" sourcerect="0,0,40,40"/>
    <TurretAmmo maxchargetimemultiplier="0.5"/>
    <ItemContainer capacity="1"><Containable items="bolt"/></ItemContainer></Item>
  <Item identifier="boxloader" linkable="true"><Sprite texture="l.png" sourcerect="0,0,60,60"/>
    <ItemContainer capacity="1"><Containable items="ammobox"/></ItemContainer></Item>
  <Item identifier="magazinegun" tags="weapon" scale="0.5"><Sprite texture="g.png" sourcerect="0,0,76,41"/>
    <Body width="72" height="40" density="25"/>
    <Holdable slots="Any,RightHand,LeftHand" aimpos="70,5"/>
    <RangedWeapon barrelpos="29,11" reload="0.1" spread="0" unskilledspread="0">
      <RequiredItems items="magazine" type="Contained"/>
      <StatusEffect type="OnUse" target="Contained" targets="magazine" Condition="-10" disabledeltatime="true"/>
    </RangedWeapon>
    <ItemContainer capacity="1" hideitems="true"><Containable items="magazine"/></ItemContainer></Item>
  <Item identifier="magazine"><Sprite texture="g.png" sourcerect="0,0,20,20"/>
    <Body width="20" height="20" density="25"/>
    <Pickable slots="Any"/>
    <ItemContainer capacity="1" maxstacksize="6" hideitems="true"><Containable items="round"/>
      <StatusEffect type="OnUse" target="This" Condition="-10" disabledeltatime="true"/>
    </ItemContainer></Item>
"#;

/// A room like [`build`]'s with the items above.
fn room(extra: &str) -> Simulation {
    world_of(
        &[(
            format!(
                r#"<Submarine name="Room" gameversion="1.15.40.0">
                  <Hull ID="1" rect="-1000,200,2000,400"/>
                  <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
                  <Structure ID="3" name="" identifier="wall" rect="600,190,32,384"/>
                  {extra}
                </Submarine>"#
            ),
            [0.0; 2],
        )],
        None,
    )
}

/// A closed box 400 × 400 px around `position` with walls 32 px thick.
fn boxed(extra: &str) -> String {
    format!(
        r#"<Submarine name="Box" gameversion="1.15.40.0">
          <Hull ID="1" rect="-200,200,400,400"/>
          <Structure ID="2" name="" identifier="wall" rect="-232,-200,464,32"/>
          <Structure ID="3" name="" identifier="wall" rect="-232,232,464,32"/>
          <Structure ID="4" name="" identifier="wall" rect="-232,200,32,400"/>
          <Structure ID="5" name="" identifier="wall" rect="200,200,32,400"/>
          {extra}
        </Submarine>"#
    )
}

fn world_of(subs: &[(String, [f32; 2])], bodies: Option<&[LevelBodySpec]>) -> Simulation {
    let prefabs = map_prefabs_with(MORE);
    let mut world = World::new();
    for (xml, at) in subs {
        let doc = Document::parse(xml).expect("sub");
        world
            .load_submarine(&doc.root, &prefabs, *at)
            .expect("loads");
    }
    let setup = bodies.map(|bodies| LevelSetup {
        info: LevelInfo {
            width: 200_000.0,
            height: 100_000.0,
            params_height: 0.0,
            bottom: -200_000.0,
            initial_depth: None,
        },
        bodies,
        submarine_slots: &[],
        waypoints: &[],
    });
    Simulation::with_level(&world, &prefabs, SimOptions::default(), setup)
}

fn entity(sim: &Simulation, id: EntityId) -> Entity {
    sim.world().resource::<EntityIndex>().get(id).expect("item")
}

/// Launches a new `identifier` from world point `at` in `space`.
fn fire(
    sim: &mut Simulation,
    identifier: &str,
    at: [f32; 2],
    space: Option<usize>,
    angle: f32,
    user: Option<EntityId>,
) -> EntityId {
    let id = sim.spawn_item_at(identifier, at, space).expect("spawned");
    let e = entity(sim, id);
    let user = user.map(|u| entity(sim, u));
    let position = to_space(sim.world(), space, at);
    assert!(internal_launch(
        sim.world_mut(),
        e,
        &Launch {
            user,
            launcher: None,
            space,
            position,
            rotation: angle,
            ignored: Vec::new(),
            damage_multiplier: 1.0,
            extra_impulse: 0.0,
        },
    ));
    id
}

fn place(sim: &Simulation, id: EntityId) -> Option<[f32; 2]> {
    sim.projectiles().iter().find(|p| p.0 == id).map(|p| p.2)
}

fn torso(sim: &Simulation, ch: EntityId) -> [f32; 2] {
    sim.snapshot()
        .characters
        .iter()
        .find(|c| c.id == ch)
        .expect("character")
        .collider
        .position
}

/// Ticks until `stop` finds something in the tick's events.
fn until<T>(
    sim: &mut Simulation,
    ticks: usize,
    mut stop: impl FnMut(&Simulation, &WeaponEvent) -> Option<T>,
) -> Option<T> {
    for _ in 0..ticks {
        sim.tick();
        for e in sim.take_weapon_events() {
            if let Some(t) = stop(sim, &e) {
                return Some(t);
            }
        }
    }
    None
}

fn exploded(e: &WeaponEvent) -> Option<[f32; 2]> {
    match e {
        WeaponEvent::Exploded(x) => Some(x.position),
        _ => None,
    }
}

/// X1: what breaks in flight explodes where it is, not where it started.
#[test]
fn a_bomb_bursts_where_it_flies() {
    for space in [Some(0), None] {
        let mut sim = room("");
        let from = if space.is_some() {
            [-500.0, 0.0]
        } else {
            [-3000.0, 900.0]
        };
        fire(&mut sim, "bomb", from, space, 0.0, None);
        let at = until(&mut sim, 60, |_, e| exploded(e)).expect("it bursts");
        // 20 m/s for about 0.2 s = 400 px.
        assert!(
            (300.0..500.0).contains(&(at[0] - from[0])),
            "{space:?}: {at:?}"
        );
    }
}

/// X1: explosives inside a flying shell go off at the shell.
#[test]
fn a_charge_inside_a_shell_goes_off_at_the_shell() {
    let mut sim = room("");
    let shell = sim
        .spawn_item_at("carrier", [-500.0, 0.0], Some(0))
        .expect("shell");
    let charge = sim
        .spawn_item_in_container(shell, 0, "charge")
        .expect("charge");
    let e = entity(&sim, shell);
    let position = to_space(sim.world(), Some(0), [-500.0, 0.0]);
    internal_launch(
        sim.world_mut(),
        e,
        &Launch {
            user: None,
            launcher: None,
            space: Some(0),
            position,
            rotation: 0.0,
            ignored: Vec::new(),
            damage_multiplier: 1.0,
            extra_impulse: 0.0,
        },
    );
    for _ in 0..10 {
        sim.tick();
    }
    let at = place(&sim, shell).expect("flying");
    sim.take_weapon_events();
    assert!(sim.set_item_condition(charge, 0.0));
    let x = until(&mut sim, 2, |_, e| exploded(e)).expect("explodes");
    assert!((x[0] - at[0]).abs() < 80.0, "shell {at:?}, explosion {x:?}");
    assert!(x[0] > -300.0);
}

/// X1, X16: a grenade flies from the thrower's centre towards the cursor and
/// explodes where it has got to.
#[test]
fn a_thrown_grenade_flies_at_the_cursor_and_explodes_there() {
    let chars = characters();
    let mut sim = room("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let g = sim.spawn_item_in_inventory(ch, "grenade").expect("grenade");
    assert!(sim.equip_item(ch, g));
    let mut thrown = None;
    let mut target = [0.0; 2];
    for t in 0..120 {
        let c = torso(&sim, ch);
        target = [c[0] + 60.0, c[1] + 30.0];
        sim.set_character_cursor(ch, Some(target));
        sim.set_interaction_input(
            ch,
            InteractionInput {
                aim: held(true),
                shoot: held(t > 20),
                ..InteractionInput::default()
            },
        );
        sim.tick();
        if sim
            .take_weapon_events()
            .iter()
            .any(|e| matches!(e, WeaponEvent::Thrown { .. }))
        {
            thrown = Some(c);
            break;
        }
    }
    let c = thrown.expect("thrown");
    let w = sim.world().get::<Weapon>(entity(&sim, g)).expect("weapon");
    let v = sim
        .physics()
        .solver()
        .body(w.body.expect("in flight").handle)
        .expect("body");
    // It keeps the turn of the swinging hand.
    assert!(v.angular_velocity().abs() > 0.1, "it spins");
    let v = v.linear_velocity();
    let wanted = (target[1] - c[1]).atan2(target[0] - c[0]);
    let got = v.y.atan2(v.x);
    // One tick of gravity bends it a little.
    assert!((got - wanted).abs() < 0.06, "{got} instead of {wanted}");
    let at = until(&mut sim, 60, |_, e| exploded(e)).expect("explodes");
    assert!(
        (at[0] - c[0]).abs() > 100.0,
        "thrown from {c:?}, burst at {at:?}"
    );
}

/// One full swing of `fighter` at `dummy`: swings and limb hits.
fn swing_once(sim: &mut Simulation, fighter: EntityId, dummy: EntityId) -> (i32, i32) {
    let club = sim.spawn_item_in_inventory(fighter, "club").expect("club");
    assert!(sim.equip_item(fighter, club));
    for _ in 0..70 {
        sim.tick();
    }
    let (mut swings, mut hits) = (0, 0);
    for t in 0..58 {
        let at = torso(sim, dummy);
        sim.set_character_cursor(fighter, Some(at));
        sim.set_interaction_input(
            fighter,
            InteractionInput {
                aim: held(true),
                shoot: held(t >= 20),
                ..InteractionInput::default()
            },
        );
        sim.tick();
        for e in sim.take_weapon_events() {
            match e {
                WeaponEvent::Swing { .. } => swings += 1,
                WeaponEvent::Impact {
                    target: HitKind::Limb { .. },
                    ..
                } => hits += 1,
                _ => {}
            }
        }
    }
    (swings, hits)
}

/// X2: a swing hurts a character once, however many limbs it meets.
#[test]
fn a_swing_hits_a_character_once() {
    let chars = characters();
    let mut sim = room("");
    let fighter = walker(&mut sim, &chars, -60.0, true);
    let dummy = walker(&mut sim, &chars, 0.0, false);
    assert_eq!(swing_once(&mut sim, fighter, dummy), (1, 1));
    assert!((affliction(&sim, dummy, "gunshotwound") - 10.0).abs() < 0.01);
}

/// X19: a fighting bot's swing passes over a team mate who is not its
/// target.
#[test]
fn a_fighting_bot_does_not_hit_its_mates() {
    use abyssal_sim::sim::ai::objectives::combat::{Combat, Mode};
    use abyssal_sim::sim::ai::{HumanAis, controller::Controller, objective};
    let chars = characters();
    for mate in [true, false] {
        let mut sim = room("");
        sim.set_crew_ai_enabled(false);
        let bot = walker(&mut sim, &chars, -60.0, false);
        let other = walker(&mut sim, &chars, 0.0, false);
        let enemy = walker(&mut sim, &chars, 500.0, false);
        let (b, target) = (
            entity(&sim, bot),
            entity(&sim, if mate { enemy } else { other }),
        );
        let mut c = Controller::new(sim.world_mut(), b);
        let combat = Combat::new(target, Mode::Offensive);
        c.manager.objectives.push(objective::Objective::new(
            1,
            "combat",
            objective::Kind::Combat(Box::new(combat)),
        ));
        c.manager.current = Some(1);
        sim.world_mut()
            .get_resource_or_insert_with(HumanAis::default)
            .0
            .insert(b, c);
        let hits = swing_once(&mut sim, bot, other);
        assert_eq!(hits, (1, i32::from(!mate)));
    }
}

/// X3: a magazine loses condition once per shot, through the weapon.
#[test]
fn a_magazine_wears_once_per_shot() {
    let chars = characters();
    let mut sim = room("");
    let ch = walker(&mut sim, &chars, -300.0, true);
    let gun = sim.spawn_item_in_inventory(ch, "magazinegun").expect("gun");
    assert!(sim.equip_item(ch, gun));
    let magazine = sim
        .spawn_item_in_container(gun, 0, "magazine")
        .expect("magazine");
    for _ in 0..3 {
        sim.spawn_item_in_container(magazine, 0, "round")
            .expect("round");
    }
    for _ in 0..60 {
        sim.tick();
    }
    let target = [500.0, -80.0];
    aim_at(&mut sim, ch, target, 30);
    let condition = |sim: &Simulation| {
        sim.world()
            .get::<ItemCondition>(entity(sim, magazine))
            .map(|c| c.value)
    };
    assert_eq!(condition(&sim), Some(100.0));
    let events = shoot(&mut sim, ch, target, 1);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WeaponEvent::Fired { .. }))
    );
    assert_eq!(condition(&sim), Some(90.0));
    assert_eq!(rounds_left(&sim, magazine), 2);
}

/// X4, X20: what a bolt spawns flies on in the bolt's direction and belongs
/// to its user; an item that is no projectile gets its impulse.
#[test]
fn shrapnel_follows_the_bolt_and_belongs_to_its_user() {
    let chars = characters();
    let mut sim = room("");
    let ch = walker(&mut sim, &chars, -900.0, false);
    fire(&mut sim, "bomb", [400.0, 50.0], Some(0), PI, Some(ch));
    let mut angles = Vec::new();
    let mut items = Vec::new();
    for _ in 0..30 {
        sim.tick();
        for e in sim.take_weapon_events() {
            if let WeaponEvent::Launched {
                item,
                angle,
                position,
                ..
            } = e
                && position[0] < 300.0
            {
                angles.push(angle);
                items.push(item);
                assert!((-150.0..150.0).contains(&position[0]), "{position:?}");
            }
        }
        if !items.is_empty() {
            break;
        }
    }
    assert_eq!(angles.len(), 12, "{angles:?}");
    for a in &angles {
        assert!((a.abs() - PI).abs() <= 40f32.to_radians() + 1e-3, "{a}");
    }
    assert!(angles.iter().any(|a| (a - angles[0]).abs() > 0.01));
    let user = entity(&sim, ch);
    for i in items {
        let w = sim.world().get::<Weapon>(entity(&sim, i)).expect("weapon");
        assert_eq!(w.projectile.as_ref().and_then(|p| p.user), Some(user));
    }
    let scrap = item_id(&sim, "scrap");
    let b = sim.physics().body(scrap).expect("body");
    let v = sim
        .physics()
        .solver()
        .body(b)
        .expect("body")
        .linear_velocity();
    // 2 N·s on 0.2 kg.
    assert!(v.x < -5.0, "{v:?}");
}

/// X5: a motion sensor flies with its bolt and bursts it next to a monster;
/// it sleeps until the launch.
#[test]
fn a_motion_sensor_is_a_proximity_fuse() {
    let chars = characters();
    let mut sim = room("");
    let ch = walker(&mut sim, &chars, 100.0, false);
    let at = torso(&sim, ch);
    // Lying next to the monster it does nothing.
    let idle = sim
        .spawn_item_at("fusebolt", [at[0] - 40.0, at[1]], Some(0))
        .expect("bolt");
    assert!(until(&mut sim, 20, |_, e| exploded(e)).is_none());
    assert!(sim.remove_item(idle));
    // Passing 120 px above its head.
    let y = 90.0;
    fire(&mut sim, "fusebolt", [-600.0, y], Some(0), 0.0, None);
    let x = until(&mut sim, 60, |_, e| exploded(e)).expect("bursts");
    assert!(
        (x[0] - at[0]).abs() < 230.0 && x[0] < at[0],
        "monster {at:?}, burst {x:?}"
    );
    // Without anybody near it flies on to the wall.
    let mut sim = room("");
    fire(&mut sim, "fusebolt", [-600.0, y], Some(0), 0.0, None);
    assert!(until(&mut sim, 30, |_, e| exploded(e)).is_none());
}

/// X6: a spear that sticks is where it is seen, and can be taken from there.
#[test]
fn a_stuck_spear_can_be_picked_up() {
    let chars = characters();
    let mut sim = room("");
    let ch = walker(&mut sim, &chars, 500.0, true);
    let y = torso(&sim, ch)[1];
    let spear = fire(&mut sim, "harpoon", [0.0, y + 60.0], Some(0), 0.0, None);
    // The walker stands in the way: shoot over the head instead.
    let mut stuck = false;
    for _ in 0..120 {
        sim.tick();
        let w = sim.world().get::<Weapon>(entity(&sim, spear)).expect("w");
        if w.projectile.as_ref().is_some_and(|p| p.stick.is_some()) {
            stuck = true;
            break;
        }
    }
    assert!(stuck, "it sticks");
    sim.tick();
    let seen = place(&sim, spear).expect("drawn");
    let r = sim
        .world()
        .get::<LocalRect>(entity(&sim, spear))
        .expect("rect")
        .0
        .center();
    assert!(
        (r[0] - seen[0]).abs() < 2.0 && (r[1] - seen[1]).abs() < 2.0,
        "seen {seen:?}, reachable {r:?}"
    );
    assert!(sim.try_interact(ch, spear, Force::Select), "taken");
    let store = sim.inventories().expect("inventories");
    assert!(store.parent(spear).is_some());
    let w = sim.world().get::<Weapon>(entity(&sim, spear)).expect("w");
    assert!(w.body.is_none());
    let p = w.projectile.as_ref().expect("projectile");
    assert!(p.stick.is_none() && !p.active);
    // Nothing is left on the wall, and the spear can be shot again.
    sim.tick();
    assert!(place(&sim, spear).is_none());
}

fn slab(x: f32, tag: u64) -> LevelBodySpec {
    let mut spec = LevelBodySpec::new_static([x, 9.0], tag);
    spec.fixtures.push(LevelFixtureSpec {
        shape: LevelShape::Polygon(vec![[-0.5, -3.0], [0.5, -3.0], [0.5, 3.0], [-0.5, 3.0]]),
        density: 5.0,
        user_data: tag,
    });
    spec
}

/// X7: nothing pierces a level wall.
#[test]
fn a_piercing_shot_stops_at_a_level_wall() {
    let bodies = [slab(-20.0, LEVEL_CELL_TAG)];
    let mut sim = world_of(&[(boxed(""), [0.0; 2])], Some(&bodies));
    let shot = fire(&mut sim, "piercer", [-3000.0, 900.0], None, 0.0, None);
    let mut most = f32::MIN;
    for _ in 0..90 {
        sim.tick();
        if let Some(p) = place(&sim, shot) {
            most = most.max(p[0]);
        }
    }
    // The wall spans x −2050 to −1950; a tick is 67 px without continuous
    // collision.
    assert!((-2100.0..-1980.0).contains(&most), "got to {most}");
}

/// X9: the push of an attack goes to the hit limb and in full to the main
/// limb.
#[test]
fn an_attack_pushes_the_main_limb_too() {
    let chars = characters();
    let mut sim = room("");
    let ch = walker(&mut sim, &chars, 0.0, false);
    let (_, rd) = sim.character(ch).expect("character");
    let head = rd
        .limb_of_type(abyssal_content::characters::LimbType::Head)
        .expect("head");
    let main = rd.main_limb().expect("main limb");
    assert_ne!(head, main);
    let (hb, mb) = (rd.limbs[head].body, rd.limbs[main].body);
    let mass = |sim: &Simulation, b| sim.physics().solver().body(b).expect("body").mass();
    let speed = |sim: &Simulation, b| {
        sim.physics()
            .solver()
            .body(b)
            .expect("body")
            .linear_velocity()
    };
    let main_mass = mass(&sim, mb);
    let p = sim.physics().solver().body(hb).expect("head").position();
    let at = abyssal_sim::sim::weapons::to_world(sim.world(), Some(0), p);
    let before = speed(&sim, mb);
    let shot = fire(
        &mut sim,
        "sticky",
        [at[0] - 300.0, at[1]],
        Some(0),
        0.0,
        None,
    );
    let _ = shot;
    let attack = {
        let e = entity(&sim, shot);
        let w = sim.world().get::<Weapon>(e).expect("weapon");
        let mut a = w.defs.projectile_attack.clone().expect("attack");
        a.def.target_force = 20.0;
        a
    };
    sim.remove_item(shot);
    let (e, hit_from) = (entity(&sim, ch), [at[0] - 5.0, at[1]]);
    abyssal_sim::sim::weapons::attack::attack_limb(
        sim.world_mut(),
        &abyssal_sim::sim::weapons::attack::Hit {
            attack: &attack,
            multiplier: 1.0,
            attacker: None,
            source: None,
            penetration: 0.0,
            dt: 1.0,
        },
        e,
        head,
        hit_from,
    );
    let after = speed(&sim, mb);
    let wanted = 20.0 / main_mass;
    assert!(
        (after.x - before.x - wanted).abs() < 0.05,
        "main limb {before:?} → {after:?}, wanted + {wanted}"
    );
    // The light head hits the 32 m/s cap or takes the push in full.
    let h = speed(&sim, hb).length();
    assert!(h > 1.0 && h <= 32.01, "head {h}");
}

/// X10: a harpoon acts on what it sticks in on every tick.
#[test]
fn a_stuck_harpoon_works_on_its_target() {
    let chars = characters();
    let mut sim = room("");
    let ch = walker(&mut sim, &chars, 0.0, false);
    let at = torso(&sim, ch);
    let spear = fire(
        &mut sim,
        "harpoon",
        [at[0] - 300.0, at[1]],
        Some(0),
        0.0,
        None,
    );
    for _ in 0..60 {
        sim.tick();
    }
    let w = sim.world().get::<Weapon>(entity(&sim, spear)).expect("w");
    let p = w.projectile.as_ref().expect("projectile");
    assert!(p.stick.is_some(), "it sticks");
    assert!(
        affliction(&sim, ch, "stun") > 0.0,
        "nothing reached the target"
    );
}

/// X11: a harpoon in another submarine's wall is joined to its hull.
#[test]
fn a_harpoon_in_a_foreign_hull_travels_with_it() {
    let bodies = [slab(-90.0, LEVEL_CELL_TAG)];
    let mut sim = world_of(&[(boxed(""), [0.0; 2])], Some(&bodies));
    let spear = fire(&mut sim, "harpoon", [-900.0, 0.0], None, 0.0, None);
    for _ in 0..60 {
        sim.tick();
    }
    let hull = sim.physics().submarine_body(0).expect("hull");
    let st = {
        let w = sim.world().get::<Weapon>(entity(&sim, spear)).expect("w");
        w.projectile.as_ref().and_then(|p| p.stick).expect("sticks")
    };
    assert_eq!(st.target, hull);
    let gap = |sim: &Simulation| {
        let s = sim.physics().submarine_world_position(0).expect("sub");
        let p = place(sim, spear).expect("spear");
        [p[0] - s[0], p[1] - s[1]]
    };
    let (start, before) = (
        sim.physics().submarine_world_position(0).expect("sub"),
        gap(&sim),
    );
    for _ in 0..60 {
        sim.world_mut()
            .resource_mut::<Physics>()
            .0
            .set_submarine_velocity(0, Vec2::new(0.0, 2.0));
        sim.tick();
    }
    let moved = sim.physics().submarine_world_position(0).expect("sub");
    assert!(moved[1] - start[1] > 100.0, "{start:?} → {moved:?}");
    let after = gap(&sim);
    assert!(
        (after[0] - before[0]).abs() < 10.0 && (after[1] - before[1]).abs() < 10.0,
        "{before:?} → {after:?}"
    );
}

/// Position, range and amount of level wall damage.
type WallHit = ([f32; 2], f32, f32);

/// Level walls that write down the damage they take and break at once.
struct Recorder(Arc<Mutex<Vec<WallHit>>>);

impl LevelRuntime for Recorder {
    fn update(&mut self, _: &mut PhysicsScene, _: &[Option<BodyHandle>], _: f32) {}

    fn damage_walls_in_range(
        &mut self,
        _: &mut PhysicsScene,
        _: &[Option<BodyHandle>],
        position: [f32; 2],
        range: f32,
        amount: f32,
        _: &mut MtRandom,
    ) -> Vec<[f32; 2]> {
        self.0.lock().expect("lock").push((position, range, amount));
        vec![position]
    }
}

/// X14: explosions and shots damage destructible level walls.
#[test]
fn weapons_damage_level_walls() {
    let bodies = [slab(-20.0, LEVEL_WALL_TAG)];
    let mut sim = world_of(&[(boxed(""), [0.0; 2])], Some(&bodies));
    let log = Arc::new(Mutex::new(Vec::new()));
    sim.set_level_runtime(Box::new(Recorder(log.clone())));
    // Only the wall damage counts when both are given.
    sim.explode_at(
        r#"<Explosion range="500" structuredamage="20" levelwalldamage="140"/>"#,
        [-2500.0, 900.0],
        None,
    );
    assert_eq!(
        log.lock().expect("lock").as_slice(),
        &[([-2500.0, 900.0], 500.0, 140.0)]
    );
    assert!(
        sim.drain_level_sounds()
            .iter()
            .any(|s| matches!(s, LevelSound::LevelWallBroken { .. }))
    );
    log.lock().expect("lock").clear();
    // Without its own value the structure damage counts.
    sim.explode_at(
        r#"<Explosion range="500" structuredamage="20"/>"#,
        [-2500.0, 900.0],
        None,
    );
    assert_eq!(log.lock().expect("lock")[0].2, 20.0);
    log.lock().expect("lock").clear();
    fire(&mut sim, "piercer", [-3000.0, 900.0], None, 0.0, None);
    for _ in 0..60 {
        sim.tick();
    }
    let hits = log.lock().expect("lock").clone();
    assert_eq!(hits.len(), 1, "{hits:?}");
    // At the wall's face, x −20.5 m.
    assert!((hits[0].0[0] + 2050.0).abs() < 2.0, "{hits:?}");
    assert_eq!(hits[0].2, 70.0);
}

/// X15: a round that armour deflects bounces off and does not stick.
#[test]
fn a_deflected_round_does_not_stick() {
    let chars = characters();
    for armoured in [false, true] {
        let mut sim = room("");
        let ch = walker(&mut sim, &chars, 0.0, false);
        if armoured {
            let vest = sim.spawn_item_in_inventory(ch, "vest").expect("vest");
            assert!(sim.equip_item(ch, vest));
        }
        let at = torso(&sim, ch);
        let shot = fire(
            &mut sim,
            "sticky",
            [at[0] - 300.0, at[1]],
            Some(0),
            0.0,
            None,
        );
        let hit = until(&mut sim, 60, |sim, e| match e {
            WeaponEvent::Impact {
                target: HitKind::Limb { .. },
                ..
            } => {
                let w = sim.world().get::<Weapon>(entity(sim, shot)).expect("w");
                Some(w.projectile.as_ref().is_some_and(|p| p.stick.is_some()))
            }
            _ => None,
        });
        assert_eq!(hit, Some(!armoured));
    }
}

/// X18: a shot stops at a device on the outside of another submarine, but
/// not at one of its own.
#[test]
fn a_foreign_outer_device_stops_a_shot() {
    let device = r#"<Item ID="10" name="" identifier="outerdevice" rect="-332,50,100,100"/>"#;
    for own in [false, true] {
        let mut sim = world_of(&[(boxed(device), [0.0; 2])], Some(&[]));
        let id = sim
            .spawn_item_at("piercer", [-900.0, 0.0], None)
            .expect("shot");
        let e = entity(&sim, id);
        let launcher = own.then(|| entity(&sim, item_id(&sim, "outerdevice")));
        let p = to_space(sim.world(), None, [-900.0, 0.0]);
        assert!(shoot_projectile(
            sim.world_mut(),
            e,
            p,
            Launch {
                user: None,
                launcher,
                space: None,
                position: p,
                rotation: 0.0,
                ignored: Vec::new(),
                damage_multiplier: 1.0,
                extra_impulse: 0.0,
            },
        ));
        let first = until(&mut sim, 60, |_, e| match e {
            WeaponEvent::Impact { target, .. } => Some(*target),
            _ => None,
        })
        .expect("hits something");
        assert_eq!(matches!(first, HitKind::Item(_)), !own, "{first:?}");
    }
}

/// X21: a turret without a loader refills its own container.
#[test]
fn a_turret_uses_its_own_container() {
    let mut sim =
        room(r#"<Item ID="10" name="" identifier="selfturret" rect="-100,150,100,100"/>"#);
    let turret = item_id(&sim, "selfturret");
    sim.tick();
    // The first trigger finds nothing and orders a bolt, the next one fires.
    sim.deliver_signal(turret, "trigger_in", "1");
    sim.tick();
    sim.take_weapon_events();
    sim.deliver_signal(turret, "trigger_in", "1");
    let events = sim.take_weapon_events();
    assert!(
        events
            .iter()
            .any(|e| matches!(e, WeaponEvent::Launched { .. })),
        "{events:?}"
    );
}

/// A shot in the open water belongs to no submarine, whatever it was fired
/// from.
#[test]
fn a_shot_outside_belongs_to_no_submarine() {
    let mut sim = room("");
    let shot = fire(&mut sim, "bomb", [-3000.0, 900.0], None, 0.0, None);
    assert!(sim.world().get::<SubIndex>(entity(&sim, shot)).is_none());
}

/// X12: a charging turret tells the client how far it is, where its muzzle
/// is and which ammunition it takes; it stops telling when it winds down.
#[test]
fn a_charging_turret_reports_its_charge_and_ammunition() {
    let mut sim = room(
        r#"<Item ID="10" name="" identifier="chargeturret" rect="-100,150,100,100" linked="11"/>
           <Item ID="11" name="" identifier="boxloader" rect="-300,0,60,60" linked="10"/>"#,
    );
    let (turret, loader) = (item_id(&sim, "chargeturret"), item_id(&sim, "boxloader"));
    let ammo = sim
        .spawn_item_in_container(loader, 0, "ammobox")
        .expect("box");
    sim.spawn_item_in_container(ammo, 0, "bolt").expect("bolt");
    sim.tick();
    assert!(sim.charging_weapons().is_empty());
    let mut fired = false;
    for t in 1..=40 {
        sim.deliver_signal(turret, "trigger_in", "1");
        sim.tick();
        fired |= sim
            .take_weapon_events()
            .iter()
            .any(|e| matches!(e, WeaponEvent::Fired { .. }));
        if t == 15 {
            // Half of the ammunition's 0.5 s.
            let list = sim.charging_weapons();
            assert_eq!(list.len(), 1);
            let c = list[0];
            assert_eq!(c.item, turret);
            assert!((c.ratio - 0.5).abs() < 0.05, "{}", c.ratio);
            // Pivot (−50, 100), barrel at 180°: 60 px to the left.
            assert!((c.muzzle[0] + 110.0).abs() < 0.1 && (c.muzzle[1] - 100.0).abs() < 0.1);
        }
    }
    assert!(fired);
    let prefab = sim.prefab_index("ammobox");
    assert_eq!(sim.turret_ammo(turret)[1], prefab);
    sim.tick();
    assert!(sim.charging_weapons().is_empty(), "winding down");
}

/// Water slows a shot (`physics.md` §6.6): 0.1 × a tenth for a bullet, by
/// density; outside every submarine there is water everywhere.
#[test]
fn water_slows_a_shot() {
    let mut sim = world_of(&[(boxed(""), [0.0; 2])], Some(&[]));
    let shot = fire(&mut sim, "piercer", [-9000.0, 9000.0], None, 0.0, None);
    let speed = |sim: &Simulation| {
        let w = sim.world().get::<Weapon>(entity(sim, shot)).expect("w");
        let b = w.body.expect("flying").handle;
        sim.physics()
            .solver()
            .body(b)
            .expect("body")
            .linear_velocity()
    };
    for _ in 0..2 {
        sim.tick();
    }
    let before = speed(&sim);
    for _ in 0..6 {
        sim.tick();
    }
    let after = speed(&sim);
    // 40² × 0.1 × 0.1 × 10 ÷ 30 = 5.3 m/s² and 4 m/s² by the body's damping
    // of 0.1; it falls with two thirds of gravity.
    let slowed = (before.x - after.x) * 10.0;
    assert!((8.6..9.5).contains(&slowed), "{slowed} m/s²");
    let fall = (before.y - after.y) * 10.0;
    assert!((6.0..7.2).contains(&fall), "{fall} m/s²");
}

/// `attacks-and-explosions.md` §6.4: a crystal of the caves is only a
/// trigger, but a ray stops at it and breaks it whatever its health; other
/// plants let it through.
#[test]
fn a_ray_breaks_a_crystal() {
    use abyssal_content::level_objects::{LevelObjectFile, LevelObjectPrefabs};
    use abyssal_sim::sim::level_triggers::LevelObjectRecord;
    const OBJECTS: &str = r#"<LevelObjects>
      <Crystal takelevelwalldamage="true" health="20" hidewhenbroken="true"><Trigger radius="100" triggeredby="Human"/></Crystal>
      <Weed health="20" hidewhenbroken="true"><Trigger radius="100" triggeredby="Human"/></Weed>
    </LevelObjects>"#;
    let doc: &'static Document = Box::leak(Box::new(Document::parse(OBJECTS).expect("xml")));
    let none = |_: &str| -> Option<PathBuf> { None };
    let library = Arc::new(LevelObjectPrefabs::build(&[LevelObjectFile {
        root: &doc.root,
        priority: 0,
        resolve: &none,
    }]));
    let mut sim = world_of(&[(boxed(""), [0.0; 2])], Some(&[]));
    let records: Vec<LevelObjectRecord> = [("weed", -2600.0), ("crystal", -2200.0)]
        .into_iter()
        .map(|(name, x)| LevelObjectRecord {
            prefab: library
                .prefabs
                .iter()
                .position(|p| p.identifier.eq_ignore_ascii_case(name))
                .expect("prefab"),
            position: [x, 900.0],
            scale: 1.0,
            rotation: 0.0,
            triggers: vec![[x, 900.0]],
        })
        .collect();
    sim.add_level_objects(&library, &records);
    sim.tick();
    fire(&mut sim, "beam", [-3000.0, 900.0], None, 0.0, None);
    for _ in 0..5 {
        sim.tick();
    }
    let gone: Vec<bool> = sim.level_objects().iter().map(|o| o.hidden).collect();
    assert_eq!(
        gone,
        [false, true],
        "the weed is no obstacle, the crystal is"
    );
}

/// `signal-components.md` §21: a sensor that detects something uses itself:
/// a peel on the floor gives way under whoever walks over it.
#[test]
fn a_peel_waits_for_a_foot() {
    let chars = characters();
    let mut sim = room("");
    let ch = walker(&mut sim, &chars, -200.0, true);
    let floor = torso(&sim, ch)[1] - 90.0;
    let peel = sim
        .spawn_item_at("peel", [100.0, floor], Some(0))
        .expect("peel");
    for _ in 0..120 {
        sim.tick();
    }
    let whole = |sim: &Simulation| {
        sim.world()
            .get::<ItemCondition>(entity(sim, peel))
            .is_some_and(|c| c.value > 0.0)
    };
    assert!(whole(&sim), "nobody has stepped on it");
    let walk = abyssal_sim::sim::characters::MovementInput {
        right: true,
        ..Default::default()
    };
    assert!(sim.set_character_input(ch, Some(walk)));
    let trodden = (0..300).any(|_| {
        sim.tick();
        !whole(&sim)
    });
    assert!(
        trodden,
        "peel at {:?}, walker at {:?}",
        place(&sim, peel),
        torso(&sim, ch)
    );
}

/// `projectiles.md` §4.4: a syringe is drawn upright, so it flies turned by
/// 90°, straight on all the same.
#[test]
fn a_dart_flies_point_first() {
    let mut sim = room("");
    let dart = fire(&mut sim, "syringe", [-600.0, 90.0], Some(0), 0.0, None);
    sim.tick();
    let (_, _, at, angle) = *sim
        .projectiles()
        .iter()
        .find(|p| p.0 == dart)
        .expect("flies");
    assert!(at[0] > -600.0 && (at[1] - 90.0).abs() < 5.0, "{at:?}");
    assert!((angle + PI / 2.0).abs() < 0.05, "{angle}");
}

/// `engine-steering.md` §4.5: a running propeller cuts whoever is near it.
#[test]
fn a_running_propeller_cuts() {
    let chars = characters();
    for (x, force, struck) in [
        (0.0, "100", true),
        (0.0, "0", false),
        (-500.0, "100", false),
    ] {
        let mut sim = room(r#"<Item ID="4" name="" identifier="screw" rect="0,-60,40,40"/>"#);
        walker(&mut sim, &chars, x, false);
        sim.take_health_events();
        let engine = sim.engine(EntityId(4)).is_some();
        assert!(engine, "the engine is there");
        assert!(sim.deliver_signal(EntityId(4), "set_force", force));
        let mut hurt = false;
        for _ in 0..120 {
            sim.tick();
            hurt |= !sim.take_health_events().is_empty();
        }
        assert_eq!(hurt, struck, "at {x} with force {force}");
    }
}

/// `attacks-and-explosions.md` §9.4: several explosions in one tick (a hull
/// that breaks in many places) reach what was there and what came since.
#[test]
fn explosions_of_one_tick_find_every_item() {
    const BLAST: &str = r#"<Explosion range="300" itemdamage="10" force="0"/>"#;
    let mut sim = room("");
    let left = |sim: &Simulation, id| {
        sim.world()
            .get::<ItemCondition>(entity(sim, id))
            .map_or(0.0, |c| c.value)
    };
    let vase =
        |sim: &mut Simulation, x: f32| sim.spawn_item_at("vase", [x, 0.0], Some(0)).expect("vase");
    let (near, far) = (vase(&mut sim, 0.0), vase(&mut sim, 550.0));
    sim.explode_at(BLAST, [0.0, 0.0], None);
    let late = vase(&mut sim, 20.0);
    sim.explode_at(BLAST, [0.0, 0.0], None);
    assert!(left(&sim, near) < 85.0, "hit twice: {}", left(&sim, near));
    assert!(
        left(&sim, late) < 95.0 && left(&sim, late) > 85.0,
        "{}",
        left(&sim, late)
    );
    assert_eq!(left(&sim, far), 100.0);
    sim.tick();
    sim.explode_at(BLAST, [550.0, 0.0], None);
    assert!(left(&sim, far) < 95.0);
}

/// `holdable.md` §6.5: nobody walks through a held shield but its holder,
/// and shots stop at it; dropped it blocks nobody.
#[test]
fn a_held_shield_blocks_others() {
    let chars = characters();
    for shielded in [true, false] {
        let mut sim = room("");
        let guard = walker(&mut sim, &chars, 0.0, true);
        let shield = sim
            .spawn_item_in_inventory(guard, "shield")
            .expect("shield");
        assert!(sim.equip_item(guard, shield));
        for _ in 0..30 {
            sim.tick();
        }
        let start = torso(&sim, guard);
        if shielded {
            // Its holder walks about with it.
            let walk = abyssal_sim::sim::characters::MovementInput {
                right: true,
                ..Default::default()
            };
            sim.set_character_input(guard, Some(walk));
            for _ in 0..30 {
                sim.tick();
            }
            sim.set_character_input(guard, Some(Default::default()));
            assert!(
                torso(&sim, guard)[0] > start[0] + 10.0,
                "the holder is free"
            );
            for _ in 0..30 {
                sim.tick();
            }
        } else {
            assert!(sim.drop_item(shield, Some(guard)));
        }
        let g = torso(&sim, guard);
        let other = walker(&mut sim, &chars, g[0] + 250.0, true);
        let walk = abyssal_sim::sim::characters::MovementInput {
            left: true,
            ..Default::default()
        };
        sim.set_character_input(other, Some(walk));
        for _ in 0..240 {
            sim.tick();
        }
        let passed = torso(&sim, other)[0] < g[0] - 50.0;
        assert_eq!(passed, !shielded, "{:?} against {g:?}", torso(&sim, other));
    }
}
