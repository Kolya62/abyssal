// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A circuit box between a server's and a client's simulation: the client asks, the server builds,
//! both have the same box (`docs/specs/net-client-simulation.md`, "Circuit boxes").

mod stage;
mod walker;

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_net::bridge::circuit_box::wishes;
use abyssal_net::bridge::components::{ComponentRequest, apply_component_request};
use abyssal_net::event_dispatch::{Layout, Layouts};
use abyssal_net::item_events::ComponentKind;
use abyssal_net::{BitReader, BitWriter};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::net::NetAction;
use abyssal_sim::sim::wiring::circuit_box::net::BoxItems;
use abyssal_sim::sim::wiring::circuit_box::{CircuitBox, CircuitBoxError, End, IoKind};
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;
use stage::Stage;

const ITEMS: &str = r##"<Items>
  <Item identifier="wire" tags="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/><Holdable slots="Any,RightHand,LeftHand"/></Item>
  <Item identifier="redwire" tags="wire"><Sprite texture="w.png" sourcerect="0,0,4,4" color="255,0,0,255"/>
    <Wire/><Holdable slots="Any,RightHand,LeftHand"/></Item>
  <Item identifier="fpgacircuit" tags="smallitem"><Sprite texture="c.png" sourcerect="0,0,8,8"/>
    <Holdable slots="Any,RightHand,LeftHand"/></Item>
  <Item identifier="andcomponent" name="And" tags="smallitem,circuitboxcomponent">
    <Sprite texture="c.png" sourcerect="0,0,8,8"/><AndComponent/><Holdable slots="Any,RightHand,LeftHand"/>
    <ConnectionPanel><input name="signal_in1"/><input name="signal_in2"/><output name="signal_out"/></ConnectionPanel></Item>
  <Item identifier="circuitbox"><Sprite texture="b.png" sourcerect="0,0,32,32"/>
    <ConnectionPanel canbeselected="true" hudpriority="10">
      <input name="signal_in1"/><input name="signal_in2"/><output name="signal_out1"/><output name="signal_out2"/></ConnectionPanel>
    <ItemContainer capacity="4" maxstacksize="1" canbeselected="false" drawinventory="false">
      <Containable items="circuitboxcomponent"/></ItemContainer>
    <ItemContainer capacity="4" maxstacksize="1" canbeselected="false" drawinventory="false">
      <Containable items="wire"/></ItemContainer>
    <CircuitBox canbeselected="true"/></Item>
</Items>"##;

const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" body="true" width="16" height="16"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
</prefabs>"#;

const SUB: &str = r#"<Submarine name="Room" gameversion="1.15.40.0">
  <Hull ID="1" rect="-800,200,1600,400"/>
  <Structure ID="2" name="" identifier="wall" rect="-816,-200,1632,32"/>
  <Item ID="3" name="" identifier="circuitbox" rect="0,-100,32,32"/>
</Submarine>"#;

const BOX: EntityId = EntityId(3);

struct Scene {
    prefabs: Arc<MapPrefabs>,
    world: World,
}

impl Scene {
    fn new() -> Self {
        let none = |_: &str| -> Option<PathBuf> { None };
        let docs = [
            (ITEMS, PrefabKind::Item),
            (STRUCTURES, PrefabKind::Structure),
        ];
        let files = docs.map(|(xml, kind)| {
            let doc: &'static Document = Box::leak(Box::new(Document::parse(xml).expect("xml")));
            PrefabFile {
                root: &doc.root,
                priority: 0,
                package: "Test",
                folder: String::new(),
                resolve: &none,
                kind,
            }
        });
        let prefabs = MapPrefabs::build(&files);
        assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
        let doc = Document::parse(SUB).expect("sub");
        let mut world = World::new();
        world
            .load_submarine(&doc.root, &prefabs, [0.0; 2])
            .expect("loads");
        Self {
            prefabs: Arc::new(prefabs),
            world,
        }
    }

    fn sim(&self) -> Simulation {
        Simulation::new(&self.world, &self.prefabs, SimOptions::default())
    }

    fn start(&self) -> Layouts {
        let content = stage::content(&self.prefabs, walker::characters());
        let mut start = Layouts::new(&content);
        start.add_submarine(&self.world.submarines[0]);
        start
    }

    /// The room with somebody at the box, who has two circuits and what makes an AND.
    fn stage(&self) -> (Stage, EntityId) {
        let content = stage::content(&self.prefabs, walker::characters());
        let mut stage = Stage::new(content, &self.world, &|| self.sim(), &|_| {});
        let chars = walker::characters();
        let made = stage
            .server
            .spawn_character(&chars, "Walker", [16.0, -85.0]);
        let who = made.expect("spawn");
        assert!(stage.server.create_character_inventory(&chars, who, ""));
        let still = Some(MovementInput::default());
        assert!(stage.server.set_character_input(who, still));
        for item in ["fpgacircuit", "andcomponent", "fpgacircuit"] {
            stage
                .server
                .spawn_item_in_inventory(who, item)
                .expect("something to build with");
        }
        stage.play(1.0);
        (stage, who)
    }
}

fn circuit_box(sim: &Simulation) -> &CircuitBox {
    sim.circuit_box(BOX).expect("the box")
}

/// The server and the client have the same box.
fn assert_alike(server: &Simulation, client: &Simulation) {
    let (a, b) = (circuit_box(server), circuit_box(client));
    let sorted = |bx: &CircuitBox| {
        let mut bx = bx.clone();
        bx.components.sort_by_key(|c| c.id);
        bx.wires.sort_by_key(|w| w.id);
        bx.labels.sort_by_key(|l| l.id);
        bx
    };
    assert_eq!(sorted(a), sorted(b));
    assert_eq!(
        server.circuit_box_selection(BOX),
        client.circuit_box_selection(BOX)
    );
}

/// What the client's player has just asked for reaches the server as bytes, and the client hears
/// what has come of it.
fn ask(stage: &mut Stage, who: EntityId) -> usize {
    let mut asked = 0;
    let Some(Layout::Item(layout)) = stage.client.layouts.get(BOX.0) else {
        panic!("the box has a layout");
    };
    let kinds = &layout.components;
    let index = kinds.iter().position(|k| *k == ComponentKind::CircuitBox);
    let index = index.expect("the component");
    let kind = kinds[index].clone();
    for action in stage.client.sim.take_net_actions() {
        let NetAction::CircuitBox {
            item,
            component,
            request,
        } = action
        else {
            continue;
        };
        assert_eq!((item, component), (BOX, index));
        for wish in wishes(&stage.client.sim, who, &request) {
            let mut w = BitWriter::new();
            let wish = ComponentRequest::CircuitBox(wish);
            wish.write(&kind, 0, &mut w).expect("writes");
            let bytes = w.finish();
            let read = ComponentRequest::read(&kind, 0, &mut BitReader::new(&bytes));
            let read = read.expect("reads");
            apply_component_request(&mut stage.server, Some(who), item, index, &read);
            asked += 1;
        }
    }
    stage.pass();
    asked
}

fn pin(name: &str) -> End {
    End::Pin(name.to_owned())
}

fn of(id: u16, name: &str) -> End {
    End::Component {
        id,
        name: name.to_owned(),
    }
}

#[test]
fn a_client_builds_a_circuit_through_the_server() {
    let scene = Scene::new();
    let (mut stage, who) = scene.stage();
    let and = stage.client.sim.prefab_index("andcomponent").expect("and");
    // Two components. Nothing happens here until the server has done it.
    for x in [0.0, 300.0] {
        let client = &mut stage.client.sim;
        let before = circuit_box(client).clone();
        client
            .circuit_box_add_component(Some(who), BOX, and, [x, 50.0])
            .expect("may ask");
        assert_eq!(*circuit_box(client), before);
        assert_eq!(ask(&mut stage, who), 1);
        assert_alike(&stage.server, &stage.client.sim);
    }
    let bx = circuit_box(&stage.client.sim).clone();
    assert_eq!(bx.components.len(), 2);
    // The AND itself is used up first, then a circuit.
    let used: Vec<&str> = bx.components.iter().map(|c| c.resource.as_str()).collect();
    assert_eq!(used, ["andcomponent", "fpgacircuit"]);
    let [a, b] = [bx.components[0].id, bx.components[1].id];
    // Wires: from a pin, between the components, to a pin.
    let ends = [
        (pin("signal_in1"), of(a, "signal_in1")),
        (of(a, "signal_out"), of(b, "signal_in1")),
        (of(b, "signal_out"), pin("signal_out1")),
    ];
    for (from, to) in ends {
        let client = &mut stage.client.sim;
        client
            .circuit_box_add_wire(BOX, from, to, "redwire")
            .expect("may ask");
        assert_eq!(ask(&mut stage, who), 1);
        assert_alike(&stage.server, &stage.client.sim);
    }
    let bx = circuit_box(&stage.client.sim).clone();
    assert_eq!(bx.wires.len(), 3);
    let inner = bx.wires.iter().find_map(|w| w.backing).expect("an item");
    assert!(stage.client.sim.net_entity(inner).is_some());
    // The signal goes the same way on both sides.
    for sim in [&mut stage.server, &mut stage.client.sim] {
        sim.set_signal_log(true);
        assert!(sim.send_signal(bx.components[0].item, "signal_out", "1"));
        sim.tick();
        let log = sim.take_signal_log();
        let arrived = |s: &abyssal_sim::sim::signals::SentSignal| {
            s.item == bx.components[0].item && s.connection == "signal_out"
        };
        assert!(log.iter().any(arrived), "{log:?}");
    }
    // Moving, also a node of pins; then a component goes with its wires.
    let client = &mut stage.client.sim;
    client
        .circuit_box_move(BOX, &[a], &[IoKind::Output], &[], [16.0, -8.0])
        .expect("may ask");
    ask(&mut stage, who);
    assert_alike(&stage.server, &stage.client.sim);
    let bx = circuit_box(&stage.client.sim);
    assert_eq!(bx.components[0].position, [16.0, 42.0]);
    assert_eq!(bx.output_node.position, [528.0, -8.0]);
    let client = &mut stage.client.sim;
    client
        .circuit_box_remove_components(Some(who), BOX, &[b])
        .expect("may ask");
    ask(&mut stage, who);
    assert_alike(&stage.server, &stage.client.sim);
    assert_eq!(circuit_box(&stage.client.sim).wires.len(), 1);
    assert!(stage.client.sim.net_entity(inner).is_none());
    let client = &mut stage.client.sim;
    client.circuit_box_remove_wires(BOX, &[0]).expect("may ask");
    ask(&mut stage, who);
    assert_alike(&stage.server, &stage.client.sim);
    assert!(circuit_box(&stage.client.sim).wires.is_empty());
}

#[test]
fn labels_and_names_of_pins_go_both_ways() {
    let scene = Scene::new();
    let (mut stage, who) = scene.stage();
    let step = |stage: &mut Stage, f: &dyn Fn(&mut Simulation)| {
        f(&mut stage.client.sim);
        ask(stage, who);
        assert_alike(&stage.server, &stage.client.sim);
    };
    step(&mut stage, &|sim| {
        let made = sim.circuit_box_add_label(BOX, [10.0, 20.0], [0, 0, 255, 255]);
        made.expect("may ask");
    });
    step(&mut stage, &|sim| {
        sim.circuit_box_edit_label(BOX, 0, [1, 2, 3], "Head", "Text")
            .expect("may ask");
    });
    step(&mut stage, &|sim| {
        // Smaller than labels can be.
        sim.circuit_box_resize_label(BOX, 0, [30.0, 40.0], [1.0, 500.0])
            .expect("may ask");
    });
    let label = circuit_box(&stage.client.sim).labels[0].clone();
    assert_eq!(
        (label.header.as_str(), label.body.as_str()),
        ("Head", "Text")
    );
    assert_eq!((label.color, label.size), ([1, 2, 3, 255], [128.0, 500.0]));
    let names = |name: &str| vec![("signal_in1".to_owned(), name.to_owned())];
    step(&mut stage, &|sim| {
        sim.circuit_box_rename_pins(BOX, IoKind::Input, &names("lamp"))
            .expect("may ask");
    });
    let view = stage.client.sim.circuit_box_view(BOX).expect("a view");
    assert_eq!(view.inputs[0].label_override.as_deref(), Some("lamp"));
    step(&mut stage, &|sim| {
        sim.circuit_box_rename_pins(BOX, IoKind::Input, &names(""))
            .expect("may ask");
    });
    assert!(
        circuit_box(&stage.client.sim)
            .input_node
            .overrides
            .is_empty()
    );
    step(&mut stage, &|sim| {
        sim.circuit_box_remove_labels(BOX, &[0]).expect("may ask");
    });
    assert!(circuit_box(&stage.client.sim).labels.is_empty());
}

#[test]
fn a_locked_or_distant_box_stays_as_it_is() {
    let scene = Scene::new();
    let (mut stage, who) = scene.stage();
    let label = |sim: &mut Simulation| sim.circuit_box_add_label(BOX, [0.0; 2], [0, 0, 255, 255]);
    // Locked on the server only: the client may ask in vain.
    stage
        .server
        .set_circuit_box_locked(BOX, true)
        .expect("locks");
    label(&mut stage.client.sim).expect("may ask");
    ask(&mut stage, who);
    assert!(circuit_box(&stage.server).labels.is_empty());
    let client = &mut stage.client.sim;
    client.set_circuit_box_locked(BOX, true).expect("locks");
    assert_eq!(label(client), Err(CircuitBoxError::Locked));
    stage
        .server
        .set_circuit_box_locked(BOX, false)
        .expect("opens");
    let client = &mut stage.client.sim;
    client.set_circuit_box_locked(BOX, false).expect("opens");
    // From the other end of the room.
    assert!(stage.server.teleport_character(who, [700.0, -85.0]));
    label(&mut stage.client.sim).expect("may ask");
    ask(&mut stage, who);
    assert!(circuit_box(&stage.server).labels.is_empty());
    assert!(circuit_box(&stage.client.sim).labels.is_empty());
}

#[test]
fn everybody_sees_who_has_selected_what() {
    let scene = Scene::new();
    let (mut stage, who) = scene.stage();
    stage
        .server
        .circuit_box_add_label(BOX, [0.0; 2], [0, 0, 255, 255])
        .expect("a label");
    stage.pass();
    assert!(stage.server.select_item(who, Some(BOX)));
    let chosen = BoxItems {
        nodes: vec![IoKind::Input],
        labels: vec![0],
        ..BoxItems::default()
    };
    stage.client.sim.circuit_box_select(who, BOX, &chosen);
    // Nodes and wires are asked for separately.
    assert_eq!(ask(&mut stage, who), 2);
    let selected = stage.client.sim.circuit_box_selection(BOX);
    assert_eq!(selected.nodes, [(IoKind::Input, who)]);
    assert_eq!(selected.labels, [(0, who)]);
    assert_alike(&stage.server, &stage.client.sim);
    // Who leaves the box lets go of everything.
    assert!(stage.server.select_item(who, None));
    stage.pass();
    assert_eq!(
        stage.client.sim.circuit_box_selection(BOX),
        Default::default()
    );
}

#[test]
fn who_comes_late_gets_the_whole_box() {
    let scene = Scene::new();
    let (mut stage, who) = scene.stage();
    let and = stage.server.prefab_index("andcomponent").expect("and");
    let server = &mut stage.server;
    let a = server.circuit_box_add_component(Some(who), BOX, and, [0.0; 2]);
    let a = a.expect("placed");
    server
        .circuit_box_add_wire(BOX, pin("signal_in2"), of(a, "signal_in2"), "redwire")
        .expect("a wire");
    stage.pass();
    // The same way twice: a step that is only told once would lead elsewhere.
    for _ in 0..2 {
        let server = &mut stage.server;
        server
            .circuit_box_move(BOX, &[a], &[], &[], [100.0, 0.0])
            .expect("moves");
        stage.pass();
    }
    assert_alike(&stage.server, &stage.client.sim);
    let late = stage.latecomer(&scene.world, &|| scene.sim(), &scene.start());
    assert_eq!(circuit_box(&late.sim).components[0].position, [200.0, 0.0]);
    assert_alike(&stage.server, &late.sim);
    // It is told again to those who know it, too.
    assert_alike(&stage.server, &stage.client.sim);
}
