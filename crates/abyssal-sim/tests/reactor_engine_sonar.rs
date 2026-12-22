// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Reactors, engines, steering and sonar on hand-written fixtures
//! (`docs/specs/reactor.md` §17–§18, `docs/specs/engine-steering.md`
//! §16–§17, `docs/specs/sonar.md` §11).

use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::MachineEvent;
use abyssal_sim::{EntityId, SceneOptions, SimOptions, Simulation, World};
use abyssal_xml::Document;

/// Test items modelled on the vanilla data tables (reactor.md §16,
/// engine-steering.md §2, sonar.md §2).
const ITEMS: &str = r#"<Items>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/></Item>
  <Item identifier="reactor" tags="reactor"><Sprite texture="r.png" sourcerect="0,0,8,8"/>
    <Reactor firedelay="20" meltdowndelay="120" maxpoweroutput="5000" fuelconsumptionrate="0.2" vulnerabletoemp="false"/>
    <ConnectionPanel>
      <output name="power_out" maxwires="1"/>
      <input name="shutdown"/><input name="set_fissionrate"/><input name="set_turbineoutput"/>
      <output name="temperature_out"/><output name="meltdown_warning"/>
      <output name="power_value_out"/><output name="load_value_out"/>
      <output name="fuel_out"/><output name="fuel_percentage_left"/>
    </ConnectionPanel>
    <ItemContainer capacity="4">
      <Containable items="fuelrod">
        <StatusEffect type="OnContaining" target="This" AvailableFuel="80.0" disabledeltatime="true"/>
      </Containable>
      <Containable items="reactorfuel"/>
    </ItemContainer></Item>
  <Item identifier="fuelrod" tags="smallitem,reactorfuel"><Sprite texture="f.png" sourcerect="0,0,4,4"/></Item>
  <Item identifier="load"><Sprite texture="c.png" sourcerect="0,0,8,8"/>
    <Powered isactive="true" powerconsumption="1000"/>
    <ConnectionPanel><input name="power_in"/></ConnectionPanel></Item>
  <Item identifier="engine"><Sprite texture="e.png" sourcerect="0,0,8,8"/>
    <Engine minvoltage="0.5" powerconsumption="2000.0" maxforce="300" propellerpos="-320,0">
      <propellerdamage damagerange="60"/>
    </Engine>
    <ConnectionPanel><input name="power_in"/><input name="set_force"/></ConnectionPanel></Item>
  <Item identifier="freeengine"><Sprite texture="e.png" sourcerect="0,0,8,8"/>
    <Engine maxforce="300" propellerpos="-320,0"/>
    <ConnectionPanel><input name="set_force"/></ConnectionPanel></Item>
  <Item identifier="src"><Sprite texture="s.png" sourcerect="0,0,8,8"/>
    <PowerTransfer powerconsumption="-2000"/>
    <ConnectionPanel><output name="power"/></ConnectionPanel></Item>
  <Item identifier="navterminal"><Sprite texture="n.png" sourcerect="0,0,8,8"/>
    <Steering IsActive="true"/>
    <Sonar/>
    <ConnectionPanel>
      <input name="velocity_in"/><input name="transducer_in"/>
      <output name="velocity_x_out"/><output name="velocity_y_out"/>
      <output name="current_velocity_x"/><output name="current_velocity_y"/>
      <output name="current_position_x"/><output name="current_position_y"/>
    </ConnectionPanel></Item>
  <Item identifier="charge" sonarsize="5"><Sprite texture="c.png" sourcerect="0,0,8,8"/>
    <Pickable slots="Any"/></Item>
  <Item identifier="opencrate"><Sprite texture="c.png" sourcerect="0,0,8,8"/>
    <ItemContainer capacity="2" hideitems="false"/></Item>
  <Item identifier="closedcrate"><Sprite texture="c.png" sourcerect="0,0,8,8"/>
    <ItemContainer capacity="2"/></Item>
  <Item identifier="pinger"><Sprite texture="p.png" sourcerect="0,0,8,8"/>
    <Sonar powerconsumption="0"><StatusEffect type="OnUse" target="This" Condition="-1"/></Sonar></Item>
  <Item identifier="transducer"><Sprite texture="t.png" sourcerect="0,0,8,8"/>
    <SonarTransducer/>
    <ConnectionPanel><output name="data_out"/></ConnectionPanel></Item>
</Items>"#;

fn prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let items: &'static Document = Box::leak(Box::new(Document::parse(ITEMS).expect("items")));
    let prefabs = MapPrefabs::build(&[PrefabFile {
        root: &items.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Item,
    }]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

/// Saved connection links of one item: per panel index, `(wire, end)`.
fn panel(links: &[&[(u16, u8)]]) -> String {
    let mut s = String::from("<ConnectionPanel>");
    for l in links {
        s.push_str("<input name=\"x\">");
        for (w, i) in *l {
            s.push_str(&format!(r#"<link w="{w}" i="{i}"/>"#));
        }
        s.push_str("</input>");
    }
    s.push_str("</ConnectionPanel>");
    s
}

fn wires(ids: &[u16]) -> String {
    ids.iter()
        .map(|w| {
            format!(
                r#"<Item ID="{w}" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>"#
            )
        })
        .collect()
}

fn build_with(body: &str, options: SimOptions) -> Simulation {
    let xml = format!(
        r#"<Submarine name="Machines" gameversion="1.15.40.0"><Hull ID="1" rect="-500,500,1000,1000"/>{body}</Submarine>"#
    );
    let prefabs = prefabs();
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
    let sim = Simulation::new(&world, &prefabs, options);
    assert!(sim.power().issues.is_empty(), "{:?}", sim.power().issues);
    sim
}

fn build(body: &str) -> Simulation {
    build_with(body, SimOptions::default())
}

#[track_caller]
fn near(a: f32, b: f32, tol: f32, what: &str) {
    assert!((a - b).abs() <= tol, "{what}: {a} vs {b}");
}

/// The §17.1 scene: reactor (2) with one fuel rod (3) feeding a 1000 kW
/// load (4) over wire 5.
fn warm_up_scene(reactor_attrs: &str) -> Simulation {
    let body = format!(
        r#"<Item ID="2" name="" identifier="reactor" rect="0,0,8,8">
             <Reactor {reactor_attrs}/>
             {}
             <ItemContainer contained="3,,,"/></Item>
           <Item ID="3" name="" identifier="fuelrod" rect="0,0,4,4"/>
           <Item ID="4" name="" identifier="load" rect="0,0,8,8">{}</Item>
           {}"#,
        panel(&[&[(5, 0)]]),
        panel(&[&[(5, 1)]]),
        wires(&[5])
    );
    build(&body)
}

/// An unskilled player works the reactor: no quick adjustment at the start
/// of the round (reactor.md §4.1 step 3).
fn player_at_the_controls(sim: &mut Simulation) {
    let mut r = sim.reactor_mut(EntityId(2)).expect("reactor");
    r.set_last_user(Some((0.0, true)));
}

/// One row of the §17.1 table.
type Row = (u64, f32, f32, f32, f32, f32, f32, f32, f32);

/// reactor.md §17.1: warming up with default settings, tick by tick.
#[test]
fn reactor_warms_up_like_the_worked_example() {
    let mut sim = warm_up_scene(r#"PowerOn="True" AutoTemp="True" AvailableFuel="80""#);
    player_at_the_controls(&mut sim);
    sim.set_signal_log(true);
    // tick, F*, F, t*, t, C, T, output, rod condition
    let table: [Row; 7] = [
        (1, 0.1000, 0.0017, 0.0, 0.0, 0.3333, 0.0027, 0.0, 100.0),
        (
            2, 0.2000, 0.0050, 0.0056, 0.0001, 0.6611, 0.0079, 0.267, 100.0,
        ),
        (
            60, 6.0, 2.2523, 1.8770, 0.6741, 12.7042, 2.9296, 82.7, 99.9983,
        ),
        (
            300, 26.7768, 21.8601, 9.8770, 7.9239, 19.8708, 27.0523, 444.5, 99.9029,
        ),
        (
            600, 42.3850, 42.6984, 19.2230, 17.7316, 19.9992, 50.5858, 1000.0, 99.5628,
        ),
        (
            1200, 43.7548, 43.7412, 19.9999, 19.9995, 19.9999, 49.9863, 1000.0, 98.6924,
        ),
        (
            5400, 43.7397, 43.7509, 19.9999, 19.9998, 19.9999, 50.0016, 1000.0, 92.5721,
        ),
    ];
    let mut tick = 0u64;
    for (at, tf, f, tt, t, c, temp, output, rod) in table {
        while tick < at {
            sim.tick();
            tick += 1;
        }
        let r = sim.reactor(EntityId(2)).expect("reactor");
        let tol = |v: f32| 2e-3f32.max(v.abs() * 2e-4);
        near(r.target_fission_rate, tf, tol(tf), &format!("F* @{at}"));
        near(r.fission_rate(), f, tol(f), &format!("F @{at}"));
        near(r.target_turbine_output, tt, tol(tt), &format!("t* @{at}"));
        near(r.turbine_output(), t, tol(t), &format!("t @{at}"));
        near(r.correct_turbine_output, c, tol(c), &format!("C @{at}"));
        near(r.temperature(), temp, tol(temp), &format!("T @{at}"));
        let snap = sim.snapshot();
        let out = snap.reactors[0].output;
        near(
            out,
            output,
            0.05f32.max(output * 1e-3),
            &format!("output @{at}"),
        );
        let rod_condition = sim.world().get::<abyssal_sim::sim::ItemCondition>(
            sim.world()
                .resource::<abyssal_sim::sim::EntityIndex>()
                .get(EntityId(3))
                .expect("rod"),
        );
        near(
            rod_condition.expect("rod").value,
            rod,
            2e-3,
            &format!("rod @{at}"),
        );
        if at == 600 {
            let log = sim.take_signal_log();
            let last = |name: &str| {
                log.iter()
                    .rev()
                    .find(|s| s.connection == name)
                    .map(|s| s.value.clone())
                    .unwrap_or_default()
            };
            assert_eq!(last("temperature_out"), "5058");
            assert_eq!(last("meltdown_warning"), "0");
            assert_eq!(last("fuel_out"), "80");
            assert_eq!(last("fuel_percentage_left"), "99");
            assert_eq!(last("load_value_out"), "1000");
            let order: Vec<&str> = log
                .iter()
                .rev()
                .take(6)
                .map(|s| s.connection.as_str())
                .collect();
            assert_eq!(
                order,
                [
                    "meltdown_warning",
                    "temperature_out",
                    "fuel_percentage_left",
                    "fuel_out",
                    "load_value_out",
                    "power_value_out"
                ]
            );
        }
    }
}

/// A saved vanilla-style reactor (power off) stays cold; switching it on
/// with auto temperature makes it supply the load (reactor.md §14).
#[test]
fn reactor_power_switch_and_shutdown_signal() {
    let mut sim = warm_up_scene("");
    player_at_the_controls(&mut sim);
    for _ in 0..120 {
        sim.tick();
    }
    assert_eq!(sim.snapshot().reactors[0].output, 0.0);
    {
        let mut r = sim.reactor_mut(EntityId(2)).expect("reactor");
        r.power_on = true;
        r.auto_temp = true;
    }
    for _ in 0..900 {
        sim.tick();
    }
    let snap = sim.snapshot();
    near(snap.reactors[0].output, 1000.0, 1.0, "output");
    // `shutdown` with targets above 0 turns it off.
    assert!(sim.deliver_signal(EntityId(2), "shutdown", "1"));
    let r = sim.reactor(EntityId(2)).expect("reactor");
    assert!(!r.power_on && !r.auto_temp);
    assert_eq!(r.target_fission_rate, 0.0);
    // Signals are ignored while the power is off.
    assert!(sim.deliver_signal(EntityId(2), "set_fissionrate", "50"));
    sim.tick();
    assert_eq!(
        sim.reactor(EntityId(2))
            .expect("reactor")
            .target_fission_rate,
        0.0
    );
}

/// A hot, fuelled reactor without control: fire after the fire delay,
/// meltdown after the meltdown delay (reactor.md §8).
#[test]
fn reactor_overheats_fire_then_meltdown() {
    let mut sim = warm_up_scene(
        r#"PowerOn="True" AvailableFuel="80" FissionRate="100" TargetFissionRate="100" Temperature="100" MeltdownDelay="1" FireDelay="0.5""#,
    );
    let mut fire_tick = None;
    let mut melt_tick = None;
    for tick in 1..=120u32 {
        sim.tick();
        if fire_tick.is_none() && !sim.snapshot().fires.is_empty() {
            fire_tick = Some(tick);
        }
        if sim
            .machine_events()
            .iter()
            .any(|e| matches!(e, MachineEvent::ReactorMeltdown { .. }))
        {
            melt_tick = Some(tick);
            break;
        }
    }
    // 30 × (1/60) ≥ 0.5 and 61 × (1/60) > 1 in single precision.
    assert!(matches!(fire_tick, Some(30 | 31)), "{fire_tick:?}");
    assert!(matches!(melt_tick, Some(60 | 61)), "{melt_tick:?}");
    let index = sim.world().resource::<abyssal_sim::sim::EntityIndex>();
    let cond = |id| {
        sim.world()
            .get::<abyssal_sim::sim::ItemCondition>(index.get(EntityId(id)).expect("item"))
            .expect("condition")
            .value
    };
    assert_eq!(cond(2), 0.0);
    assert_eq!(cond(3), 0.0);
    assert!(sim.reactor(EntityId(2)).expect("reactor").melted_down);
    // Broken update: the temperature drops 1000/s, no output.
    sim.tick();
    sim.tick();
    assert!(sim.reactor(EntityId(2)).expect("reactor").temperature() < 100.0 - 30.0);
}

/// engine-steering.md §17.1: 50 % from a signal, 707.1 kW asked, 3000 N.
#[test]
fn engine_force_at_fifty_percent() {
    let body = format!(
        r#"<Item ID="2" name="" identifier="src" rect="0,0,8,8">{}</Item>
           <Item ID="3" name="" identifier="engine" rect="0,0,8,8">{}</Item>
           <Item ID="4" name="" identifier="freeengine" rect="0,0,8,8"/>
           {}"#,
        panel(&[&[(5, 0)]]),
        panel(&[&[(5, 1)]]),
        wires(&[5])
    );
    let mut sim = build(&body);
    assert!(sim.deliver_signal(EntityId(3), "set_force", "50"));
    assert!(sim.deliver_signal(EntityId(4), "set_force", "50"));
    assert!(
        sim.deliver_signal(EntityId(4), "set_force", "abc"),
        "ignored"
    );
    // f* changes in the first engine update; the next power phase asks
    // for it.
    sim.tick();
    sim.tick();
    let draw = sim
        .power()
        .first_device(EntityId(3))
        .expect("engine")
        .curr_consumption;
    near(draw, 707.1068, 0.01, "draw");
    for _ in 0..120 {
        sim.tick();
    }
    let free = sim.engine(EntityId(4)).expect("engine");
    near(free.force(), 50.0, 1e-3, "force");
    near(free.last_thrust[0], 3000.0, 0.5, "thrust");
    assert_eq!(free.last_thrust[1], 0.0);
    // The level-less default does not move the sub.
    assert_eq!(sim.physics().submarine_velocity(0).x, 0.0);
    // The propeller hook fires (every 0.4 s).
    let snap = sim.snapshot();
    assert_eq!(snap.engines.len(), 2);
}

/// With submarine forces on, the engines push the sub body.
#[test]
fn engine_pushes_the_submarine_when_forces_are_on() {
    let body = r#"<Item ID="2" name="" identifier="freeengine" rect="0,0,8,8"/>"#;
    let options = SimOptions {
        physics: SceneOptions {
            submarine_forces: true,
            ..SceneOptions::default()
        },
        ..SimOptions::default()
    };
    let mut sim = build_with(body, options);
    assert!(sim.deliver_signal(EntityId(2), "set_force", "100"));
    for _ in 0..60 {
        sim.tick();
    }
    assert!(sim.physics().submarine_velocity(0).x > 0.0);
}

/// Steering → engine wiring, velocity text, `-0.0000` at rest
/// (engine-steering.md §10).
#[test]
fn steering_drives_the_engine_and_reports_velocity() {
    // Panel of the terminal: velocity_in, transducer_in, velocity_x_out…
    let body = format!(
        r#"<Item ID="2" name="" identifier="navterminal" rect="0,0,8,8">{}</Item>
           <Item ID="3" name="" identifier="freeengine" rect="0,0,8,8">{}</Item>
           {}"#,
        panel(&[&[], &[], &[(4, 0)]]),
        panel(&[&[(4, 1)]]),
        wires(&[4])
    );
    let mut sim = build(&body);
    sim.set_signal_log(true);
    assert!(sim.deliver_signal(EntityId(2), "velocity_in", "50,20"));
    sim.tick();
    let s = sim.steering(EntityId(2)).expect("steering");
    assert_eq!(s.target_velocity(), [50.0, -20.0]);
    assert_eq!(
        sim.engine(EntityId(3)).expect("engine").last_received,
        Some(50.0)
    );
    let log = sim.take_signal_log();
    let value = |name: &str| {
        log.iter()
            .find(|s| s.connection == name)
            .map(|s| s.value.clone())
            .unwrap_or_default()
    };
    assert_eq!(value("velocity_x_out"), "50");
    // n = 0.5, V.y = −20 → lerp(0, 100, 0.2) = 20.
    assert_eq!(value("velocity_y_out"), "20");
    assert_eq!(value("current_velocity_x"), "0.0000");
    assert_eq!(value("current_velocity_y"), "-0.0000");
    assert_eq!(value("current_position_x"), "0.0000");
    assert_eq!(value("current_position_y"), "-0.0000");
    // Manual mode with a = 0.2: V stays at S once the signal wrote it.
    for _ in 0..90 {
        sim.tick();
    }
    assert_eq!(
        sim.steering(EntityId(2))
            .expect("steering")
            .target_velocity(),
        [50.0, -20.0]
    );
    // Autopilot: maintain position at rest → V decays towards 0.
    assert!(sim.set_autopilot(EntityId(2), true));
    for _ in 0..200 {
        sim.tick();
    }
    let v = sim
        .steering(EntityId(2))
        .expect("steering")
        .target_velocity();
    assert!(v[0].abs() < 0.01 && v[1].abs() < 0.01, "{v:?}");
}

/// sonar.md §4: an active sonar pings every 121 ticks; transducers link
/// and time out.
#[test]
fn sonar_pings_and_transducers() {
    let body = format!(
        r#"<Item ID="2" name="" identifier="navterminal" rect="0,0,8,8"><Sonar UseTransducers="True"/>{}</Item>
           <Item ID="3" name="" identifier="transducer" rect="0,0,8,8">{}</Item>
           {}"#,
        panel(&[&[], &[(4, 1)]]),
        panel(&[&[(4, 0)]]),
        wires(&[4])
    );
    let mut sim = build(&body);
    sim.sonar_mut(EntityId(2)).expect("sonar").active = true;
    let mut pings = Vec::new();
    for tick in 1..=300u32 {
        sim.tick();
        if sim
            .machine_events()
            .iter()
            .any(|e| matches!(e, MachineEvent::SonarPing { .. }))
        {
            pings.push(tick);
        }
    }
    // The transducer's first data_out comes after 0.5 s; the next tick
    // the sonar has a transducer and pings.
    assert_eq!(pings[0], 31, "{pings:?}");
    assert_eq!(pings[1] - pings[0], 121);
    let sonar = sim.sonar(EntityId(2)).expect("sonar");
    assert_eq!(sonar.transducers.len(), 1);
    // Steering's controlled sub comes from the transducer.
    assert_eq!(
        sim.steering(EntityId(2)).expect("steering").controlled_sub,
        Some(0)
    );
}

/// `sonar.md` §4.2: every ping uses the item, so the sonar's OnUse status
/// effects run (one per ping).
#[test]
fn a_ping_runs_on_use_effects() {
    let mut sim = build(r#"<Item ID="2" name="" identifier="pinger" rect="0,0,8,8"/>"#);
    sim.sonar_mut(EntityId(2)).expect("sonar").active = true;
    let condition = |sim: &Simulation| {
        let e = sim
            .world()
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(EntityId(2))
            .expect("item");
        sim.world()
            .get::<abyssal_sim::sim::ItemCondition>(e)
            .expect("condition")
            .value
    };
    let mut pings = 0;
    for _ in 0..250 {
        sim.tick();
        pings += sim
            .machine_events()
            .iter()
            .filter(|e| matches!(e, MachineEvent::SonarPing { .. }))
            .count();
    }
    assert_eq!(pings, 3, "a ping every 121 ticks");
    assert_eq!(condition(&sim), 97.0);
}

/// `machine-interfaces.md` §7.6: items with a prefab `sonarsize` outside
/// the hulls are blip sources when loose or in a container that shows its
/// items; the source carries offset = size, fade = size, scale = 0.1 ×
/// size. Inside a hull or a hiding container: none.
#[test]
fn sonar_sources_from_items_outside_hulls() {
    let mut sim = build(
        r#"<Item ID="2" name="" identifier="charge" rect="2000,4,8,8"/>
           <Item ID="3" name="" identifier="charge" rect="0,4,8,8"/>
           <Item ID="4" name="" identifier="opencrate" rect="3000,4,8,8"><ItemContainer contained="5"/></Item>
           <Item ID="5" name="" identifier="charge" rect="3000,4,8,8"/>
           <Item ID="6" name="" identifier="closedcrate" rect="4000,4,8,8"><ItemContainer contained="7"/></Item>
           <Item ID="7" name="" identifier="charge" rect="4000,4,8,8"/>"#,
    );
    sim.tick();
    let sources = sim.sonar_sources();
    assert_eq!(sources.len(), 2, "{sources:?}");
    for s in &sources {
        assert_eq!(
            (s.offset, s.fade, s.scale, s.radius_check),
            (5.0, 5.0, 0.5, false)
        );
    }
    assert!(
        sources
            .iter()
            .any(|s| (s.position[0] - 2004.0).abs() < 50.0)
    );
    assert!(
        sources
            .iter()
            .any(|s| (s.position[0] - 3004.0).abs() < 50.0)
    );
    // The test sub has a hull but no walls: the fallback triangle.
    let outline = sim.submarine_outline(0).expect("outline");
    assert_eq!(outline.len(), 3);
}
