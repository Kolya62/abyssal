// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine differences of the parity audit
//! (`docs/audits/2026-12-22-parity-submarine.md` §4–§8, §12, §13) on
//! hand-written fixtures. Rules: `docs/specs/wall-damage.md`, `doors.md`,
//! `power.md`, `reactor.md`, `docking-port.md`, `sonar.md`,
//! `signal-components.md`, `initial-supplies.md`.

mod weapon_support;

use abyssal_physics::Vec2;
use abyssal_sim::level_bodies::{LEVEL_CELL_TAG, LevelBodySpec, LevelFixtureSpec, LevelShape};
use abyssal_sim::sim::interaction::{InteractionEvent, InteractionInput, KeyState};
use abyssal_sim::sim::level::{LevelInfo, LevelSetup};
use abyssal_sim::sim::weapons::WeaponEvent;
use abyssal_sim::sim::{BreachEffect, Physics, WallEvent};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;
use weapon_support::*;

/// Items only these tests need.
const MORE: &str = r#"
  <Item identifier="walldamageprojectile"><Sprite texture="p.png" sourcerect="0,0,32,32"/>
    <Body radius="5" density="15"/>
    <Projectile characterusable="false" launchimpulse="20"><Attack structuredamage="1"/></Projectile></Item>
  <Item identifier="hotreactor"><Sprite texture="r.png" sourcerect="0,0,80,80"/>
    <Reactor maxpoweroutput="1000" fuelconsumptionrate="0.2" meltdowndelay="1" firedelay="100"><RequiredSkill identifier="electrical" level="50"/></Reactor>
    <LightComponent powerconsumption="0" IsOn="false"><IsActive targetitemcomponent="Reactor" temperaturecritical="eq true"/></LightComponent>
    <ConnectionPanel><output name="power_out"/><RequiredSkill identifier="electrical" level="90"/></ConnectionPanel></Item>
  <Item identifier="capacitor"><Sprite texture="r.png" sourcerect="0,0,80,80"/>
    <PowerContainer capacity="20" maxrechargespeed="100" maxoutput="400"><IsActive OutputDisabled="false" targetitemcomponent="PowerContainer"/></PowerContainer>
    <LightComponent powerconsumption="0" IsOn="false"><IsActive targetitemcomponent="PowerContainer" rechargeratio="gt 0.7"/></LightComponent>
    <ConnectionPanel><input name="power_in"/><output name="power_out"/><input name="disable_output"/></ConnectionPanel></Item>
  <Item identifier="motor"><Sprite texture="r.png" sourcerect="0,0,80,80"/>
    <Engine powerconsumption="100" minvoltage="0.5" maxforce="100"/>
    <LightComponent powerconsumption="0" IsOn="false"><IsActive targetitemcomponent="Engine" currentvolume="gt 0.01"/></LightComponent>
    <LightComponent powerconsumption="0" IsOn="false"><IsActive targetitemcomponent="Repairable" StressDeteriorationMultiplier="gt 2.0"/></LightComponent>
    <Repairable/>
    <ConnectionPanel><input name="power_in"/></ConnectionPanel></Item>
  <Item identifier="press"><Sprite texture="r.png" sourcerect="0,0,80,80"/>
    <Fabricator powerconsumption="100" minvoltage="0.5"/>
    <ItemContainer capacity="1"/><ItemContainer capacity="1"/>
    <ConnectionPanel><input name="power_in"/></ConnectionPanel></Item>
  <Item identifier="smokey"><Sprite texture="w.png" sourcerect="0,0,8,8"/><SmokeDetector/>
    <ConnectionPanel><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="wetty"><Sprite texture="w.png" sourcerect="0,0,8,8"/><WaterDetector/>
    <ConnectionPanel><output name="signal_out"/><output name="water_%"/><output name="high_pressure"/></ConnectionPanel></Item>
  <Item identifier="airy"><Sprite texture="w.png" sourcerect="0,0,8,8"/><OxygenDetector/>
    <ConnectionPanel><output name="signal_out"/><output name="low_oxygen"/></ConnectionPanel></Item>
  <Item identifier="chair"><Sprite texture="s.png" sourcerect="0,0,60,100"/>
    <Controller canbeselected="true"><limbposition limb="Waist" position="0,-50"/></Controller></Item>
  <Item identifier="cupboard" tags="container"><Sprite texture="x.png" sourcerect="0,0,60,80"/>
    <ItemContainer capacity="4" canbeselected="true"/></Item>
  <Item identifier="ball"><Sprite texture="x.png" sourcerect="0,0,60,60"/>
    <Body radius="30" density="60"/></Item>
  <Item identifier="door" tags="door"><Sprite texture="d.png" sourcerect="0,0,24,208"/>
    <Door canbeselected="true" canbepicked="true"><Sprite texture="d.png" sourcerect="0,0,24,208"/></Door>
    <ConnectionPanel><input name="toggle"/><input name="set_state"/><output name="state_out"/></ConnectionPanel></Item>
  <Item identifier="rack" linkable="true"><Sprite texture="l.png" sourcerect="0,0,60,60"/>
    <ItemContainer capacity="1"><Containable items="bolt"/></ItemContainer><Repairable/></Item>
"#;

fn sim_of(xml: &str) -> Simulation {
    let prefabs = map_prefabs_with(MORE);
    let doc = Document::parse(xml).expect("sub");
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

/// The room of [`build`] with the items above: its floor (wall 2) is an
/// outer wall.
fn room(extra: &str) -> Simulation {
    sim_of(&format!(
        r#"<Submarine name="Room" gameversion="1.15.40.0">
          <Hull ID="1" rect="-1000,200,2000,400"/>
          <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
          {extra}
        </Submarine>"#
    ))
}

const FLOOR_WALL: EntityId = EntityId(2);

/// The section of the floor under `x`.
fn floor_section(sim: &Simulation, x: f32) -> usize {
    let wall = sim.wall(FLOOR_WALL).expect("floor");
    wall.sections
        .iter()
        .position(|s| (s.rect.x as f32) <= x && x < (s.rect.x + s.rect.w) as f32)
        .expect("section")
}

fn breach_of(events: &[WallEvent]) -> Option<&BreachEffect> {
    events.iter().find_map(|e| match e {
        WallEvent::Breach(b) => Some(b),
        _ => None,
    })
}

// ---------------------------------------------------------------------------
// Walls (W)
// ---------------------------------------------------------------------------

/// W1: a breach cuts, stuns and shakes those near it, whatever their
/// distance inside its range; a character beyond the range is spared.
#[test]
fn a_breach_blasts_the_room() {
    let mut sim = room("");
    let chars = characters();
    let near = walker(&mut sim, &chars, 0.0, true);
    let far = walker(&mut sim, &chars, 800.0, false);
    sim.take_weapon_events();
    sim.drain_wall_events();
    let i = floor_section(&sim, 100.0);
    sim.damage_wall_section(FLOOR_WALL, i, 100.0, None);
    let events = sim.drain_wall_events();
    let b = breach_of(&events).expect("a breach").clone();
    // A hole: open 0.75, 375 px, stun 0.75 s.
    assert_eq!((b.open, b.range, b.stun), (0.75, 375.0, 0.75));
    assert_eq!(b.inward, Some((EntityId(1), [0.0, 1.0])));
    let blast = sim.take_weapon_events();
    let shake = blast.iter().find_map(|e| match e {
        WeaponEvent::Exploded(x) => Some((x.camera_shake, x.particles, x.flash)),
        _ => None,
    });
    assert_eq!(shake, Some(((25.0, 375.0), [false; 6], None)));
    assert!(
        blast
            .iter()
            .any(|e| matches!(e, WeaponEvent::LimbSound { sound, .. } if sound.damage > 0.0)),
        "the hurt character sounds"
    );
    // No falloff and no cover from the breached wall: 5 on every limb in
    // range (the torso's fixture armour halves it).
    let cuts = affliction(&sim, near, "lacerations");
    assert!(cuts > 5.0, "cuts {cuts}");
    assert_eq!(affliction(&sim, far, "lacerations"), 0.0);
    assert!(affliction(&sim, near, "stun") > 0.5 && affliction(&sim, far, "stun") == 0.0);
}

/// W1: the monster that bit the hole is not hurt by it, and a crew member
/// outside is not either.
#[test]
fn a_breach_spares_its_maker() {
    let mut sim = room("");
    let chars = characters();
    let ch = walker(&mut sim, &chars, 0.0, true);
    let i = floor_section(&sim, 100.0);
    sim.damage_wall_section(FLOOR_WALL, i, 100.0, Some(ch));
    assert!(breach_of(&sim.drain_wall_events()).is_some());
    assert_eq!(affliction(&sim, ch, "lacerations"), 0.0);
}

/// W2: struck sections throw pieces by the damage they really took.
#[test]
fn struck_sections_report_their_damage() {
    let mut sim = room("");
    sim.damage_wall_section(FLOOR_WALL, 3, 20.0, None);
    sim.damage_wall_section(FLOOR_WALL, 3, 200.0, None);
    sim.damage_wall_section(FLOOR_WALL, 3, -50.0, None);
    let struck: Vec<f32> = sim
        .drain_wall_events()
        .iter()
        .filter_map(|e| match e {
            WallEvent::Struck(s) => Some(s.damage),
            _ => None,
        })
        .collect();
    assert_eq!(struck, [20.0, 80.0], "mending throws none");
}

/// W3: an attack that makes wall fragments fires one into the room.
#[test]
fn a_breach_can_fire_a_fragment_into_the_room() {
    let mut sim = room("");
    let bite = abyssal_sim::sim::WallAttack {
        structure_damage: 100.0,
        damage_range: 10.0,
        create_wall_damage_projectiles: true,
    };
    sim.attack_wall(FLOOR_WALL, [0.0, -216.0], &bite, None);
    let events = sim.drain_wall_events();
    let b = breach_of(&events).expect("a breach");
    assert_eq!(b.projectile_angle, Some(std::f32::consts::FRAC_PI_2));
    sim.take_weapon_events();
    let mut launched = None;
    for _ in 0..3 {
        sim.tick();
        for e in sim.take_weapon_events() {
            if let WeaponEvent::Launched { angle, .. } = e {
                launched = Some(angle);
            }
        }
    }
    assert_eq!(launched, Some(std::f32::consts::FRAC_PI_2));
}

// ---------------------------------------------------------------------------
// Power, reactor, engines (P)
// ---------------------------------------------------------------------------

/// An item of the fixtures at `x`, with the saved component elements.
fn device(id: u16, identifier: &str, x: i32, saved: &str) -> String {
    format!(
        r#"<Item ID="{id}" name="" identifier="{identifier}" rect="{x},-100,80,80">{saved}</Item>"#
    )
}

/// P1: a critical temperature switches the alarm light on (it carries the
/// sound and the smoke).
#[test]
fn an_overheating_reactor_raises_its_alarm() {
    let reactor = |temperature: f32| {
        let mut sim = room(&device(
            3,
            "hotreactor",
            0,
            &format!(
                r#"<Reactor PowerOn="True" FissionRate="100" TargetFissionRate="100" AvailableFuel="100" Temperature="{temperature}"/>"#
            ),
        ));
        sim.tick();
        sim.component_active(EntityId(3), 1)
    };
    assert!(reactor(95.0));
    assert!(!reactor(60.0));
}

/// P2: the working hum of fabricators follows the relative voltage.
#[test]
fn sounds_can_follow_the_relative_voltage() {
    let mut sim = room(&device(3, "press", 0, ""));
    sim.tick();
    let press = EntityId(3);
    assert_eq!(
        sim.component_property(press, 0, "RelativeVoltage"),
        Some(0.0)
    );
    for (voltage, volume) in [(0.25, 0.5), (0.5, 1.0), (1.4, 1.0)] {
        sim.power_mut()
            .device_of_mut(press, 0)
            .expect("device")
            .set_voltage(voltage);
        assert_eq!(
            sim.component_property(press, 0, "relativevoltage"),
            Some(volume)
        );
    }
}

/// P3 and P8: the recharge ratio warns above 70 %; a container that is on
/// while its output is enabled stays on.
#[test]
fn power_containers_read_their_recharge_ratio_and_output() {
    let mut sim = room(
        &[
            device(3, "capacitor", 0, r#"<PowerContainer RechargeSpeed="80"/>"#),
            device(
                4,
                "capacitor",
                200,
                r#"<PowerContainer RechargeSpeed="70"/>"#,
            ),
        ]
        .concat(),
    );
    sim.tick();
    assert!(sim.component_active(EntityId(3), 1));
    assert!(!sim.component_active(EntityId(4), 1), "70 % is not more");
    assert!(sim.component_active(EntityId(3), 0));
    assert!(sim.deliver_signal(EntityId(3), "disable_output", "1"));
    sim.tick();
    assert!(!sim.component_active(EntityId(3), 0));
}

/// P4: a running engine lights up; long stress lights the warning.
#[test]
fn engines_show_that_they_run_and_suffer() {
    let mut sim = room(&device(3, "motor", 0, ""));
    let motor = EntityId(3);
    sim.tick();
    assert!(!sim.component_active(motor, 1) && !sim.component_active(motor, 2));
    for _ in 0..120 {
        sim.power_mut()
            .device_of_mut(motor, 0)
            .expect("device")
            .set_voltage(1.0);
        sim.engine_mut(motor).expect("engine").target_force = 100.0;
        sim.tick();
    }
    assert!(sim.component_active(motor, 1), "the engine runs");
    assert!(!sim.component_active(motor, 2));
    sim.item_repair_mut(motor).expect("repairable").units[0].stress_multiplier = 3.0;
    sim.tick();
    assert!(sim.component_active(motor, 2), "stressed");
}

/// P9: how often a box that breaks catches fire follows the round's
/// tension, which the power net reads every tick.
#[test]
fn the_power_net_knows_how_tense_the_round_is() {
    let mut sim = room("");
    sim.tick();
    assert_eq!(sim.power().intensity, sim.intensity().current);
}

/// P11: an invulnerable reactor never melts down.
#[test]
fn an_invulnerable_reactor_does_not_melt_down() {
    let run = |attributes: &str| {
        let mut sim = room(&format!(
            r#"<Item ID="3" name="" identifier="hotreactor" rect="0,-100,80,80" {attributes}>
                 <Reactor PowerOn="True" FissionRate="100" TargetFissionRate="100" AvailableFuel="100" Temperature="100"/></Item>"#
        ));
        for _ in 0..90 {
            sim.tick();
            if let Some(mut r) = sim.reactor_mut(EntityId(3)) {
                r.available_fuel = 100.0;
            }
        }
        sim.item_audio(EntityId(3)).expect("item").condition.0
    };
    assert_eq!(run(""), 0.0);
    assert_eq!(run(r#"InvulnerableToDamage="True""#), 100.0);
}

/// P10: at the start of a round the automatic control catches up with a
/// changed load at once, whoever used the reactor before the save; not
/// while a player works it in this round.
#[test]
fn the_reactor_adjusts_quickly_at_round_start() {
    let run = |player_now: bool| {
        let mut sim = room(&device(
            3,
            "hotreactor",
            0,
            r#"<Reactor PowerOn="True" AutoTemp="True" LastUserWasPlayer="True" AvailableFuel="80"/>"#,
        ));
        if player_now {
            let mut r = sim.reactor_mut(EntityId(3)).expect("reactor");
            r.set_last_user(Some((0.5, true)));
        }
        sim.tick();
        sim.reactor(EntityId(3))
            .expect("reactor")
            .target_fission_rate
    };
    assert_eq!(run(false), 5.0, "as far as the window allows");
    assert!(run(true) < 0.5);
}

/// P6: a skilled bot steers the reactor itself (one step every 0.2 s), an
/// unskilled one switches the automatic control on; its skill widens the
/// ranges and speeds the automatic control up while it is there.
#[test]
fn a_bot_runs_the_reactor_by_its_skill() {
    use abyssal_sim::sim::machines::reactor::{ReactorJob, ReactorState};
    let user = bevy_ecs::prelude::Entity::PLACEHOLDER;
    let mut r = ReactorState::new(0);
    // Unskilled.
    assert!(!r.ai_operate(user, 0.3, ReactorJob::PowerUp, false, 0.0, 1000.0));
    assert!(r.power_on && r.auto_temp && !r.last_user_was_player);
    // Skilled, but nobody asked and the automatic control runs: it stays.
    r.ai_operate(user, 0.75, ReactorJob::PowerUp, false, 0.0, 1000.0);
    assert!(r.auto_temp);
    // On an order it takes over, with one step of 1 × lerp(0.5, 2, 0.75),
    // twice that because the output is below the load (without fuel the
    // optimal rate adds nothing).
    let before = r.target_fission_rate;
    r.ai_operate(user, 0.75, ReactorJob::PowerUp, true, 0.0, 1000.0);
    assert!(!r.auto_temp);
    let step = r.target_fission_rate - before;
    assert!((step - 2.0 * 1.625).abs() < 1e-3, "{step}");
    // It leaves: the automatic control comes back.
    assert_eq!(r.ai_user(), Some(user));
    r.release_ai();
    assert!(r.auto_temp && r.ai_user().is_none());
    // Sabotage stays as it was left.
    assert!(!r.ai_operate(user, 0.75, ReactorJob::BlowUp, false, 0.0, 1000.0));
    assert_eq!((r.target_fission_rate, r.auto_temp), (100.0, false));
    r.release_ai();
    assert!(!r.auto_temp);
    assert!(r.ai_operate(user, 0.75, ReactorJob::ShutDown, false, 0.0, 1000.0));
    assert!(!r.power_on);
}

/// P6: a bot that turned away from the controls gives them back.
#[test]
fn a_bot_that_leaves_gives_the_reactor_back() {
    use abyssal_sim::sim::EntityIndex;
    use abyssal_sim::sim::machines::{devices::operate_reactor, reactor::ReactorJob};
    let mut sim = room(&device(
        3,
        "hotreactor",
        0,
        r#"<Reactor PowerOn="True"/><ItemContainer/>"#,
    ));
    let chars = characters();
    let bot = walker(&mut sim, &chars, 40.0, false);
    let index = sim.world().resource::<EntityIndex>();
    let (reactor, user) = (
        index.get(EntityId(3)).expect("reactor"),
        index.get(bot).expect("bot"),
    );
    operate_reactor(sim.world_mut(), reactor, user, ReactorJob::BlowUp, true);
    assert!(
        sim.reactor(EntityId(3))
            .expect("reactor")
            .ai_user()
            .is_some()
    );
    sim.tick();
    let r = sim.reactor(EntityId(3)).expect("reactor");
    assert_eq!(r.ai_user(), None, "it never selected the reactor");
}

/// P12: only the reactor component's own skill counts (50, not the mean
/// with the panel's 90).
#[test]
fn the_reactor_asks_for_its_own_skill_only() {
    use abyssal_sim::sim::EntityIndex;
    use abyssal_sim::sim::machines::devices::reactor_success;
    let mut sim = room(&device(3, "hotreactor", 0, ""));
    let chars = characters();
    let bot = walker(&mut sim, &chars, 40.0, false);
    let index = sim.world().resource::<EntityIndex>();
    let (reactor, user) = (
        index.get(EntityId(3)).expect("reactor"),
        index.get(bot).expect("bot"),
    );
    // Skill 0 against 50: (−50 + 100) ÷ 200.
    assert_eq!(reactor_success(sim.world(), reactor, user), 0.25);
}

/// P7: a turret's shot marks the loader the shell came from as in use.
#[test]
fn a_shot_wears_the_loader() {
    use abyssal_sim::sim::EntityIndex;
    use abyssal_sim::sim::weapons::projectile::{Launch, internal_launch};
    let mut sim = room(
        &[
            device(3, "rack", 0, ""),
            format!(
                r#"<Item ID="4" name="" identifier="turret" rect="200,0,100,100">{}</Item>"#,
                ""
            ),
        ]
        .concat(),
    );
    let used_until = |sim: &Simulation| {
        sim.item_repair(EntityId(3)).expect("repairable").units[0].last_active_time
    };
    for (launcher, wears) in [(None, false), (Some(EntityId(4)), true)] {
        let bolt = sim
            .spawn_item_in_container(EntityId(3), 0, "bolt")
            .expect("bolt");
        let index = sim.world().resource::<EntityIndex>();
        let (e, launcher) = (
            index.get(bolt).expect("bolt"),
            launcher.and_then(|l| index.get(l)),
        );
        let before = used_until(&sim);
        let launch = Launch {
            user: None,
            launcher,
            space: Some(0),
            position: Vec2::new(3.0, 1.0),
            rotation: 0.0,
            ignored: Vec::new(),
            damage_multiplier: 1.0,
            extra_impulse: 0.0,
        };
        internal_launch(sim.world_mut(), e, &launch);
        assert_eq!(used_until(&sim) > before, wears);
    }
}

// ---------------------------------------------------------------------------
// Detectors (O)
// ---------------------------------------------------------------------------

/// O1: a detector that was moved reads the room it is in now.
#[test]
fn detectors_read_the_room_they_are_in_now() {
    use abyssal_sim::sim::{EntityIndex, LocalRect};
    let detectors: String = ["smokey", "wetty", "airy"]
        .iter()
        .zip([4, 5, 6])
        .map(|(name, id)| {
            format!(r#"<Item ID="{id}" name="" identifier="{name}" rect="-500,0,8,8"/>"#)
        })
        .collect();
    let mut sim = sim_of(&format!(
        r#"<Submarine name="Rooms" gameversion="1.15.40.0">
          <Hull ID="1" rect="-1000,200,900,400"/>
          <Hull ID="2" rect="0,200,900,400" water="180000" oxygen="36000"/>
          <Structure ID="3" name="" identifier="wall" rect="-100,200,100,400"/>
          {detectors}
        </Submarine>"#
    ));
    sim.start_fire([500.0, 100.0], Some([200.0, 50.0]));
    sim.set_signal_log(true);
    let last = |sim: &mut Simulation, id: u16, connection: &str| {
        for _ in 0..130 {
            sim.tick();
        }
        sim.take_signal_log()
            .iter()
            .rev()
            .find(|s| s.item == EntityId(id) && s.connection == connection)
            .map(|s| s.value.clone())
    };
    let is = |v: &str| Some(v.to_owned());
    assert_eq!(last(&mut sim, 4, "signal_out"), is("0"));
    assert_eq!(last(&mut sim, 5, "signal_out"), is("0"));
    assert_eq!(last(&mut sim, 6, "low_oxygen"), is("0"));
    // Put up again in the burning, flooded room without air.
    for id in [4, 5, 6] {
        let e = sim
            .world()
            .resource::<EntityIndex>()
            .get(EntityId(id))
            .expect("detector");
        let y = if id == 5 { -180 } else { 100 };
        let mut rect = sim.world_mut().get_mut::<LocalRect>(e).expect("rect");
        (rect.0.x, rect.0.y) = (500, y);
    }
    sim.start_fire([500.0, 100.0], Some([200.0, 50.0]));
    assert_eq!(last(&mut sim, 4, "signal_out"), is("1"));
    assert_eq!(last(&mut sim, 5, "signal_out"), is("1"));
    assert_eq!(last(&mut sim, 6, "low_oxygen"), is("1"));
}

// ---------------------------------------------------------------------------
// Impacts, holes and mending (W4–W9)
// ---------------------------------------------------------------------------

/// [`sim_of`] beside a rock wall whose face is at world x 2000.
fn beside_a_rock(xml: &str) -> Simulation {
    let prefabs = map_prefabs_with(MORE);
    let doc = Document::parse(xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut rock = LevelBodySpec::new_static([24.0, 0.0], LEVEL_CELL_TAG);
    let corners = vec![[-4.0, -20.0], [4.0, -20.0], [4.0, 20.0], [-4.0, 20.0]];
    rock.fixtures.push(LevelFixtureSpec {
        shape: LevelShape::Polygon(corners),
        density: 5.0,
        user_data: LEVEL_CELL_TAG,
    });
    let info = LevelInfo {
        width: 200_000.0,
        height: 100_000.0,
        params_height: -30_000.0,
        bottom: -200_000.0,
        initial_depth: None,
    };
    Simulation::with_level(
        &world,
        &prefabs,
        SimOptions::default(),
        Some(LevelSetup {
            info,
            bodies: &[rock],
            submarine_slots: &[],
            waypoints: &[],
        }),
    )
}

/// The room with walls all round, so that it can hit something.
fn hull_xml(attributes: &str, extra: &str) -> String {
    format!(
        r#"<Submarine name="Room" gameversion="1.15.40.0" {attributes}>
          <Hull ID="1" rect="-1000,200,2000,400"/>
          <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
          <Structure ID="3" name="" identifier="wall" rect="1000,200,32,400"/>
          {extra}
        </Submarine>"#
    )
}

/// Drives the submarine into the rock at 5 m/s until somebody aboard feels
/// it.
fn ram(sim: &mut Simulation) -> Vec<abyssal_sim::sim::camera::CameraImpact> {
    for _ in 0..400 {
        sim.world_mut()
            .resource_mut::<Physics>()
            .0
            .set_submarine_velocity(0, Vec2::new(5.0, 0.0));
        sim.tick();
        let hits = sim.take_camera_impacts();
        if !hits.is_empty() {
            return hits;
        }
    }
    panic!("no impact");
}

fn pressed() -> KeyState {
    KeyState {
        held: true,
        hit: true,
    }
}

/// The cursor rests on `at`, then `press` is given once.
fn point_at(sim: &mut Simulation, ch: EntityId, at: [f32; 2], select: bool) {
    for i in 0..5 {
        sim.set_character_cursor(ch, Some(at));
        let mut input = InteractionInput::default();
        if select && i == 4 {
            input.select = pressed();
        }
        sim.set_interaction_input(ch, input);
        sim.tick();
    }
    sim.set_interaction_input(ch, InteractionInput::default());
}

/// W4: the submarine's impact throws those who stand; who sits only jerks.
#[test]
fn an_impact_does_not_throw_who_holds_on() {
    let mut sim = beside_a_rock(&hull_xml(
        "",
        r#"<Item ID="4" name="" identifier="chair" rect="-30,-100,60,100"/>"#,
    ));
    let chars = characters();
    let standing = walker(&mut sim, &chars, -500.0, false);
    let sitting = walker(&mut sim, &chars, 0.0, true);
    point_at(&mut sim, sitting, [0.0, -150.0], true);
    let view = sim.interaction(sitting).expect("view");
    assert!(
        view.selected.or(view.secondary) == Some(EntityId(4)),
        "{view:?}"
    );
    sim.take_camera_impacts();
    let hits = ram(&mut sim);
    assert!(hits.iter().any(|h| h.character == standing));
    // The view of both jerks.
    assert!(hits.iter().any(|h| h.character == sitting));
    sim.tick();
    let hurt = |ch| {
        let stun = affliction(&sim, ch, "stun");
        (affliction(&sim, ch, "blunttrauma") > 0.0, stun > 0.5)
    };
    assert_eq!(hurt(standing), (true, true));
    assert_eq!(hurt(sitting), (false, false));
}

/// W8: only a player's submarine tilts the view.
#[test]
fn only_player_submarines_tilt_the_view() {
    for (attributes, tilts) in [("", true), (r#"type="EnemySubmarine""#, false)] {
        let mut sim = beside_a_rock(&hull_xml(attributes, ""));
        let chars = characters();
        walker(&mut sim, &chars, 0.0, true);
        sim.take_camera_impacts();
        let hits = ram(&mut sim);
        assert!(hits.iter().all(|h| h.tilts == tilts), "{attributes}");
    }
}

/// W5: what stands behind an inner wall is out of reach until the wall has
/// a hole there.
#[test]
fn hands_reach_through_a_hole() {
    let mut sim = room(
        r#"<Structure ID="3" name="" identifier="wall" rect="60,200,16,400"/>
           <Item ID="4" name="" identifier="cupboard" rect="80,-60,60,80"/>"#,
    );
    let chars = characters();
    let ch = walker(&mut sim, &chars, 20.0, true);
    let at = [110.0, -100.0];
    let focused = |sim: &mut Simulation| {
        point_at(sim, ch, at, false);
        sim.interaction(ch).expect("view").focused_item
    };
    assert_eq!(focused(&mut sim), None);
    let wall = EntityId(3);
    let sections = sim.wall(wall).expect("wall").sections.len();
    for i in 0..sections {
        sim.damage_wall_section(wall, i, 1000.0, None);
    }
    assert_eq!(focused(&mut sim), Some(EntityId(4)));
}

/// W6: mending a wall teaches its mender, breaking it does not.
#[test]
fn welding_teaches_mechanics() {
    use abyssal_content::jobs::{CharacterInfo, Job, JobPrefab};
    let mut sim = room("");
    let chars = characters();
    let ch = walker(&mut sim, &chars, 0.0, true);
    let job = Job::bare(std::sync::Arc::new(JobPrefab::new("tester")));
    assert!(sim.set_character_info(ch, CharacterInfo::with_job("Walker", "Tester", Some(job))));
    assert!(sim.set_character_skill(ch, "mechanical", 10.0));
    let i = floor_section(&sim, 0.0);
    sim.damage_wall_section(FLOOR_WALL, i, 60.0, Some(ch));
    assert_eq!(sim.skill_level(ch, "mechanical"), 10.0);
    sim.repair_wall_at(FLOOR_WALL, [0.0, -210.0], 30.0, Some(ch));
    assert!(sim.skill_level(ch, "mechanical") > 10.0);
}

/// W9: a heavy body that falls on a wall thuds; a light one is silent.
#[test]
fn heavy_things_thud_on_walls() {
    let mut sim = room("");
    let thud = |sim: &mut Simulation, item: &str| {
        sim.drain_wall_events();
        sim.spawn_item_at(item, [0.0, 150.0], Some(0))
            .expect("item");
        let mut thuds = Vec::new();
        for _ in 0..240 {
            sim.tick();
            thuds.extend(sim.drain_wall_events().into_iter().filter_map(|e| match e {
                WallEvent::Thud {
                    structure, impact, ..
                } => Some((structure, impact)),
                _ => None,
            }));
        }
        thuds
    };
    let heavy = thud(&mut sim, "ball");
    assert!(
        heavy.iter().any(|&(s, i)| s == FLOOR_WALL && i > 10.0),
        "{heavy:?}"
    );
    assert!(thud(&mut sim, "round").is_empty());
}

/// W7: a rising submarine lifts a helpless enemy that lies on it, but not
/// one of its own side.
#[test]
fn a_dead_enemy_on_top_is_lifted() {
    use abyssal_content::jobs::Team;
    use abyssal_sim::sim::info::SubAccess;
    let climb = |upper: Team| {
        let prefabs = map_prefabs_with(MORE);
        let mut world = World::new();
        // The upper one is flooded and sinks onto the lower one.
        for (y, water) in [(0.0, 0), (460.0, 80_000)] {
            let xml = format!(
                r#"<Submarine name="Sub" gameversion="1.15.40.0">
                  <Hull ID="1" rect="-1000,200,2000,400" water="{water}"/>
                  <Structure ID="2" name="" identifier="wall" rect="-1016,-200,2032,32"/>
                  <Structure ID="3" name="" identifier="wall" rect="-1016,232,2032,32"/>
                </Submarine>"#
            );
            let doc = Document::parse(&xml).expect("sub");
            world
                .load_submarine(&doc.root, &prefabs, [0.0, y])
                .expect("loads");
        }
        let mut options = SimOptions::default();
        options.physics.submarine_forces = true;
        let mut sim = Simulation::new(&world, &prefabs, options);
        let mut access = sim.world_mut().resource_mut::<SubAccess>();
        access.0[0].team = Team::Team1;
        access.0[1].team = upper;
        for _ in 0..1800 {
            sim.tick();
        }
        sim.physics().submarine_world_position(0).expect("lower")[1]
    };
    let own = climb(Team::Team1);
    let enemy = climb(Team::Team2);
    assert!(enemy > own + 1.0, "enemy {enemy}, own {own}");
}

// ---------------------------------------------------------------------------
// Doors (R)
// ---------------------------------------------------------------------------

fn door_events(sim: &mut Simulation) -> (usize, usize) {
    let events = sim.take_interaction_events();
    let count = |f: fn(&InteractionEvent) -> bool| events.iter().filter(|e| f(e)).count();
    (
        count(|e| matches!(e, InteractionEvent::DoorToggled { .. })),
        count(|e| matches!(e, InteractionEvent::DoorFailed { .. })),
    )
}

/// R1, R2, R4: the client learns of a door's health and weld; a signal to a
/// welded door is refused with a shake.
#[test]
fn doors_tell_their_state_and_refusals() {
    let mut sim = room(r#"<Item ID="3" name="" identifier="door" rect="100,8,24,208"/>"#);
    sim.tick();
    let door = EntityId(3);
    let state = |sim: &Simulation| {
        sim.doors()
            .into_iter()
            .find(|d| d.id == door)
            .expect("door")
    };
    let before = state(&sim);
    assert_eq!((before.open, before.stuck), (false, 0.0));
    // R5: the mark for bots is read from the submarine.
    let marked = room(
        r#"<Item ID="3" name="" identifier="door" rect="100,8,24,208"><Door botsshouldkeepopen="True"/></Item>"#,
    );
    let flag = |s: &Simulation| {
        let e = s
            .world()
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(door);
        let d = s
            .world()
            .get::<abyssal_sim::sim::doors::DoorState>(e.expect("door"));
        d.expect("door").bots_keep_open
    };
    assert!(flag(&marked) && !flag(&sim));
    sim.take_interaction_events();
    assert!(sim.deliver_signal(door, "toggle", "1"));
    sim.tick();
    assert_eq!(door_events(&mut sim), (1, 0));
    assert!(state(&sim).open);
    for _ in 0..120 {
        sim.tick();
    }
    assert!(sim.deliver_signal(door, "toggle", "1"));
    for _ in 0..120 {
        sim.tick();
    }
    assert!(!state(&sim).open);
    sim.take_interaction_events();
    let e = sim
        .world()
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(door)
        .expect("door");
    let mut weld = sim
        .world_mut()
        .get_mut::<abyssal_sim::sim::doors::DoorState>(e)
        .expect("door");
    weld.set_stuck(100.0);
    assert_eq!(state(&sim).stuck, 100.0);
    assert!(sim.deliver_signal(door, "toggle", "1"));
    sim.tick();
    assert!(!state(&sim).open, "welded shut");
}

// ---------------------------------------------------------------------------
// Sonar (SN)
// ---------------------------------------------------------------------------

const SONARS: &str = r#"
  <Item identifier="sonarset"><Sprite texture="r.png" sourcerect="0,0,80,80"/>
    <Sonar range="10000"/></Item>
  <Item identifier="wallsonar"><Sprite texture="r.png" sourcerect="0,0,80,80"/>
    <Sonar range="10000" detectsubmarinewalls="true"/></Item>"#;

/// Two rooms far apart with a sonar in the first.
fn two_subs(sonar: &str, other: &str, at: [f32; 2]) -> Simulation {
    let prefabs = map_prefabs_with(&format!("{MORE}{SONARS}"));
    let mut world = World::new();
    let set = format!(r#"<Item ID="4" name="" identifier="{sonar}" rect="0,0,80,80"/>"#);
    let door = r#"<Item ID="4" name="" identifier="door" rect="0,8,24,208"/>"#;
    for (xml, at) in [(hull_xml("", &set), [0.0; 2]), (hull_xml(other, door), at)] {
        let doc = Document::parse(&xml).expect("sub");
        world
            .load_submarine(&doc.root, &prefabs, at)
            .expect("loads");
    }
    Simulation::new(&world, &prefabs, SimOptions::default())
}

/// SN1: another submarine echoes as an outline; its walls and closed doors
/// show when the ping starts inside it or the outpost says so.
#[test]
fn submarines_echo_a_ping() {
    use abyssal_sim::sim::sonar_view::EchoKind;
    let sim = two_subs("sonarset", "", [3000.0, 0.0]);
    let set = EntityId(4);
    let frame = sim.sonar_frame(set).expect("a sonar");
    assert_eq!((frame.centre, frame.group.as_slice()), ([0.0; 2], &[0][..]));
    let kinds = |source: [f32; 2], range: f32, all: &[usize]| {
        let all = all.iter().copied().collect();
        let mut kinds: Vec<EchoKind> = Vec::new();
        for e in sim.structure_echoes(set, source, range, &all) {
            assert!(e.a[0] > 1500.0 && e.b[0] > 1500.0, "the other one: {e:?}");
            if !kinds.contains(&e.kind) {
                kinds.push(e.kind);
            }
        }
        kinds
    };
    assert_eq!(kinds([0.0; 2], 10_000.0, &[]), [EchoKind::Outline]);
    assert!(kinds([0.0; 2], 500.0, &[]).is_empty(), "out of range");
    let inside = [EchoKind::Wall, EchoKind::Door];
    assert_eq!(kinds([3000.0, 0.0], 10_000.0, &[]), inside);
    assert_eq!(kinds([0.0; 2], 10_000.0, &[1]), inside);
}

/// SN4: a sonar that feels walls knows only the room it is in.
#[test]
fn a_wall_sonar_feels_its_room() {
    let sim = two_subs("wallsonar", "", [3000.0, 0.0]);
    let none = Default::default();
    let echoes = sim.structure_echoes(EntityId(4), [0.0; 2], 10_000.0, &none);
    assert_eq!(echoes.len(), 4);
    for e in echoes {
        assert!(e.a[0].abs() <= 1000.0 && e.a[1].abs() <= 200.0, "{e:?}");
    }
}

// ---------------------------------------------------------------------------
// Linked submarines (D3)
// ---------------------------------------------------------------------------

/// D3: a drone left in another level stays there until it is bought back;
/// in its own level it lies where it was left.
#[test]
fn a_drone_stays_in_the_level_it_was_left_in() {
    use abyssal_sim::submarine::LinkedSubRules;
    let prefabs = map_prefabs_with(MORE);
    let xml = |extra: &str| {
        hull_xml(
            "",
            &format!(
                r#"<LinkedSubmarine name="Drone" gameversion="1.15.40.0" pos="0,-900" {extra}>
                  <Hull ID="1" rect="-100,100,200,200" water="500"/>
                </LinkedSubmarine>"#
            ),
        )
    };
    let load = |extra: &str, rules: LinkedSubRules| {
        let doc = Document::parse(&xml(extra)).expect("sub");
        let mut world = World::new();
        world.linked_rules = rules;
        world
            .load_submarine(&doc.root, &prefabs, [0.0; 2])
            .expect("loads");
        world
    };
    let seed = |s: &str| LinkedSubRules {
        level_seed: Some(s.to_owned()),
        ..LinkedSubRules::default()
    };
    let left = r#"location="abc" worldpos="7000,-3000""#;
    assert_eq!(load("", seed("abc")).submarines.len(), 2);
    assert_eq!(load(left, seed("other")).submarines.len(), 1);
    let here = load(left, seed("abc"));
    assert_eq!(here.submarines[1].position, [7000.0, -3000.0]);
    assert!(here.submarines[1].left_here);
    let mirrored = LinkedSubRules {
        mirrored_width: Some(10_000.0),
        ..seed("abc")
    };
    let turned = load(left, mirrored);
    assert_eq!(turned.submarines[1].position, [3000.0, -3000.0]);
    let bought = LinkedSubRules {
        restore: true,
        ..seed("other")
    };
    assert_eq!(load(left, bought).submarines.len(), 2);
    // One that came along keeps its place beside the submarine.
    let along = load(r#"posrelativetomainsub="50,-800""#, seed("abc"));
    assert_eq!(along.submarines[1].position, [50.0, -800.0]);
    assert!(!along.submarines[1].left_here);
}

// ---------------------------------------------------------------------------
// Supplies and purchases (SU)
// ---------------------------------------------------------------------------

const GOODS: &str = r#"
  <Item identifier="metalcrate" tags="crate"><Sprite texture="c.png" sourcerect="0,0,60,40"/>
    <Body width="60" height="40" density="10"/><ItemContainer capacity="2"/></Item>
  <Item identifier="shelf"><Sprite texture="c.png" sourcerect="0,0,90,60"/>
    <ItemContainer capacity="1"><Containable items="crate"/></ItemContainer></Item>
  <Item identifier="tin" scale="0.5"><Sprite texture="t.png" sourcerect="0,0,20,40"/>
    <Body width="20" height="40" density="10"/><Pickable slots="Any"/></Item>
  <Item identifier="satchel"><Sprite texture="t.png" sourcerect="0,0,20,20"/>
    <Body width="20" height="20" density="10"/><Pickable slots="Any"/><ItemContainer capacity="1"/></Item>
  <Item identifier="card"><Sprite texture="t.png" sourcerect="0,0,20,20"/>
    <Body width="20" height="20" density="10"/><IdCard slots="Any,Card"/></Item>"#;

fn shop_room(extra: &str) -> Simulation {
    let prefabs = map_prefabs_with(&format!("{MORE}{GOODS}"));
    let doc = Document::parse(&hull_xml(r#"type="Player""#, extra)).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    assert!(world.submarines[0].issues.is_empty());
    Simulation::new(&world, &prefabs, SimOptions::default())
}

/// SU3: bought goods go into a crate that stands on a shelf before a new
/// one is made.
#[test]
fn cargo_uses_the_crates_on_shelves() {
    let mut sim = shop_room(
        r#"<WayPoint ID="4" x="300" y="0" spawn="Cargo"/>
           <Item ID="5" name="" identifier="shelf" rect="0,0,90,60"/>"#,
    );
    let shelf = item_id(&sim, "shelf");
    let crate_on_it = sim
        .spawn_item_in_container(shelf, 0, "metalcrate")
        .expect("crate");
    let done = sim.deliver_cargo(0, &[("tin".to_owned(), 3)]);
    assert!(done.notify && done.issues.is_empty(), "{:?}", done.issues);
    // Three tins and one more crate: two fit into the old one.
    assert_eq!((done.bought.len(), done.created.len()), (3, 4));
    let store = sim.inventories().expect("inventories");
    let holder = |id| store.parent(id).and_then(|p| store.get(p)).map(|i| i.owner);
    let in_old = done
        .bought
        .iter()
        .filter(|(_, id)| {
            matches!(holder(*id), Some(abyssal_sim::sim::inventory::Owner::Item { item, .. }) if item == crate_on_it)
        })
        .count();
    assert_eq!(in_old, 2);
}

/// SU6: what the buyer cannot hold goes into a bag they carry, then to the
/// floor at their feet.
#[test]
fn purchases_go_into_the_bag() {
    let mut sim = shop_room("");
    let chars = characters();
    let ch = walker(&mut sim, &chars, 0.0, true);
    let bag = sim.spawn_item_in_inventory(ch, "satchel").expect("bag");
    let got = sim.deliver_to_character(ch, "tin", 3);
    assert_eq!(got.len(), 3);
    let store = sim.inventories().expect("inventories");
    let holder = |id| store.parent(id).and_then(|p| store.get(p)).map(|i| i.owner);
    use abyssal_sim::sim::inventory::Owner;
    assert!(matches!(holder(got[0]), Some(Owner::Character(c)) if c == ch));
    assert!(matches!(holder(got[1]), Some(Owner::Item { item, .. }) if item == bag));
    assert_eq!(holder(got[2]), None);
    assert!(sim.item_draw_state(got[2]).is_some_and(|s| s.has_body));
}

/// SU4: a bought ID card is its buyer's.
#[test]
fn a_bought_card_opens_its_buyers_doors() {
    use abyssal_content::jobs::{CharacterInfo, Job, JobPrefab};
    use abyssal_sim::sim::info::IdCard;
    let mut sim = shop_room(
        r#"<WayPoint ID="4" x="300" y="0" spawn="Human" job="tester" idcardtags="id_tester"/>"#,
    );
    let chars = characters();
    let ch = walker(&mut sim, &chars, 0.0, true);
    let job = Job::bare(std::sync::Arc::new(JobPrefab::new("tester")));
    assert!(sim.set_character_info(ch, CharacterInfo::with_job("Walker", "Ann", Some(job))));
    let card = sim.deliver_to_character(ch, "card", 1)[0];
    let e = sim
        .world()
        .resource::<abyssal_sim::sim::EntityIndex>()
        .get(card)
        .expect("card");
    let has = |sim: &Simulation, t: &str| abyssal_sim::sim::ai::items::has_tag(sim.world(), e, t);
    assert!(
        sim.world()
            .get::<IdCard>(e)
            .is_none_or(|c| c.owner_name.is_empty())
    );
    assert!(!has(&sim, "id_tester"));
    sim.initialize_bought_card(card, ch, 0);
    assert!(sim.world().get::<IdCard>(e).is_some());
    assert!(has(&sim, "id_tester") && has(&sim, "name:Ann"));
}

/// SU8: a cargo item starts on the floor under its place, raised by its
/// unscaled sprite.
#[test]
fn cargo_lands_on_the_floor() {
    let mut sim = shop_room(r#"<WayPoint ID="4" x="300" y="0" spawn="Cargo"/>"#);
    let done = sim.deliver_cargo(0, &[("tin".to_owned(), 1)]);
    let made = done.created.iter().find(|&&id| id != done.bought[0].1);
    let at = sim
        .item_world_position(*made.expect("a crate"))
        .expect("placed");
    // The crate: floor −200 + 40 ÷ 2, give or take the hull's edge.
    assert!((at[1] + 180.0).abs() < 25.0, "{at:?}");
}

/// SU7: an item an effect makes in a full inventory lies on the floor when
/// the effect says so, else there is none; it goes into the first container
/// that takes such things.
#[test]
fn effects_fill_the_container_that_takes_the_item() {
    use abyssal_sim::sim::{EntityOrder, ItemRef};
    let nest = |full: bool| {
        format!(
            r#"<Item identifier="nest{full}"><Sprite texture="t.png" sourcerect="0,0,20,20"/>
              <ItemContainer capacity="1"><Containable items="bolt"/></ItemContainer>
              <ItemContainer capacity="1"><Containable items="tin"/></ItemContainer>
              <Holdable><StatusEffect type="Always" target="This" interval="0.5">
                <SpawnItem identifier="tin" spawnposition="ThisInventory" spawnifinventoryfull="{full}"/>
              </StatusEffect></Holdable></Item>"#
        )
    };
    for full in [false, true] {
        let prefabs = map_prefabs_with(&format!("{MORE}{GOODS}{}", nest(full)));
        let item = format!(r#"<Item ID="4" name="" identifier="nest{full}" rect="0,0,20,20"/>"#);
        let doc = Document::parse(&hull_xml("", &item)).expect("sub");
        let mut world = World::new();
        world
            .load_submarine(&doc.root, &prefabs, [0.0; 2])
            .expect("loads");
        let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
        for _ in 0..75 {
            sim.tick();
        }
        let tin = sim.prefab_index("tin").expect("tin");
        let world = sim.world();
        let tins: Vec<EntityId> = world
            .resource::<EntityOrder>()
            .items
            .iter()
            .filter(|&&e| world.get::<ItemRef>(e).is_some_and(|r| r.prefab == tin))
            .filter_map(|&e| Some(world.get::<abyssal_sim::sim::GameId>(e)?.0))
            .collect();
        let store = sim.inventories().expect("inventories");
        let held = tins.iter().filter(|t| store.parent(**t).is_some()).count();
        assert_eq!(held, 1, "{full}: {tins:?}");
        assert_eq!(tins.len() > 1, full, "{tins:?}");
    }
}

/// R8: `shouldbeopen` asks a door to move, `isopen` puts it there at once;
/// a door that is jammed refuses signals.
#[test]
fn effects_open_doors() {
    let ajar = |property: &str| {
        let more = format!(
            r#"{MORE}<Item identifier="magicdoor" tags="door"><Sprite texture="d.png" sourcerect="0,0,24,208"/>
              <Door canbeselected="true"><Sprite texture="d.png" sourcerect="0,0,24,208"/>
                <StatusEffect type="Always" target="This" {property}="true" setvalue="true"/></Door>
              <ConnectionPanel><input name="toggle"/></ConnectionPanel></Item>"#
        );
        let prefabs = map_prefabs_with(&more);
        let item = r#"<Item ID="4" name="" identifier="magicdoor" rect="100,8,24,208"/>"#;
        let doc = Document::parse(&hull_xml("", item)).expect("sub");
        let mut world = World::new();
        world
            .load_submarine(&doc.root, &prefabs, [0.0; 2])
            .expect("loads");
        let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
        for _ in 0..3 {
            sim.tick();
        }
        sim
    };
    let amount = |sim: &Simulation| {
        let d = sim.doors().into_iter().next().expect("door");
        (d.open, d.amount)
    };
    let (open, part) = amount(&ajar("shouldbeopen"));
    assert!(open && part > 0.0 && part < 1.0, "moving: {part}");
    assert_eq!(amount(&ajar("isopen")), (true, 1.0));
    let mut jammed = ajar("isjammed");
    assert!(jammed.deliver_signal(EntityId(4), "toggle", "1"));
    assert!(!amount(&jammed).0);
}

/// SN2, SN3: a sonar with transducers shows their submarine's
/// surroundings and leaves out all that is docked to it; without a
/// transducer it belongs to its own submarine.
#[test]
fn a_sonar_belongs_to_its_transducers_submarine() {
    use abyssal_sim::sim::docking::DockedSubs;
    use abyssal_sim::sim::machines::{LinkedTransducer, SonarState};
    use abyssal_sim::sim::{EntityIndex, EntityOrder, SubIndex};
    let mut sim = two_subs("sonarset", "", [3000.0, 0.0]);
    let set = EntityId(4);
    let world = sim.world_mut();
    let sonar = world.resource::<EntityIndex>().get(set).expect("sonar");
    let items = world.resource::<EntityOrder>().items.clone();
    let there = items
        .into_iter()
        .find(|&e| world.get::<SubIndex>(e).is_some_and(|s| s.0 == 1))
        .expect("an item of the other submarine");
    // Docked to each other: neither is an echo any more.
    world.resource_mut::<DockedSubs>().0 = vec![vec![(1, there)], vec![(0, sonar)]];
    let none = Default::default();
    let frame = sim.sonar_frame(set).expect("a sonar");
    assert_eq!((frame.centre[0], frame.group), (0.0, vec![0, 1]));
    assert!(
        sim.structure_echoes(set, [0.0; 2], 10_000.0, &none)
            .is_empty()
    );
    // Undocked, with a transducer in the other one.
    let world = sim.world_mut();
    world.resource_mut::<DockedSubs>().0 = vec![Vec::new(); 2];
    let mut s = world.get_mut::<SonarState>(sonar).expect("sonar");
    s.use_transducers = true;
    s.transducers = vec![LinkedTransducer {
        item: there,
        strength: 1.0,
        timer: 1.0,
    }];
    let frame = sim.sonar_frame(set).expect("a sonar");
    assert_eq!((frame.centre, frame.group), ([3000.0, 0.0], vec![1]));
    let echoes = sim.structure_echoes(set, [3000.0, 0.0], 10_000.0, &none);
    assert!(!echoes.is_empty() && echoes.iter().all(|e| e.a[0] < 1500.0));
}
