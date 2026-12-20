// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Item containers and character inventories on hand-written submarines
//! (`docs/specs/item-containers.md` §17, `docs/specs/inventory.md` §18).

use std::path::{Path, PathBuf};

use abyssal_content::characters::{CharacterFile, CharacterFs, CharacterPrefabs};
use abyssal_content::prefabs::inventory::slot;
use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_sim::sim::LocalRect;
use abyssal_sim::sim::inventory::{InventoryEvent, PutOptions};
use abyssal_sim::{EntityId, EntityKind, SimOptions, Simulation, World};
use abyssal_xml::Document;

const ITEMS: &str = r#"<Items>
  <Item identifier="wire"><Sprite texture="w.png" sourcerect="0,0,4,4"/><Wire/></Item>
  <Item identifier="shelf"><Sprite texture="s.png" sourcerect="0,0,100,50"/>
    <ItemContainer capacity="2" maxstacksize="1" hideitems="false" itempos="10,-10" iteminterval="20,0">
      <Containable items="tool"/>
    </ItemContainer>
    <ConnectionPanel><output name="contained_items"/><output name="contained_conditions"/>
      <output name="contained_conditions_percentage"/></ConnectionPanel>
  </Item>
  <Item identifier="wrench" tags="tool,smallitem"><Sprite texture="r.png" sourcerect="0,0,8,8"/>
    <Body width="8" height="8"/><Holdable slots="Any,RightHand,LeftHand"/></Item>
  <Item identifier="rock" tags="smallitem"><Sprite texture="k.png" sourcerect="0,0,8,8"/><Pickable slots="Any"/></Item>
</Items>"#;

fn map_prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<PathBuf> { None };
    let doc: &'static Document = Box::leak(Box::new(Document::parse(ITEMS).expect("items")));
    let prefabs = MapPrefabs::build(&[PrefabFile {
        root: &doc.root,
        priority: 0,
        package: "Test",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Item,
    }]);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

fn load(body: &str) -> (World, MapPrefabs) {
    let prefabs = map_prefabs();
    let xml = format!(
        r#"<Submarine name="Inv" gameversion="1.15.40.0"><Hull ID="1" rect="-500,500,1000,1000"/>{body}</Submarine>"#
    );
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
    (world, prefabs)
}

fn item(world: &World, id: u16) -> &abyssal_sim::entities::Item {
    match &world.submarines[0]
        .entity(EntityId(id))
        .expect("entity")
        .kind
    {
        EntityKind::Item(i) => i,
        _ => panic!("not an item"),
    }
}

/// item-containers.md §10.2: a slot index beyond the capacity is never
/// filled (legacy saves); items the rules refuse stay loose.
#[test]
fn load_applies_container_rules() {
    let (world, _) = load(
        r#"<Item ID="2" name="" identifier="shelf" rect="0,0,100,50"><ItemContainer contained="3;4,5,6"/></Item>
           <Item ID="3" name="" identifier="wrench" rect="0,0,8,8"/>
           <Item ID="4" name="" identifier="wrench" rect="0,0,8,8"/>
           <Item ID="5" name="" identifier="rock" rect="0,0,8,8"/>
           <Item ID="6" name="" identifier="wrench" rect="0,0,8,8"/>"#,
    );
    let shelf = item(&world, 2);
    // Slot limit 1: the second wrench of slot 0 is refused; the rock does
    // not match; slot 2 is beyond the capacity.
    assert_eq!(shelf.contained, vec![vec![EntityId(3)], vec![]]);
    assert_eq!(item(&world, 3).container, Some(EntityId(2)));
    for id in [4, 5, 6] {
        assert_eq!(item(&world, id).container, None, "{id}");
    }
    let r = &world.submarines[0].containers;
    assert_eq!(
        (r.listed, r.inserted, r.legacy_slots, r.refused),
        (4, 1, 1, 2)
    );
}

/// item-containers.md §8.1–§8.2: a body-less container places its items
/// from `itempos` with `iteminterval` steps; rects are truncated.
#[test]
fn contained_positions() {
    let (world, prefabs) = load(
        r#"<Item ID="2" name="" identifier="shelf" rect="0,0,100,50"><ItemContainer contained="3,4"/></Item>
           <Item ID="3" name="" identifier="wrench" rect="200,200,8,8"/>
           <Item ID="4" name="" identifier="wrench" rect="200,200,8,8"/>"#,
    );
    let sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let snap = sim.snapshot();
    let pos: Vec<[f32; 2]> = snap
        .inventories
        .positions
        .iter()
        .map(|p| p.position)
        .collect();
    assert_eq!(pos, vec![[10.0, -10.0], [30.0, -10.0]]);
    let index = sim.world().resource::<abyssal_sim::sim::EntityIndex>();
    let rect = |id| {
        sim.world()
            .get::<LocalRect>(index.get(EntityId(id)).expect("entity"))
            .expect("rect")
            .0
    };
    assert_eq!((rect(3).x, rect(3).y), (6, -6));
    assert_eq!((rect(4).x, rect(4).y), (26, -6));
    assert_eq!(snap.inventories.containers.len(), 1);
    assert_eq!(snap.inventories.containers[0].slots.len(), 2);
}

/// item-containers.md §7.3: the outputs are sent every update, empty until
/// a value changed once.
#[test]
fn contained_signals_start_empty() {
    let (world, prefabs) = load(
        r#"<Item ID="2" name="" identifier="shelf" rect="0,0,100,50"/>
           <Item ID="3" name="" identifier="shelf" rect="0,0,100,50"><ItemContainer contained="4"/></Item>
           <Item ID="4" name="" identifier="wrench" rect="0,0,8,8"/>"#,
    );
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    sim.set_signal_log(true);
    sim.tick();
    sim.tick();
    let log = sim.take_signal_log();
    let values = |id: u16, name: &str| -> Vec<String> {
        log.iter()
            .filter(|s| s.item == EntityId(id) && s.connection == name)
            .map(|s| s.value.clone())
            .collect()
    };
    assert_eq!(
        values(2, "contained_items"),
        vec![String::new(), String::new()]
    );
    assert_eq!(
        values(3, "contained_items"),
        vec!["1".to_owned(), "1".to_owned()]
    );
    assert_eq!(
        values(3, "contained_conditions_percentage"),
        vec!["100", "100"]
    );
}

struct MemFs(Vec<(String, String)>);

impl CharacterFs for MemFs {
    fn resolve(&self, _package: usize, raw: &str) -> Option<PathBuf> {
        let wanted = format!("/{}", raw.replace('\\', "/").trim_end_matches('/')).to_lowercase();
        for (path, _) in &self.0 {
            let lower = path.to_lowercase();
            if lower == wanted {
                return Some(PathBuf::from(path));
            }
            if lower.starts_with(&format!("{wanted}/")) {
                return Some(PathBuf::from(&path[..wanted.len()]));
            }
        }
        None
    }

    fn list_files(&self, dir: &Path) -> Vec<PathBuf> {
        self.0
            .iter()
            .map(|(p, _)| PathBuf::from(p))
            .filter(|p| p.parent() == Some(dir))
            .collect()
    }

    fn load(&self, path: &Path) -> Result<Document, String> {
        let text = self
            .0
            .iter()
            .find(|(p, _)| Path::new(p) == path)
            .map(|(_, c)| c)
            .ok_or_else(|| format!("{} not found", path.display()))?;
        Document::parse(text).map_err(|e| e.to_string())
    }
}

const DUMMY: &str = r#"<Character SpeciesName="Dummy" humanoid="true">
  <health vitality="100"/>
  <inventory slots="Card, RightHand, LeftHand, Any, Any" accessiblewhenalive="true"/>
  <ragdolls folder="default"/>
  <animations folder="default"/>
</Character>"#;

const DUMMY_RAGDOLL: &str = r#"<Ragdoll mainlimb="Torso">
  <collider radius="20" height="60"/>
  <limb id="0" type="Torso" radius="15" height="40"/>
  <limb id="1" type="RightHand" radius="4"/>
  <limb id="2" type="LeftHand" radius="4"/>
  <joint limb1="0" limb2="1" limb1anchor="10,0" limb2anchor="0,0" weldjoint="true"/>
  <joint limb1="0" limb2="2" limb1anchor="-10,0" limb2anchor="0,0" weldjoint="true"/>
</Ragdoll>"#;

const DUMMY_WALK: &str =
    r#"<DummyWalk animationtype="Walk" movementspeed="1" headposition="1.0" torsoposition="0.8"/>"#;

fn characters() -> CharacterPrefabs {
    let files = [
        ("/Content/Characters/Dummy/Dummy.xml", DUMMY),
        (
            "/Content/Characters/Dummy/Ragdolls/DummyDefaultRagdoll.xml",
            DUMMY_RAGDOLL,
        ),
        (
            "/Content/Characters/Dummy/Animations/DummyWalk.xml",
            DUMMY_WALK,
        ),
    ];
    let fs = MemFs(
        files
            .iter()
            .map(|(p, c)| ((*p).to_owned(), (*c).to_owned()))
            .collect(),
    );
    let doc: &'static Document = Box::leak(Box::new(Document::parse(DUMMY).expect("character")));
    let list = vec![CharacterFile {
        root: &doc.root,
        priority: 0,
        package: "Test",
        file: files[0].0.trim_start_matches('/').to_owned(),
        path: PathBuf::from(files[0].0),
        vanilla: true,
    }];
    let prefabs = CharacterPrefabs::build(&list, &fs);
    assert!(prefabs.errors.is_empty(), "{:?}", prefabs.errors);
    prefabs
}

/// inventory.md §6, §7.3, §8.1 through the simulation API.
#[test]
fn character_picks_equips_and_drops() {
    let (world, prefabs) = load(
        r#"<Item ID="2" name="" identifier="wrench" rect="0,0,8,8"/>
           <Item ID="3" name="" identifier="shelf" rect="0,0,100,50"/>"#,
    );
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    let chars = characters();
    let ch = sim
        .spawn_character(&chars, "Dummy", [0.0, 0.0])
        .expect("spawns");
    assert!(sim.create_character_inventory(&chars, ch, ""));
    assert!(!sim.create_character_inventory(&chars, ch, ""));
    assert_eq!(
        sim.character_slot_types(ch),
        vec![
            slot::CARD,
            slot::RIGHT_HAND,
            slot::LEFT_HAND,
            slot::ANY,
            slot::ANY
        ]
    );
    let wrench = EntityId(2);
    assert!(sim.pick_item(ch, wrench));
    let inv = sim
        .inventories()
        .and_then(|s| s.character_inventory(ch))
        .expect("inventory");
    assert_eq!(
        sim.inventories()
            .unwrap()
            .get(inv)
            .unwrap()
            .find_all(wrench),
        vec![3]
    );
    // A picked item's body is disabled.
    let body = sim.physics().body(wrench).expect("body");
    assert!(!sim.physics().solver().body(body).unwrap().is_enabled());
    assert!(sim.put_item_at(inv, 1, wrench, PutOptions::default()));
    assert_eq!(
        sim.inventories()
            .unwrap()
            .get(inv)
            .unwrap()
            .find_all(wrench),
        vec![1, 3]
    );
    assert!(sim.inventory_hooks().iter().any(|e| matches!(
        e,
        InventoryEvent::Equipped { item, .. } if *item == wrench
    )));
    let snap = sim.snapshot();
    assert_eq!(snap.inventories.characters[0].slots.len(), 2);
    // Into the shelf (containable `tool`), then dropped.
    assert!(sim.put_in_container(EntityId(3), 0, wrench, Some(ch)));
    assert_eq!(
        sim.inventories().unwrap().container_of(wrench),
        Some(EntityId(3))
    );
    assert!(
        sim.inventories()
            .unwrap()
            .get(inv)
            .unwrap()
            .find(wrench)
            .is_none()
    );
    assert!(sim.drop_item(wrench, Some(ch)));
    assert!(sim.inventories().unwrap().parent(wrench).is_none());
    assert!(sim.physics().solver().body(body).unwrap().is_enabled());
    sim.tick();
}
