// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

use abyssal_content::prefabs::{MapPrefabs, PrefabFile, PrefabKind};
use abyssal_xml::Document as Xml;

use super::*;
use crate::catalogue::component;
use crate::parts::{part_mut, place_of, set};

const SUB: &str = r#"<Submarine name="Tub" gameversion="1.15.41.0">
  <Hull ID="1" rect="-160,80,320,160"/>
  <Structure name="" identifier="wall" ID="2" rect="-160,96,320,16"/>
  <Item name="" identifier="lamp" ID="4" rect="0,0,16,16"><Wire nodes="0;0;8;8"/></Item>
</Submarine>"#;

fn sub() -> Document {
    Document::open(SUB.as_bytes(), &MapPrefabs::default()).unwrap()
}

fn text(document: &Document) -> String {
    let root = document.root(document.header().clone());
    abyssal_xml::lossless::RawDocument::bare(root).write()
}

fn label(key: &'static str) -> Label {
    Label {
        key,
        args: Vec::new(),
    }
}

#[test]
fn every_command_can_be_undone_and_done_again() {
    let mut d = sub();
    let mut history = History::new(10);
    let mut texts = vec![text(&d)];
    let of = |d: &Document, id| d.by_id(id).unwrap().handle;
    let (wall, lamp) = (of(&d, 2), of(&d, 4));

    let mut edit = Edit::new(&mut d);
    edit.shift(lamp, [16, -32]);
    edit.shift(lamp, [16, 0]);
    history.store(edit.finish(label("Undo.MovedItem")));
    assert_eq!(d.get(lamp).unwrap().rect(), Some([32, -32, 16, 16]));
    texts.push(text(&d));

    // It is deleted, and another takes its id and its place.
    let mut edit = Edit::new(&mut d);
    assert_eq!(edit.delete(wall).unwrap().id(), Some(2));
    assert!(edit.delete(wall).is_none());
    let none = MapPrefabs::default();
    let gap = RawElement::new("Gap");
    let new = edit.add(EntityType::Gap, gap, &none).unwrap();
    history.store(edit.finish(label("Undo.RemovedItem")));
    assert_eq!((d.get(new).unwrap().id(), d.place(new)), (Some(2), Some(2)));
    texts.push(text(&d));

    assert_eq!(history.undo(&mut d).unwrap().label.key, "Undo.RemovedItem");
    assert_eq!((text(&d), d.place(wall)), (texts[1].clone(), Some(1)));
    history.undo(&mut d).unwrap();
    assert_eq!(text(&d), texts[0]);
    assert!(history.undo(&mut d).is_none());
    for wanted in &texts[1..] {
        history.redo(&mut d).unwrap();
        assert_eq!(text(&d), *wanted);
    }
    assert!(history.redo(&mut d).is_none() && d.place(new) == Some(2));
}

#[test]
fn what_was_undone_is_forgotten_when_something_new_is_done() {
    let mut d = sub();
    let mut history = History::new(2);
    let lamp = d.by_id(4).unwrap().handle;
    for x in 1..=3 {
        let mut edit = Edit::new(&mut d);
        edit.shift(lamp, [x * 16, 0]);
        history.store(edit.finish(label("Undo.MovedItem")));
    }
    // Only two are remembered.
    assert_eq!((history.steps().0.len(), history.steps().1), (2, 2));
    history.undo(&mut d);
    let mut edit = Edit::new(&mut d);
    edit.shift(lamp, [0, 16]);
    history.store(edit.finish(Label::default()));
    assert!(history.redo(&mut d).is_none());
    while history.undo(&mut d).is_some() {}
    assert_eq!(d.get(lamp).unwrap().rect(), Some([16, 0, 16, 16]));
    // A command that has changed nothing says so.
    let mut edit = Edit::new(&mut d);
    edit.shift(lamp, [0, 0]);
    assert!(edit.finish(Label::default()).is_empty());
}

const LAMP: &str = r#"<Items><Item identifier="lamp" width="16" height="16">
  <LightComponent range="100"/>
  <LightComponent range="200"><requireditem items="fuse" type="contained"/></LightComponent>
  <Holdable/>
</Item></Items>"#;

#[test]
fn values_of_components_go_where_the_loader_looks_for_them() {
    let doc = Xml::parse(LAMP).unwrap();
    let none = |_: &str| -> Option<std::path::PathBuf> { None };
    let prefabs = MapPrefabs::build(&[PrefabFile {
        root: &doc.root,
        priority: 0,
        package: "Vanilla",
        folder: String::new(),
        resolve: &none,
        kind: PrefabKind::Item,
    }]);
    let prefab = &prefabs.items[prefabs.item("lamp").unwrap()];
    let mut item = RawElement::new("Item");
    item.push(RawElement::new("Holdable"));
    // The second light gets an element, so the first needs one too.
    let light = part_mut(&mut item, prefab, 1).unwrap();
    let range = component("LightComponent").property("Range").unwrap();
    assert!(set(light, range, "300.0") && !set(light, range, "bright"));
    assert!(set(light, range, "9000"));
    assert_eq!(
        light.attr("Range"),
        Some("2048"),
        "no more than the table allows"
    );
    assert_eq!(
        light.child("requireditem").unwrap().attr("items"),
        Some("fuse")
    );
    let names: Vec<&str> = item.elements().map(|(_, e)| e.name()).collect();
    assert_eq!(names, ["Holdable", "LightComponent", "LightComponent"]);
    assert_eq!(place_of(&item, prefab, 1), Some(2));
    assert_eq!(place_of(&item, prefab, 0), Some(1));
    assert_eq!(place_of(&item, prefab, 2), Some(0));
    assert!(part_mut(&mut item, prefab, 3).is_none());
    // An old spelling is replaced.
    let mut old = RawElement::new("LightComponent");
    old.set_attr("range", "1");
    set(&mut old, range, "2");
    assert_eq!((old.attrs().len(), old.attr_exact("Range")), (1, Some("2")));
}
