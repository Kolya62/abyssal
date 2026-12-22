// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Docking ports on hand-written fixtures (`docs/specs/docking-port.md`
//! §20): the soft phase and the lock, the docking hulls and gap links, the
//! power bridge, undocking, the signals (`state_out`, `proximity_sensor`,
//! `on_dock`, `on_undock`, the late `on_undock`, the cooldown), a hull
//! creation failure and water flowing between docked subs.

use std::path::PathBuf;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::docking::DockingPortView;
use abyssal_sim::sim::signals::SentSignal;
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

const ITEMS: &str = r#"<Items>
  <Item identifier="hatchport" tags="dock" scale="0.5" linkable="true">
    <Sprite texture="p.png" sourcerect="0,0,256,224"/>
    <DockingPort IsHorizontal="false" DistanceTolerance="64,200" DockedDistance="172"/>
    <PowerTransfer canbeoverloaded="false"/>
    <Wire/>
    <ConnectionPanel>
      <input name="toggle"/><input name="set_state"/><input name="set_active"/>
      <output name="power" maxwires="6"/><output name="state_out"/>
      <output name="proximity_sensor"/><output name="on_dock"/><output name="on_undock"/>
    </ConnectionPanel>
  </Item>
  <Item identifier="hatch" scale="0.5">
    <Sprite texture="h.png" sourcerect="0,0,256,40"/>
    <Door horizontal="true"><Sprite texture="h.png" sourcerect="0,0,256,40"/></Door>
  </Item>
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

/// The upper sub: one hull, a floor hatch with its gap and a docking hatch
/// below it (port centre (0, −100)).
fn upper(port_extra: &str) -> String {
    format!(
        r#"<Submarine name="Upper" gameversion="1.15.40.0">
  <Hull ID="1" rect="-200,100,400,200"/>
  <Item ID="2" name="" identifier="hatch" rect="-64,-90,128,20" linked="3"><Door IsOpen="False"/></Item>
  <Gap ID="3" rect="-64,-98,128,4" horizontal="False"/>
  <Item ID="4" name="" identifier="hatchport" rect="-64,-44,128,112"><DockingPort {port_extra}/></Item>
  <WayPoint ID="5" x="-100" y="-60" spawn="Path" linkedto0="6"/>
  <WayPoint ID="6" x="0" y="-80" spawn="Path" gap="3" linkedto0="5"/>
</Submarine>"#
    )
}

/// The lower sub: the same with the hatch in the ceiling; `port_y` is the
/// centre height of its hatch and port (100: at the hull's top; higher
/// breaks hull creation).
fn lower(port_y: i32) -> String {
    let (door, gap, port) = (port_y + 10, port_y + 2, port_y + 56);
    format!(
        r#"<Submarine name="Lower" gameversion="1.15.40.0">
  <Hull ID="1" rect="-200,100,400,200"/>
  <Item ID="2" name="" identifier="hatch" rect="-64,{door},128,20" linked="3"><Door IsOpen="False"/></Item>
  <Gap ID="3" rect="-64,{gap},128,4" horizontal="False"/>
  <Item ID="4" name="" identifier="hatchport" rect="-64,{port},128,112"/>
  <WayPoint ID="5" x="-100" y="-60" spawn="Path" linkedto0="6"/>
  <WayPoint ID="6" x="0" y="80" spawn="Path" gap="3" linkedto0="5"/>
</Submarine>"#
    )
}

struct Scene {
    sim: Simulation,
    upper: EntityId,
    lower: EntityId,
}

/// Loads both subs; the lower one `gap` px further down than docked.
fn scene(gap: f32, port_extra: &str, port_y: i32) -> Scene {
    let prefabs = prefabs();
    let mut world = World::new();
    let a = Document::parse(&upper(port_extra)).expect("test value");
    let b = Document::parse(&lower(port_y)).expect("test value");
    world
        .load_submarine(&a.root, &prefabs, [0.0; 2])
        .expect("test value");
    // Docked: lower port at −100 − 86.
    world
        .load_submarine(&b.root, &prefabs, [0.0, -186.0 - port_y as f32 - gap])
        .expect("test value");
    let sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let ports = sim.docking_ports();
    assert_eq!(
        ports.len(),
        2,
        "{:?}",
        world
            .submarines
            .iter()
            .map(|s| &s.issues)
            .collect::<Vec<_>>()
    );
    let find = |sub: usize| {
        ports
            .iter()
            .find(|p| p.sub == Some(sub))
            .expect("test value")
            .id
    };
    Scene {
        upper: find(0),
        lower: find(1),
        sim,
    }
}

impl Scene {
    fn port(&self, id: EntityId) -> DockingPortView {
        self.sim.docking_port(id).expect("test value")
    }

    fn lock(&mut self) -> usize {
        for n in 1..=120 {
            self.sim.tick();
            if self.port(self.lower).locked {
                return n;
            }
        }
        panic!("never locked");
    }

    fn log(&mut self) -> Vec<SentSignal> {
        self.sim.take_signal_log()
    }
}

fn sent<'a>(log: &'a [SentSignal], item: EntityId, conn: &str) -> Vec<&'a str> {
    log.iter()
        .filter(|s| s.item == item && s.connection == conn)
        .map(|s| s.value.as_str())
        .collect()
}

#[test]
fn soft_phase_nudges_then_locks_with_hulls() {
    let mut s = scene(30.0, "", 100);
    assert!(s.sim.dock_ports(s.lower, s.upper));
    let p = s.port(s.lower);
    assert!(p.docked && !p.locked && p.owner);
    // The lower port points up (its door is above its hull), the upper down.
    assert_eq!(p.dir, 1);
    assert_eq!(s.port(s.upper).dir, -1);
    assert!(s.port(s.upper).docked && !s.port(s.upper).owner);
    assert_eq!(s.sim.docked_to(0), vec![1]);
    let ticks = s.lock();
    assert!(ticks <= 61, "locks before the 1 s force-lock: {ticks}");
    let a = s
        .sim
        .physics()
        .submarine_world_position(0)
        .expect("test value");
    let b = s
        .sim
        .physics()
        .submarine_world_position(1)
        .expect("test value");
    // The joint brought the ports within 4 px of the docked offset.
    assert!(((a[1] - b[1]) - 286.0).abs() < 4.5, "{a:?} {b:?}");
    let p = s.port(s.lower);
    assert_eq!(p.hulls.len(), 2);
    assert!(p.gap_linked);
    // Lower hull first in the geometry, in the lower sub; upper in sub 0.
    assert_eq!(p.hulls[0].0, 1);
    assert_eq!(p.hulls[1].0, 0);
    // The power bridge: the lower port's wire joins both power outputs.
    let ends = s.sim.power().wire_ends(s.lower).expect("test value");
    assert!(ends[0].is_some() && ends[1].is_some());
    // Undock: everything goes away, the wire is dropped.
    assert!(s.sim.undock_port(s.lower));
    let p = s.port(s.lower);
    assert!(!p.docked && p.partner.is_none() && p.hulls.is_empty() && p.gap.is_none());
    assert!(!s.port(s.upper).docked);
    assert!(s.sim.docked_to(0).is_empty() && s.sim.docked_to(1).is_empty());
    let ends = s.sim.power().wire_ends(s.lower).expect("test value");
    assert!(ends[0].is_none() && ends[1].is_none());
}

#[test]
fn locked_already_at_the_docked_offset_moves_nothing() {
    let mut s = scene(0.0, "", 100);
    s.sim.dock_ports(s.lower, s.upper);
    // d = 0: the first update locks.
    assert_eq!(s.lock(), 1);
    assert_eq!(
        s.sim
            .physics()
            .submarine_world_position(1)
            .expect("test value"),
        [0.0, -286.0]
    );
    // Exact geometry (§8.2): R0 from the lower port's centre line up 43,
    // grown down to the lower hull's top (−186) and up by the mid
    // correction, then expanded by 5.
    let p = s.port(s.lower);
    // World: lower port rect (−64, −130, 128, 112), centre y −186; R0 =
    // (−64, −143, 128, 43); lo = (−186 + 186) + 5 = 5 → h 48; upper R1 =
    // (−64, −100, 128, 43); up = (−100 + 100) + 5 = 5 → (−64, −95, 128, 48);
    // mid = (−143 − −143) + 2 = 2 → R0.h 50, R1 (−64, −97, 128, 50);
    // expand: R0 (−64, −138, 128, 60), R1 (−64, −92, 128, 60).
    assert_eq!(
        p.hulls[0],
        (
            1,
            abyssal_sim::Rect {
                x: -64,
                y: -138 + 286,
                w: 128,
                h: 60
            }
        )
    );
    assert_eq!(
        p.hulls[1],
        (
            0,
            abyssal_sim::Rect {
                x: -64,
                y: -92,
                w: 128,
                h: 60
            }
        )
    );
}

#[test]
fn signals_follow_the_docking_state() {
    let mut s = scene(0.0, "", 100);
    s.sim.set_signal_log(true);
    s.sim.tick();
    let log = s.log();
    // Free ports: state_out 0 and the proximity sensor every tick.
    assert_eq!(sent(&log, s.upper, "state_out"), vec!["0"]);
    assert_eq!(sent(&log, s.upper, "proximity_sensor"), vec!["1"]);
    // A toggle docks (adjacent port within tolerance), the next update
    // locks: on_dock from the owner first, then the partner.
    assert!(s.sim.deliver_signal(s.lower, "toggle", "1"));
    assert!(s.port(s.lower).docked);
    s.sim.tick();
    let log = s.log();
    let docks: Vec<EntityId> = log
        .iter()
        .filter(|x| x.connection == "on_dock")
        .map(|x| x.item)
        .collect();
    assert_eq!(docks, vec![s.lower, s.upper]);
    s.sim.tick();
    let log = s.log();
    assert_eq!(sent(&log, s.lower, "state_out"), vec!["1"]);
    assert_eq!(sent(&log, s.upper, "state_out"), vec!["1"]);
    assert!(sent(&log, s.upper, "proximity_sensor").is_empty());
    // set_state 1 while docked does nothing; set_state 0 undocks after the
    // cooldown has run out.
    for _ in 0..6 {
        s.sim.tick();
    }
    s.log();
    assert!(s.sim.deliver_signal(s.upper, "set_state", "0"));
    let log = s.log();
    assert_eq!(sent(&log, s.upper, "on_undock"), vec!["1"]);
    assert_eq!(sent(&log, s.lower, "on_undock"), vec!["1"]);
    assert!(!s.port(s.upper).docked && !s.port(s.lower).docked);
    // Cooldown 0.1 s: an immediate toggle is ignored.
    s.sim.deliver_signal(s.upper, "toggle", "1");
    assert!(!s.port(s.upper).docked);
    // Unknown connections and a toggle of "0" do nothing.
    for _ in 0..7 {
        s.sim.tick();
    }
    s.sim.deliver_signal(s.upper, "toggle", "0");
    s.sim.deliver_signal(s.upper, "power", "1");
    assert!(!s.port(s.upper).docked);
    s.sim.deliver_signal(s.upper, "set_state", "1");
    assert!(s.port(s.upper).docked);
}

#[test]
fn a_port_saved_docked_reports_a_late_undock() {
    let mut s = scene(400.0, r#"WasDocked="True""#, 100);
    s.sim.set_signal_log(true);
    s.sim.tick();
    let log = s.log();
    assert_eq!(sent(&log, s.upper, "on_undock"), vec!["1"]);
    s.sim.tick();
    let log = s.log();
    assert!(sent(&log, s.upper, "on_undock").is_empty());
    // Too far for the proximity sensor.
    assert_eq!(sent(&log, s.upper, "proximity_sensor"), vec!["0"]);
}

#[test]
fn hull_creation_fails_beyond_100_px_and_the_subs_stay_welded() {
    // The lower hull's top 150 px below its hatch.
    let mut s = scene(0.0, "", 250);
    s.sim.dock_ports(s.lower, s.upper);
    s.lock();
    let p = s.port(s.lower);
    assert!(p.locked && p.hulls.is_empty());
    assert!(
        s.sim
            .docking_messages()
            .iter()
            .any(|m| m.contains("creating hulls")),
        "{:?}",
        s.sim.docking_messages()
    );
}

#[test]
fn water_flows_between_docked_subs_through_open_hatches() {
    let mut s = scene(0.0, "", 100);
    s.sim.dock_ports(s.lower, s.upper);
    s.lock();
    assert!(s.sim.edit_water([0.0, 0.0], 60_000.0));
    s.sim.set_all_doors(true);
    for _ in 0..600 {
        s.sim.tick();
    }
    let snapshot = s.sim.snapshot();
    let lower: f32 = snapshot
        .hulls
        .iter()
        .filter(|h| h.sub == 1)
        .map(|h| h.water)
        .sum();
    assert!(lower > 1000.0, "water reached the lower sub: {lower}");
    // Undocked, the lower hatch's gap is room-to-outside again.
    s.sim.set_all_doors(false);
    for _ in 0..10 {
        s.sim.tick();
    }
    s.sim.undock_port(s.lower);
    let gaps = s.sim.snapshot().gaps;
    assert!(gaps.iter().all(|g| g.links.len() <= 1), "{gaps:?}");
}

/// §10: `set_active` behaves exactly like `set_state`.
#[test]
fn set_active_is_set_state() {
    let mut s = scene(0.0, "", 100);
    assert!(s.sim.deliver_signal(s.upper, "set_active", "1"));
    assert!(s.port(s.upper).docked);
    for _ in 0..7 {
        s.sim.tick();
    }
    assert!(s.port(s.upper).locked);
    // "1" again while docked does nothing; "0" undocks.
    s.sim.deliver_signal(s.upper, "set_active", "1");
    assert!(s.port(s.upper).docked);
    assert!(s.sim.deliver_signal(s.upper, "set_active", "0"));
    assert!(!s.port(s.upper).docked && !s.port(s.lower).docked);
}

/// §8.1 step 7, §12: each docking hull takes an id and frees it at once, so
/// both carry the first free id (reported in the snapshot, so a character
/// in a docking hull is in a hull), and neither occupies it.
#[test]
fn docking_hulls_carry_a_freed_id() {
    let mut s = scene(0.0, "", 100);
    let loaded: Vec<EntityId> = s.sim.snapshot().hulls.iter().map(|h| h.id).collect();
    assert_eq!(loaded.len(), 2);
    s.sim.dock_ports(s.lower, s.upper);
    s.lock();
    let hulls = s.sim.snapshot().hulls;
    assert_eq!(hulls.len(), 4, "{hulls:?}");
    let docking: Vec<&abyssal_sim::sim::HullSnapshot> =
        hulls.iter().filter(|h| !loaded.contains(&h.id)).collect();
    assert_eq!(docking.len(), 2, "{hulls:?}");
    assert_eq!(docking[0].id, docking[1].id, "the same freed id");
    assert_eq!((docking[0].sub, docking[1].sub), (1, 0));
    // Freed: the id is not in the id index…
    assert_eq!(
        s.sim
            .world()
            .resource::<abyssal_sim::sim::EntityIndex>()
            .get(docking[0].id),
        None
    );
    // …but the HUD still finds the hull's oxygen (`character-hud.md`
    // §6.6, audit 2026-12-21).
    assert!(s.sim.hull_oxygen_fraction(docking[0].id).is_some());
}

/// `ai-pathfinding.md` §2.8 (audit D1): a lock links the waypoints of the
/// two hatches, so a path leads from one submarine into the other; the
/// undocking takes the link away.
#[test]
fn docking_links_the_waypoints_of_the_hatches() {
    let mut s = scene(0.0, "", 100);
    let links = |sim: &Simulation| {
        let g = sim.waypoint_graph().expect("graph");
        g.nodes
            .iter()
            .flat_map(|n| n.connections.iter().map(move |&c| (n.sub, c)))
            .filter(|&(sub, c)| g.nodes[c].sub != sub)
            .count()
    };
    assert_eq!(links(&s.sim), 0);
    s.sim.dock_ports(s.lower, s.upper);
    s.lock();
    assert_eq!(links(&s.sim), 2, "both ways");
    assert!(s.sim.undock_port(s.lower));
    for _ in 0..5 {
        s.sim.tick();
    }
    assert_eq!(links(&s.sim), 0);
}

/// D4, D6: nobody stays in a docking tunnel, and its rooms have a name.
#[test]
fn tunnel_rooms_are_named_and_not_to_stay_in() {
    let mut s = scene(0.0, "", 100);
    let loaded: Vec<EntityId> = s.sim.snapshot().hulls.iter().map(|h| h.id).collect();
    s.sim.dock_ports(s.lower, s.upper);
    s.lock();
    let world = s.sim.world();
    let mut tunnel = 0;
    for &h in &world.resource::<abyssal_sim::sim::EntityOrder>().hulls {
        let state = world
            .get::<abyssal_sim::sim::water::HullState>(h)
            .expect("hull");
        let id = world.get::<abyssal_sim::sim::GameId>(h).expect("id").0;
        assert_eq!(state.avoid_staying, !loaded.contains(&id));
        if state.avoid_staying {
            tunnel += 1;
            assert_eq!(s.sim.room_name_key(id), Some("entityname.dockinghatch"));
        }
    }
    assert_eq!(tunnel, 2);
}

/// D5: two submarines that meet shake the view by the difference of their
/// speeds.
#[test]
fn docking_shakes_by_the_speed_of_approach() {
    let mut s = scene(0.0, "", 100);
    s.sim.take_level_camera_shakes();
    s.sim
        .world_mut()
        .resource_mut::<abyssal_sim::sim::Physics>()
        .0
        .set_submarine_velocity(1, abyssal_physics::Vec2::new(0.0, 1.5));
    s.sim.dock_ports(s.lower, s.upper);
    let shakes = s.sim.take_level_camera_shakes();
    assert!(
        shakes.contains(&(0, 1.5)) && shakes.contains(&(1, 1.5)),
        "{shakes:?}"
    );
}
