// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Properties that a client's player changes by name: as bytes to the server, and from there to
//! everybody (`docs/specs/net-client-simulation.md`, "Properties").

mod stage;
mod walker;

use std::path::PathBuf;
use std::sync::Arc;

use abyssal_content::prefabs::editable::PropertyValue;
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_net::bridge::components::{ComponentRequest, apply_component_request};
use abyssal_net::bridge::properties::serve_property;
use abyssal_net::client_requests::{Ask, Requests};
use abyssal_net::event_dispatch::{Layout, Layouts};
use abyssal_net::event_queue::ClientEvents;
use abyssal_net::property_change::PropertyChange;
use abyssal_net::{BitReader, BitWriter};
use abyssal_sim::sim::characters::MovementInput;
use abyssal_sim::sim::signals::logic::Logic;
use abyssal_sim::{EntityId, SimOptions, Simulation, World};
use abyssal_xml::Document;
use stage::Stage;

const ITEMS: &str = r#"<Items>
  <Item identifier="headset"><Sprite texture="h.png" sourcerect="0,0,20,20"/><Body width="20" height="20"/>
    <Holdable slots="Any,RightHand,LeftHand"/><WifiComponent linktochat="true" range="20000"/></Item>
  <Item identifier="sign"><Sprite texture="s.png" sourcerect="0,0,32,32"/>
    <Terminal canbeselected="true"/><LightComponent lightcolor="255,255,255,255" range="50"/></Item>
  <Item identifier="sealed"><Sprite texture="s.png" sourcerect="0,0,32,32"/>
    <MemoryComponent value="old" allowingameediting="false"/><Terminal canbeselected="true"/></Item>
</Items>"#;

const STRUCTURES: &str = r#"<prefabs>
  <wall identifier="wall" body="true" width="16" height="16"><Sprite texture="w.png" sourcerect="0,0,16,16"/></wall>
</prefabs>"#;

const SUB: &str = r#"<Submarine name="Room" gameversion="1.15.40.0">
  <Hull ID="1" rect="-800,200,1600,400"/>
  <Structure ID="2" name="" identifier="wall" rect="-816,-200,1632,32"/>
  <Item ID="3" name="" identifier="sign" rect="0,-100,32,32"/>
  <Item ID="4" name="" identifier="sign" rect="700,-100,32,32"/>
  <Item ID="5" name="" identifier="sealed" rect="40,-100,32,32"/>
</Submarine>"#;

const NEAR: EntityId = EntityId(3);
const FAR: EntityId = EntityId(4);
const SEALED: EntityId = EntityId(5);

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

    /// The room with somebody who has a headset, and a second client.
    fn stage(&self) -> (Stage, EntityId, EntityId) {
        let chars = walker::characters();
        let content = stage::content(&self.prefabs, chars.clone());
        let mut stage = Stage::new(content, &self.world, &|| self.sim(), &|_| {});
        let made = stage
            .server
            .spawn_character(&chars, "Walker", [16.0, -85.0]);
        let who = made.expect("spawn");
        assert!(stage.server.create_character_inventory(&chars, who, ""));
        let still = Some(MovementInput::default());
        assert!(stage.server.set_character_input(who, still));
        let headset = stage.server.spawn_item_in_inventory(who, "headset");
        let headset = headset.expect("a headset");
        stage.play(1.0);
        let other = stage.latecomer(&self.world, &|| self.sim(), &self.start());
        stage.others.push(other);
        (stage, who, headset)
    }
}

/// What the client's player has just done reaches the server as bytes. Returns how many messages
/// that took.
fn ask(stage: &mut Stage, requests: &mut Requests, who: EntityId) -> usize {
    let mut events = ClientEvents::default();
    let client = &mut stage.client;
    requests.collect(&mut client.sim, &client.layouts, who, 1, 1.0, &mut events);
    let (sim, layouts) = (&client.sim, &client.layouts);
    let mut body = |ask: &Ask| requests.body(sim, layouts, ask);
    let packet = events.next_packet(0, 1.0, 0, &mut body);
    let asked = packet.map_or_else(Vec::new, |p| p.events);
    for event in &asked {
        let Some(Layout::Item(layout)) = stage.watch.layouts.get(event.entity_id) else {
            panic!("an event for {}", event.entity_id);
        };
        let layout = Arc::clone(layout);
        let item = EntityId(event.entity_id);
        let mut r = BitReader::new(&event.body);
        assert_eq!(r.read_u16(), Ok(1), "the input it belongs to");
        match r.read_ranged_i32(0, 15).expect("a kind") {
            0 => {
                let index = layout.read_component(&mut r).expect("a component");
                let kind = &layout.components[index];
                let request = ComponentRequest::read(kind, 1, &mut r).expect("reads");
                apply_component_request(&mut stage.server, Some(who), item, index, &request);
            }
            3 => {
                let change = PropertyChange::read_wish(&layout, &mut r).expect("reads");
                serve_property(&mut stage.server, Some(who), item, &change, true);
            }
            kind => panic!("an event of kind {kind}"),
        }
    }
    stage.pass();
    asked.len()
}

fn value(
    sim: &Simulation,
    item: EntityId,
    component: Option<usize>,
    name: &str,
) -> Option<PropertyValue> {
    sim.net_property(item, sim.net_property_place(item, component, name)?)
}

/// The two clients have what the server has.
fn assert_told(stage: &Stage, item: EntityId, component: Option<usize>, name: &str) {
    let there = value(&stage.server, item, component, name);
    assert!(there.is_some(), "{name}");
    assert_eq!(value(&stage.client.sim, item, component, name), there);
    assert_eq!(value(&stage.others[0].sim, item, component, name), there);
}

#[test]
fn the_channel_of_a_radio_goes_from_one_client_to_the_other() {
    let scene = Scene::new();
    let (mut stage, who, headset) = scene.stage();
    let mut requests = Requests::default();
    ask(&mut stage, &mut requests, who);
    let radio = 1;
    assert!(stage.client.sim.set_radio_channel(headset, 1234));
    assert_eq!(ask(&mut stage, &mut requests, who), 1);
    let channel = value(&stage.server, headset, Some(radio), "Channel");
    assert_eq!(channel, Some(PropertyValue::Int(1234)));
    assert_told(&stage, headset, Some(radio), "Channel");
    // One of the ten buttons, which go with all that the radio is set to.
    assert!(stage.client.sim.set_radio_preset(headset, 4, 77));
    assert_eq!(ask(&mut stage, &mut requests, who), 1);
    for sim in [&stage.server, &stage.client.sim, &stage.others[0].sim] {
        let e = sim.net_entity(headset).expect("the headset");
        let Some(Logic::Wifi(wifi)) = sim.net_logic(e, radio) else {
            panic!("a radio");
        };
        assert_eq!((wifi.channel, wifi.channel_memory[4]), (1234, 77));
    }
    // Who comes later hears it too.
    let late = stage.latecomer(&scene.world, &|| scene.sim(), &scene.start());
    let told = value(&late.sim, headset, Some(radio), "Channel");
    assert_eq!(told, Some(PropertyValue::Int(1234)));
}

#[test]
fn only_who_gets_at_an_item_changes_it() {
    let scene = Scene::new();
    let (mut stage, who, _) = scene.stage();
    let mut requests = Requests::default();
    ask(&mut stage, &mut requests, who);
    let red = PropertyValue::Color([255, 0, 0, 255]);
    let white = PropertyValue::Color([255; 4]);
    for (item, there) in [(NEAR, &red), (FAR, &white)] {
        // Here it is so at once, as in the original; the server may see it differently.
        let client = &mut stage.client.sim;
        assert!(client.edit_property(item, Some(1), "LightColor", &red));
        assert_eq!(
            value(client, item, Some(1), "LightColor").as_ref(),
            Some(&red)
        );
        assert_eq!(ask(&mut stage, &mut requests, who), 1);
        let light = value(&stage.server, item, Some(1), "LightColor");
        assert_eq!(light.as_ref(), Some(there), "{}", item.0);
        assert_told(&stage, item, Some(1), "LightColor");
    }
    // The component does not want it, whoever asks.
    let new = PropertyValue::Text("new".to_owned());
    let client = &mut stage.client.sim;
    client.edit_property(SEALED, Some(0), "Value", &new);
    assert_eq!(ask(&mut stage, &mut requests, who), 1);
    let kept = value(&stage.server, SEALED, Some(0), "Value");
    assert_eq!(kept, Some(PropertyValue::Text("old".to_owned())));
    assert_told(&stage, SEALED, Some(0), "Value");
}

#[test]
fn a_client_cannot_mean_what_only_the_editor_changes() {
    let scene = Scene::new();
    let (mut stage, who, _) = scene.stage();
    let Some(Layout::Item(layout)) = stage.watch.layouts.get(NEAR.0) else {
        panic!("a layout");
    };
    let mut w = BitWriter::new();
    w.write_string("Range");
    w.write_f32(2000.0);
    let bytes = w.finish();
    let wish = PropertyChange::read_wish(layout, &mut BitReader::new(&bytes)).expect("reads");
    let before = value(&stage.server, NEAR, Some(1), "Range");
    serve_property(&mut stage.server, Some(who), NEAR, &wish, true);
    assert_eq!(value(&stage.server, NEAR, Some(1), "Range"), before);
}

#[test]
fn a_window_hangs_where_a_player_has_moved_it() {
    let scene = Scene::new();
    let (mut stage, who, _) = scene.stage();
    let mut requests = Requests::default();
    ask(&mut stage, &mut requests, who);
    let client = &mut stage.client.sim;
    let (at, fixed) = (PropertyValue::Point([-40, 25]), PropertyValue::Bool(true));
    client.edit_property(NEAR, Some(0), "GuiFrameOffset", &at);
    client.edit_property(NEAR, Some(0), "LockGuiFramePosition", &fixed);
    assert_eq!(ask(&mut stage, &mut requests, who), 2);
    let there = (Some([-40, 25]), Some(true));
    assert_eq!(stage.server.window_place(NEAR, 0), there);
    assert_eq!(stage.others[0].sim.window_place(NEAR, 0), there);
    // The name means the first component that has it. The window of the second one is moved here
    // only: the others would see the first one move.
    let elsewhere = PropertyValue::Point([90, 90]);
    let client = &mut stage.client.sim;
    client.edit_property(NEAR, Some(1), "GuiFrameOffset", &elsewhere);
    assert_eq!(client.window_place(NEAR, 1).0, Some([90, 90]));
    assert_eq!(ask(&mut stage, &mut requests, who), 0);
    assert_eq!(stage.others[0].sim.window_place(NEAR, 0), there);
}

#[test]
fn what_the_server_changes_itself_is_told() {
    let scene = Scene::new();
    let (mut stage, _, headset) = scene.stage();
    let tags = PropertyValue::Text("smallitem,id_captain".to_owned());
    assert!(stage.server.edit_property(headset, None, "Tags", &tags));
    stage.pass();
    assert_told(&stage, headset, None, "Tags");
    let has = |sim: &Simulation| value(sim, headset, None, "Tags");
    assert_eq!(has(&stage.client.sim), Some(tags));
}
