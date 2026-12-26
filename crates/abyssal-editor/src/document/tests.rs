// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

use super::*;

const SUB: &str = r#"<Submarine name="Tub" gameversion="1.15.41.0" mystery="kept">
  <Hull ID="7" rect="100,200,320,160" water="0"/>
  <Structure name="" identifier="wall" ID="3" rect="96,216,320,16"/>
  <Item name="" identifier="cable" ID="5" rect="100,100,16,16">
    <Wire nodes="104;200;184;40.5"/>
  </Item>
  <WayPoint ID="9" x="260" y="120" spawn="Path"/>
  <LinkedSubmarine name="Boat" pos="300,40"><Hull ID="1" rect="0,0,10,10"/></LinkedSubmarine>
  <Puzzle piece="1"/>
</Submarine>"#;

fn open(text: &str) -> Document {
    Document::open(text.as_bytes(), &MapPrefabs::default()).unwrap()
}

#[test]
fn the_middle_of_the_rooms_is_the_origin() {
    let d = open(SUB);
    // Its middle is 260,120, which lies on the grid at 256,112.
    let of = |id| d.by_id(id).unwrap();
    assert_eq!(of(7).rect(), Some([-156, 88, 320, 160]));
    assert_eq!(of(3).rect(), Some([-160, 104, 320, 16]));
    let wire = of(5).element.child("Wire").unwrap();
    assert_eq!(wire.attr("nodes"), Some("-152;88;-72;-71.5"));
    assert_eq!(of(9).element.attr("x"), Some("4"));
    let linked = d
        .entities()
        .iter()
        .find(|e| e.kind == EntityType::LinkedSubmarine);
    let linked = &linked.unwrap().element;
    assert_eq!(linked.attr("pos"), Some("44,-72"));
    // What is in it stays as it is.
    assert_eq!(
        linked.child("Hull").unwrap().attr("rect"),
        Some("0,0,10,10")
    );
    // Opened again nothing moves any more.
    let root = d.root(d.header().clone());
    let again = Document::from_root(root, &MapPrefabs::default()).unwrap();
    assert_eq!(again.by_id(7).unwrap().rect(), Some([-156, 88, 320, 160]));
}

#[test]
fn entities_are_written_by_their_ids_and_the_unknown_stays() {
    let d = open(SUB);
    let root = d.root(d.header().clone());
    let names: Vec<&str> = root.elements().map(|(_, e)| e.name()).collect();
    let all = [
        "Structure",
        "Item",
        "Hull",
        "WayPoint",
        "LinkedSubmarine",
        "Puzzle",
    ];
    assert_eq!(names, all);
    assert_eq!(root.attr("mystery"), Some("kept"));
    assert_eq!(d.free_id(), Some(1));
}

#[test]
fn entities_come_and_go_with_their_handles() {
    let mut d = open(SUB);
    let wall = d.by_id(3).unwrap().handle;
    let (place, taken) = d.take(wall).unwrap();
    assert!(d.get(wall).is_none() && d.take(wall).is_none());
    assert_eq!(place, 1);
    d.insert(
        place,
        taken.kind,
        taken.element,
        Look::default(),
        Some(wall),
    );
    assert_eq!(d.place(wall), Some(1));
    let mut new = RawElement::new("Gap");
    new.set_attr("ID", d.free_id().unwrap().to_string());
    let gap = d.insert(99, EntityType::Gap, new, Look::default(), None);
    assert!(gap != wall && d.free_id() == Some(2));
    assert_eq!(d.entities().last().unwrap().handle, gap);
}

#[test]
fn broken_files_are_refused() {
    let open = |t: &str| Document::open(t.as_bytes(), &MapPrefabs::default());
    assert!(matches!(open("<Submarine"), Err(OpenError::Xml(_))));
    let odd = open(r#"<Submarine gameversion="soon"/>"#);
    assert_eq!(odd.unwrap_err(), OpenError::Version("soon".to_owned()));
    // A newer version is not taken back to ours.
    let newer = open(r#"<Submarine gameversion="2.0.0.0"/>"#).unwrap();
    assert_eq!(newer.header().attr("gameversion"), Some("2.0.0.0"));
    let older = open(r#"<Submarine gameversion="1.0.0.0"/>"#).unwrap();
    assert_eq!(older.header().attr("gameversion"), Some(GAME_VERSION));
}

#[test]
fn the_list_has_the_order_of_the_original() {
    let look = |prefab, texture, wall: Option<f32>| Look {
        prefab: Some(prefab),
        texture: Some(texture),
        depth: wall,
        wall: wall.is_some(),
    };
    let mut d = Document::new("Tub");
    let mut names = Vec::new();
    let mut add = |look: Look, name: &'static str| {
        let place = d.place_for(look);
        d.insert(place, EntityType::Item, RawElement::new("Item"), look, None);
        names.insert(place, name);
    };
    add(Look::default(), "room");
    add(look(1, 1, None), "lamp");
    add(look(2, 2, None), "pump");
    // Beside the first of its kind, or the first with its texture.
    add(look(1, 1, None), "lamp 2");
    add(look(3, 2, None), "valve");
    add(look(9, 9, None), "new");
    // Walls stand by their depth; what is no wall counts as the deepest.
    add(look(5, 5, Some(0.5)), "wall");
    add(look(6, 5, Some(0.8)), "back wall");
    add(look(6, 5, Some(0.1)), "front wall");
    let walls = ["back wall", "wall", "front wall"];
    let others = ["room", "lamp", "lamp 2", "pump", "valve", "new"];
    assert_eq!(names, [&others[..], &walls[..]].concat());
}
