// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The state of item components between two simulations: what the server has, the client shows; what
//! the client's player wants, the server does or refuses
//! (`docs/specs/net-client-simulation.md`, "Item components"; `docs/specs/net-entity-events.md` §13).

mod walker;

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_net::bridge::components::*;
use abyssal_net::circuit_box::BoxWish;
use abyssal_net::codec::{Int, Quant};
use abyssal_net::item_events::*;
use abyssal_net::{BitReader, BitWriter};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::net::{NetAction, NetRole};
use abyssal_sim::sim::repair::RepairAction;
use abyssal_sim::sim::signals::logic::Logic;
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;

const ITEMS: &str = r#"<Items>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/><Holdable slots="Any,RightHand,LeftHand"/></Item>
  <Item identifier="door"><Sprite texture="d.png" sourcerect="0,0,24,208"/>
    <Door canbeselected="true" canbepicked="true" PickingTime="0.5"><Sprite texture="d.png" sourcerect="0,0,24,208"/></Door>
    <ConnectionPanel><input name="toggle"/><input name="set_state"/><output name="state_out"/></ConnectionPanel></Item>
  <Item identifier="pump"><Sprite texture="p.png" sourcerect="0,0,64,64"/>
    <Pump canbeselected="true" maxflow="500" powerconsumption="60"/>
    <ConnectionPanel canbeselected="true"><input name="power_in"/><input name="set_speed"/></ConnectionPanel></Item>
  <Item identifier="engine"><Sprite texture="e.png" sourcerect="0,0,64,64"/>
    <Engine canbeselected="true" maxforce="100"/></Item>
  <Item identifier="terminal"><Sprite texture="n.png" sourcerect="0,0,64,64"/>
    <Steering canbeselected="true"/><Sonar canbeselected="true"/>
    <ConnectionPanel><output name="toggle_docking"/></ConnectionPanel></Item>
  <Item identifier="reactor"><Sprite texture="r.png" sourcerect="0,0,64,64"/>
    <Reactor canbeselected="true" maxpoweroutput="1000"/><ItemContainer capacity="2"/></Item>
  <Item identifier="battery"><Sprite texture="b.png" sourcerect="0,0,64,64"/>
    <PowerContainer canbeselected="true" capacity="1000" maxrechargespeed="500"/></Item>
  <Item identifier="relay"><Sprite texture="y.png" sourcerect="0,0,16,16"/>
    <RelayComponent/><ConnectionPanel><input name="power_in"/><output name="power_out"/><input name="toggle"/></ConnectionPanel></Item>
  <Item identifier="lamp"><Sprite texture="l.png" sourcerect="0,0,16,16"/>
    <LightComponent range="200" powerconsumption="5"/><LightComponent range="100" ison="true"/></Item>
  <Item identifier="fixable"><Sprite texture="x.png" sourcerect="0,0,32,32"/>
    <Repairable canbeselected="true" mindeteriorationdelay="100" maxdeteriorationdelay="100" repairthreshold="80"/></Item>
  <Item identifier="switches"><Sprite texture="s.png" sourcerect="0,0,32,32"/>
    <CustomInterface canbeselected="true">
      <Button text="press" connection="signal_out1"/><TickBox text="tick" connection="signal_out2"/><TextBox text="type"/>
    </CustomInterface>
    <ConnectionPanel><output name="signal_out1"/><output name="signal_out2"/></ConnectionPanel></Item>
  <Item identifier="radio"><Sprite texture="s.png" sourcerect="0,0,16,16"/><WifiComponent canbeselected="true"/>
    <ConnectionPanel><input name="signal_in"/></ConnectionPanel></Item>
  <Item identifier="memory"><Sprite texture="s.png" sourcerect="0,0,16,16"/><MemoryComponent/>
    <ConnectionPanel><input name="signal_in"/><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="label"><Sprite texture="s.png" sourcerect="0,0,16,16"/><ItemLabel text="old"/></Item>
  <Item identifier="console"><Sprite texture="s.png" sourcerect="0,0,16,16"/><Terminal canbeselected="true"/>
    <ConnectionPanel><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="chair"><Sprite texture="c.png" sourcerect="0,0,32,64"/>
    <Controller canbeselected="true" istoggle="true"/>
    <ConnectionPanel><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="fab" tags="fabricator"><Sprite texture="f.png" sourcerect="0,0,64,64"/>
    <Fabricator canbeselected="true" powerconsumption="0"/><ItemContainer capacity="5"/><ItemContainer capacity="1"/></Item>
  <Item identifier="decon" tags="deconstructor"><Sprite texture="f.png" sourcerect="0,0,64,64"/>
    <Deconstructor canbeselected="true" powerconsumption="0"/><ItemContainer capacity="3"/><ItemContainer capacity="5"/></Item>
  <Item identifier="ingot" tags="material" maxstacksize="8"><Sprite texture="a.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/>
    <Deconstruct time="10"><Item identifier="ingot"/></Deconstruct></Item>
  <Item identifier="plate" maxstacksize="8"><Sprite texture="t.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/>
    <Fabricate suitablefabricators="fabricator" requiredtime="10"><RequiredItem identifier="ingot"/></Fabricate></Item>
  <Item identifier="bracket"><Sprite texture="k.png" sourcerect="0,0,16,16"/><Body width="16" height="16" density="10"/>
    <Holdable attachable="true" slots="Any,RightHand,LeftHand" pickingtime="1"/></Item>
</Items>"#;

/// The items of the room, a hundred pixels apart; the first has the id 3.
const ROOM: [&str; 22] = [
    "door", "pump", "engine", "terminal", "reactor", "battery", "relay", "lamp", "fixable",
    "switches", "radio", "memory", "label", "console", "chair", "fab", "decon", "wire", "wire",
    "bracket", "relay", "memory",
];

fn id(name: &str) -> EntityId {
    let n = ROOM.iter().position(|i| *i == name).expect("in the room");
    EntityId(3 + n as u16)
}

const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" body="true" width="16" height="16"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
</prefabs>"#;

struct Room {
    sim: Simulation,
    prefabs: Arc<MapPrefabs>,
}

fn prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let docs = [
        (STRUCTURES, PrefabKind::Structure),
        (ITEMS, PrefabKind::Item),
    ]
    .map(|(x, kind)| {
        let doc: &'static Document = Box::leak(Box::new(Document::parse(x).expect("xml")));
        PrefabFile {
            root: &doc.root,
            priority: 0,
            package: "Test",
            folder: String::new(),
            resolve: &none,
            kind,
        }
    });
    let prefabs = MapPrefabs::build(&docs);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

fn room(role: NetRole) -> Room {
    let prefabs = prefabs();
    let mut body = String::from(
        r#"<Hull ID="1" rect="-1500,200,3000,400"/><Structure ID="2" name="" identifier="wall" rect="-1516,-200,3032,32"/>"#,
    );
    for (n, name) in ROOM.iter().enumerate() {
        let (item, x) = (n + 3, -1200 + 100 * n as i32);
        body.push_str(&format!(
            r#"<Item ID="{item}" name="" identifier="{name}" rect="{x},-90,32,64"/>"#
        ));
    }
    let xml = format!(r#"<Submarine name="Room" gameversion="1.15.40.0">{body}</Submarine>"#);
    let doc = Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    sim.set_net_role(role);
    Room {
        sim,
        prefabs: Arc::new(prefabs),
    }
}

/// A client makes nothing by itself: here it does what the server would have told it.
fn as_told<T>(sim: &mut Simulation, f: impl FnOnce(&mut Simulation) -> T) -> T {
    let role = sim.net_role();
    sim.set_net_role(NetRole::Alone);
    let made = f(sim);
    sim.set_net_role(role);
    made
}

impl Room {
    fn layout(&self, item: EntityId) -> ItemLayout {
        let name = ROOM[usize::from(item.0) - 3];
        let prefab = self.prefabs.item(name).expect("prefab");
        ItemLayout::from_prefab(&self.prefabs.items[prefab])
    }

    /// The first component of a kind, by a look at its name.
    fn part(&self, item: EntityId, is: impl Fn(&ComponentKind) -> bool) -> (usize, ComponentKind) {
        let all = self.layout(item).components;
        let k = all.iter().position(is).expect("the component");
        (k, all[k].clone())
    }

    fn state(&self, item: EntityId, k: usize, kind: &ComponentKind) -> ComponentState {
        component_state(&self.sim, item, k, kind).expect("a state")
    }

    /// Everybody stands at `x`, settled.
    fn walker(&mut self, x: f32) -> EntityId {
        let chars = walker::characters();
        let ch = as_told(&mut self.sim, |s| {
            s.spawn_character(&chars, "Walker", [x, -85.0])
        })
        .expect("spawn");
        assert!(self.sim.create_character_inventory(&chars, ch, ""));
        assert!(
            self.sim
                .set_character_input(ch, Some(MovementInput::default()))
        );
        for _ in 0..60 {
            self.sim.tick();
        }
        ch
    }

    /// Where an item is.
    fn x_of(item: EntityId) -> f32 {
        -1200.0 + 100.0 * f32::from(item.0 - 3) + 16.0
    }
}

/// A state as it arrives: written and read.
fn sent(layout: &ItemLayout, k: usize, state: &ComponentState) -> ComponentState {
    let event = ItemEvent::Component {
        index: k as i32,
        state: state.clone(),
    };
    let mut w = BitWriter::new();
    event.write(layout, &mut w).expect("writes");
    let bytes = w.finish();
    match ItemEvent::read(layout, &mut BitReader::new(&bytes)).expect("reads") {
        ItemEvent::Component { state, .. } => state,
        other => panic!("{other:?}"),
    }
}

/// Tells the client one component's state and checks that it has it then.
fn tell(
    server: &Room,
    client: &mut Room,
    item: EntityId,
    is: impl Fn(&ComponentKind) -> bool,
) -> (ComponentState, ComponentState) {
    let (k, kind) = server.part(item, is);
    let before = client.state(item, k, &kind);
    let now = server.state(item, k, &kind);
    assert!(
        differs(&kind, &before, &now),
        "{kind:?}: {before:?}, {now:?}"
    );
    apply_component_state(
        &mut client.sim,
        item,
        k,
        &sent(&server.layout(item), k, &now),
    );
    let after = client.state(item, k, &kind);
    assert!(
        !differs(&kind, &now, &after),
        "{kind:?}: {now:?}, {after:?}"
    );
    (now, after)
}

fn both() -> (Room, Room) {
    (room(NetRole::Server), room(NetRole::Client))
}

#[test]
fn a_door_opens_on_the_client_and_is_heard() {
    let (mut server, mut client) = both();
    let door = id("door");
    assert_eq!(server.sim.set_all_doors(true), 1);
    client.sim.take_interaction_events();
    tell(&server, &mut client, door, |k| *k == ComponentKind::Door);
    let opened = |sim: &mut Simulation| {
        sim.take_interaction_events()
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    abyssal_sim::sim::interaction::InteractionEvent::DoorToggled { open: true, .. }
                )
            })
            .count()
    };
    assert_eq!(opened(&mut client.sim), 1);
    // It swings open; the same word again is not heard.
    let (k, kind) = server.part(door, |k| *k == ComponentKind::Door);
    assert!(client.sim.doors()[0].amount < 1.0);
    let state = server.state(door, k, &kind);
    apply_component_state(&mut client.sim, door, k, &state);
    assert_eq!(opened(&mut client.sim), 0);
    for _ in 0..240 {
        client.sim.tick();
    }
    assert!(client.sim.doors()[0].amount >= 1.0);
}

#[test]
fn a_welded_door_is_shut_at_once_and_a_broken_one_is_silent() {
    let (_, mut client) = both();
    let door = id("door");
    let mut state = DoorState {
        stuck: true,
        weld: Quant(100.0),
        ..DoorState::default()
    };
    apply_component_state(
        &mut client.sim,
        door,
        0,
        &ComponentState::Door(state.clone()),
    );
    assert_eq!(client.sim.doors()[0].stuck, 100.0);
    // Welded or not, the server decides.
    (state.open, state.broken) = (true, true);
    apply_component_state(
        &mut client.sim,
        door,
        0,
        &ComponentState::Door(state.clone()),
    );
    let d = client.sim.doors()[0];
    assert!(d.open && d.broken);
    client.sim.take_interaction_events();
    state.open = false;
    apply_component_state(&mut client.sim, door, 0, &ComponentState::Door(state));
    assert!(client.sim.take_interaction_events().is_empty());
}

#[test]
fn machines_follow_the_server() {
    let (mut server, mut client) = both();
    let (pump, engine, terminal) = (id("pump"), id("engine"), id("terminal"));
    let s = &mut server.sim;
    {
        let mut p = s.pump_mut(pump).expect("pump");
        p.set_flow(-70.0);
        p.target_level = Some(25.0);
        p.hijacked = true;
        let on = s.power().device_of(pump, 0).expect("device").is_active();
        s.power_mut().set_active(pump, 0, !on);
        s.engine_mut(engine).expect("engine").target_force = 40.0;
        let mut st = s.steering_mut(terminal).expect("steering");
        st.hold([120.0, -40.0]);
        let mut so = s.sonar_mut(terminal).expect("sonar");
        so.active = true;
        so.set_zoom(2.5);
        so.directional = true;
        so.direction = [0.0, -1.0];
    }
    let (now, after) = tell(&server, &mut client, pump, |k| *k == ComponentKind::Pump);
    assert_eq!(now, after);
    tell(&server, &mut client, engine, |k| {
        *k == ComponentKind::Engine
    });
    let force = client.sim.engine(engine).expect("engine").target_force;
    assert_eq!(force, 40.0);
    let (now, after) = tell(&server, &mut client, terminal, |k| {
        *k == ComponentKind::Steering
    });
    assert_eq!(now, after);
    tell(&server, &mut client, terminal, |k| {
        *k == ComponentKind::Sonar
    });
    let sonar = client.sim.sonar(terminal).expect("sonar");
    assert!((sonar.zoom() - 2.5).abs() < 0.02);
    assert!(
        (sonar.direction[1] + 1.0).abs() < 1e-3,
        "{:?}",
        sonar.direction
    );
    // By hand again: the velocity comes along.
    {
        let mut st = server.sim.steering_mut(terminal).expect("steering");
        st.set_autopilot(false);
        st.set_steering_input([30.0, -60.0]);
        st.set_target_velocity([10.0, -5.0]);
        st.adjust_speed = 0.4;
    }
    let (now, after) = tell(&server, &mut client, terminal, |k| {
        *k == ComponentKind::Steering
    });
    assert_eq!(now, after);
    // To the end of the level.
    let ends = SteeringState {
        mode: SteeringMode::Destination { to_start: true },
        ..SteeringState::default()
    };
    apply_component_state(
        &mut client.sim,
        terminal,
        0,
        &ComponentState::Steering(ends.clone()),
    );
    let there = client.state(terminal, 0, &ComponentKind::Steering);
    assert_eq!(there, ComponentState::Steering(ends));
}

#[test]
fn a_reactor_a_battery_and_a_relay_follow_the_server() {
    let (mut server, mut client) = both();
    let (reactor, battery, relay) = (id("reactor"), id("battery"), id("relay"));
    {
        let mut r = server.sim.reactor_mut(reactor).expect("reactor");
        r.power_on = true;
        r.auto_temp = !r.auto_temp;
        r.target_fission_rate = 44.0;
        r.target_turbine_output = 61.0;
        r.set_temperature(33.0);
        r.set_boost(25.0);
    }
    tell(&server, &mut client, reactor, |k| {
        *k == ComponentKind::Reactor
    });
    let r = client.sim.reactor(reactor).expect("reactor");
    assert!((r.temperature() - 33.0).abs() < 0.5 && (r.boost() - 25.0).abs() < 0.3);
    {
        let mut net = server.sim.power_mut();
        let d = net.device_of_mut(battery, 0).expect("battery");
        let abyssal_sim::sim::power::Role::Battery(b) = &mut d.role else {
            panic!("a battery");
        };
        b.set_recharge_speed(350.0);
        b.set_charge(600.0);
    }
    let (now, _) = tell(&server, &mut client, battery, |k| {
        *k == ComponentKind::PowerContainer
    });
    let ComponentState::PowerContainer(b) = now else {
        panic!("a battery");
    };
    assert_eq!(b.recharge, Int(7));
    assert!(server.sim.deliver_signal(relay, "toggle", "1"));
    tell(&server, &mut client, relay, |k| {
        *k == ComponentKind::RelayComponent
    });
}

#[test]
fn lights_are_told_apart_and_switched() {
    let (mut server, mut client) = both();
    let lamp = id("lamp");
    let kind = ComponentKind::LightComponent;
    let on = |r: &Room, k| r.state(lamp, k, &kind);
    let second = on(&server, 1);
    let ComponentState::LightComponent(first) = on(&server, 0) else {
        panic!("a light");
    };
    server.sim.as_told(|s| s.told_light(lamp, 0, !first));
    assert_eq!(on(&server, 0), ComponentState::LightComponent(!first));
    assert_eq!(on(&server, 1), second);
    apply_component_state(&mut client.sim, lamp, 0, &on(&server, 0));
    assert_eq!(on(&client, 0), on(&server, 0));
    assert_eq!(on(&client, 1), second);
}

#[test]
fn texts_and_panels_follow_the_server() {
    let (mut server, mut client) = both();
    let (label, memory, radio, switches) = (id("label"), id("memory"), id("radio"), id("switches"));
    server.sim.told_label(label, 0, "new words");
    tell(&server, &mut client, label, |k| {
        *k == ComponentKind::ItemLabel
    });
    server.sim.net_change_logic(memory, 0, |l| {
        if let Logic::Memory(m) = l {
            m.value = "17".to_owned();
        }
    });
    tell(&server, &mut client, memory, |k| {
        *k == ComponentKind::MemoryComponent
    });
    server.sim.net_change_logic(radio, 0, |l| {
        if let Logic::Wifi(w) = l {
            (w.channel, w.channel_memory[3]) = (55, 1234);
        }
    });
    let (now, after) = tell(&server, &mut client, radio, |k| {
        *k == ComponentKind::WifiComponent
    });
    assert_eq!(now, after);
    server.sim.set_interface_tick_box(switches, 1, true);
    server.sim.net_change_element(
        switches,
        0,
        2,
        &abyssal_sim::sim::net::panels::ElementChange::Text("typed".to_owned()),
    );
    let (now, after) = tell(&server, &mut client, switches, |k| {
        matches!(k, ComponentKind::CustomInterface(_))
    });
    assert_eq!(now, after);
    let ComponentState::CustomInterface(values) = after else {
        panic!("an interface");
    };
    assert_eq!(values[1], InterfaceValue::TickBox(true));
    assert_eq!(values[2], InterfaceValue::Text("typed".to_owned()));
}

#[test]
fn presses_and_lines_are_told_as_actions() {
    let (mut server, mut client) = both();
    let (switches, console) = (id("switches"), id("console"));
    for r in [&mut server, &mut client] {
        r.sim.set_signal_log(true);
    }
    // The server's own player, or a script.
    server.sim.press_interface_button(switches, 0);
    server.sim.enter_terminal_text(console, "hello");
    let actions = server.sim.take_net_actions();
    assert_eq!(actions.len(), 2, "{actions:?}");
    for a in &actions {
        let (item, k, state) = action_state(&server.sim, a).expect("told");
        apply_component_state(
            &mut client.sim,
            item,
            k,
            &sent(&server.layout(item), k, &state),
        );
    }
    let of = |sim: &mut Simulation| -> Vec<String> {
        let log = sim.take_signal_log();
        log.into_iter().map(|s| s.value).collect()
    };
    let heard = of(&mut client.sim);
    assert_eq!(heard, of(&mut server.sim));
    assert!(heard.contains(&"hello".to_owned()), "{heard:?}");
    // What the server told is not asked for again.
    assert!(client.sim.take_net_actions().is_empty());
}

#[test]
fn a_clients_actions_are_asked_for_and_change_nothing() {
    let mut client = room(NetRole::Client);
    let (switches, console, fab) = (id("switches"), id("console"), id("fab"));
    client.sim.set_signal_log(true);
    client.sim.press_interface_button(switches, 0);
    client.sim.enter_terminal_text(console, "hello");
    client.sim.start_fabrication(fab, 77, None, 3);
    assert!(client.sim.take_signal_log().is_empty());
    let view = client.sim.fabricator_view(fab).expect("fabricator");
    assert_eq!(view.recipe, None);
    let actions = client.sim.take_net_actions();
    let asked: Vec<_> = { actions.iter() }
        .map(|a| action_request(&client.sim, a).expect("a request"))
        .collect();
    assert_eq!(asked.len(), 3);
    let buttons = ComponentRequest::CustomInterface(vec![
        InterfaceWish::Button(true),
        InterfaceWish::TickBox(false),
        InterfaceWish::Text("1".to_owned()),
    ]);
    assert_eq!(asked[0], (switches, 0, buttons));
    let line = ComponentRequest::Terminal("hello".to_owned());
    assert_eq!(asked[1], (console, 0, line));
    let work = FabricatorRequest {
        recipe: 77,
        amount: Int(3),
    };
    assert_eq!(asked[2], (fab, 0, ComponentRequest::Fabricator(work)));
}

#[test]
fn single_player_notes_nothing() {
    let mut alone = room(NetRole::Alone);
    alone.sim.press_interface_button(id("switches"), 0);
    assert!(alone.sim.take_net_actions().is_empty());
}

/// Fills a container of an item.
fn fill(room: &mut Room, item: EntityId, container: usize, what: &str) -> EntityId {
    as_told(&mut room.sim, |s| {
        s.spawn_item_in_container(item, container, what)
    })
    .expect("fits")
}

#[test]
fn a_fabricator_works_alike_and_only_the_server_makes_the_item() {
    let (mut server, mut client) = both();
    let fab = id("fab");
    for r in [&mut server, &mut client] {
        fill(r, fab, 0, "ingot");
    }
    let recipe = server.sim.fabricator_view(fab).expect("view").table[0].2;
    assert!(server.sim.start_fabrication(fab, recipe, None, 2));
    let (now, after) = tell(&server, &mut client, fab, |k| {
        *k == ComponentKind::Fabricator
    });
    assert_eq!(now, after);
    let ComponentState::Fabricator(f) = now else {
        panic!("a fabricator");
    };
    assert_eq!((f.state, f.recipe, f.remaining), (1, recipe, Int(2)));
    let made = |r: &Room| {
        let store = r.sim.inventories().expect("inventories");
        let out = store.owned_by(fab)[1];
        store.get(out).expect("output").all_items().len()
    };
    for r in [&mut server, &mut client] {
        for _ in 0..700 {
            r.sim.tick();
        }
    }
    assert_eq!((made(&server), made(&client)), (1, 0));
    // It ran out of ingots.
    let (_, after) = tell(&server, &mut client, fab, |k| {
        *k == ComponentKind::Fabricator
    });
    let ComponentState::Fabricator(f) = after else {
        panic!("a fabricator");
    };
    assert_eq!((f.state, f.recipe), (0, 0));
}

#[test]
fn a_deconstructor_follows_the_server_and_takes_nothing_apart() {
    let (mut server, mut client) = both();
    let decon = id("decon");
    let mut inside = Vec::new();
    for r in [&mut server, &mut client] {
        inside.push(fill(r, decon, 0, "ingot"));
    }
    server.sim.set_deconstructor_active(decon, true, None);
    for _ in 0..60 {
        server.sim.tick();
    }
    let (now, after) = tell(&server, &mut client, decon, |k| {
        *k == ComponentKind::Deconstructor
    });
    assert_eq!(now, after);
    for _ in 0..700 {
        client.sim.tick();
    }
    assert!(client.sim.net_entity(inside[1]).is_some());
}

#[test]
fn a_repair_is_told_with_its_fixer() {
    let (mut server, mut client) = both();
    let item = id("fixable");
    let fixer = server.walker(Room::x_of(item));
    assert_eq!(client.walker(Room::x_of(item)), fixer);
    let state = RepairableState {
        deterioration_timer: 12.0,
        fixer: fixer.0,
        action: Int(1),
        ..RepairableState::default()
    };
    let told = ComponentState::Repairable(state);
    apply_component_state(&mut client.sim, item, 0, &told);
    assert_eq!(client.state(item, 0, &ComponentKind::Repairable), told);
    let unit = client.sim.item_repair(item).expect("repair").units[0].clone();
    assert_eq!(unit.action, RepairAction::Repair);
    let done = ComponentState::Repairable(RepairableState::default());
    apply_component_state(&mut client.sim, item, 0, &done);
    assert_eq!(client.state(item, 0, &ComponentKind::Repairable), done);
}

#[test]
fn a_controller_has_the_user_the_server_names() {
    let (mut server, mut client) = both();
    let chair = id("chair");
    let who = server.walker(Room::x_of(chair));
    assert_eq!(client.walker(Room::x_of(chair)), who);
    let told = ComponentState::Controller(ControllerState {
        state: true,
        user: who.0,
    });
    apply_component_state(&mut client.sim, chair, 0, &told);
    assert_eq!(client.state(chair, 0, &ComponentKind::Controller), told);
    let nobody = ComponentState::Controller(ControllerState::default());
    apply_component_state(&mut client.sim, chair, 0, &nobody);
    assert_eq!(client.state(chair, 0, &ComponentKind::Controller), nobody);
}

/// The first wire of the room; the second is right after it.
fn wires() -> [EntityId; 2] {
    let first = id("wire");
    [first, EntityId(first.0 + 1)]
}

#[test]
fn wires_come_and_go_with_the_panels() {
    let (mut server, mut client) = both();
    let (a, b) = (id("switches"), id("memory"));
    let [wire, _] = wires();
    assert!(server.sim.connect_wire_to(wire, a, 0, true));
    assert!(server.sim.connect_wire_to(wire, b, 0, true));
    let panel = |k: &ComponentKind| *k == ComponentKind::ConnectionPanel;
    let (now, after) = tell(&server, &mut client, a, panel);
    assert_eq!(now, after);
    tell(&server, &mut client, b, panel);
    assert_eq!(
        client.sim.wire_end_items(wire),
        server.sim.wire_end_items(wire)
    );
    // The nodes are the wire's own state.
    let (_, after) = tell(&server, &mut client, wire, |k| *k == ComponentKind::Wire);
    let ComponentState::Wire(nodes) = after else {
        panic!("a wire");
    };
    assert_eq!(nodes.nodes.len(), 2);
    // From one item to another.
    let c = id("relay");
    server.sim.disconnect_wire_from(wire, b);
    assert!(server.sim.connect_wire_to(wire, c, 2, true));
    tell(&server, &mut client, b, panel);
    tell(&server, &mut client, c, panel);
}

#[test]
fn a_wire_told_on_its_new_panel_first_waits_for_its_old_one() {
    let (mut server, mut client) = both();
    let (a, b, c) = (id("switches"), id("memory"), id("relay"));
    let [wire, _] = wires();
    for r in [&mut server, &mut client] {
        assert!(r.sim.connect_wire_to(wire, a, 0, false));
        assert!(r.sim.connect_wire_to(wire, b, 0, false));
    }
    server.sim.disconnect_wire_from(wire, b);
    assert!(server.sim.connect_wire_to(wire, c, 2, false));
    for item in [c, b] {
        let (k, kind) = server.part(item, |k| *k == ComponentKind::ConnectionPanel);
        let state = server.state(item, k, &kind);
        apply_component_state(&mut client.sim, item, k, &state);
    }
    assert_eq!(
        client.sim.wire_end_items(wire),
        server.sim.wire_end_items(wire)
    );
}

#[test]
fn a_long_wire_is_told_in_parts() {
    let (mut server, mut client) = both();
    let [wire, _] = wires();
    let nodes: Vec<[f32; 2]> = (0..70).map(|i| [i as f32 * 16.0, 8.0]).collect();
    server.sim.told_nodes(wire, 0, &nodes);
    let (k, kind) = server.part(wire, |k| *k == ComponentKind::Wire);
    assert_eq!(component_parts(&server.sim, wire, &kind), 3);
    let mut told = Told::known(&client.sim, wire, k, &kind);
    let send = |told: &mut Told, server: &Room, client: &mut Room, now| {
        let news = told.news(&server.sim, wire, k, &kind, now);
        for state in &news {
            apply_component_state(&mut client.sim, wire, k, state);
        }
        news.len()
    };
    assert_eq!(send(&mut told, &server, &mut client, 1.0), 3);
    let of = |r: &Room| r.sim.wire_state(wire).expect("wire").nodes.clone();
    assert_eq!(of(&client), nodes);
    assert_eq!(send(&mut told, &server, &mut client, 2.0), 0);
    // The second part changes: the third is told again, or it would be lost.
    let mut changed = nodes.clone();
    changed[31] = [0.0, 0.0];
    server.sim.told_nodes(wire, 0, &changed);
    assert_eq!(send(&mut told, &server, &mut client, 3.0), 2);
    assert_eq!(of(&client), changed);
    // It becomes shorter by whole parts.
    server.sim.told_nodes(wire, 0, &changed[..30]);
    assert_eq!(send(&mut told, &server, &mut client, 4.0), 1);
    assert_eq!(of(&client).len(), 30);
}

#[test]
fn an_item_is_put_on_the_wall_and_taken_off() {
    let (mut server, mut client) = both();
    let item = id("bracket");
    let k = client.sim.net_holdable(item).expect("holdable");
    let there = |r: &Room| match r.state(item, k, &ComponentKind::Holdable) {
        ComponentState::Holdable(h) => h.attach.expect("attachable"),
        other => panic!("{other:?}"),
    };
    let before = there(&server);
    let hang = |attached| {
        ComponentState::Holdable(HoldableState {
            picker: 0,
            attach: Some(AttachState {
                attached,
                position: [before.position[0] + 0.5, before.position[1]],
                ..before.clone()
            }),
        })
    };
    if before.attached {
        apply_component_state(&mut client.sim, item, k, &hang(false));
        assert!(!there(&client).attached);
    }
    apply_component_state(&mut client.sim, item, k, &hang(true));
    let now = there(&client);
    assert!(now.attached);
    let off = now.position[0] - before.position[0];
    assert!((off - 0.5).abs() < 0.02, "{off}");
    apply_component_state(&mut client.sim, item, k, &hang(false));
    assert!(!there(&client).attached);
    let _ = &mut server;
}

/// The server does what the client asks if its character is near, and not from afar.
#[test]
fn a_request_needs_a_character_in_reach() {
    let mut client = room(NetRole::Client);
    let pump = id("pump");
    let mut p = client.sim.pump_mut(pump).expect("pump");
    p.set_flow(80.0);
    let wanted = component_request(&client.sim, pump, 0, &ComponentKind::Pump).expect("settable");

    let mut server = room(NetRole::Server);
    let near = server.walker(Room::x_of(pump));
    let far = server.walker(Room::x_of(pump) + 800.0);
    let has = |r: &Room| settable(r.state(pump, 0, &ComponentKind::Pump)).expect("settable");
    let known = has(&server);
    assert!(request_differs(&known, &wanted));
    apply_component_request(&mut server.sim, None, pump, 0, &wanted);
    apply_component_request(&mut server.sim, Some(far), pump, 0, &wanted);
    assert_eq!(has(&server), known);
    apply_component_request(&mut server.sim, Some(near), pump, 0, &wanted);
    assert_eq!(has(&server), wanted);
    assert!(!request_differs(&has(&server), &wanted));
}

#[test]
fn a_client_steers_with_the_skill_of_its_character() {
    let mut server = room(NetRole::Server);
    let terminal = id("terminal");
    let who = server.walker(Room::x_of(terminal));
    let ask = ComponentRequest::Steering(SteeringRequest {
        docking_clicked: true,
        mode: SteeringWish::Manual([50.0, 0.0]),
    });
    apply_component_request(&mut server.sim, Some(who), terminal, 0, &ask);
    let s = server.sim.steering(terminal).expect("steering");
    assert_eq!(s.steering_input(), [50.0, 0.0]);
    assert!(!s.autopilot() && (0.2..=1.0).contains(&s.adjust_speed));
    let pressed = server.sim.take_net_actions();
    assert!(matches!(
        pressed[..],
        [NetAction::DockingButton { user: Some(u), .. }] if u == who
    ));
    let (_, _, state) = action_state(&server.sim, &pressed[0]).expect("told");
    let ComponentState::Steering(s) = state else {
        panic!("steering");
    };
    assert!(s.docking_clicked && s.user == who.0);
}

#[test]
fn a_client_types_presses_and_repairs() {
    let mut server = room(NetRole::Server);
    let console = id("console");
    let who = server.walker(Room::x_of(console));
    let line = ComponentRequest::Terminal("a line".to_owned());
    apply_component_request(&mut server.sim, Some(who), console, 0, &line);
    let told = server.sim.take_net_actions();
    assert_eq!(told.len(), 1, "{told:?}");
    // The buttons are four items further left: out of reach.
    let switches = id("switches");
    let press = ComponentRequest::CustomInterface(vec![
        InterfaceWish::Button(true),
        InterfaceWish::TickBox(true),
        InterfaceWish::Text("x".to_owned()),
    ]);
    apply_component_request(&mut server.sim, Some(who), switches, 0, &press);
    assert!(server.sim.take_net_actions().is_empty());
    let closer = server.walker(Room::x_of(switches));
    apply_component_request(&mut server.sim, Some(closer), switches, 0, &press);
    let told = server.sim.take_net_actions();
    assert!(matches!(
        told[..],
        [NetAction::InterfaceButton { element: 0, user: Some(u), .. }] if u == closer
    ));
    let kind = server.layout(switches).components[0].clone();
    let ComponentState::CustomInterface(v) = server.state(switches, 0, &kind) else {
        panic!("an interface");
    };
    assert_eq!(v[1], InterfaceValue::TickBox(true));
}

#[test]
fn a_client_rewires_a_panel_in_reach() {
    let mut server = room(NetRole::Server);
    let (relay, memory) = (id("relay"), id("memory"));
    let [wire, _] = wires();
    assert!(server.sim.connect_wire_to(wire, relay, 2, true));
    assert!(server.sim.connect_wire_to(wire, memory, 0, true));
    let k = server
        .part(relay, |k| *k == ComponentKind::ConnectionPanel)
        .0;
    let off = ComponentRequest::ConnectionPanel(PanelRequest {
        connections: vec![Vec::new(); 3],
        disconnected: vec![wire.0],
    });
    let far = server.walker(1200.0);
    apply_component_request(&mut server.sim, Some(far), relay, k, &off);
    let ends = |s: &Simulation| s.wire_end_items(wire).iter().flatten().count();
    assert_eq!(ends(&server.sim), 2);
    let near = server.walker(Room::x_of(relay));
    // The roll can hurt; a skilled hand does not need more than a few tries.
    for _ in 0..50 {
        apply_component_request(&mut server.sim, Some(near), relay, k, &off);
        if ends(&server.sim) == 1 {
            break;
        }
    }
    assert_eq!(ends(&server.sim), 1);
    assert_eq!(server.sim.hanging_wires(relay), [wire]);
    // Not allowed at all.
    let mut rules = server.sim.wiring_settings();
    rules.allow_rewiring = false;
    server.sim.set_wiring_settings(rules);
    let on = ComponentRequest::ConnectionPanel(PanelRequest {
        connections: vec![Vec::new(), Vec::new(), vec![wire.0]],
        disconnected: Vec::new(),
    });
    apply_component_request(&mut server.sim, Some(near), relay, k, &on);
    assert_eq!(ends(&server.sim), 1);
}

#[test]
fn a_client_starts_a_fabricator_and_a_repair() {
    let mut server = room(NetRole::Server);
    let (fab, item) = (id("fab"), id("fixable"));
    fill(&mut server, fab, 0, "ingot");
    let recipe = server.sim.fabricator_view(fab).expect("view").table[0].2;
    let ask = |recipe| {
        ComponentRequest::Fabricator(FabricatorRequest {
            recipe,
            amount: Int(1),
        })
    };
    let far = server.walker(Room::x_of(item));
    apply_component_request(&mut server.sim, Some(far), fab, 0, &ask(recipe));
    let running = |r: &Room| r.sim.fabricator_view(fab).expect("view").recipe;
    assert_eq!(running(&server), None);
    let near = server.walker(Room::x_of(fab));
    apply_component_request(&mut server.sim, Some(near), fab, 0, &ask(recipe));
    assert_eq!(running(&server), Some(recipe));
    apply_component_request(&mut server.sim, Some(near), fab, 0, &ask(0));
    assert_eq!(running(&server), None);

    // The one who is far from the fabricator is at the broken device.
    server.sim.set_item_condition(item, 20.0);
    assert!(server.sim.select_item(far, Some(item)));
    let mend = ComponentRequest::Repairable(RepairRequest {
        // No traitor: a repair all the same.
        action: Int(2),
        success: false,
    });
    apply_component_request(&mut server.sim, Some(near), item, 0, &mend);
    server.sim.tick();
    let work = |r: &Room| match r.state(item, 0, &ComponentKind::Repairable) {
        ComponentState::Repairable(s) => (s.fixer, s.action.0),
        other => panic!("{other:?}"),
    };
    assert_eq!(work(&server), (0, 0));
    apply_component_request(&mut server.sim, Some(far), item, 0, &mend);
    server.sim.tick();
    assert_eq!(work(&server), (far.0, 1));
}

#[test]
fn a_client_puts_an_item_on_the_wall_within_reach() {
    let mut server = room(NetRole::Server);
    let who = server.walker(0.0);
    let item = { server.sim.spawn_item_in_inventory(who, "bracket") }.expect("in the hands");
    let k = server.sim.net_holdable(item).expect("holdable");
    // Bodies in a submarine are in its hidden place in the world of bodies.
    let hidden = server.sim.physics().hidden_position(0).expect("the room");
    let at = |x: f32| {
        ComponentRequest::Holdable(AttachRequest {
            position: [(hidden[0] + x) / 100.0, (hidden[1] - 100.0) / 100.0],
            ..AttachRequest::default()
        })
    };
    let hangs = |r: &Room| {
        let e = r.sim.net_entity(item).expect("item");
        r.sim.net_attached(e)
    };
    apply_component_request(&mut server.sim, Some(who), item, k, &at(400.0));
    assert!(!hangs(&server));
    apply_component_request(&mut server.sim, Some(who), item, k, &at(60.0));
    assert!(hangs(&server));
    let told = server.sim.take_net_actions();
    assert_eq!(told, [NetAction::Attached { item, by: who }]);
    let (_, _, state) = action_state(&server.sim, &told[0]).expect("told");
    let ComponentState::Holdable(h) = state else {
        panic!("a holdable");
    };
    let a = h.attach.expect("attachable");
    assert!(a.attached && a.attacher == who.0);
    let x = a.position[0] * 100.0 - hidden[0];
    assert!((x - 60.0).abs() < 1.5, "{x}");
}

#[test]
fn a_changing_value_is_not_told_every_time() {
    let mut server = room(NetRole::Server);
    let (pump, lamp, battery) = (id("pump"), id("lamp"), id("battery"));
    let kind = ComponentKind::Pump;
    let mut told = Told::known(&server.sim, pump, 0, &kind);
    assert!(told.news(&server.sim, pump, 0, &kind, 0.0).is_empty());
    let mut events = 0;
    for i in 0..100 {
        let flow = if i % 2 == 0 { 50.0 } else { -50.0 };
        server.sim.pump_mut(pump).expect("pump").set_flow(flow);
        events += told
            .news(&server.sim, pump, 0, &kind, f64::from(i) * 0.1)
            .len();
    }
    assert!((9..=12).contains(&events), "{events}");
    // Again after five seconds, also unchanged.
    assert_eq!(told.news(&server.sim, pump, 0, &kind, 30.0).len(), 1);

    // A blinking light is never told, a switched one half a second later.
    let kind = ComponentKind::LightComponent;
    let mut told = Told::known(&server.sim, lamp, 0, &kind);
    let start = server.state(lamp, 0, &kind) == ComponentState::LightComponent(true);
    let mut now = 0.0;
    for i in 0..50 {
        now = f64::from(i) * 0.1;
        server.sim.told_light(lamp, 0, (i % 4 < 2) != start);
        assert!(told.news(&server.sim, lamp, 0, &kind, now).is_empty());
    }
    server.sim.told_light(lamp, 0, !start);
    let mut after = 0;
    while told.news(&server.sim, lamp, 0, &kind, now).is_empty() {
        now += 0.1;
        after += 1;
        assert!(after < 10);
    }
    assert!((4..=7).contains(&after), "{after}");

    // A battery that charges is told every five percent.
    let kind = ComponentKind::PowerContainer;
    let mut told = Told::known(&server.sim, battery, 0, &kind);
    let mut events = 0;
    for i in 0..=100 {
        if let Some(d) = server.sim.power_mut().device_of_mut(battery, 0)
            && let abyssal_sim::sim::power::Role::Battery(b) = &mut d.role
        {
            b.set_charge(i as f32 * 10.0);
        }
        events += told
            .news(&server.sim, battery, 0, &kind, f64::from(i))
            .len();
    }
    assert!((15..=20).contains(&events), "{events}");
}

#[test]
fn unknown_items_and_foreign_states_are_ignored() {
    let mut client = room(NetRole::Client);
    let nobody = EntityId(999);
    let states = [
        ComponentState::Door(DoorState::default()),
        ComponentState::Turret(TurretState::default()),
        ComponentState::Growable(GrowableState::default()),
        ComponentState::Projectile(Some(ProjectileState::default())),
        ComponentState::Rope(None),
        ComponentState::Wire(WireNodes::default()),
        ComponentState::DockingPort(Some(DockedTo::default())),
    ];
    for state in &states {
        apply_component_state(&mut client.sim, nobody, 0, state);
        // An item that has no such component.
        apply_component_state(&mut client.sim, id("label"), 0, state);
        apply_component_state(&mut client.sim, id("label"), 99, state);
    }
    let known = component_state(&client.sim, id("label"), 0, &ComponentKind::ItemLabel);
    assert!(known.is_some());
    assert!(component_state(&client.sim, id("label"), 0, &ComponentKind::Door).is_none());
}

/// Every request, filled, comes back from the wire; cut short it is an error, not a panic.
#[test]
fn every_request_round_trips() {
    use ComponentKind as K;
    use ComponentRequest as R;
    let wires = PanelRequest {
        connections: vec![vec![5, 6], vec![], vec![7]],
        disconnected: vec![8],
    };
    let attach = AttachRequest {
        position: [1.5, -2.0],
        sprite_depth: 0.25,
        flipped: true,
    };
    let steering = |docking_clicked, mode| {
        R::Steering(SteeringRequest {
            docking_clicked,
            mode,
        })
    };
    let interface = K::CustomInterface(vec![
        InterfaceInput::Text,
        InterfaceInput::Button,
        InterfaceInput::TickBox,
    ]);
    let wishes = vec![
        InterfaceWish::Text("40".to_owned()),
        InterfaceWish::Button(true),
        InterfaceWish::TickBox(true),
    ];
    let group = |change| DistributorState { group: 2, change };
    let distributor = K::PowerDistributor { groups: 3 };
    let sonar = SonarState {
        zoom: Quant(4.0),
        ping_direction: Some(Quant(1.0)),
        mineral_scanner: true,
    };
    let requests: Vec<(K, i32, R)> = vec![
        (K::Holdable, 0, R::Holdable(attach)),
        (K::Planter, 0, R::Planter(PlanterRequest::Uproot)),
        (K::Planter, 0, R::Planter(PlanterRequest::Plant(77))),
        (
            K::Planter,
            0,
            R::Planter(PlanterRequest::Settings(Quant(100.0))),
        ),
        (K::Planter, 0, R::Planter(PlanterRequest::Empty)),
        (K::DockingPort, 0, R::DockingPort(2)),
        (K::Deconstructor, 0, R::Deconstructor(true)),
        (K::Engine, 0, R::Engine(Int(-10))),
        (
            K::Fabricator,
            0,
            R::Fabricator(FabricatorRequest {
                recipe: 0xDEAD_BEEF,
                amount: Int(99),
            }),
        ),
        (
            K::Pump,
            0,
            R::Pump(PumpRequest {
                flow: Int(7),
                active: true,
            }),
        ),
        (
            K::Reactor,
            0,
            R::Reactor(ReactorRequest {
                auto_temp: true,
                power_on: false,
                fission: Quant(100.0),
                turbine: Quant(0.0),
                boost: Quant(25.0),
            }),
        ),
        (
            K::Steering,
            0,
            steering(true, SteeringWish::Manual([1.0, 2.0])),
        ),
        (
            K::Steering,
            0,
            steering(false, SteeringWish::Maintain([3.0, 4.0])),
        ),
        (
            K::Steering,
            0,
            steering(false, SteeringWish::Destination { to_start: true }),
        ),
        (K::Sonar, 0, R::Sonar(None)),
        (K::Sonar, 0, R::Sonar(Some(sonar))),
        (K::PowerContainer, 0, R::PowerContainer(Int(10))),
        (
            distributor.clone(),
            0,
            R::PowerDistributor(group(DistributorChange::Name("x".to_owned()))),
        ),
        (
            distributor,
            0,
            R::PowerDistributor(group(DistributorChange::Ratio(20))),
        ),
        (
            K::Repairable,
            0,
            R::Repairable(RepairRequest {
                action: Int(3),
                success: true,
            }),
        ),
        (K::ButtonTerminal { signals: 4 }, 0, R::ButtonTerminal(3)),
        (
            K::CircuitBox,
            0,
            R::CircuitBox(BoxWish::RemoveWires(vec![1, 2])),
        ),
        (K::ConnectionPanel, 0, R::ConnectionPanel(wires)),
        (interface, 0, R::CustomInterface(wishes)),
        (K::Terminal, 0, R::Terminal("text".to_owned())),
        (
            K::WifiComponent,
            0,
            R::WifiComponent(WifiState {
                channel: Int(10_000),
                ..WifiState::default()
            }),
        ),
        (K::Wire, 0, R::Wire(0, None)),
        (K::Wire, 0, R::Wire(12, Some([7.0, 8.0]))),
        (K::SwappableProsthetic, 3, R::SwappableProsthetic(3)),
        (
            K::ResourceGenerator,
            0,
            R::ResourceGenerator(GeneratorRequest {
                enabled: Hashes(vec![1, 2]),
                disabled: Hashes(vec![3]),
            }),
        ),
        (K::LaunchButton, 0, R::LaunchButton(true)),
        (K::LineDrawer, 0, R::LineDrawer(12.5)),
        (
            K::LinkTool,
            0,
            R::LinkTool(LinkChange {
                first: 1,
                second: 2,
                unlink: true,
            }),
        ),
        (
            K::SingularityReactor,
            0,
            R::SingularityReactor(SingularityReactorRequest {
                auto: true,
                feeding: Quant(100.0),
                offset: Quant(-1.0),
                match_error: Quant(1.0),
                ..SingularityReactorRequest::default()
            }),
        ),
        (
            K::TurretControlPanel,
            0,
            R::TurretControlPanel(TurretPanelRequest {
                rotation: 45.0,
                firing: true,
                turned: false,
            }),
        ),
        (K::ItemCatalog, 0, R::ItemCatalog(vec![9])),
    ];
    for (kind, parts, request) in &requests {
        let mut w = BitWriter::new();
        request.write(kind, *parts, &mut w).expect("writes");
        let bits = w.len_bits();
        let bytes = w.finish();
        let mut r = BitReader::new(&bytes);
        let back = ComponentRequest::read(kind, *parts, &mut r).expect("reads");
        assert_eq!(&back, request);
        assert_eq!(r.bit_position(), bits, "{kind:?}");
        for len in 0..bytes.len() {
            let _ = ComponentRequest::read(kind, *parts, &mut BitReader::new(&bytes[..len]));
        }
    }
    // Lights cannot be asked for anything.
    let mut r = BitReader::new(&[0; 8]);
    assert!(ComponentRequest::read(&K::LightComponent, 0, &mut r).is_err());
}

/// The widths of the fields, from the original's writers.
#[test]
fn requests_have_the_width_of_the_original() {
    let bits = |kind: ComponentKind, request: ComponentRequest| {
        let mut w = BitWriter::new();
        request.write(&kind, 0, &mut w).expect("writes");
        w.len_bits()
    };
    use ComponentKind as K;
    use ComponentRequest as R;
    assert_eq!(bits(K::Engine, R::Engine(Int(0))), 5);
    assert_eq!(bits(K::Pump, R::Pump(PumpRequest::default())), 6);
    assert_eq!(bits(K::Reactor, R::Reactor(ReactorRequest::default())), 26);
    assert_eq!(
        bits(K::Fabricator, R::Fabricator(FabricatorRequest::default())),
        32 + 7
    );
    assert_eq!(
        bits(K::Repairable, R::Repairable(RepairRequest::default())),
        3
    );
    assert_eq!(bits(K::PowerContainer, R::PowerContainer(Int(0))), 4);
    assert_eq!(
        bits(K::ButtonTerminal { signals: 3 }, R::ButtonTerminal(0)),
        2
    );
    assert_eq!(bits(K::Holdable, R::Holdable(AttachRequest::default())), 97);
}
