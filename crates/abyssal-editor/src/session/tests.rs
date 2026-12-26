// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

use abyssal_content::prefabs::{PrefabFile, PrefabKind};
use abyssal_xml::Document as Xml;
use abyssal_xml::lossless::RawDocument;

use super::*;
use crate::catalogue::{ITEM, component};

const ITEMS: &str = r#"<Items>
  <Item identifier="lamp" category="Electrical" subcategory="lights" width="16" height="16" scale="1">
    <Sprite texture="a.png" sourcerect="0,0,16,16" depth="0.5"/>
    <LightComponent range="100"/>
    <ConnectionPanel><input name="power"/></ConnectionPanel>
  </Item>
  <Item identifier="cabinet" width="32" height="32" scale="1">
    <Sprite texture="b.png" sourcerect="0,0,32,32" depth="0.8"/><ItemContainer capacity="3"/>
  </Item>
  <Item identifier="cable" width="8" height="8" scale="1">
    <Sprite texture="c.png" sourcerect="0,0,8,8" depth="0.4"/><Wire/>
  </Item>
  <Item identifier="door" width="16" height="96" scale="1">
    <Sprite texture="d.png" sourcerect="0,0,16,96" depth="0.6"/><Door horizontal="false"/>
  </Item>
</Items>"#;
const WALLS: &str = r#"<Structures>
  <Wall identifier="wall" width="64" height="16" body="true" resizehorizontal="true">
    <Sprite texture="w.png" sourcerect="0,0,64,16" depth="0.3"/>
  </Wall>
</Structures>"#;

/// Two lamps with a cable between them, a cabinet with a lamp in it, a wall, a door with its gap, a room.
const SUB: &str = r#"<Submarine gameversion="1.15.41.0">
  <Hull ID="1" rect="-320,160,640,320"/>
  <Structure name="" identifier="wall" ID="2" rect="-320,176,640,16"/>
  <Item name="" identifier="lamp" ID="3" rect="0,0,16,16" linked="4">
    <ConnectionPanel><input name="power"><link w="5" i="0"/></input></ConnectionPanel></Item>
  <Item name="" identifier="lamp" ID="4" rect="160,0,16,16" linked="3">
    <ConnectionPanel><input name="power"><link w="5" i="1"/></input></ConnectionPanel></Item>
  <Item name="" identifier="cable" ID="5" rect="80,0,8,8"><Wire nodes="8;-8;88;40;168;-8"/></Item>
  <Item name="" identifier="cabinet" ID="6" rect="-160,0,32,32"><ItemContainer contained=",7,"/></Item>
  <Item name="" identifier="lamp" ID="7" rect="-160,0,16,16"/>
  <Item name="" identifier="door" ID="8" rect="240,96,16,96" linked="9"/>
  <Gap ID="9" horizontal="true" rect="240,96,16,96"/>
</Submarine>"#;

fn prefabs() -> MapPrefabs {
    let none = |_: &str| -> Option<std::path::PathBuf> { None };
    let (items, walls) = (Xml::parse(ITEMS).unwrap(), Xml::parse(WALLS).unwrap());
    let file = |root, kind| PrefabFile {
        root,
        priority: 0,
        package: "Vanilla",
        folder: String::new(),
        resolve: &none,
        kind,
    };
    MapPrefabs::build(&[
        file(&items.root, PrefabKind::Item),
        file(&walls.root, PrefabKind::Structure),
    ])
}

pub(crate) fn session() -> Session {
    let prefabs = Arc::new(prefabs());
    let document = Document::open(SUB.as_bytes(), &prefabs).unwrap();
    let names: Names = Arc::new(|_, id| id.to_owned());
    Session::new(document, prefabs, names, 100)
}

pub(crate) fn handle(s: &Session, id: u16) -> Handle {
    s.document().by_id(id).unwrap().handle
}

pub(crate) fn ids(s: &Session, some: impl IntoIterator<Item = Handle>) -> Vec<u16> {
    let id = |h| s.document().get(h).unwrap().id().unwrap();
    some.into_iter().map(id).collect()
}

fn text(s: &Session) -> String {
    let root = s.document().root(s.document().header().clone());
    RawDocument::bare(root).write()
}

fn nodes(s: &Session, id: u16) -> String {
    let wire = s
        .document()
        .by_id(id)
        .unwrap()
        .element
        .child("Wire")
        .unwrap();
    wire.attr("nodes").unwrap().to_owned()
}

#[test]
fn the_mouse_finds_what_is_foremost_and_shown() {
    let mut s = session();
    assert_eq!(ids(&s, s.under([4.0, -4.0])), [3]);
    // The lamp in the cabinet cannot be reached, the cabinet can.
    assert_eq!(ids(&s, s.under([-150.0, -8.0])), [6]);
    assert!(s.under([0.0, 100.0]).is_empty());
    // Rooms are not shown at first; only their edges can be clicked.
    assert!(s.under([-318.0, 0.0]).is_empty());
    (s.shown.hulls, s.shown.gaps) = (true, true);
    assert_eq!(ids(&s, s.under([-318.0, 0.0])), [1]);
    // An opening has no sprite: it lies before its door.
    assert_eq!(ids(&s, s.under([242.0, 50.0])), [9, 8]);
    s.shown.hidden.insert("lights".to_owned());
    assert!(s.under([4.0, -4.0]).is_empty());
}

#[test]
fn doors_and_cables_are_selected_along() {
    let mut s = session();
    let all = s.covered([-10.0, 20.0], [180.0, -30.0]);
    assert_eq!(ids(&s, all.clone()), [3, 4]);
    s.choose(&all, false);
    assert_eq!(ids(&s, s.selection.iter()), [3, 4, 5]);
    let door = handle(&s, 8);
    s.choose(&[door], false);
    assert_eq!(ids(&s, s.selection.iter()), [8, 9]);
    assert_eq!(s.primary(), Some(door));
    s.choose(&[door], true);
    assert!(s.selection.is_empty());
    s.selection.clear();
    s.select_same(&[handle(&s, 3)]);
    // The list has things of the same kind beside the first of them.
    assert_eq!(ids(&s, s.selection.iter()), [3, 7, 4]);
}

#[test]
fn a_cable_follows_the_lamps_it_is_at() {
    let mut s = session();
    let before = text(&s);
    let lamp = handle(&s, 3);
    s.choose(&[lamp], false);
    s.move_by([-16, 16]);
    assert_eq!(
        s.document().get(lamp).unwrap().rect(),
        Some([-16, 16, 16, 16])
    );
    assert_eq!(nodes(&s, 5), "-8;8;88;40;168;-8");
    let (steps, done) = s.history().steps();
    assert_eq!(
        (steps.len(), done, steps[0].label.key),
        (1, 1, "Undo.MovedItem")
    );
    assert_eq!(steps[0].label.args, [("item", "lamp".to_owned())]);
    // With both lamps the whole cable goes.
    s.choose(&[lamp, handle(&s, 4)], false);
    s.move_by([16, -16]);
    assert_eq!(nodes(&s, 5), "8;-8;104;24;184;-24");
    assert!(s.undo() && s.undo() && !s.undo());
    assert_eq!(text(&s), before);
    assert!(s.redo());
    s.jump(0);
    assert_eq!(text(&s), before);
}

#[test]
fn what_is_deleted_leaves_nothing_behind() {
    let mut s = session();
    let before = text(&s);
    s.choose(&[handle(&s, 3)], false);
    s.delete(&[handle(&s, 3)]);
    // The cable is still at the other lamp; the link to the first is gone.
    let other = &s.document().by_id(4).unwrap().element;
    assert_eq!(other.attr("linked"), None);
    assert!(s.document().by_id(5).is_some() && s.selection.is_empty());
    s.delete(&[handle(&s, 4)]);
    assert!(s.document().by_id(5).is_none(), "a cable without ends");
    // A cabinet goes with what is in it, a door with its opening.
    s.delete(&[handle(&s, 6), handle(&s, 8)]);
    let left: Vec<u16> = s
        .document()
        .entities()
        .iter()
        .filter_map(|e| e.id())
        .collect();
    assert_eq!(left.len(), 2, "{left:?}");
    s.jump(0);
    assert_eq!(text(&s), before);
}

#[test]
fn copies_know_only_each_other() {
    let mut s = session();
    let (a, b, cabinet) = (handle(&s, 3), handle(&s, 4), handle(&s, 6));
    s.copy(&[a, b, handle(&s, 5), cabinet]);
    assert!(s.can_paste());
    s.paste([0.0, -200.0]);
    // Two lamps, a cable, a cabinet with a lamp: five more; what lies in the cabinet is not selected.
    assert_eq!(s.document().entities().len(), 14);
    assert_eq!(s.selection.len(), 4);
    let new = |id: u16| &s.document().by_id(id).unwrap().element;
    assert_eq!(
        (new(10).attr("linked"), new(11).attr("linked")),
        (Some("11"), Some("10"))
    );
    let end = |id| {
        let panel = new(id)
            .child("ConnectionPanel")
            .unwrap()
            .child("input")
            .unwrap();
        panel.child("link").unwrap().attr("w").unwrap().to_owned()
    };
    assert_eq!((end(10), end(11)), ("12".to_owned(), "12".to_owned()));
    let within = new(13).child("ItemContainer").unwrap().attr("contained");
    assert_eq!(within, Some(",14,"));
    // A cable without one of its lamps stays behind.
    s.choose(&[a], false);
    s.duplicate([32, 0]);
    let copy = s.document().by_id(15).unwrap();
    assert_eq!(
        (copy.rect(), copy.element.attr("linked")),
        (Some([32, 0, 16, 16]), None)
    );
    assert_eq!(s.document().entities().len(), 15);
    assert!(s.undo() && s.undo());
    assert_eq!(s.document().entities().len(), 9);
}

#[test]
fn new_doors_have_openings_and_new_things_their_layer() {
    let mut s = session();
    s.active_layer = Some("Upper".to_owned());
    let mut door = RawElement::new("Item");
    for (name, value) in [
        ("name", ""),
        ("identifier", "door"),
        ("rect", "-96,96,16,96"),
    ] {
        door.set_attr(name, value);
    }
    let door = s.place(EntityType::Item, door).unwrap();
    let shape = s.shapes().get(door).unwrap();
    assert_eq!((shape.id, shape.layer.as_str()), (10, "Upper"));
    let gap = s.document().get(shape.companion.unwrap()).unwrap();
    assert_eq!((gap.id(), gap.rect()), (Some(11), Some([-96, 96, 16, 96])));
    assert_eq!(gap.element.attr("horizontal"), Some("true"));
    assert!(s.undo());
    assert_eq!(s.document().entities().len(), 9);
}

#[test]
fn properties_layers_links_and_places_on_the_grid() {
    let mut s = session();
    let (a, b) = (handle(&s, 3), handle(&s, 4));
    let range = component("LightComponent").property("Range").unwrap();
    assert!(s.set_property(&[a, b], Some(0), range, "250"));
    let element = &s.document().get(b).unwrap().element;
    assert_eq!(
        element.child("LightComponent").unwrap().attr("Range"),
        Some("250")
    );
    let label = &s.history().steps().0[0].label;
    assert_eq!(label.key, "Undo.ChangedPropertyMultiple");
    assert!(!s.set_property(&[a], None, ITEM.property("Scale").unwrap(), "big"));
    s.set_layer(&[a], "Lights");
    assert_eq!(ids(&s, s.of_layer("Lights")), [3]);
    s.toggle_link(a, b, false);
    assert!(s.shapes().get(a).unwrap().links.is_empty());
    s.toggle_link(a, handle(&s, 6), false);
    assert_eq!(
        ids(&s, s.shapes().get(handle(&s, 6)).unwrap().links.clone()),
        [3]
    );
    s.choose(&[handle(&s, 8)], false);
    s.move_by([3, 5]);
    s.snap();
    let door = s.document().by_id(8).unwrap().rect().unwrap();
    assert_eq!(door, s.document().by_id(9).unwrap().rect().unwrap());
    assert_eq!([(door[0] + 8) % 16, (door[1] - 48) % 16], [8, 8]);
    s.choose(&[a, b], false);
    s.mirror(0);
    assert_eq!(s.document().get(a).unwrap().rect(), Some([160, 0, 16, 16]));
    assert_eq!(s.document().get(b).unwrap().rect(), Some([0, 0, 16, 16]));
}
