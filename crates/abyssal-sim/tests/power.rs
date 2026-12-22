// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Electrical power on hand-written fixtures (`docs/specs/power.md` §15).

use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::power::{ConnId, PoweredKind, Role};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

/// Generic test items of §15: SRC, CONS, JB, BAT, RELAY, plus a wire, a
/// distributor and a reactor.
const ITEMS: &str = r#"<Items>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/></Item>
  <Item identifier="src"><Sprite texture="s.png" sourcerect="0,0,8,8"/>
    <PowerTransfer powerconsumption="-100"/>
    <ConnectionPanel><output name="power"/></ConnectionPanel></Item>
  <Item identifier="cons"><Sprite texture="c.png" sourcerect="0,0,8,8"/>
    <Powered isactive="true" powerconsumption="50"/>
    <ConnectionPanel><input name="power_in"/></ConnectionPanel></Item>
  <Item identifier="jb" tags="junctionbox"><Sprite texture="j.png" sourcerect="0,0,8,8"/>
    <PowerTransfer/>
    <LightComponent powerconsumption="1" IsOn="true"/>
    <ConnectionPanel><output name="power"/><output name="power_value_out"/><output name="load_value_out"/></ConnectionPanel>
    <Repairable/></Item>
  <Item identifier="bat"><Sprite texture="b.png" sourcerect="0,0,8,8"/>
    <PowerContainer capacity="10" maxrechargespeed="100" rechargespeed="100" efficiency="0.95"/>
    <ConnectionPanel><input name="power_in"/><output name="power_out"/><output name="charge"/></ConnectionPanel></Item>
  <Item identifier="relay"><Sprite texture="r.png" sourcerect="0,0,8,8"/>
    <RelayComponent canbeoverloaded="false"/>
    <ConnectionPanel><input name="power_in"/><output name="power_out"/><input name="toggle"/><output name="state_out"/></ConnectionPanel></Item>
  <Item identifier="dist" tags="junctionbox"><Sprite texture="d.png" sourcerect="0,0,8,8"/>
    <PowerDistributor canbeoverloaded="false"/>
    <ConnectionPanel><input name="power_in"/><input name="set_supply_ratio_0"/>
      <output name="power_out_0" ispower="true" maxwires="1"/><output name="supply_ratio_out_0"/></ConnectionPanel></Item>
  <Item identifier="reactor"><Sprite texture="x.png" sourcerect="0,0,8,8"/>
    <Reactor/>
    <ConnectionPanel><output name="power_out" maxwires="1"/></ConnectionPanel></Item>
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

/// One fixture item: file id, identifier, extra component elements and the
/// saved links of each connection (by panel index) as `(wire id, end)`.
struct Part<'a> {
    id: u16,
    identifier: &'a str,
    components: &'a str,
    links: &'a [&'a [(u16, u8)]],
}

fn part<'a>(id: u16, identifier: &'a str, links: &'a [&'a [(u16, u8)]]) -> Part<'a> {
    Part {
        id,
        identifier,
        components: "",
        links,
    }
}

/// Builds a sub: hull id 1, the parts, then one wire item per wire id used.
fn build(parts: &[Part<'_>]) -> Simulation {
    let mut body = String::from(r#"<Hull ID="1" rect="-500,500,1000,1000"/>"#);
    let mut wires: Vec<u16> = Vec::new();
    for p in parts {
        let mut panel = String::from("<ConnectionPanel>");
        for links in p.links {
            panel.push_str("<input name=\"x\">");
            for &(w, end) in *links {
                panel.push_str(&format!(r#"<link w="{w}" i="{end}"/>"#));
                if !wires.contains(&w) {
                    wires.push(w);
                }
            }
            panel.push_str("</input>");
        }
        panel.push_str("</ConnectionPanel>");
        body.push_str(&format!(
            r#"<Item ID="{}" name="" identifier="{}" rect="0,0,8,8">{}{}</Item>"#,
            p.id, p.identifier, p.components, panel
        ));
    }
    wires.sort_unstable();
    for w in wires {
        body.push_str(&format!(
            r#"<Item ID="{w}" name="" identifier="wire" rect="0,0,4,4"><Wire nodes=""/></Item>"#
        ));
    }
    let xml = format!(r#"<Submarine name="Power" gameversion="1.15.40.0">{body}</Submarine>"#);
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
    sim
}

fn conn(sim: &Simulation, id: u16, name: &str) -> ConnId {
    sim.power()
        .connection_named(EntityId(id), name)
        .unwrap_or_else(|| panic!("item {id} has no connection {name}"))
}

fn grid_voltage(sim: &Simulation, id: u16, name: &str) -> Option<f32> {
    sim.power().grid_of(conn(sim, id, name)).map(|g| g.voltage)
}

fn grid_load(sim: &Simulation, id: u16, name: &str) -> f32 {
    sim.power()
        .grid_of(conn(sim, id, name))
        .map_or(f32::NAN, |g| g.load)
}

fn battery(sim: &Simulation, id: u16) -> abyssal_sim::sim::power::Battery {
    match &sim
        .power()
        .first_device(EntityId(id))
        .expect("battery")
        .role
    {
        Role::Battery(b) => b.clone(),
        other => panic!("not a battery: {other:?}"),
    }
}

fn relay(sim: &Simulation, id: u16) -> (f32, f32, f32) {
    let d = sim.power().first_device(EntityId(id)).expect("relay");
    match &d.role {
        Role::Relay(t, r) => (d.curr_consumption, -t.transfer_load, r.buffer),
        other => panic!("not a relay: {other:?}"),
    }
}

/// Relative closeness for single-precision expectations printed with
/// 7–8 significant digits.
fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 2e-6 * b.abs().max(1.0)
}

#[track_caller]
fn assert_close(a: f32, b: f32) {
    assert!(close(a, b), "{a} != {b}");
}

#[test]
fn runtime_ids_match_the_fixture_ids() {
    let sim = build(&[part(2, "src", &[&[(3, 0)]]), part(4, "cons", &[&[(3, 1)]])]);
    let net = sim.power();
    assert_eq!(net.items().len(), 2);
    assert_eq!(net.items()[0].id, EntityId(2));
    assert_eq!(net.wires().len(), 1);
    assert_eq!(net.wires()[0].id, EntityId(3));
}

/// §15.1: SRC → JB → CONS(50), CONS(30); switching, overvoltage, breaking.
#[test]
fn one_source_two_consumers() {
    let mut sim = build(&[
        part(2, "src", &[&[(10, 0)]]),
        part(3, "jb", &[&[(10, 1), (11, 0), (12, 0)]]),
        part(4, "cons", &[&[(11, 1)]]),
        Part {
            components: r#"<Powered PowerConsumption="30" IsActive="True"/>"#,
            ..part(5, "cons", &[&[(12, 1)]])
        },
    ]);
    sim.tick();
    assert_eq!(sim.power().grid_count(), 1);
    let grid = sim.power().grids()[0].clone();
    let members: Vec<EntityId> = grid
        .connections
        .iter()
        .filter_map(|&c| sim.power().connection_item(c))
        .collect();
    // Flood fill from SRC.power, LIFO over JB's recipients.
    assert_eq!(
        members,
        vec![EntityId(2), EntityId(3), EntityId(5), EntityId(4)]
    );
    assert_eq!((grid.load, grid.power, grid.voltage), (80.0, 100.0, 1.25));
    for id in [4, 5] {
        assert!(
            sim.power()
                .first_device(EntityId(id))
                .expect("cons")
                .on_active
        );
    }
    // CONS(30) off → 2.0, not overloaded (2 > 2 is false).
    sim.power_mut().set_active(EntityId(5), 0, false);
    for _ in 0..400 {
        sim.tick();
    }
    // Saved connection names are not used (matched by index).
    assert!(sim.power().connection_named(EntityId(4), "x").is_none());
    assert_eq!(grid_voltage(&sim, 4, "power_in"), Some(2.0));
    let jb = |sim: &Simulation| match &sim.power().first_device(EntityId(3)).expect("jb").role {
        Role::Transfer(t) => t.overload,
        _ => panic!(),
    };
    assert!(!jb(&sim));
    // CONS(50) → 40: 2.5, overloaded after the first 5 s; it breaks.
    if let Some(d) = sim.power_mut().device_of_mut(EntityId(4), 0) {
        d.power_consumption = 40.0;
    }
    sim.tick();
    assert_eq!(grid_voltage(&sim, 4, "power_in"), Some(2.5));
    assert!(jb(&sim));
    let jb_condition = |sim: &Simulation| {
        sim.power()
            .items()
            .iter()
            .find(|i| i.id == EntityId(3))
            .map_or(f32::NAN, |i| i.condition)
    };
    let mut broke = None;
    let mut first_drop = None;
    for t in 0..60 * 600 {
        let before = jb_condition(&sim);
        sim.tick();
        let after = jb_condition(&sim);
        if first_drop.is_none() && after < before {
            first_drop = Some(before - after);
        }
        if after <= 0.0 {
            broke = Some(t);
            break;
        }
    }
    assert!(broke.is_some(), "the junction box never broke");
    // dt × [10, 500) × lerp(5, 1, 1) at full condition.
    let drop = first_drop.expect("damage");
    assert!((10.0 / 60.0 - 1e-5..500.0 / 60.0).contains(&drop), "{drop}");
    // Next tick: all links through JB are invalid. The consumers still have
    // a recipient (JB), so the incremental rebuild gives each a lone grid
    // with no power (§3.4; §15.1 says "no grid", see power.md §16).
    sim.tick();
    assert_eq!(grid_voltage(&sim, 4, "power_in"), Some(0.0));
    assert_eq!(grid_voltage(&sim, 5, "power_in"), Some(0.0));
    let net = sim.power();
    let lone = net.grid_of(conn(&sim, 4, "power_in")).expect("grid");
    assert_eq!(lone.connections.len(), 1);
    assert_eq!(lone.load, 40.0);
    // The source sits alone on its own grid: overvolted at 1000.
    assert_eq!(grid_voltage(&sim, 2, "power"), Some(1000.0));
}

/// §15.1: min voltage 0.625 at voltage 0.625 has power (≥) but does not
/// apply OnActive (>).
#[test]
fn min_voltage_boundary() {
    let mut sim = build(&[
        part(2, "src", &[&[(10, 0)]]),
        Part {
            components: r#"<Powered PowerConsumption="160" MinVoltage="0.625" IsActive="True"/>"#,
            ..part(3, "cons", &[&[(10, 1)]])
        },
    ]);
    sim.tick();
    let net = sim.power();
    let d = net.first_device(EntityId(3)).expect("cons");
    assert_eq!(net.voltage(d), 0.625);
    assert!(net.has_power(d));
    assert!(!d.on_active);
}

/// §15.2: SRC → BAT(cap 10, rate 100), output unwired.
#[test]
fn battery_charging() {
    let mut sim = build(&[part(2, "src", &[&[(10, 0)]]), part(3, "bat", &[&[(10, 1)]])]);
    let mut charges = Vec::new();
    let mut draws = Vec::new();
    let mut volts = Vec::new();
    for _ in 0..381 {
        sim.tick();
        charges.push(battery(&sim, 3).charge());
        draws.push(
            sim.power()
                .first_device(EntityId(3))
                .expect("bat")
                .curr_consumption,
        );
        volts.push(grid_voltage(&sim, 3, "power_in").expect("grid"));
    }
    assert_close(charges[0], 0.026_388_89);
    assert_close(charges[1], 0.052_777_78);
    assert_close(charges[59], 1.583_333_1);
    assert_close(charges[341], 9.025_043_5);
    assert_eq!((draws[0], volts[0]), (100.0, 1.0));
    assert_close(draws[342], 97.495_65);
    assert_close(volts[342], 1.025_686_7);
    assert_close(charges[342], 9.051_433);
    assert_eq!(charges[378], 10.0);
    assert_close(draws[378], 2.494_812);
    assert_close(volts[378], 40.083_18);
    assert!(charges[377] < 10.0);
    assert_eq!((draws[379], volts[379]), (0.0, 1000.0));
    assert_eq!((draws[380], volts[380]), (0.0, 1000.0));
}

/// §15.3: BAT(cap 100, out 60) charged → CONS(30).
#[test]
fn battery_discharging() {
    let prefab_charge = r#"<PowerContainer Capacity="100" MaxOutPut="60" Charge="100"/>"#;
    let run = |components: &str, ticks: usize| {
        let mut sim = build(&[
            Part {
                components,
                ..part(2, "bat", &[&[], &[(10, 0)]])
            },
            Part {
                components: r#"<Powered PowerConsumption="30" IsActive="True"/>"#,
                ..part(3, "cons", &[&[(10, 1)]])
            },
        ]);
        let mut out = Vec::new();
        for _ in 0..ticks {
            sim.tick();
            out.push((
                battery(&sim, 2).current_output,
                grid_voltage(&sim, 3, "power_in").expect("grid"),
                battery(&sim, 2).charge(),
            ));
        }
        out
    };
    // Charge only in the instance element: previous charge comes from the
    // prefab (0), so the first tick outputs nothing.
    let r = run(prefab_charge, 60);
    assert_eq!((r[0].0, r[0].1), (0.0, 0.0));
    assert_eq!((r[1].0, r[1].1), (30.0, 1.0));
    // From the second tick on it matches the "also in the prefab" case one
    // tick later.
    assert_close(r[1].2, 99.991_67);
    assert_close(r[2].2, 99.983_34);
    // Low charge: 5 % → max output 30, 2 % → 12 (voltage 0.4).
    let r = run(
        r#"<PowerContainer Capacity="100" MaxOutPut="60" Charge="5"/>"#,
        2,
    );
    assert_eq!((r[1].0, r[1].1), (30.0, 1.0));
    let r = run(
        r#"<PowerContainer Capacity="100" MaxOutPut="60" Charge="2"/>"#,
        2,
    );
    assert_close(r[1].0, 12.0);
    assert_close(r[1].1, 0.4);
}

/// §15.4: BAT → RELAY → CONS(50).
#[test]
fn relay_fed_by_a_battery() {
    let mut sim = build(&[
        Part {
            components: r#"<PowerContainer Capacity="1000" MaxOutPut="1000" Charge="1000"/>"#,
            ..part(2, "bat", &[&[], &[(10, 0)]])
        },
        part(3, "relay", &[&[(10, 1)], &[(11, 0)]]),
        part(4, "cons", &[&[(11, 1)]]),
    ]);
    // The prefab has no charge: give the battery its charge as if from the
    // prefab, so it can output from tick 1 (§6.3).
    {
        let mut net = sim.power_mut();
        if let Some(d) = net.device_of_mut(EntityId(2), 0)
            && let Role::Battery(b) = &mut d.role
        {
            b.prev_charge = b.charge();
        }
    }
    let expected = [
        (0.001, 0.0, 2000.0),
        (0.001, 50.0, 1950.001),
        (31.060_104, 50.0, 1931.061),
        (46.045_193, 50.0, 1_927.106_2),
        (49.974_056, 50.0, 1_927.080_2),
    ];
    for (tick, &(draw, out, buffer)) in expected.iter().enumerate() {
        sim.tick();
        let (d, o, b) = relay(&sim, 3);
        assert!(
            close(d, draw) && close(o, out) && close(b, buffer),
            "tick {}: ({d}, {o}, {b}) != ({draw}, {out}, {buffer})",
            tick + 1
        );
        if tick >= 1 {
            assert_eq!(grid_voltage(&sim, 3, "power_in"), Some(1.0));
            assert_eq!(grid_voltage(&sim, 4, "power_in"), Some(1.0));
        }
    }
    for _ in 0..600 {
        sim.tick();
    }
    let (d, o, b) = relay(&sim, 3);
    assert!((d - 50.0).abs() < 0.01 && o == 50.0, "{d} {o}");
    assert!((b - (3000.0 - 1_150_000f32.sqrt())).abs() < 0.05, "{b}");
}

/// §15.5: SRC (100) → RELAY → CONS(50): overvoltage passes through.
#[test]
fn relay_passes_overvoltage() {
    let mut sim = build(&[
        part(2, "src", &[&[(10, 0)]]),
        part(3, "relay", &[&[(10, 1)], &[(11, 0)]]),
        part(4, "cons", &[&[(11, 1)]]),
    ]);
    sim.tick();
    let (d, o, b) = relay(&sim, 3);
    assert_eq!((d, o), (0.001, 0.0));
    assert_eq!(grid_voltage(&sim, 3, "power_in"), Some(1000.0));
    assert!((b - 1927.62).abs() < 0.01, "{b}");
    sim.tick();
    let (d, o, _) = relay(&sim, 3);
    assert!((d - 45.4546).abs() < 1e-3, "{d}");
    assert!((grid_voltage(&sim, 3, "power_in").expect("in") - 2.2).abs() < 1e-3);
    assert_eq!(o, 1000.0);
    assert_eq!(grid_voltage(&sim, 4, "power_in"), Some(20.0));
    sim.tick();
    let (d, o, _) = relay(&sim, 3);
    assert!((d - 49.5868).abs() < 1e-3, "{d}");
    assert!((o - 109.9748).abs() < 1e-2, "{o}");
    assert!((grid_voltage(&sim, 4, "power_in").expect("out") - 2.1995).abs() < 1e-3);
    for _ in 0..20 {
        sim.tick();
    }
    let vin = grid_voltage(&sim, 3, "power_in").expect("in");
    let vout = grid_voltage(&sim, 4, "power_in").expect("out");
    assert!(
        (vin - 2.0).abs() < 0.01 && (vout - 2.0).abs() < 0.01,
        "{vin} {vout}"
    );
}

/// §15.6: reactor, relay and battery on one grid with a 300 kW load: the
/// reactor supplies first, the relay group sees the power so far, the
/// battery gives the rest.
#[test]
fn source_priorities() {
    let mut sim = build(&[
        // Range (0, 200, P) at turbine 1, temperature 100, P = 10 000.
        // The reactor model runs now (reactor.md): the turbine target keeps
        // t at 1, and without fuel T falls 10/s, staying above 50 (full
        // temperature factor) for the 30 ticks.
        Part {
            components: r#"<Reactor MaxPowerOutput="10000" TurbineOutput="1" TargetTurbineOutput="1" Temperature="100" PowerOn="True"/>"#,
            ..part(2, "reactor", &[&[(10, 0)]])
        },
        part(3, "src", &[&[(14, 0)]]),
        part(4, "relay", &[&[(14, 1)], &[(11, 0)]]),
        Part {
            components: r#"<PowerContainer Capacity="1000" MaxOutPut="1000" Charge="1000"/>"#,
            ..part(5, "bat", &[&[], &[(12, 0)]])
        },
        Part {
            components: r#"<Powered PowerConsumption="300" IsActive="True"/>"#,
            ..part(6, "cons", &[&[(13, 1)]])
        },
        part(7, "jb", &[&[(10, 1), (11, 1), (12, 1), (13, 0)]]),
    ]);
    for _ in 0..30 {
        sim.tick();
    }
    let net = sim.power();
    let reactor = net.first_device(EntityId(2)).expect("reactor");
    let reactor_out = -reactor.curr_consumption;
    assert_eq!(reactor_out, 200.0);
    let (_, relay_out, _) = relay(&sim, 4);
    let bat = battery(&sim, 5);
    // The relay group sees the reactor's 200 kW as the power so far; the
    // battery group covers only what is still missing.
    let total = reactor_out + relay_out + bat.current_output;
    let grid = net.grid_of(conn(&sim, 6, "power_in")).expect("grid");
    assert_close(grid.power, total);
    assert_eq!(grid.load, 300.0);
    if relay_out >= 100.0 {
        assert_eq!(bat.current_output, 0.0);
    } else {
        assert_close(bat.current_output, 100.0 - relay_out);
    }
}

/// §15.7: grid building cases.
#[test]
fn grid_building() {
    // Two inputs directly: no common grid (each has a recipient, so each
    // gets a lone grid, §3.3). Via JB: one grid.
    let mut sim = build(&[
        part(2, "cons", &[&[(10, 0)]]),
        part(3, "cons", &[&[(10, 1)]]),
    ]);
    sim.tick();
    let separate = |sim: &Simulation, a: u16, an: &str, b: u16, bn: &str| {
        let ga = sim.power().grid_of(conn(sim, a, an)).map(|g| g.id);
        let gb = sim.power().grid_of(conn(sim, b, bn)).map(|g| g.id);
        ga.is_some() && gb.is_some() && ga != gb
    };
    assert_eq!(sim.power().grid_count(), 2);
    assert!(separate(&sim, 2, "power_in", 3, "power_in"));
    let mut sim = build(&[
        part(2, "cons", &[&[(10, 0)]]),
        part(3, "jb", &[&[(10, 1), (11, 0)]]),
        part(4, "cons", &[&[(11, 1)]]),
    ]);
    sim.tick();
    assert_eq!(sim.power().grid_count(), 1);
    assert_eq!(sim.power().grids()[0].connections.len(), 3);
    // Two outputs directly: none. Output → input: one grid.
    let mut sim = build(&[part(2, "src", &[&[(10, 0)]]), part(3, "src", &[&[(10, 1)]])]);
    sim.tick();
    assert!(separate(&sim, 2, "power", 3, "power"));
    let mut sim = build(&[
        part(2, "src", &[&[(10, 0)]]),
        part(3, "cons", &[&[(10, 1)]]),
    ]);
    sim.tick();
    assert_eq!(sim.power().grid_count(), 1);
    // A device alone (no recipients) has no grid.
    let mut sim = build(&[part(2, "cons", &[&[]])]);
    sim.tick();
    assert_eq!(sim.power().grid_count(), 0);
    // Battery in and out on one JB: one grid with both connections.
    let mut sim = build(&[
        part(2, "src", &[&[(10, 0)]]),
        part(3, "jb", &[&[(10, 1), (11, 0), (12, 0)]]),
        part(4, "bat", &[&[(11, 1)], &[(12, 1)]]),
    ]);
    sim.tick();
    assert_eq!(sim.power().grid_count(), 1);
    assert_eq!(
        sim.power().grid_of(conn(&sim, 4, "power_in")).map(|g| g.id),
        sim.power()
            .grid_of(conn(&sim, 4, "power_out"))
            .map(|g| g.id)
    );
    // Relay output wired back into its input grid: no output.
    let mut sim = build(&[
        part(2, "src", &[&[(10, 0)]]),
        part(3, "jb", &[&[(10, 1), (11, 0), (12, 0), (13, 0)]]),
        part(4, "relay", &[&[(11, 1)], &[(12, 1)]]),
        part(5, "cons", &[&[(13, 1)]]),
    ]);
    for _ in 0..10 {
        sim.tick();
    }
    assert_eq!(relay(&sim, 4).1, 0.0, "short circuit");
}

/// §15.7, §15.8: breaking splits, repairing rejoins, only changed
/// connections rebuild, and freed registry slots are reused last-freed
/// first.
#[test]
fn incremental_rebuild_and_registry_order() {
    let mut sim = build(&[
        part(2, "src", &[&[(20, 0)]]),
        part(3, "cons", &[&[(20, 1)]]),
        part(4, "src", &[&[(21, 0)]]),
        part(5, "cons", &[&[(21, 1)]]),
        part(6, "src", &[&[(22, 0)]]),
        part(7, "cons", &[&[(22, 1)]]),
    ]);
    sim.tick();
    let order = |sim: &Simulation| -> Vec<(u32, Vec<u16>)> {
        sim.power()
            .grids()
            .iter()
            .map(|g| {
                (
                    g.id,
                    g.connections
                        .iter()
                        .filter_map(|&c| sim.power().connection_item(c))
                        .map(|id| id.0)
                        .collect(),
                )
            })
            .collect()
    };
    let first = order(&sim);
    assert_eq!(
        first.iter().map(|g| g.1.clone()).collect::<Vec<_>>(),
        vec![vec![2, 3], vec![4, 5], vec![6, 7]]
    );
    // Break the middle source: its consumer keeps a lone grid in the freed
    // slot (it still has a recipient, the link is just invalid).
    assert!(sim.set_item_condition(EntityId(4), 0.0));
    sim.tick();
    let o = order(&sim);
    assert_eq!(o[0], first[0], "untouched grids keep their identity");
    assert_eq!(o[2], first[2]);
    assert_eq!(o[1].1, vec![5]);
    assert_eq!(grid_voltage(&sim, 5, "power_in"), Some(0.0));
    // Repair: rejoined in the same slot.
    assert!(sim.set_item_condition(EntityId(4), 100.0));
    sim.tick();
    let o = order(&sim);
    assert_eq!(o[1].1, vec![4, 5]);
    assert_eq!(grid_voltage(&sim, 5, "power_in"), Some(2.0));
    // The repaired junction-box-like source flags its connections again in
    // its first update after the repair (§3.5); let that rebuild happen.
    sim.tick();
    assert_eq!(order(&sim)[1].1, vec![4, 5]);
    // Break the first and the last source in one tick: slots 0 then 2 are
    // freed; the first new grid takes slot 2, the second slot 0.
    sim.set_item_condition(EntityId(2), 0.0);
    sim.set_item_condition(EntityId(6), 0.0);
    sim.tick();
    let o = order(&sim);
    assert_eq!(
        o.iter().map(|g| g.1.clone()).collect::<Vec<_>>(),
        vec![vec![7], vec![4, 5], vec![3]]
    );
}

/// Runtime rewiring through the incremental API (§3.5).
#[test]
fn rewiring_at_runtime() {
    let mut sim = build(&[
        part(2, "src", &[&[(5, 0)]]),
        part(3, "cons", &[&[(5, 1)]]),
        part(4, "cons", &[&[(6, 0)]]),
    ]);
    sim.tick();
    assert_eq!(sim.power().grid_count(), 1);
    assert_eq!(grid_voltage(&sim, 4, "power_in"), None);
    // Move wire 5's consumer end from item 3 to item 4 (contiguous fixture
    // ids keep their value after remapping).
    sim.power_mut()
        .disconnect_wire(EntityId(5), 1)
        .expect("disconnect");
    sim.power_mut()
        .connect_wire(EntityId(5), 1, EntityId(4), 0)
        .expect("connect");
    sim.tick();
    assert_eq!(grid_voltage(&sim, 3, "power_in"), None);
    assert_eq!(grid_voltage(&sim, 4, "power_in"), Some(2.0));
}

/// §9: a distributor feeds its output grid with load × ratio × input
/// voltage.
#[test]
fn distributor_output() {
    let mut sim = build(&[
        part(2, "src", &[&[(10, 0)]]),
        part(3, "dist", &[&[(10, 1)], &[], &[(11, 0)], &[]]),
        part(4, "cons", &[&[(11, 1)]]),
    ]);
    sim.tick();
    // Tick 1: no group load yet → input unloaded (1000), output overvolted.
    assert_eq!(grid_voltage(&sim, 3, "power_in"), Some(1000.0));
    sim.tick();
    assert_eq!(grid_voltage(&sim, 3, "power_in"), Some(2.0));
    assert_eq!(grid_voltage(&sim, 4, "power_in"), Some(2.0));
    assert_eq!(grid_load(&sim, 3, "power_in"), 50.0);
    sim.power_mut()
        .receive_signal(EntityId(3), "set_supply_ratio_0", "50");
    sim.tick();
    assert_eq!(grid_load(&sim, 3, "power_in"), 25.0);
    let ratio: Vec<_> = sim
        .power()
        .signals
        .iter()
        .filter(|s| s.connection == "supply_ratio_out_0")
        .map(|s| s.value.clone())
        .collect();
    assert_eq!(ratio, vec!["50".to_owned()]);
    // A broken one ignores the signal: repaired, it has the old ratio.
    sim.set_item_condition(EntityId(3), 0.0);
    sim.power_mut()
        .receive_signal(EntityId(3), "set_supply_ratio_0", "90");
    sim.set_item_condition(EntityId(3), 100.0);
    for _ in 0..3 {
        sim.tick();
    }
    assert_eq!(grid_load(&sim, 3, "power_in"), 25.0);
}

/// §12 signals reach the outbox; the snapshot exposes voltages and charge.
#[test]
fn signals_and_snapshot() {
    let mut sim = build(&[
        part(2, "src", &[&[(10, 0)]]),
        part(3, "jb", &[&[(10, 1), (11, 0)], &[], &[]]),
        part(4, "bat", &[&[(11, 1)], &[], &[]]),
    ]);
    sim.tick();
    let values: Vec<(u16, String, String)> = sim
        .power()
        .signals
        .iter()
        .map(|s| (s.item.0, s.connection.clone(), s.value.clone()))
        .collect();
    assert!(values.contains(&(3, "power_value_out".into(), "100".into())));
    assert!(values.contains(&(3, "load_value_out".into(), "100".into())));
    assert!(values.contains(&(4, "charge".into(), "0".into())));
    let snapshot = sim.snapshot();
    let bat = snapshot
        .powered
        .iter()
        .find(|p| p.id == EntityId(4))
        .expect("battery");
    assert_eq!(bat.kind, PoweredKind::Battery);
    assert_eq!(bat.voltage, 1.0);
    assert_eq!(bat.charge.map(|c| c.1), Some(10.0));
    // The junction box's light lists the `power` output and sees its grid.
    let light = snapshot
        .powered
        .iter()
        .find(|p| p.id == EntityId(3) && p.component == 1)
        .expect("light");
    assert_eq!(light.voltage, 1.0);
}
