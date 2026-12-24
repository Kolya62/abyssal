// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A submarine with a shuttle written from a round (`submarine-format.md`
//! §4.9): each document keeps its own ids, and what is carried from one to
//! the other keeps what it was set to.

#![allow(clippy::unwrap_used)]

use abyssal_core::collections::HashMap;

use abyssal_formats::save::archive::SubEntry;
use abyssal_formats::save::write::gzip;
use abyssal_sim::entities::LinkedSubPlaceholder;
use abyssal_sim::sim::campaign::ItemSave;
use abyssal_sim::sim::item_view::ItemPlace;
use abyssal_sim::{EntityId, EntityKind, MapEntity, Rect, Submarine};
use abyssal_xml::lossless::RawNode;
use abyssal_xml::{Document, Element, RawDocument, RawElement};

use super::capture::{Doc, ItemIndex, RegeneratedSub, regenerate_sub};
use crate::services::shipyard::clear_out;

const DOC: &str = r#"<Submarine name="Ship" gameversion="1.15.40.0">
  <Item name="" identifier="cabinet" ID="2" rect="0,0,32,32" conditionpercentage="100">
    <ItemContainer contained="3" />
  </Item>
  <Item name="" identifier="tool" ID="3" rect="0,0,8,8" spritecolor="1,2,3,255" linked="2" conditionpercentage="100">
    <WifiComponent channel="5" />
  </Item>
  <LinkedSubmarine name="Shuttle" gameversion="1.15.40.0" linkedto="2">
    <Item name="" identifier="locker" ID="2" rect="0,0,32,32" conditionpercentage="100">
      <ItemContainer contained="," />
    </Item>
    <Item name="" identifier="tank" ID="9" rect="0,0,8,8" conditionpercentage="100" />
  </LinkedSubmarine>
</Submarine>"#;

fn submarine(name: &str, offset: u16, entities: Vec<MapEntity>) -> Submarine {
    Submarine {
        id: EntityId(65_532),
        name: name.to_owned(),
        sub_type: "Player".to_owned(),
        game_version: [1, 15, 40, 0],
        entities,
        position: [0.0; 2],
        issues: Vec::new(),
        parent: None,
        containers: Default::default(),
        initial_supplies_spawned: false,
        manually_outfitted: false,
        hull_decals: Vec::new(),
        docked_at_load: None,
        left_here: false,
        id_offset: offset,
        context: Default::default(),
    }
}

/// Runtime ids: cabinet 1, tool 2, placeholder 3; locker 4, tank 5.
fn subs(shuttle: Option<usize>) -> Vec<Submarine> {
    let placeholder = MapEntity {
        id: EntityId(3),
        rect: Rect::default(),
        layer: String::new(),
        hidden_in_game: true,
        disabled: false,
        sprite_depth: None,
        scale: 1.0,
        links: Vec::new(),
        kind: EntityKind::LinkedSub(LinkedSubPlaceholder {
            pos: [0.0; 2],
            child: shuttle,
            linked_to: Vec::new(),
            original_linked_to: None,
            original_my_port: None,
        }),
    };
    vec![
        submarine("Ship", 1, vec![placeholder]),
        submarine("Shuttle", 4, Vec::new()),
    ]
}

fn item(id: u16, identifier: &str, sub: usize, holder: Option<u16>) -> ItemSave {
    ItemSave {
        id: EntityId(id),
        identifier: identifier.to_owned(),
        sub,
        place: holder.map_or(ItemPlace::Free, |h| ItemPlace::Container {
            container: EntityId(h),
            index: 0,
            slot: 0,
        }),
        rect: Rect {
            w: 8,
            h: 8,
            ..Rect::default()
        },
        body: None,
        condition: (100.0, 100.0),
        tags: Vec::new(),
        id_card: None,
        containers: Vec::new(),
        placed: None,
        stats: None,
        made_later: false,
    }
}

fn holding(mut it: ItemSave, slots: &[&[u16]]) -> ItemSave {
    let slot = |s: &&[u16]| s.iter().map(|i| EntityId(*i)).collect();
    it.containers = vec![slots.iter().map(slot).collect()];
    it
}

/// The tool went into the locker of the shuttle, the tank into the cabinet.
fn exchanged() -> ItemIndex {
    ItemIndex::new(vec![
        holding(item(1, "cabinet", 0, None), &[&[5]]),
        item(2, "tool", 1, Some(4)),
        holding(item(4, "locker", 1, None), &[&[], &[2]]),
        item(5, "tank", 0, Some(1)),
    ])
}

fn regenerate(subs: &[Submarine], items: &ItemIndex) -> RegeneratedSub {
    let entry = SubEntry {
        name: "Ship".to_owned(),
        entry_name: "Ship.sub".to_owned(),
        data: gzip(DOC.as_bytes()),
    };
    let mut seen = Vec::new();
    let made = regenerate_sub(
        &entry,
        subs,
        0,
        items,
        &HashMap::default(),
        None,
        &|_| Vec::new(),
        &mut |doc: Doc<'_>| {
            seen.push(doc.sub);
            for c in doc.root.children_mut() {
                if let RawNode::Element(e) = &mut c.node
                    && e.is("Item")
                {
                    e.set_attr("edited", "yes");
                }
            }
        },
    )
    .unwrap();
    // What moves on is made from what was written, edits included.
    for id in items.iter().map(|i| i.id) {
        assert_eq!(made.elements[&id].attr("edited"), Some("yes"), "{id:?}");
    }
    let all: Vec<usize> = (0..made.ids.len()).collect();
    assert_eq!(seen, all, "each document is edited once");
    made
}

fn root(entry: &SubEntry) -> Element {
    let xml = abyssal_formats::save::inflate(&entry.data).unwrap();
    Document::parse(std::str::from_utf8(&xml).unwrap())
        .unwrap()
        .root
}

fn find<'a>(root: &'a Element, identifier: &str) -> Option<&'a Element> {
    let mut all = root.children.iter();
    all.find(|c| c.attr("identifier") == Some(identifier))
}

fn contained(root: &Element, identifier: &str) -> String {
    let item = find(root, identifier).unwrap();
    let container = item.child("ItemContainer").unwrap();
    container.attr("contained").unwrap().to_owned()
}

#[test]
fn things_change_between_a_submarine_and_its_shuttle() {
    let subs = subs(Some(1));
    let made = regenerate(&subs, &exchanged());
    let ship = root(&made.entry);
    let shuttle = ship.child("LinkedSubmarine").unwrap();
    // Each gets the next free id of the document it is in now.
    assert_eq!(made.written(0, EntityId(5)), Some(4));
    assert_eq!(made.written(1, EntityId(2)), Some(10));
    assert_eq!(contained(&ship, "cabinet"), "4");
    assert_eq!(contained(shuttle, "locker"), ",10");
    assert!(find(&ship, "tool").is_none() && find(shuttle, "tank").is_none());
    // The tool keeps its settings, but not its link to the cabinet.
    let tool = find(shuttle, "tool").unwrap();
    assert_eq!(tool.attr("ID"), Some("10"));
    assert_eq!(tool.attr("spritecolor"), Some("1,2,3,255"));
    assert_eq!(tool.attr("linked"), None);
    let wifi = tool.child("WifiComponent").unwrap();
    assert_eq!(wifi.attr("channel"), Some("5"));
    // What the placeholder names is in the ship: not touched.
    assert_eq!(shuttle.attr("linkedto"), Some("2"));
}

#[test]
fn a_shuttle_that_is_not_here_keeps_its_contents() {
    let subs = subs(None);
    let items = ItemIndex::new(vec![holding(item(1, "cabinet", 0, None), &[&[]])]);
    let made = regenerate(&subs, &items);
    let ship = root(&made.entry);
    assert!(find(&ship, "tool").is_none());
    let before = Document::parse(DOC).unwrap().root;
    let text = |r: &Element| format!("{:?}", r.child("LinkedSubmarine").unwrap().children.len());
    assert_eq!(text(&ship), text(&before));
    assert_eq!(
        contained(ship.child("LinkedSubmarine").unwrap(), "locker"),
        ","
    );
}

#[test]
fn luggage_leaves_the_shuttle_too() {
    let subs = subs(Some(1));
    let made = regenerate(&subs, &exchanged());
    let left = clear_out(&made, &subs, 0, &[EntityId(2), EntityId(5)]).unwrap();
    let ship = root(&left);
    let shuttle = ship.child("LinkedSubmarine").unwrap();
    assert!(find(&ship, "tank").is_none() && find(shuttle, "tool").is_none());
    assert_eq!(contained(&ship, "cabinet"), "");
    assert_eq!(contained(shuttle, "locker"), ",");
    assert_eq!(ship.attr("noitems"), Some("true"));
    assert_eq!(shuttle.attr("noitems"), None);
}

/// An item out of somebody's pocket keeps what it was set to; the slots and
/// contents its element had there go.
#[test]
fn a_dropped_item_keeps_its_settings() {
    let pocket = RawDocument::parse(
        r#"<Item name="" identifier="lamp" ID="70" i="3" rect="1,2,3,4" spritecolor="9,9,9,9">
          <LightComponent lightcolor="1,1,1,1" /><inventory><Item identifier="x" i="0" /></inventory>
        </Item>"#,
    )
    .unwrap();
    let sources: HashMap<EntityId, RawElement> = HashMap::from_iter([(EntityId(6), pocket.root)]);
    let mut lamp = item(6, "lamp", 0, None);
    lamp.body = Some([50.0, 60.0]);
    let entry = SubEntry {
        name: "Ship".to_owned(),
        entry_name: "Ship.sub".to_owned(),
        data: gzip(DOC.as_bytes()),
    };
    let made = regenerate_sub(
        &entry,
        &subs(None),
        0,
        &ItemIndex::new(vec![lamp]),
        &sources,
        None,
        &|_| Vec::new(),
        &mut |_| {},
    )
    .unwrap();
    let ship = root(&made.entry);
    let lamp = find(&ship, "lamp").unwrap();
    assert_eq!(lamp.attr("ID"), Some("4"));
    assert_eq!(lamp.attr("rect"), Some("46,64,3,4"));
    assert_eq!(lamp.attr("spritecolor"), Some("9,9,9,9"));
    assert_eq!(lamp.attr("i"), None);
    assert_eq!(lamp.children.len(), 1);
}
