// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Inventory rules on hand-written prefabs (`inventory.md` §18,
//! `item-containers.md` §17).

use abyssal_core::collections::HashMap;

use abyssal_content::prefabs::ComponentDef;
use abyssal_content::prefabs::inventory::{InventoryDef, parse_inventory, slot};
use abyssal_xml::Document;

use super::*;

const PREFABS: &str = r#"<Items>
  <Item identifier="metalcrate" tags="crate">
    <Holdable slots="RightHand+LeftHand"/>
    <ItemContainer capacity="20" maxstacksize="32">
      <Containable items="smallitem,mediumitem" excludeditems="toolbelt,toolbox"/>
    </ItemContainer>
  </Item>
  <Item identifier="revolverround" tags="smallitem,revolverammo" maxstacksize="32" maxstacksizecharacterinventory="12">
    <Pickable slots="Any"/>
  </Item>
  <Item identifier="oxygentank" tags="smallitem,oxygensource" maxstacksize="8"
        maxstacksizecharacterinventory="1" maxstacksizeholdableorwearableinventory="1">
    <Pickable slots="Any"/>
  </Item>
  <Item identifier="toolbox" tags="mediumitem,mobilecontainer,tool">
    <Body width="10" height="10"/>
    <MeleeWeapon slots="RightHand,LeftHand"/>
    <ItemContainer capacity="12" maxstacksize="32"><Containable items="smallitem"/></ItemContainer>
  </Item>
  <Item identifier="wrench" tags="smallitem,tool"><Holdable slots="Any,RightHand,LeftHand"/></Item>
  <Item identifier="steelcabinet">
    <ItemContainer capacity="35">
      <Containable items="smallitem,mediumitem" excludedidentifiers="mobilecontainer"/>
      <SubContainer capacity="5" maxstacksize="1"><Containable items="mobilecontainer"/></SubContainer>
    </ItemContainer>
  </Item>
  <Item identifier="revolver" tags="smallitem,weapon">
    <Body width="5" height="5"/>
    <Holdable slots="Any,RightHand,LeftHand"/>
    <ItemContainer capacity="1" maxstacksize="6"><Containable items="revolverammo"/></ItemContainer>
  </Item>
  <Item identifier="divingsuit" tags="diving,deepdiving" allowdroppingonswapwith="diving">
    <Wearable slots="OuterClothes"/>
    <Holdable slots="RightHand+LeftHand"/>
    <ItemContainer capacity="1" maxstacksize="1"><Containable items="oxygensource"/></ItemContainer>
  </Item>
  <Item identifier="divingsuitlocker">
    <ItemContainer capacity="1"><Containable items="deepdiving"/></ItemContainer>
  </Item>
  <Item identifier="tankx" maxstacksize="8"><Pickable slots="Any"/></Item>
  <Item identifier="rack"><ItemContainer capacity="1" maxstacksize="3"><Containable items="tankx"/></ItemContainer></Item>
  <Item identifier="shelf"><ItemContainer capacity="1" maxstacksize="1"><Containable items="tankx,suitx,suity"/></ItemContainer></Item>
  <Item identifier="suitx" allowdroppingonswapwith="tankx"><Pickable slots="Any"/></Item>
  <Item identifier="suity"><Pickable slots="Any"/></Item>
  <Item identifier="flare" tags="smallitem" maxstacksize="12"><Pickable slots="Any"/></Item>
  <Item identifier="mask">
    <ItemContainer capacity="1" maxstacksize="1">
      <Containable items="oxygensource" hide="true"/>
      <Containable items="oxygentank"><StatusEffect type="OnInserted"/><StatusEffect type="OnContaining"/></Containable>
    </ItemContainer>
  </Item>
  <Item identifier="fuel" health="100"><Pickable slots="Any"/><Repairable canbecombined="true" removeoncombined="true"/></Item>
  <Item identifier="handcuffs"><Wearable slots="Any,RightHand+LeftHand" autoequipwhenfull="false"/></Item>
  <Item identifier="cap"><Wearable slots="Any,Head"/></Item>
  <Item identifier="bodyarmor"><Wearable slots="Any,OuterClothes"/></Item>
  <Item identifier="headset"><Wearable slots="Any,Headset"/></Item>
</Items>"#;

const HUMAN: &str = "Card, Headset, Head, InnerClothes, OuterClothes, LeftHand, RightHand, Bag, \
                     Any, Any, Any, Any, Any, Any, Any, Any, Any, Any, HealthInterface, \
                     RightHandProsthetic, LeftHandProsthetic, RightLegProsthetic, LeftLegProsthetic";

const CHAR: EntityId = EntityId(1000);

struct Mock {
    defs: HashMap<String, InventoryDef>,
    items: HashMap<EntityId, (String, f32)>,
    right_hand: bool,
}

impl Mock {
    fn new() -> Self {
        let doc = Document::parse(PREFABS).unwrap();
        let mut defs = HashMap::default();
        for el in &doc.root.children {
            let id = el.attr("identifier").unwrap().to_owned();
            let tags: Vec<String> = el
                .attr("tags")
                .unwrap_or("")
                .split(',')
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            let components: Vec<ComponentDef> = el
                .children
                .iter()
                .filter(|c| !c.is("body"))
                .map(|c| ComponentDef {
                    name: c.name.clone(),
                    element: c.clone(),
                })
                .collect();
            defs.insert(id.clone(), parse_inventory(el, &id, &tags, &components));
        }
        Self {
            defs,
            items: HashMap::default(),
            right_hand: true,
        }
    }

    fn add(&mut self, id: u16, prefab: &str, condition: f32) -> EntityId {
        assert!(self.defs.contains_key(prefab), "{prefab}");
        self.items
            .insert(EntityId(id), (prefab.to_owned(), condition));
        EntityId(id)
    }
}

impl Facts for Mock {
    fn def(&self, item: EntityId) -> Option<&InventoryDef> {
        self.defs.get(&self.items.get(&item)?.0)
    }
    fn condition(&self, item: EntityId) -> f32 {
        self.items.get(&item).map_or(0.0, |i| i.1)
    }
    fn loose_body(&self, _item: EntityId) -> bool {
        true
    }
    fn has_hand(&self, _c: EntityId, right: bool) -> bool {
        !right || self.right_hand
    }
    fn has_character_info(&self, _c: EntityId) -> bool {
        true
    }
}

fn container(store: &mut Inventories, f: &Mock, item: EntityId) -> InvId {
    let def = f.def(item).unwrap().containers[0].clone();
    store.create_container(item, 0, &def, &[], 0)
}

fn human(store: &mut Inventories) -> InvId {
    let types = HUMAN.split(',').map(|s| slot::parse(s).unwrap()).collect();
    store.create_character(
        CHAR,
        CharacterSlots {
            types,
            accessible_when_alive: true,
            accessible_by_owner: true,
        },
    )
}

fn lens(store: &Inventories, inv: InvId) -> Vec<usize> {
    store
        .get(inv)
        .unwrap()
        .slots
        .iter()
        .map(Vec::len)
        .filter(|&n| n > 0)
        .collect()
}

#[test]
fn nearly_equal_vectors() {
    assert!(nearly_equal(1.0, 1.0));
    assert!(nearly_equal(0.0, 0.000_09));
    assert!(!nearly_equal(0.0, 0.000_2));
    assert!(nearly_equal(100.0, 100.009));
    assert!(!nearly_equal(100.0, 100.03));
    assert!(nearly_equal(0.000_01, -0.000_01));
}

/// item-containers.md §15.1.
#[test]
fn metal_crate_worked_example() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let crate_id = f.add(1, "metalcrate", 100.0);
    let inv = container(&mut s, &f, crate_id);
    for i in 0..30 {
        let r = f.add(10 + i, "revolverround", 100.0);
        assert!(s.put_auto(&f, r, inv, None, None, PutOptions::default()));
    }
    // Carried container → character limit 12; slot limit 32.
    assert_eq!(lens(&s, inv), vec![12, 12, 6]);
    let round = f.def(EntityId(10)).unwrap().clone();
    assert_eq!(s.max_stack(&f, &round, inv), 12);
    let tank_def = f.defs["oxygentank"].clone();
    assert_eq!(s.max_stack(&f, &tank_def, inv), 1);
    let toolbox = f.add(100, "toolbox", 100.0);
    assert!(!s.put_auto(&f, toolbox, inv, None, None, PutOptions::default()));
    let wrench = f.add(101, "wrench", 100.0);
    assert!(s.put_auto(&f, wrench, inv, None, None, PutOptions::default()));
    assert_eq!(s.parent(wrench), Some(inv));
    assert_eq!(s.container_of(wrench), Some(crate_id));
}

/// item-containers.md §15.2.
#[test]
fn steel_cabinet_with_toolbox() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let cab = f.add(1, "steelcabinet", 100.0);
    let inv = container(&mut s, &f, cab);
    assert_eq!(s.get(inv).unwrap().slots.len(), 40);
    let toolbox = f.add(2, "toolbox", 100.0);
    assert!(s.put_auto(&f, toolbox, inv, None, None, PutOptions::default()));
    assert_eq!(s.get(inv).unwrap().find(toolbox), Some(35));
    for i in 0..9 {
        let t = f.add(10 + i, "oxygentank", 100.0);
        assert!(s.put_auto(&f, t, inv, None, None, PutOptions::default()));
    }
    // A fixed cabinet uses the plain stack size 8.
    assert_eq!(s.get(inv).unwrap().slots[0].len(), 8);
    assert_eq!(s.get(inv).unwrap().slots[1].len(), 1);
}

#[test]
fn stack_sizes_per_inventory() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let ch = human(&mut s);
    let cab = f.add(1, "steelcabinet", 100.0);
    let cab_inv = container(&mut s, &f, cab);
    let round = f.defs["revolverround"].clone();
    assert_eq!(s.max_stack(&f, &round, ch), 12);
    assert_eq!(s.max_stack(&f, &round, cab_inv), 32);
    s.inv_mut(cab_inv).extra_stack_size = 40;
    assert_eq!(s.max_stack(&f, &round, cab_inv), 63);
    let wrench = f.defs["wrench"].clone();
    assert_eq!(s.max_stack(&f, &wrench, cab_inv), 1);
    let rev = f.add(2, "revolver", 100.0);
    let rev_inv = container(&mut s, &f, rev);
    // Carried container: 12, then the revolver's slot limit 6.
    assert_eq!(s.max_stack(&f, &round, rev_inv), 12);
    assert_eq!(s.slot_limit(&f, &round, rev_inv, 0), 6);
}

/// inventory.md §16.3: condition classes and stack order.
#[test]
fn stacking_order_and_condition_classes() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let cab = f.add(1, "steelcabinet", 100.0);
    let inv = container(&mut s, &f, cab);
    let opts = PutOptions::plain(None);
    let b1 = f.add(2, "flare", 0.0);
    let b2 = f.add(3, "flare", 0.0);
    let full = f.add(4, "flare", 100.0);
    assert!(s.put_at(&f, b1, inv, 0, opts));
    assert!(s.put_at(&f, b2, inv, 0, opts));
    assert!(!s.put_at(&f, full, inv, 0, opts));
    let half = f.add(5, "flare", 50.0);
    assert!(s.put_at(&f, full, inv, 1, opts));
    assert!(!s.put_at(&f, half, inv, 1, opts));
    // Ignoring condition stacks it, in ascending condition order.
    let ignore = PutOptions {
        ignore_condition: true,
        ..opts
    };
    assert!(s.put_at(&f, half, inv, 1, ignore));
    assert_eq!(s.get(inv).unwrap().slots[1], vec![half, full]);
}

/// inventory.md §16.1: picking up a revolver and equipping it.
#[test]
fn revolver_pick_and_equip() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let ch = human(&mut s);
    let rev = f.add(1, "revolver", 100.0);
    assert!(s.pick(&f, CHAR, rev, 0));
    assert_eq!(s.get(ch).unwrap().find_all(rev), vec![8]);
    s.take_events();
    assert!(s.put_at(&f, rev, ch, 6, PutOptions::default()));
    assert_eq!(s.get(ch).unwrap().find_all(rev), vec![6, 8]);
    assert!(s.events.iter().any(|e| matches!(
        e,
        InventoryEvent::Equipped { item, character: CHAR, .. } if *item == rev
    )));
    assert!(s.has_equipped(CHAR, rev, None));
    assert_eq!(s.held_items(CHAR), vec![rev]);
    // Unequip goes back to the general slot only.
    assert!(s.unequip(&f, CHAR, rev));
    assert_eq!(s.get(ch).unwrap().find_all(rev), vec![8]);
}

#[test]
fn two_handed_crate_takes_both_hands() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let ch = human(&mut s);
    let c = f.add(1, "metalcrate", 100.0);
    assert!(s.pick(&f, CHAR, c, 0));
    assert_eq!(s.get(ch).unwrap().find_all(c), vec![5, 6]);
    // Without a right hand the two-handed combination is skipped.
    let mut f2 = Mock::new();
    f2.right_hand = false;
    let mut s2 = Inventories::default();
    human(&mut s2);
    let c2 = f2.add(1, "metalcrate", 100.0);
    assert!(!s2.pick(&f2, CHAR, c2, 0));
}

/// inventory.md §16.2 (a): dragging a suit from a locker onto the worn
/// suit trades them.
#[test]
fn swapping_suits_with_a_locker() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let ch = human(&mut s);
    let worn = f.add(1, "divingsuit", 100.0);
    let new = f.add(2, "divingsuit", 100.0);
    let locker = f.add(3, "divingsuitlocker", 100.0);
    container(&mut s, &f, worn);
    container(&mut s, &f, new);
    let linv = container(&mut s, &f, locker);
    assert!(s.put_at(&f, worn, ch, 4, PutOptions::default()));
    assert_eq!(s.get(ch).unwrap().find_all(worn), vec![4]);
    assert!(s.put_auto(&f, new, linv, None, None, PutOptions::default()));
    assert!(s.put_at(&f, new, ch, 4, PutOptions::default()));
    assert_eq!(s.get(ch).unwrap().slots[4], vec![new]);
    assert_eq!(s.get(linv).unwrap().slots[0], vec![worn]);
    assert_eq!(s.parent(worn), Some(linv));
}

/// inventory.md §4.7 step 6 with decision D1: the rest of a whole stack
/// goes back to its source slot.
#[test]
fn drop_on_swap_returns_leftovers() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let rack = f.add(1, "rack", 100.0);
    let shelf = f.add(2, "shelf", 100.0);
    let rinv = container(&mut s, &f, rack);
    let sinv = container(&mut s, &f, shelf);
    let tanks: Vec<EntityId> = (0..3).map(|i| f.add(10 + i, "tankx", 100.0)).collect();
    for &t in &tanks {
        assert!(s.put_auto(&f, t, rinv, None, None, PutOptions::default()));
    }
    let suit = f.add(20, "suitx", 100.0);
    assert!(s.put_auto(&f, suit, sinv, None, None, PutOptions::default()));
    assert!(s.put_at(&f, tanks[0], sinv, 0, PutOptions::default()));
    let moved = s.get(sinv).unwrap().slots[0].clone();
    assert_eq!(moved.len(), 1);
    let rest = s.get(rinv).unwrap().slots[0].clone();
    assert_eq!(rest.len(), 2);
    assert!(!rest.contains(&moved[0]));
    for t in rest {
        assert_eq!(s.parent(t), Some(rinv));
    }
    assert_eq!(s.parent(suit), None);
}

/// inventory.md §4.7 step 8: a failed swap restores both inventories.
#[test]
fn failed_swap_restores() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let rack = f.add(1, "rack", 100.0);
    let shelf = f.add(2, "shelf", 100.0);
    let rinv = container(&mut s, &f, rack);
    let sinv = container(&mut s, &f, shelf);
    let t1 = f.add(10, "tankx", 100.0);
    let t2 = f.add(11, "tankx", 100.0);
    assert!(s.put_auto(&f, t1, rinv, None, None, PutOptions::default()));
    assert!(s.put_auto(&f, t2, rinv, None, None, PutOptions::default()));
    let suit = f.add(20, "suity", 100.0);
    assert!(s.put_auto(&f, suit, sinv, None, None, PutOptions::default()));
    let before = (
        s.get(rinv).unwrap().slots.clone(),
        s.get(sinv).unwrap().slots.clone(),
    );
    assert!(!s.put_at(&f, t1, sinv, 0, PutOptions::default()));
    // Same contents; equal-condition items may come back in another order
    // (the single-item attempt re-appends the moved item).
    let sorted = |v: &Vec<Vec<EntityId>>| {
        v.iter()
            .map(|s| {
                let mut s = s.clone();
                s.sort();
                s
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(sorted(&s.get(rinv).unwrap().slots), sorted(&before.0));
    assert_eq!(s.get(sinv).unwrap().slots, before.1);
    assert_eq!(s.parent(t1), Some(rinv));
    assert_eq!(s.parent(suit), Some(sinv));
}

/// item-containers.md §6.1, §5.4, §15.4.
#[test]
fn contained_effects_and_hide() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let mask = f.add(1, "mask", 100.0);
    let inv = container(&mut s, &f, mask);
    let tank = f.add(2, "oxygentank", 100.0);
    assert!(s.put_auto(&f, tank, inv, None, None, PutOptions::default()));
    let c = s.get(inv).unwrap().container().unwrap();
    // Effects of the second entry; hide from the first.
    assert_eq!(c.effects.len(), 2);
    assert!(c.entries[0].hide);
    assert!(c.active);
    // The first matching entry (no effects) already set the flag, so the
    // second entry's OnInserted does not run.
    let inserted = |s: &Inventories| {
        s.events
            .iter()
            .filter(|e| {
                matches!(
                    e,
                    InventoryEvent::ContainedEffect {
                        kind: EffectKind::OnInserted,
                        ..
                    }
                )
            })
            .count()
    };
    assert_eq!(inserted(&s), 0);
    assert!(s.link(tank).inserted_effects_applied);
    s.drop_item(&f, tank, None, true, false);
    let removed = s
        .events
        .iter()
        .filter(|e| {
            matches!(
                e,
                InventoryEvent::ContainedEffect {
                    kind: EffectKind::OnRemoved,
                    ..
                }
            )
        })
        .count();
    assert_eq!(removed, 2);
    assert!(!s.link(tank).inserted_effects_applied);
    assert!(s.get(inv).unwrap().container().unwrap().effects.is_empty());
}

#[test]
fn generic_combine_moves_condition() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let a = f.add(1, "fuel", 30.0);
    let b = f.add(2, "fuel", 50.0);
    assert!(s.combine(&f, a, b, None));
    assert!(s.events.contains(&InventoryEvent::SetCondition {
        item: a,
        value: 80.0
    }));
    assert!(s.events.contains(&InventoryEvent::RemoveItem { item: b }));
    let full = f.add(3, "fuel", 100.0);
    assert!(!s.combine(&f, full, a, None));
}

/// inventory.md §6.7 step 2: handcuffs are not put on when the inventory
/// is full.
#[test]
fn auto_equip_when_full() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let ch = human(&mut s);
    for i in 0..10u16 {
        let w = f.add(10 + i, "wrench", 100.0);
        assert!(s.put_auto(&f, w, ch, None, Some(&[slot::ANY]), PutOptions::default()));
    }
    let cuffs = f.add(1, "handcuffs", 100.0);
    assert!(!s.pick(&f, CHAR, cuffs, 0));
}

/// inventory.md §4.4 step 5a: dropping a round on a revolver puts it into
/// the revolver.
#[test]
fn combining_into_a_gun() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let ch = human(&mut s);
    let rev = f.add(1, "revolver", 100.0);
    let rinv = container(&mut s, &f, rev);
    assert!(s.pick(&f, CHAR, rev, 0));
    let round = f.add(2, "revolverround", 100.0);
    assert!(s.pick(&f, CHAR, round, 0));
    let slot_of_rev = s.get(ch).unwrap().find(rev).unwrap();
    assert!(s.put_at(&f, round, ch, slot_of_rev, PutOptions::default()));
    assert_eq!(s.parent(round), Some(rinv));
    assert_eq!(s.root_container(round), Some(rev));
    assert_eq!(s.owning_character_inventory(round), Some(ch));
}

#[test]
fn self_containment_is_refused() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let crate_a = f.add(1, "steelcabinet", 100.0);
    let tb = f.add(2, "toolbox", 100.0);
    let a = container(&mut s, &f, crate_a);
    let t = container(&mut s, &f, tb);
    assert!(s.put_auto(&f, tb, a, None, None, PutOptions::default()));
    assert!(s.self_containing(crate_a, t));
    assert!(!s.put_auto(&f, tb, t, None, None, PutOptions::default()));
}

// ---- player actions (inventory.md §12, inventory-hud.md §5.3, §8.5) ----

const UI_PREFABS: &str = r#"<Items>
  <Item identifier="toolbelt" tags="toolbelt">
    <Wearable slots="Bag"/>
    <Holdable slots="RightHand+LeftHand"/>
    <ItemContainer capacity="6" maxstacksize="32" slotsperrow="5" keepopenwhenequipped="false">
      <Containable items="smallitem"/>
    </ItemContainer>
  </Item>
  <Item identifier="flashlight" tags="smallitem">
    <Holdable slots="Any,RightHand,LeftHand"/>
    <ItemContainer capacity="1" maxstacksize="1" containedstateindicatorstyle="battery"><Containable items="battery"/></ItemContainer>
  </Item>
  <Item identifier="battery" tags="smallitem,battery" health="100"><Pickable slots="Any"/></Item>
  <Item identifier="welder" tags="smallitem" health="100">
    <Holdable slots="Any,RightHand,LeftHand"/>
    <ItemContainer capacity="1" showconditionincontainedstateindicator="true"><Containable items="battery"/></ItemContainer>
  </Item>
  <Item identifier="magazine" tags="smallitem">
    <Pickable slots="Any"/>
    <ItemContainer capacity="2" containedstateindicatorslot="0" maxstacksize="6"><Containable items="revolverammo"/></ItemContainer>
  </Item>
  <Item identifier="ammobox" tags="smallitem">
    <Pickable slots="Any"/>
    <ItemContainer capacity="2" maxstacksize="12" showtotalstackcapacityincontainedstateindicator="true">
      <Containable items="revolverammo"/>
      <SubContainer capacity="1"><Containable items="battery"/></SubContainer>
    </ItemContainer>
  </Item>
</Items>"#;

impl Mock {
    fn with_ui_prefabs() -> Self {
        let mut m = Self::new();
        let doc = Document::parse(UI_PREFABS).unwrap();
        for el in &doc.root.children {
            let id = el.attr("identifier").unwrap().to_owned();
            let tags: Vec<String> = el
                .attr("tags")
                .unwrap_or("")
                .split(',')
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            let components: Vec<ComponentDef> = el
                .children
                .iter()
                .map(|c| ComponentDef {
                    name: c.name.clone(),
                    element: c.clone(),
                })
                .collect();
            m.defs
                .insert(id.clone(), parse_inventory(el, &id, &tags, &components));
        }
        m
    }
}

fn ctx() -> QuickContext {
    QuickContext {
        character: CHAR,
        ..QuickContext::default()
    }
}

/// inventory-hud.md §5.3: every branch of the indicator value.
#[test]
fn indicator_value_branches() {
    let mut f = Mock::with_ui_prefabs();
    let mut s = Inventories::default();
    // Multi-slot: the share of empty slots (quirk 8).
    let belt = f.add(1, "toolbelt", 100.0);
    let belt_inv = container(&mut s, &f, belt);
    assert_eq!(s.indicator_value(&f, belt_inv), 1.0);
    let w1 = f.add(2, "wrench", 100.0);
    let w2 = f.add(3, "flare", 100.0);
    assert!(s.put_auto(&f, w1, belt_inv, None, None, PutOptions::default()));
    assert!(s.put_auto(&f, w2, belt_inv, None, None, PutOptions::default()));
    assert!((s.indicator_value(&f, belt_inv) - 4.0 / 6.0).abs() < 1e-6);
    // Capacity 1, max stack 1: the contained item's condition.
    let light = f.add(10, "flashlight", 100.0);
    let light_inv = container(&mut s, &f, light);
    assert_eq!(s.indicator_value(&f, light_inv), 0.0);
    let bat = f.add(11, "battery", 25.0);
    assert!(s.put_auto(&f, bat, light_inv, None, None, PutOptions::default()));
    assert!((s.indicator_value(&f, light_inv) - 0.25).abs() < 1e-6);
    // Own condition.
    let welder = f.add(20, "welder", 40.0);
    let welder_inv = container(&mut s, &f, welder);
    assert!((s.indicator_value(&f, welder_inv) - 0.4).abs() < 1e-6);
    // Explicit slot with a stack: items / max stack (min of stack size and
    // slot limit: 32 → 6).
    let mag = f.add(30, "magazine", 100.0);
    let mag_inv = container(&mut s, &f, mag);
    for i in 0..3 {
        let r = f.add(31 + i, "revolverround", 100.0);
        assert!(s.put_at(&f, r, mag_inv, 0, PutOptions::default()));
    }
    assert!((s.indicator_value(&f, mag_inv) - 0.5).abs() < 1e-6);
    // Total stack capacity: 12 per main slot × 2 main slots; the battery in
    // the sub-container is ignored once per matching pair.
    let boxed = f.add(50, "ammobox", 100.0);
    let box_inv = container(&mut s, &f, boxed);
    assert_eq!(s.indicator_value(&f, box_inv), 0.0);
    for i in 0..6 {
        let r = f.add(51 + i, "revolverround", 100.0);
        assert!(s.put_auto(&f, r, box_inv, None, None, PutOptions::default()));
    }
    let b2 = f.add(60, "battery", 100.0);
    assert!(s.put_at(&f, b2, box_inv, 2, PutOptions::default()));
    // (7 contained − 1 ignored) / (12 × 2).
    assert!((s.indicator_value(&f, box_inv) - 6.0 / 24.0).abs() < 1e-6);
}

/// inventory.md §12.3: equip, unequip, the *drop* quirk and the toolbelt.
#[test]
fn quick_action_equip_unequip_and_drop_quirk() {
    let mut f = Mock::with_ui_prefabs();
    let mut s = Inventories::default();
    let ch = human(&mut s);
    let wrench = f.add(1, "wrench", 100.0);
    assert!(s.put_at(&f, wrench, ch, 8, PutOptions::default()));
    let flags = QuickFlags::DOUBLE_CLICK;
    assert_eq!(
        s.quick_action_choice(&f, wrench, flags, &ctx()),
        QuickAction::Equip
    );
    let out = s.quick_action(&f, &[wrench], flags, &ctx());
    assert_eq!(out.moved, vec![wrench]);
    // Equipped from the general slot: also still in slot 8 (INV §6.4).
    assert!(s.has_equipped(CHAR, wrench, None));
    assert_eq!(
        s.quick_action_choice(&f, wrench, flags, &ctx()),
        QuickAction::Unequip
    );
    s.quick_action(&f, &[wrench], flags, &ctx());
    assert!(!s.has_equipped(CHAR, wrench, None));
    // A toolbox in hand cannot go to a general slot: *drop*, which does
    // nothing (inventory-hud.md §14 quirk 1).
    let toolbox = f.add(2, "toolbox", 100.0);
    container(&mut s, &f, toolbox);
    assert!(s.put_auto(&f, toolbox, ch, Some(CHAR), None, PutOptions::default()));
    assert!(s.has_equipped(CHAR, toolbox, None));
    assert_eq!(
        s.quick_action_choice(&f, toolbox, flags, &ctx()),
        QuickAction::Drop
    );
    let out = s.quick_action(&f, &[toolbox], flags, &ctx());
    assert_eq!(out.action, Some(QuickAction::Drop));
    assert!(out.moved.is_empty() && s.has_equipped(CHAR, toolbox, None));
    // A worn toolbelt (two pickable components) resolves to *equip*.
    let belt = f.add(3, "toolbelt", 100.0);
    container(&mut s, &f, belt);
    assert!(s.put_auto(
        &f,
        belt,
        ch,
        None,
        Some(&[slot::BAG]),
        PutOptions::default()
    ));
    assert!(s.has_equipped(CHAR, belt, None));
    assert_eq!(
        s.quick_action_choice(&f, belt, flags, &ctx()),
        QuickAction::Equip
    );
}

/// inventory.md §12.3: moves between inventories.
#[test]
fn quick_action_moves_between_inventories() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let ch = human(&mut s);
    let cab = f.add(1, "steelcabinet", 100.0);
    let cab_inv = container(&mut s, &f, cab);
    let wrench = f.add(2, "wrench", 100.0);
    assert!(s.put_at(&f, wrench, cab_inv, 3, PutOptions::default()));
    // In a container, nothing held: take from container (§6.7).
    let flags = QuickFlags::DOUBLE_CLICK;
    assert_eq!(
        s.quick_action_choice(&f, wrench, flags, &ctx()),
        QuickAction::TakeFromContainer
    );
    // The equip button never moves items between inventories.
    assert_eq!(
        s.quick_action_choice(&f, wrench, QuickFlags::EQUIP_BUTTON, &ctx()),
        QuickAction::None
    );
    let out = s.quick_action(&f, &[wrench], flags, &ctx());
    assert_eq!(out.moved, vec![wrench]);
    assert_eq!(s.parent(wrench), Some(ch));
    // Back: with the cabinet selected, put to container.
    let with_cab = QuickContext {
        selected_container: Some(cab_inv),
        ..ctx()
    };
    assert_eq!(
        s.quick_action_choice(&f, wrench, flags, &with_cab),
        QuickAction::PutToContainer
    );
    s.quick_action(&f, &[wrench], flags, &with_cab);
    assert_eq!(s.parent(wrench), Some(cab_inv));
    // Stacks stop at the parent's max stack size.
    let mut rounds = Vec::new();
    for i in 0..20 {
        let r = f.add(10 + i, "revolverround", 100.0);
        assert!(s.put_at(&f, r, cab_inv, 10, PutOptions::default()));
        rounds.push(r);
    }
    let out = s.quick_action(&f, &rounds, flags, &ctx());
    assert_eq!(out.action, Some(QuickAction::TakeFromContainer));
    assert_eq!(out.moved.len(), 20, "cabinet stack limit 32 ≥ 20");
}

/// inventory.md §12.3: put to equipped item (a held toolbox).
#[test]
fn quick_action_puts_into_a_held_container() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let ch = human(&mut s);
    let toolbox = f.add(1, "toolbox", 100.0);
    let tb_inv = container(&mut s, &f, toolbox);
    assert!(s.put_auto(&f, toolbox, ch, Some(CHAR), None, PutOptions::default()));
    let flare = f.add(2, "flare", 100.0);
    assert!(s.put_at(&f, flare, ch, 9, PutOptions::default()));
    let flags = QuickFlags::DOUBLE_CLICK;
    assert_eq!(
        s.quick_action_choice(&f, flare, flags, &ctx()),
        QuickAction::PutToEquippedItem
    );
    let out = s.quick_action(&f, &[flare], flags, &ctx());
    assert_eq!(out.receivers, vec![toolbox]);
    assert_eq!(s.parent(flare), Some(tb_inv));
}

/// inventory-hud.md §8.5 step 5: slot drops.
#[test]
fn drops_onto_slots() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let ch = human(&mut s);
    // A wrench dropped onto the empty Head slot goes where it can.
    let wrench = f.add(1, "wrench", 100.0);
    let cab = f.add(2, "steelcabinet", 100.0);
    let cab_inv = container(&mut s, &f, cab);
    assert!(s.put_at(&f, wrench, cab_inv, 0, PutOptions::default()));
    let out = s.drop_on_slot(&f, &[wrench], ch, 2, CHAR);
    assert!(out.redirected);
    assert_eq!(out.moved, vec![wrench]);
    assert_eq!(s.parent(wrench), Some(ch));
    // A stack dropped onto a cabinet slot: stops at the max stack size.
    let mut rounds = Vec::new();
    for i in 0..15 {
        let r = f.add(10 + i, "revolverround", 100.0);
        assert!(s.put_at(&f, r, cab_inv, 5, PutOptions::default()));
        rounds.push(r);
    }
    let out = s.drop_on_slot(&f, &rounds, ch, 9, CHAR);
    assert!(!out.redirected);
    assert_eq!(out.moved.len(), 12, "character stack limit");
    // Dropping onto a slot holding another item swaps (first item only).
    let flare = f.add(40, "flare", 100.0);
    assert!(s.put_at(&f, flare, cab_inv, 7, PutOptions::default()));
    let out = s.drop_on_slot(&f, &[flare], ch, 8, CHAR);
    assert_eq!(out.moved, vec![flare]);
    assert_eq!(s.parent(wrench), Some(cab_inv), "the wrench swapped out");
}

/// inventory-hud.md §4.4: sort and merge.
#[test]
fn sort_and_merge_a_container() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let cab = f.add(1, "steelcabinet", 100.0);
    let inv = container(&mut s, &f, cab);
    let w = f.add(2, "wrench", 100.0);
    let a = f.add(3, "flare", 100.0);
    let b = f.add(4, "flare", 100.0);
    assert!(s.put_at(&f, w, inv, 0, PutOptions::default()));
    assert!(s.put_at(&f, a, inv, 3, PutOptions::default()));
    assert!(s.put_at(&f, b, inv, 6, PutOptions::default()));
    s.merge_container(&f, inv);
    assert_eq!(s.get(inv).unwrap().slots[3], vec![a, b]);
    assert!(s.get(inv).unwrap().slots[6].is_empty());
    let names = |x: EntityId| {
        if x == w {
            "Wrench".to_owned()
        } else {
            "Flare".to_owned()
        }
    };
    s.sort_container(&f, inv, &names);
    let slots = &s.get(inv).unwrap().slots;
    assert_eq!(slots[0], vec![a, b]);
    assert_eq!(slots[1], vec![w]);
    assert_eq!(s.parent(w), Some(inv));
}

/// A restricted sub-container slot refuses a dropped stack.
#[test]
fn drop_onto_a_restricted_sub_slot_is_refused() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let ch = human(&mut s);
    let cab = f.add(1, "steelcabinet", 100.0);
    let cab_inv = container(&mut s, &f, cab);
    let mut rounds = Vec::new();
    for i in 0..12 {
        let r = f.add(10 + i, "revolverround", 100.0);
        assert!(s.put_at(&f, r, ch, 9, PutOptions::default()));
        rounds.push(r);
    }
    assert!(!s.can_put_in_slot(&f, rounds[0], cab_inv, 35, false, false));
    let out = s.drop_on_slot(&f, &rounds, cab_inv, 35, CHAR);
    assert!(out.moved.is_empty(), "{out:?}");
    assert!(s.get(cab_inv).unwrap().slots[35].is_empty());
}

/// Worn items in equip order (`character-rendering.md` §5.5 step 4), with
/// the §6.9 wearable rule: only items in all slots of a non-`Any`
/// combination count.
#[test]
fn worn_items_in_equip_order() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let ch = human(&mut s);
    let cap = f.add(1, "cap", 100.0);
    let headset = f.add(2, "headset", 100.0);
    let suit = f.add(3, "divingsuit", 100.0);
    let cuffs = f.add(4, "handcuffs", 100.0);
    assert!(s.put_at(&f, cap, ch, 2, PutOptions::default()));
    assert!(s.put_at(&f, headset, ch, 1, PutOptions::default()));
    assert_eq!(
        s.worn_items(&f, CHAR),
        vec![(cap, slot::HEAD), (headset, slot::HEADSET)]
    );
    // A suit held in both hands is not worn; in the outer clothes slot it is.
    assert!(s.put_at(&f, suit, ch, 5, PutOptions::default()));
    assert_eq!(s.worn_items(&f, CHAR).len(), 2);
    assert!(s.put_at(&f, suit, ch, 4, PutOptions::default()));
    assert_eq!(s.worn_items(&f, CHAR)[2], (suit, slot::OUTER_CLOTHES));
    // Re-equipping moves an item to the end; general slots do not count.
    assert!(s.put_at(&f, cap, ch, 8, PutOptions::default()));
    assert_eq!(s.worn_items(&f, CHAR).len(), 2);
    assert!(s.put_at(&f, cap, ch, 2, PutOptions::default()));
    assert_eq!(s.worn_items(&f, CHAR).last(), Some(&(cap, slot::HEAD)));
    // Handcuffs are worn in both hands.
    assert!(s.put_at(&f, cuffs, ch, 5, PutOptions::default()));
    assert!(s.worn_items(&f, CHAR).iter().any(|&(i, _)| i == cuffs));
}

// ---- wear or hold (inventory.md §6.4, §6.6, §6.9, §7.3, §12.3, §16.2;
// inventory-hud.md §8.5, §8.8) ----

fn slots_of(s: &Inventories, inv: InvId, item: EntityId) -> Vec<usize> {
    s.get(inv).unwrap().find_all(item)
}

/// A cabinet slot holding `item` (the fixture cabinet takes no suits, so
/// the item is forced in, as loading would).
fn in_cabinet(s: &mut Inventories, f: &Mock, cab_inv: InvId, k: usize, item: EntityId) {
    assert!(s.force_to_slot(f, item, cab_inv, k));
}

/// A diving suit (`Wearable` `OuterClothes`, `Holdable` both hands, no
/// `Any`) dropped onto a hand slot is held in both hands, onto the outer
/// clothes slot it is worn; onto an empty general (hotbar) slot it goes
/// where the automatic put with its allowed slots puts it: worn while the
/// outer clothes slot is free, else held (`inventory-hud.md` §8.5 step 5).
#[test]
fn suit_dropped_on_hands_wear_slot_or_hotbar() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let ch = human(&mut s);
    let cab = f.add(1, "steelcabinet", 100.0);
    let cab_inv = container(&mut s, &f, cab);
    let suit = f.add(2, "divingsuit", 100.0);
    container(&mut s, &f, suit);
    in_cabinet(&mut s, &f, cab_inv, 0, suit);
    // Onto the right hand slot: §6.6 limb branch → §6.4 [RightHand+LeftHand].
    let out = s.drop_on_slot(&f, &[suit], ch, 6, CHAR);
    assert!(!out.redirected);
    assert_eq!(out.moved, vec![suit]);
    assert_eq!(slots_of(&s, ch, suit), vec![5, 6]);
    assert_eq!(s.held_items(CHAR), vec![suit]);
    assert!(!s.is_worn(&f, suit, None), "held, not worn");
    assert!(s.worn_items(&f, CHAR).is_empty());
    // From the hands onto the outer clothes slot: worn.
    let out = s.drop_on_slot(&f, &[suit], ch, 4, CHAR);
    assert_eq!(out.moved, vec![suit]);
    assert_eq!(slots_of(&s, ch, suit), vec![4]);
    assert!(s.is_worn(&f, suit, None));
    assert!(s.held_items(CHAR).is_empty());
    // A second suit onto the left hand slot while the first is worn.
    let second = f.add(3, "divingsuit", 100.0);
    container(&mut s, &f, second);
    in_cabinet(&mut s, &f, cab_inv, 1, second);
    let out = s.drop_on_slot(&f, &[second], ch, 5, CHAR);
    assert_eq!(out.moved, vec![second]);
    assert_eq!(slots_of(&s, ch, second), vec![5, 6]);
    assert!(s.is_worn(&f, suit, None) && !s.is_worn(&f, second, None));

    // The hotbar: no `Any` combination, so the drop is redirected to the
    // automatic put with [OuterClothes, RightHand+LeftHand]; the free outer
    // clothes slot comes first (§6.4 step 6).
    let mut s = Inventories::default();
    let ch = human(&mut s);
    let cab_inv = container(&mut s, &f, cab);
    container(&mut s, &f, suit);
    container(&mut s, &f, second);
    in_cabinet(&mut s, &f, cab_inv, 0, suit);
    in_cabinet(&mut s, &f, cab_inv, 1, second);
    let out = s.drop_on_slot(&f, &[suit], ch, 8, CHAR);
    assert!(out.redirected);
    assert_eq!(out.moved, vec![suit]);
    assert_eq!(slots_of(&s, ch, suit), vec![4]);
    // With a suit worn (it cannot move to a general slot), the next one
    // goes into both hands.
    let out = s.drop_on_slot(&f, &[second], ch, 9, CHAR);
    assert!(out.redirected);
    assert_eq!(out.moved, vec![second]);
    assert_eq!(slots_of(&s, ch, second), vec![5, 6]);
    assert!(!s.is_worn(&f, second, None));
}

/// Picking a suit up: the wearable's key wears it, the holdable's key
/// takes it into both hands (§7.3 with the picking component's own list);
/// a double click or the equip button toggles between the two (two
/// pickable components: always *equip*, §12.3 rule 5, `inventory-hud.md`
/// §14 quirk 1).
#[test]
fn suit_pick_keys_and_quick_use() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let ch = human(&mut s);
    let suit = f.add(1, "divingsuit", 100.0);
    container(&mut s, &f, suit);
    // Component 1 = `Holdable` (vanilla `pickkey="Use"`).
    assert!(s.pick(&f, CHAR, suit, 1));
    assert_eq!(slots_of(&s, ch, suit), vec![5, 6]);
    assert!(!s.is_worn(&f, suit, None));
    for flags in [QuickFlags::DOUBLE_CLICK, QuickFlags::EQUIP_BUTTON] {
        assert_eq!(
            s.quick_action_choice(&f, suit, flags, &ctx()),
            QuickAction::Equip
        );
    }
    let out = s.quick_action(&f, &[suit], QuickFlags::DOUBLE_CLICK, &ctx());
    assert_eq!(out.moved, vec![suit]);
    assert_eq!(slots_of(&s, ch, suit), vec![4], "worn");
    assert!(s.is_worn(&f, suit, None));
    let out = s.quick_action(&f, &[suit], QuickFlags::EQUIP_BUTTON, &ctx());
    assert_eq!(out.moved, vec![suit]);
    assert_eq!(slots_of(&s, ch, suit), vec![5, 6], "back in both hands");
    assert!(!s.is_worn(&f, suit, None));
    // Component 0 = `Wearable` (vanilla `pickkey="Select"`): worn.
    let mut s = Inventories::default();
    let ch = human(&mut s);
    container(&mut s, &f, suit);
    assert!(s.pick(&f, CHAR, suit, 0));
    assert_eq!(slots_of(&s, ch, suit), vec![4]);
    assert!(s.is_worn(&f, suit, None));
    // While worn, picking it with the holdable is refused: it is in a slot
    // of another component (§7.3 step 1).
    assert!(!s.pick(&f, CHAR, suit, 1));
}

/// Body armour (`Wearable` `Any,OuterClothes`, no holdable) lies unworn in
/// a hotbar slot; its number key or a double click wears it, a double
/// click on the worn armour takes it off into a general slot.
#[test]
fn armour_in_the_hotbar_is_not_worn() {
    let mut f = Mock::new();
    let mut s = Inventories::default();
    let ch = human(&mut s);
    let cab = f.add(1, "steelcabinet", 100.0);
    let cab_inv = container(&mut s, &f, cab);
    let armour = f.add(2, "bodyarmor", 100.0);
    in_cabinet(&mut s, &f, cab_inv, 0, armour);
    let out = s.drop_on_slot(&f, &[armour], ch, 10, CHAR);
    assert!(!out.redirected);
    assert_eq!(out.moved, vec![armour]);
    assert_eq!(slots_of(&s, ch, armour), vec![10]);
    assert!(!s.is_worn(&f, armour, None));
    assert!(s.worn_items(&f, CHAR).is_empty());
    assert!(!s.has_equipped(CHAR, armour, None));
    // Number key (§8.8): *equip* → the outer clothes slot.
    assert_eq!(
        s.quick_action_choice(&f, armour, QuickFlags::HOTKEY, &ctx()),
        QuickAction::Equip
    );
    let out = s.quick_action(&f, &[armour], QuickFlags::HOTKEY, &ctx());
    assert_eq!(out.moved, vec![armour]);
    assert_eq!(slots_of(&s, ch, armour), vec![4]);
    assert!(s.is_worn(&f, armour, None));
    // Double click on the worn armour: *unequip* to a general slot.
    assert_eq!(
        s.quick_action_choice(&f, armour, QuickFlags::DOUBLE_CLICK, &ctx()),
        QuickAction::Unequip
    );
    s.quick_action(&f, &[armour], QuickFlags::DOUBLE_CLICK, &ctx());
    assert_eq!(slots_of(&s, ch, armour), vec![8]);
    assert!(!s.is_worn(&f, armour, None));
    // Dragged onto the outer clothes slot: worn; back onto the hotbar:
    // taken off.
    s.drop_on_slot(&f, &[armour], ch, 4, CHAR);
    assert_eq!(slots_of(&s, ch, armour), vec![4]);
    assert!(s.is_worn(&f, armour, None));
    let out = s.drop_on_slot(&f, &[armour], ch, 12, CHAR);
    assert_eq!(out.moved, vec![armour]);
    assert_eq!(slots_of(&s, ch, armour), vec![12]);
    assert!(!s.is_worn(&f, armour, None));
    // Picked up from the floor: the list has `Any`, so a general slot.
    let other = f.add(3, "bodyarmor", 100.0);
    assert!(s.pick(&f, CHAR, other, 0));
    assert_eq!(slots_of(&s, ch, other), vec![8]);
    assert!(!s.is_worn(&f, other, None));
}
