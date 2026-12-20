// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Pumps, vents and oxygen generators on hand-written fixtures
//! (`docs/specs/pumps-vents-oxygen.md` §13, §14).

use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::machines::ItemLinks;
use abyssal_sim::sim::{
    EntityIndex, GapState, HullState, OxygenGeneratorState, PumpState, STEP, VentState,
};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;
use bevy_ecs::entity::Entity;

const DT: f32 = STEP as f32;

/// Test items: a wire, a fixed 300 kW source, pumps, vents, generators and
/// a steering terminal. Values follow the vanilla data tables (§3.7, §5.5).
const ITEMS: &str = r#"<Items>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/></Item>
  <Item identifier="src"><Sprite texture="s.png" sourcerect="0,0,8,8"/>
    <PowerTransfer powerconsumption="-300"/>
    <ConnectionPanel><output name="power"/></ConnectionPanel></Item>
  <Item identifier="pump" tags="pump"><Sprite texture="p.png" sourcerect="0,0,8,8"/>
    <Pump maxflow="600" PowerConsumption="300.0" MinVoltage="0.3" IsOn="true"/>
    <ConnectionPanel><input name="power_in"/><input name="toggle"/><input name="set_active"/>
      <input name="set_speed"/><input name="set_targetlevel"/><output name="condition_out"/></ConnectionPanel>
    <Repairable RepairThreshold="80"/></Item>
  <Item identifier="defaultpump" tags="pump"><Sprite texture="p.png" sourcerect="0,0,8,8"/>
    <Pump maxflow="600" PowerConsumption="300.0" MinVoltage="0.3" IsOn="true"/>
    <ConnectionPanel><input name="power_in"/></ConnectionPanel>
    <Repairable/></Item>
  <Item identifier="legacypump" tags="pump"><Sprite texture="p.png" sourcerect="0,0,8,8"/>
    <Pump maxflow="600" PowerConsumption="300.0" MinVoltage="0.3" IsOn="true"/>
    <ConnectionPanel><input name="power_in"/></ConnectionPanel>
    <Repairable AIRepairThreshold="50"/></Item>
  <Item identifier="freepump" tags="pump"><Sprite texture="p.png" sourcerect="0,0,8,8"/>
    <Pump maxflow="600" IsOn="true"/>
    <ConnectionPanel><input name="toggle"/><input name="set_active"/><input name="set_speed"/>
      <input name="set_targetlevel"/><input name="set_state"/></ConnectionPanel></Item>
  <Item identifier="freesmallpump" tags="pump"><Sprite texture="p.png" sourcerect="0,0,8,8"/>
    <Pump maxflow="100" IsOn="true"/>
    <ConnectionPanel><input name="set_targetlevel"/></ConnectionPanel></Item>
  <Item identifier="lethalpump"><Sprite texture="p.png" sourcerect="0,0,8,8"/>
    <Pump maxflow="600" IsOn="true" cancauselethalpressure="true"/></Item>
  <Item identifier="weakpoint"><Sprite texture="p.png" sourcerect="0,0,8,8"/>
    <Pump updatewhenbroken="true" maxflow="500" flowpercentage="100" IsOn="true">
      <IsActiveConditional condition="lt 20"/>
    </Pump></Item>
  <Item identifier="oxygenerator" tags="oxygengenerator,oxygentankrefiller"><Sprite texture="o.png" sourcerect="0,0,8,8"/>
    <OxygenGenerator PowerConsumption="1000.0" MinVoltage="0.5"/>
    <ConnectionPanel><input name="power_in"/><output name="condition_out"/></ConnectionPanel>
    <Repairable RepairThreshold="80"/></Item>
  <Item identifier="freegenerator" tags="oxygengenerator"><Sprite texture="o.png" sourcerect="0,0,8,8"/>
    <OxygenGenerator/></Item>
  <Item identifier="vent"><Sprite texture="v.png" sourcerect="0,0,8,8"/><Vent/></Item>
  <Item identifier="switchvent"><Sprite texture="v.png" sourcerect="0,0,8,8"/><Vent/>
    <ConnectionPanel><input name="set_state"/><input name="toggle"/></ConnectionPanel></Item>
  <Item identifier="intake"><Sprite texture="v.png" sourcerect="0,0,8,8"/>
    <Vent MaxOxygenFlowToOtherVents="10000"/></Item>
  <Item identifier="intakevent"><Sprite texture="v.png" sourcerect="0,0,8,8"/>
    <Vent MaxOxygenFlowToOtherVents="10000" LinkWithOtherVentsIdOrTag="vent,oxygentankrefiller"/></Item>
  <Item identifier="locker"><Sprite texture="l.png" sourcerect="0,0,8,8"/>
    <Vent ShouldOxygenFlowToHull="false" FixedOxygenConsumptionFromOtherVents="10"/></Item>
  <Item identifier="crate"><Sprite texture="c.png" sourcerect="0,0,8,8"/></Item>
  <Item identifier="navterminal"><Sprite texture="n.png" sourcerect="0,0,8,8"/>
    <Steering PowerConsumption="10" NeutralBallastLevel="0.5"/>
    <ConnectionPanel><input name="power_in"/></ConnectionPanel></Item>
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

/// A fixture simulation and the file ids of its entities: the loader
/// compacts file ids (submarine-format.md §4.2), so tests look runtime ids
/// up by file id.
struct Fx {
    sim: Simulation,
    file_ids: Vec<u16>,
}

impl Fx {
    /// Runtime id of the entity with file id `file`.
    fn id(&self, file: u16) -> EntityId {
        let k = self
            .file_ids
            .iter()
            .position(|&f| f == file)
            .unwrap_or_else(|| panic!("no file id {file}"));
        EntityId(k as u16 + 1)
    }

    /// A machine signal to the entity with file id `file`.
    fn signal(&mut self, file: u16, connection: &str, value: &str) -> bool {
        let id = self.id(file);
        self.sim.machine_signal(id, connection, value)
    }

    /// Sets the condition of the item with file id `file`.
    fn condition(&mut self, file: u16, value: f32) -> bool {
        let id = self.id(file);
        self.sim.set_item_condition(id, value)
    }
}

impl std::ops::Deref for Fx {
    type Target = Simulation;
    fn deref(&self) -> &Simulation {
        &self.sim
    }
}

impl std::ops::DerefMut for Fx {
    fn deref_mut(&mut self) -> &mut Simulation {
        &mut self.sim
    }
}

fn build_typed(body: &str, sub_type: &str) -> Fx {
    let xml = format!(
        r#"<Submarine name="Machines" type="{sub_type}" gameversion="1.15.40.0">{body}</Submarine>"#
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
    let sim = Simulation::new(&world, &prefabs, SimOptions::default());
    assert!(sim.power().issues.is_empty(), "{:?}", sim.power().issues);
    let mut file_ids: Vec<u16> = body
        .split(" ID=\"")
        .skip(1)
        .filter_map(|rest| rest.split('"').next()?.parse().ok())
        .collect();
    file_ids.sort_unstable();
    Fx { sim, file_ids }
}

fn build(body: &str) -> Fx {
    build_typed(body, "Player")
}

fn entity(sim: &Fx, id: u16) -> Entity {
    sim.world()
        .resource::<EntityIndex>()
        .get(sim.id(id))
        .unwrap_or_else(|| panic!("no entity {id}"))
}

fn hull(sim: &Fx, id: u16) -> HullState {
    sim.world()
        .get::<HullState>(entity(sim, id))
        .expect("hull")
        .clone()
}

fn pump(sim: &Fx, id: u16) -> PumpState {
    sim.world()
        .get::<PumpState>(entity(sim, id))
        .expect("pump")
        .clone()
}

fn vent(sim: &Fx, id: u16) -> VentState {
    sim.world()
        .get::<VentState>(entity(sim, id))
        .expect("vent")
        .clone()
}

fn generator(sim: &Fx, id: u16) -> OxygenGeneratorState {
    sim.world()
        .get::<OxygenGeneratorState>(entity(sim, id))
        .expect("generator")
        .clone()
}

fn edit<T: bevy_ecs::component::Component<Mutability = bevy_ecs::component::Mutable>>(
    sim: &mut Fx,
    id: u16,
    f: impl FnOnce(&mut T),
) {
    let e = entity(sim, id);
    let world = sim.world_mut();
    let mut c = world.get_mut::<T>(e).expect("component");
    f(&mut c);
}

fn draw(sim: &Fx, id: u16) -> f32 {
    sim.power()
        .first_device(sim.id(id))
        .expect("device")
        .curr_consumption
}

fn active(sim: &Fx, id: u16) -> bool {
    sim.power()
        .first_device(sim.id(id))
        .expect("device")
        .is_active()
}

/// A pump (id 10) in hull 1 fed by a fixed source of `power` kW (id 11)
/// through wire 12.
fn powered_pump(hull: &str, pump_extra: &str, pump_component: &str, power: f32) -> String {
    format!(
        r#"{hull}
  <Item ID="10" name="" identifier="pump" rect="10,90,20,20" {pump_extra}>{pump_component}
    <ConnectionPanel><input name="power_in"><link w="12" i="0"/></input></ConnectionPanel></Item>
  <Item ID="11" name="" identifier="src" rect="40,90,8,8">
    <PowerTransfer powerconsumption="{}"/>
    <ConnectionPanel><output name="power"><link w="12" i="1"/></output></ConnectionPanel></Item>
  <Item ID="12" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>"#,
        -power
    )
}

// §13.1, §14.3, §14.7.
#[test]
fn pump_out_at_full_power() {
    let body = powered_pump(
        r#"<Hull ID="1" rect="0,100,1000,300" water="150000"/>"#,
        "",
        r#"<Pump FlowPercentage="-100"/>"#,
        300.0,
    );
    let mut sim = build(&body);
    assert_eq!(pump(&sim, 10).flow_percentage, -100.0);
    assert!(active(&sim, 10), "IsOn sets the powered active flag");
    sim.tick();
    assert_eq!(pump(&sim, 10).current_flow, -600.0);
    assert_eq!(hull(&sim, 1).water, 149_400.0);
    assert_eq!(draw(&sim, 10), 300.0);
    let voltage = sim
        .power()
        .first_device(sim.id(10))
        .map(|d| sim.power().voltage(d));
    assert_eq!(voltage, Some(1.0));
    for _ in 1..250 {
        sim.tick();
    }
    assert_eq!(hull(&sim, 1).water, 0.0, "empty after 250 ticks");
    assert!(pump(&sim, 10).on_active);
    sim.tick();
    let p = pump(&sim, 10);
    assert_eq!(p.current_flow, 0.0, "step 7 stops on tick 251");
    assert!(!p.on_active);
    assert_eq!(
        draw(&sim, 10),
        300.0,
        "the draw follows the requested speed"
    );
    let snapshot = sim.snapshot();
    assert_eq!(snapshot.pumps.len(), 1);
    assert_eq!(snapshot.pumps[0].flow_percentage, -100.0);
    assert!(snapshot.pumps[0].active);
}

// §13.2, §14.4, §14.7.
#[test]
fn pump_at_low_voltage_and_poor_condition() {
    let body = powered_pump(
        r#"<Hull ID="1" rect="0,100,1000,300" water="150000"/>"#,
        r#"conditionpercentage="60""#,
        r#"<Pump FlowPercentage="-50"/>"#,
        36.0,
    );
    let mut sim = build(&body);
    sim.tick();
    let d = draw(&sim, 10);
    assert!((d - 180.0).abs() < 1e-3, "300 × 0.5 × 1.2, got {d}");
    let f = pump(&sim, 10).current_flow;
    assert!((f + 48.0).abs() < 1e-3, "−0.5 × 600 × 0.2 × 0.8, got {f}");
    assert!((hull(&sim, 1).water - (150_000.0 - 48.0)).abs() < 0.02);
    let has_power = sim
        .power()
        .first_device(sim.id(10))
        .is_some_and(|d| sim.power().has_power(d));
    assert!(!has_power, "0.2 < 0.3, yet the pump moves water");
}

// §14.4: a dead grid gives no flow and no effects.
#[test]
fn pump_without_voltage_moves_nothing() {
    let body = powered_pump(
        r#"<Hull ID="1" rect="0,100,1000,300" water="150000"/>"#,
        "",
        r#"<Pump FlowPercentage="-100"/>"#,
        0.0,
    );
    let mut sim = build(&body);
    sim.tick();
    let p = pump(&sim, 10);
    assert_eq!(p.current_flow, 0.0);
    assert!(!p.on_active);
    assert_eq!(hull(&sim, 1).water, 150_000.0);
}

// §14.4: overvoltage caps the factor at 2; no consumption → factor 1.
#[test]
fn pump_power_factor_limits() {
    let body = powered_pump(
        r#"<Hull ID="1" rect="0,100,1000,300" water="150000"/>"#,
        "",
        r#"<Pump FlowPercentage="-10"/>"#,
        90.0,
    );
    let mut sim = build(&body);
    sim.tick();
    // Draw 30 kW, power 90 → voltage 3 → factor 2.
    assert_eq!(pump(&sim, 10).current_flow, -120.0);

    let mut sim = build(
        r#"<Hull ID="1" rect="0,100,1000,300" water="150000"/>
  <Item ID="10" name="" identifier="freepump" rect="10,90,20,20"><Pump FlowPercentage="-100"/></Item>"#,
    );
    sim.tick();
    assert_eq!(pump(&sim, 10).current_flow, -600.0);
}

// §14.5.
#[test]
fn pump_condition_factor_and_broken_freeze() {
    let body = r#"<Hull ID="1" rect="0,100,1000,300" water="150000"/>
  <Item ID="10" name="" identifier="freepump" rect="10,90,20,20" conditionpercentage="50"><Pump FlowPercentage="-100"/></Item>"#;
    let mut sim = build(body);
    sim.tick();
    assert_eq!(pump(&sim, 10).current_flow, -450.0, "lerp(0.5, 1, 0.5)");
    assert!(sim.condition(10, 0.0));
    edit::<PumpState>(&mut sim, 10, |p| p.speed_lock = 1.0);
    let water = hull(&sim, 1).water;
    sim.tick();
    let p = pump(&sim, 10);
    assert_eq!(p.current_flow, -450.0, "frozen while broken");
    assert_eq!(p.speed_lock, 1.0, "timers stop");
    assert_eq!(hull(&sim, 1).water, water);
}

// §13.3, §14.6.
#[test]
fn target_level_over_linked_hulls() {
    // A links to B; B links back to A and on to C (hidden).
    let body = r#"<Hull ID="1" rect="0,200,400,200" water="20000" linked="2"/>
  <Hull ID="2" rect="1000,200,400,100" water="4000" linked="1,3"/>
  <Hull ID="3" rect="2000,200,100,100" water="0" hiddeningame="true"/>
  <Item ID="10" name="" identifier="freesmallpump" rect="10,150,20,20"/>"#;
    let mut sim = build(body);
    // Without C (volume 10 000) the level would be 20 % → 40 − 20 > 10.
    assert!(sim.signal(10, "set_targetlevel", "-20"));
    assert_eq!(pump(&sim, 10).target_level, Some(40.0));
    sim.tick();
    let p = pump(&sim, 10);
    assert_eq!(p.flow_percentage, 100.0);
    assert_eq!(p.current_flow, 100.0);
    assert_eq!(hull(&sim, 1).water, 20_100.0, "only the pump's hull fills");
    assert_eq!(hull(&sim, 2).water, 4000.0);

    // Level 39 % of 130 000 = 50 700 → flow 10 %.
    edit::<HullState>(&mut sim, 1, |h| h.set_water(46_700.0));
    sim.tick();
    assert_eq!(pump(&sim, 10).flow_percentage, 10.0);
    assert_eq!(pump(&sim, 10).current_flow, 10.0);

    // 39.96 % → 0.4 rounds to 0: no pumping.
    edit::<HullState>(&mut sim, 1, |h| h.set_water(47_948.0));
    sim.tick();
    assert_eq!(pump(&sim, 10).flow_percentage, 0.0);
    assert_eq!(pump(&sim, 10).current_flow, 0.0);
    assert_eq!(hull(&sim, 1).water, 47_948.0);
}

// §14.6: no hull with a target level forces the flow to 0.
#[test]
fn target_level_without_hull_zeroes_the_flow() {
    let body = r#"<Hull ID="1" rect="0,200,400,200" water="0"/>
  <Item ID="10" name="" identifier="freepump" rect="900,150,20,20"><Pump FlowPercentage="50"/></Item>"#;
    let mut sim = build(body);
    sim.tick();
    assert_eq!(pump(&sim, 10).flow_percentage, 50.0);
    sim.signal(10, "set_targetlevel", "0");
    sim.tick();
    assert_eq!(pump(&sim, 10).flow_percentage, 0.0);
}

// §13.4, §14.3.
#[test]
fn pumping_into_an_overfull_hull() {
    let hulls = r#"<Hull ID="1" rect="0,200,500,200" water="104000"/>"#;
    let mut sim = build(&format!(
        r#"{hulls}<Item ID="10" name="" identifier="freepump" rect="10,150,20,20"><Pump FlowPercentage="100"/></Item>"#
    ));
    let p0 = hull(&sim, 1).pressure;
    sim.tick();
    let h = hull(&sim, 1);
    assert_eq!(h.water, 104_600.0);
    assert!((h.pressure - (p0 + 0.5)).abs() < 1e-4);
    sim.tick();
    let full = 100_000.0 * 1.05f32;
    assert_eq!(hull(&sim, 1).water, full);
    for _ in 0..8 {
        sim.tick();
    }
    let h = hull(&sim, 1);
    assert_eq!(h.water, full);
    assert!(
        (h.pressure - (p0 + 5.0)).abs() < 1e-3,
        "+0.5 per tick, unbounded"
    );
    assert_eq!(h.lethal, 0.0);

    let mut sim = build(&format!(
        r#"{hulls}<Item ID="10" name="" identifier="lethalpump" rect="10,150,20,20"><Pump FlowPercentage="100"/></Item>"#
    ));
    sim.tick();
    assert!((hull(&sim, 1).lethal - 0.25).abs() < 1e-6, "15 × dt");
}

// §14.1, §14.2.
#[test]
fn pump_signals() {
    let body = r#"<Hull ID="1" rect="0,200,500,200" water="1000"/>
  <Item ID="10" name="" identifier="freepump" rect="10,150,20,20"/>"#;
    let mut sim = build(body);
    assert!(active(&sim, 10));
    assert!(sim.signal(10, "toggle", "0"), "any value");
    assert!(!active(&sim, 10));
    assert!(sim.signal(10, "set_active", "1"));
    assert!(active(&sim, 10));
    assert!(sim.signal(10, "set_active", "0"));
    assert!(!active(&sim, 10));
    assert!(!sim.signal(10, "set_state", "1"), "not a pump input");
    assert!(!active(&sim, 10));
    sim.signal(10, "set_active", "1");
    assert!(sim.signal(10, "set_speed", "37.5"));
    assert_eq!(pump(&sim, 10).flow_percentage, 37.5);
    sim.tick();
    assert_eq!(pump(&sim, 10).current_flow, 225.0, "unrounded flow");
    assert!(pump(&sim, 10).is_auto_controlled());
    // NaN: water unchanged, flow NaN.
    let water = hull(&sim, 1).water;
    sim.signal(10, "set_speed", "NaN");
    sim.tick();
    assert!(pump(&sim, 10).flow_percentage.is_nan());
    assert_eq!(hull(&sim, 1).water, water);
    edit::<PumpState>(&mut sim, 10, |p| p.hijacked = true);
    assert!(!sim.signal(10, "set_speed", "10"));
    assert!(!sim.signal(10, "toggle", "1"));
    assert!(active(&sim, 10));
}

// §3.5, §14.1: a NaN speed makes the draw NaN; the rule stores it as the
// current consumption, and the classification treats it as a source (not
// ≥ 0), which leaves the grid finite.
#[test]
fn nan_speed_keeps_the_grid_finite() {
    let body = powered_pump(
        r#"<Hull ID="1" rect="0,100,1000,300" water="150000"/>"#,
        "",
        "",
        300.0,
    );
    let mut sim = build(&body);
    sim.signal(10, "set_speed", "NaN");
    let water = hull(&sim, 1).water;
    sim.tick();
    sim.tick();
    assert_eq!(hull(&sim, 1).water, water);
    assert!(draw(&sim, 10).is_nan(), "the stored draw stays NaN");
    let pump_id = sim.id(10);
    for p in sim.snapshot().powered {
        assert!(p.voltage.is_finite(), "{p:?}");
        assert!(p.id == pump_id || p.power.is_finite(), "{p:?}");
    }
    // The pump adds no load, so the source alone overvolts the grid.
    let voltage = sim
        .power()
        .first_device(pump_id)
        .map(|d| sim.power().voltage(d));
    assert_eq!(voltage, Some(1000.0));
}

// §3.6 repair threshold: default 80, legacy prefab attribute, saved value
// last, strict comparison.
#[test]
fn repair_threshold_sources() {
    let cases = [
        ("defaultpump", "60", "", 360.0),
        ("defaultpump", "80", "", 300.0),
        ("legacypump", "60", "", 300.0),
        ("legacypump", "40", "", 390.0),
        (
            "defaultpump",
            "60",
            r#"<Repairable RepairThreshold="50"/>"#,
            300.0,
        ),
    ];
    for (identifier, condition, saved, expected) in cases {
        let body = powered_pump(
            r#"<Hull ID="1" rect="0,100,1000,300" water="150000"/>"#,
            &format!(r#"conditionpercentage="{condition}""#),
            &format!(r#"<Pump FlowPercentage="-100"/>{saved}"#),
            1000.0,
        )
        .replace(
            r#"identifier="pump""#,
            &format!(r#"identifier="{identifier}""#),
        );
        let mut sim = build(&body);
        sim.tick();
        let d = draw(&sim, 10);
        assert!(
            (d - expected).abs() < 1e-3,
            "{identifier} at {condition} % {saved}: {d} ≠ {expected}"
        );
    }
}

// §14.7: inactive and disabled pumps draw nothing.
#[test]
fn inactive_and_disabled_pumps_draw_nothing() {
    for extra in [r#"IsOn="false""#, r#"Disabled="true""#] {
        let body = powered_pump(
            r#"<Hull ID="1" rect="0,100,1000,300" water="150000"/>"#,
            "",
            &format!(r#"<Pump FlowPercentage="-100" {extra}/>"#),
            300.0,
        );
        let mut sim = build(&body);
        sim.tick();
        assert_eq!(draw(&sim, 10), 0.0, "{extra}");
        assert_eq!(hull(&sim, 1).water, 150_000.0, "{extra}");
    }
}

// Weak points keep their activity conditionals: off while unevaluated.
#[test]
fn pumps_with_activity_conditionals_stay_off() {
    let body = r#"<Hull ID="1" rect="0,200,500,200" water="0"/>
  <Item ID="10" name="" identifier="weakpoint" rect="10,150,20,20"/>"#;
    let mut sim = build(body);
    sim.tick();
    assert_eq!(hull(&sim, 1).water, 0.0);
}

/// Four hulls in a row (§13.5): H1 (id 1, 500 wide), H4 (id 4), H2 (id 2),
/// H3 (id 3), joined by gaps 5 (H1–H4), 6 (H4–H2, closed), 7 (H2–H3).
/// Generator 10, then vents 11 (H1), 12 (H2), 13 (H3).
fn distribution_sub(generator: &str, extra: &str) -> Fx {
    let body = format!(
        r#"<Hull ID="1" rect="0,100,500,200" oxygen="0"/>
  <Hull ID="4" rect="500,100,250,200" oxygen="0"/>
  <Hull ID="2" rect="750,100,250,200" oxygen="0"/>
  <Hull ID="3" rect="1000,100,250,200" oxygen="0"/>
  <Gap ID="5" rect="492,50,16,100" horizontal="true"/>
  <Gap ID="6" rect="742,50,16,100" horizontal="true"/>
  <Gap ID="7" rect="992,50,16,100" horizontal="true"/>
  {generator}
  <Item ID="11" name="" identifier="vent" rect="100,50,8,8"/>
  <Item ID="12" name="" identifier="vent" rect="800,50,8,8"/>
  <Item ID="13" name="" identifier="vent" rect="1100,50,8,8"/>
  {extra}"#
    );
    let mut sim = build(&body);
    let g = entity(&sim, 6);
    sim.world_mut()
        .get_mut::<GapState>(g)
        .expect("gap")
        .set_open(0.0);
    sim
}

const FREE_GENERATOR: &str =
    r#"<Item ID="10" name="" identifier="freegenerator" rect="200,50,8,8" linked="11,12,13"/>"#;

// §13.5, §14.9.
#[test]
fn generator_distribution_by_volume() {
    let mut sim = distribution_sub(FREE_GENERATOR, "");
    let g = generator(&sim, 10);
    assert!(g.vents.is_none(), "built at the first powered update");
    sim.tick();
    let g = generator(&sim, 10);
    assert_eq!(g.current_flow, 40_000.0);
    let shares: Vec<f32> = g.vents.iter().flatten().map(|s| s.volume).collect();
    assert_eq!(shares, vec![150_000.0, 50_000.0, 50_000.0]);
    assert_eq!(g.total_volume, 250_000.0);
    assert!(
        (g.refresh_timer - (5.0 - DT)).abs() < 1e-6,
        "random start discarded"
    );
    // Generator before the vents: each adds this tick's share, then decays.
    let expected = |share: f32| share - 1000.0 * DT;
    assert!((vent(&sim, 11).oxygen_flow - expected(24_000.0)).abs() < 1e-3);
    assert!((vent(&sim, 12).oxygen_flow - expected(8000.0)).abs() < 1e-3);
    assert!((vent(&sim, 13).oxygen_flow - expected(8000.0)).abs() < 1e-3);
    assert!((hull(&sim, 2).oxygen - 8000.0 * DT).abs() < 1e-3);
    assert!((hull(&sim, 3).oxygen - 8000.0 * DT).abs() < 1e-3);
    let snapshot = sim.snapshot();
    assert_eq!(snapshot.oxygen_generators[0].current_flow, 40_000.0);

    // A door opened at t = 1 s changes the shares at the next build (5 s).
    for _ in 1..60 {
        sim.tick();
    }
    let gap = entity(&sim, 6);
    sim.world_mut()
        .get_mut::<GapState>(gap)
        .expect("gap")
        .set_open(1.0);
    for _ in 60..200 {
        sim.tick();
    }
    assert_eq!(
        generator(&sim, 10).total_volume,
        250_000.0,
        "not yet rebuilt"
    );
    for _ in 200..310 {
        sim.tick();
    }
    let g = generator(&sim, 10);
    let shares: Vec<f32> = g.vents.iter().flatten().map(|s| s.volume).collect();
    assert_eq!(shares, vec![150_000.0, 100_000.0, 100_000.0]);
    assert_eq!(g.total_volume, 350_000.0);
}

// §14.9: output by voltage (min voltage 0.5) and condition.
#[test]
fn generator_output_needs_min_voltage() {
    let generator_with = |power: f32| {
        format!(
            r#"<Item ID="10" name="" identifier="oxygenerator" rect="200,50,8,8" linked="11,12,13">
    <ConnectionPanel><input name="power_in"><link w="21" i="0"/></input></ConnectionPanel></Item>
  <Item ID="20" name="" identifier="src" rect="210,50,8,8">
    <PowerTransfer powerconsumption="{}"/>
    <ConnectionPanel><output name="power"><link w="21" i="1"/></output></ConnectionPanel></Item>
  <Item ID="21" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>"#,
            -power
        )
    };
    for (power, flow) in [(450.0, 0.0), (500.0, 20_000.0), (1500.0, 60_000.0)] {
        let mut sim = distribution_sub(&generator_with(power), "");
        assert!(active(&sim, 10), "active at construction");
        sim.tick();
        assert_eq!(draw(&sim, 10), 1000.0, "constant draw");
        let g = generator(&sim, 10);
        assert!(
            (g.current_flow - flow).abs() < 0.01,
            "{power}: {}",
            g.current_flow
        );
        if flow == 0.0 {
            assert_eq!(vent(&sim, 11).oxygen_flow, 0.0);
            assert!(g.vents.is_none(), "no build without power");
        }
    }
    // Condition 50 % (below the repair threshold): output ×0.25, draw ×1.25.
    let mut sim = distribution_sub(
        &generator_with(1000.0).replace(
            r#"linked="11,12,13""#,
            r#"linked="11,12,13" conditionpercentage="50""#,
        ),
        "",
    );
    sim.tick();
    assert_eq!(draw(&sim, 10), 1250.0);
    // Voltage 1000 / 1250 = 0.8 → 0.8 × 40 000 × 0.25.
    assert!((generator(&sim, 10).current_flow - 8000.0).abs() < 0.01);
}

// §14.9: broken → vents decay; inactive → frozen output.
#[test]
fn generator_broken_and_inactive() {
    let mut sim = distribution_sub(FREE_GENERATOR, "");
    sim.tick();
    let before = vent(&sim, 11).oxygen_flow;
    assert!(sim.condition(10, 0.0));
    sim.tick();
    assert_eq!(generator(&sim, 10).current_flow, 0.0);
    assert!((vent(&sim, 11).oxygen_flow - (before - 1000.0 * DT)).abs() < 1e-3);

    let mut sim = distribution_sub(FREE_GENERATOR, "");
    sim.tick();
    let component = generator(&sim, 10).component;
    let id = sim.id(10);
    sim.power_mut().set_active(id, component, false);
    sim.tick();
    assert_eq!(
        generator(&sim, 10).current_flow,
        40_000.0,
        "frozen CurrFlow"
    );
    let after = vent(&sim, 11).oxygen_flow;
    sim.tick();
    assert!((vent(&sim, 11).oxygen_flow - (after - 1000.0 * DT)).abs() < 1e-3);
}

// §13.6, §14.10.
#[test]
fn intake_vent_pull() {
    let body = r#"<Hull ID="1" rect="0,200,250,200" oxygen="40000"/>
  <Hull ID="2" rect="1000,200,500,200" oxygen="50000"/>
  <Item ID="10" name="" identifier="intake" rect="10,150,8,8"/>
  <Item ID="11" name="" identifier="vent" rect="1010,150,8,8" linked="10"/>
  <Item ID="12" name="" identifier="locker" rect="1100,150,8,8" linked="10"/>"#;
    let mut sim = build(body);
    edit::<VentState>(&mut sim, 11, |v| v.set_oxygen_flow(8000.0));
    sim.tick();
    let det = 0.3 * DT;
    let i = hull(&sim, 1).oxygen;
    let h = hull(&sim, 2).oxygen;
    let expected_i = 40_000.0 - det - 10_000.0 * DT - 10.0 * DT;
    assert!((i - expected_i).abs() < 0.01, "{i} vs {expected_i}");
    assert!((h - (50_000.0 - det + 300.0)).abs() < 0.01, "{h}");
    let v = vent(&sim, 11);
    assert_eq!(v.flow_from_others, 10_000.0);
    assert!((v.oxygen_flow - (8000.0 - 1000.0 * DT)).abs() < 1e-3);
    let locker = vent(&sim, 12);
    assert_eq!(locker.flow_from_others, 10.0);
    assert!(!locker.on_active, "the trigger uses last tick's pull");
    sim.tick();
    assert!(vent(&sim, 12).on_active, "refill effects run while pulling");
}

// §14.10: submerged, blocked, full hull.
#[test]
fn vent_edge_cases() {
    // Submerged: the vent centre (y 46) lies below the surface (y 100).
    let body = r#"<Hull ID="1" rect="0,200,500,200" water="50000" oxygen="0"/>
  <Item ID="11" name="" identifier="vent" rect="10,50,8,8"/>"#;
    let mut sim = build(body);
    edit::<VentState>(&mut sim, 11, |v| v.set_oxygen_flow(6000.0));
    sim.tick();
    assert_eq!(vent(&sim, 11).oxygen_flow, 6000.0, "no decay");
    assert_eq!(hull(&sim, 1).oxygen, 0.0);

    // Blocked: pulls from the intake but adds nothing.
    let body = r#"<Hull ID="1" rect="0,200,250,200" oxygen="40000"/>
  <Hull ID="2" rect="1000,200,500,200" oxygen="0"/>
  <Item ID="10" name="" identifier="intake" rect="10,150,8,8"/>
  <Item ID="11" name="" identifier="vent" rect="1010,150,8,8" linked="10"/>"#;
    let mut sim = build(body);
    edit::<VentState>(&mut sim, 11, |v| v.blocked = 10.0);
    sim.tick();
    assert!(hull(&sim, 1).oxygen < 40_000.0 - 100.0);
    assert_eq!(hull(&sim, 2).oxygen, 0.0);

    // Full hull clamps.
    let body = r#"<Hull ID="1" rect="0,200,500,200"/>
  <Item ID="11" name="" identifier="vent" rect="10,150,8,8"/>"#;
    let mut sim = build(body);
    edit::<VentState>(&mut sim, 11, |v| v.set_oxygen_flow(6000.0));
    sim.tick();
    assert_eq!(hull(&sim, 1).oxygen, 100_000.0);
}

// §14.2: generic inputs switch vents.
#[test]
fn vent_generic_inputs() {
    let body = r#"<Hull ID="1" rect="0,200,500,200" oxygen="0"/>
  <Item ID="11" name="" identifier="switchvent" rect="10,50,8,8"/>"#;
    let mut sim = build(body);
    assert!(sim.signal(11, "set_state", "0"));
    assert!(!vent(&sim, 11).active);
    edit::<VentState>(&mut sim, 11, |v| v.set_oxygen_flow(6000.0));
    sim.tick();
    assert_eq!(hull(&sim, 1).oxygen, 0.0, "inactive vents do nothing");
    assert!(!sim.signal(11, "toggle", "0"));
    assert!(sim.signal(11, "toggle", "1"));
    assert!(vent(&sim, 11).active);
}

// §14.11.
#[test]
fn intake_vents_auto_link() {
    let body = r#"<Hull ID="1" rect="0,200,1000,200"/>
  <Item ID="10" name="" identifier="oxygenerator" rect="10,150,8,8" linked="11"/>
  <Item ID="11" name="" identifier="vent" rect="100,150,8,8" linked="10"/>
  <Item ID="12" name="" identifier="crate" rect="200,150,8,8" linked="13"/>
  <Item ID="13" name="" identifier="intakevent" rect="300,150,8,8" linked="12"/>
  <Item ID="14" name="" identifier="vent" rect="400,150,8,8"/>"#;
    let sim = build(body);
    assert!(vent(&sim, 13).auto_linked);
    let links = sim.world().resource::<ItemLinks>();
    let ids = |e: Entity| -> Vec<Entity> { links.of(e).to_vec() };
    let (g, v1, c, intake, v2) = (
        entity(&sim, 10),
        entity(&sim, 11),
        entity(&sim, 12),
        entity(&sim, 13),
        entity(&sim, 14),
    );
    assert_eq!(
        ids(intake),
        vec![g, v1, v2],
        "matched by tag and identifier"
    );
    assert!(ids(c).is_empty(), "old links removed both ways");
    assert_eq!(ids(g), vec![v1, intake], "appended after the loaded links");
    assert_eq!(ids(v2), vec![intake]);
}

// §13.7, §14.12.
#[test]
fn ballast_neutralisation() {
    // Total volume 2 000 000: B1 120 000, B2 80 000 and a dry hull of
    // 1 800 000 holding 40 000 water.
    let body = r#"<Hull ID="1" rect="0,1000,1800,1000" water="40000"/>
  <Hull ID="2" rect="2000,1000,600,200" water="5000"/>
  <Hull ID="3" rect="3000,1000,400,200" roomname="roomname.ballasttank1" water="7000"/>
  <Hull ID="4" rect="4000,1000,100,100" water="0"/>
  <Item ID="10" name="" identifier="navterminal" rect="10,950,8,8"><Steering NeutralBallastLevel="0.2"/></Item>
  <Item ID="11" name="" identifier="navterminal" rect="20,950,8,8"><Steering NeutralBallastLevel="0.386"/></Item>
  <Item ID="12" name="" identifier="pump" rect="2010,950,8,8" tags="pump,ballast"><Pump FlowPercentage="-100"/></Item>
  <Item ID="13" name="" identifier="pump" rect="3010,950,8,8"><Pump FlowPercentage="50"/></Item>
  <Item ID="14" name="" identifier="lethalpump" rect="4010,950,8,8" tags="ballast"><Pump FlowPercentage="50"/></Item>"#;
    // Hull 4 (10 000) is counted in V: shrink the dry hull to compensate.
    let body = body.replace(r#"rect="0,1000,1800,1000""#, r#"rect="0,1000,1790,1000""#);
    let mut sim = build(&body);
    assert!(sim.neutralize_ballast(0));
    let n = (0.386f32 - 40_000.0 / 2_000_000.0) * 0.9;
    assert!(
        (hull(&sim, 2).water - 120_000.0 * n).abs() < 0.05,
        "{}",
        hull(&sim, 2).water
    );
    assert!((hull(&sim, 3).water - 80_000.0 * n).abs() < 0.05);
    assert_eq!(
        hull(&sim, 4).water,
        0.0,
        "a pump without a panel is ignored"
    );
    assert_eq!(pump(&sim, 12).flow_percentage, 0.0);
    assert_eq!(pump(&sim, 13).flow_percentage, 0.0);
    assert_eq!(pump(&sim, 14).flow_percentage, 50.0);
    // Negative level → 0.
    let body = body.replace(r#"water="40000""#, r#"water="1500000""#);
    let mut sim = build(&body);
    assert!(sim.neutralize_ballast(0));
    assert_eq!(hull(&sim, 2).water, 0.0);

    // Static submarines are skipped.
    let mut sim = build_typed(&body, "Outpost");
    assert!(!sim.neutralize_ballast(0));
    assert_eq!(hull(&sim, 2).water, 5000.0);
}

// §2.3, §14.8: the shared expansion budget stops a chain at the fourth hull
// after the start; a room-to-outside gap at the end is harmless.
#[test]
fn connected_hulls_budget_in_a_chain() {
    let mut body = String::new();
    for k in 0..6 {
        body.push_str(&format!(
            r#"<Hull ID="{}" rect="{},100,100,100"/>"#,
            k + 1,
            k * 100
        ));
    }
    for k in 1..6 {
        body.push_str(&format!(
            r#"<Gap ID="{}" rect="{},90,16,80" horizontal="true"/>"#,
            k + 10,
            k * 100 - 8
        ));
    }
    body.push_str(r#"<Gap ID="16" rect="592,90,16,80" horizontal="true"/>"#);
    body.push_str(
        r#"<Item ID="20" name="" identifier="freegenerator" rect="10,60,8,8" linked="21"/>
  <Item ID="21" name="" identifier="vent" rect="30,60,8,8"/>"#,
    );
    let mut sim = build(&body);
    sim.tick();
    let g = generator(&sim, 20);
    // The vent's own hull and the next four: 5 × 10 000.
    assert_eq!(g.total_volume, 50_000.0);
    assert_eq!(
        g.vents
            .iter()
            .flatten()
            .map(|s| s.volume)
            .collect::<Vec<_>>(),
        vec![50_000.0]
    );
}
