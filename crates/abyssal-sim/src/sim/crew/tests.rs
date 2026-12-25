// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tests of the crew rules with hand-written order prefabs.

use std::sync::Arc;

use abyssal_content::orders::{OrderPrefab, OrderPrefabs};
use abyssal_xml::Document;

use super::chat::{self, ChatKind, Ear, Speech, garble_amount, garble_text};
use super::orders::{self, Candidate, Order, OrderTarget};
use crate::EntityId;

fn prefabs() -> OrderPrefabs {
    let doc = Document::parse(
        r#"<Orders>
  <Order identifier="dismissed" mustmanuallyassign="true"/>
  <Order identifier="fixleaks" category="maintenance" assignmentpriority="90"/>
  <Order identifier="extinguishfires" category="emergency" assignmentpriority="90"/>
  <Order identifier="operatereactor" category="operate" mustsettarget="true" options="powerup,shutdown" assignmentpriority="10"/>
  <Order identifier="steer" category="operate" options="maintainposition,navigateback" assignmentpriority="10"/>
  <Order identifier="follow" category="movement" assignmentpriority="90"/>
  <Order identifier="wait" category="movement" assignmentpriority="90"/>
  <Order identifier="rescue" category="emergency" assignmentpriority="90"/>
  <Order identifier="reportfire" targetallcharacters="true" fadeouttime="20"/>
  <Order identifier="ignorethis" targetallcharacters="true" mustsettarget="true"/>
  <Order identifier="unignorethis" targetallcharacters="true" mustsettarget="true"/>
</Orders>"#,
    )
    .expect("fixture");
    let mut p = OrderPrefabs::default();
    p.add_file(&doc.root);
    p
}

fn prefab(p: &OrderPrefabs, id: &str) -> Arc<OrderPrefab> {
    p.get(id).expect("prefab").clone()
}

fn order(p: &OrderPrefabs, id: &str, option: &str, priority: i32) -> Order {
    Order {
        prefab: prefab(p, id),
        option: option.to_owned(),
        manual_priority: priority,
        giver: None,
        target: OrderTarget::None,
    }
}

fn ids(list: &[Order]) -> Vec<(String, i32)> {
    list.iter()
        .map(|o| (o.identifier().to_owned(), o.manual_priority))
        .collect()
}

#[test]
fn order_list_priorities_and_cap() {
    let p = prefabs();
    let mut list = Vec::new();
    orders::apply_to_list(&mut list, &order(&p, "fixleaks", "", 3));
    orders::apply_to_list(&mut list, &order(&p, "extinguishfires", "", 3));
    orders::apply_to_list(&mut list, &order(&p, "rescue", "", 3));
    assert_eq!(
        ids(&list),
        vec![
            ("rescue".into(), 3),
            ("extinguishfires".into(), 2),
            ("fixleaks".into(), 1)
        ]
    );
    // A fourth order pushes the lowest out.
    orders::apply_to_list(&mut list, &order(&p, "follow", "", 3));
    assert_eq!(list.len(), 3);
    assert_eq!(list[0].identifier(), "follow");
    assert!(!list.iter().any(|o| o.identifier() == "fixleaks"));
    // Same identifier again: the old one leaves, the ones below move up.
    orders::apply_to_list(&mut list, &order(&p, "rescue", "", 3));
    assert_eq!(
        ids(&list),
        vec![
            ("rescue".into(), 3),
            ("follow".into(), 2),
            ("extinguishfires".into(), 1)
        ]
    );
}

#[test]
fn dismissals() {
    let p = prefabs();
    let mut list = Vec::new();
    orders::apply_to_list(&mut list, &order(&p, "fixleaks", "", 3));
    orders::apply_to_list(&mut list, &order(&p, "operatereactor", "powerup", 3));
    let mut d = order(&p, "dismissed", "fixleaks", 3);
    assert!(d.dismisses(&list[1]));
    orders::apply_to_list(&mut list, &d);
    assert_eq!(ids(&list), vec![("operatereactor".into(), 3)]);
    d.option = "operatereactor.shutdown".into();
    orders::apply_to_list(&mut list, &d);
    assert_eq!(list.len(), 1, "wrong option dismisses nothing");
    d.option = "operatereactor.powerup".into();
    orders::apply_to_list(&mut list, &d);
    assert!(list.is_empty());
    orders::apply_to_list(&mut list, &order(&p, "fixleaks", "", 3));
    orders::apply_to_list(&mut list, &order(&p, "dismissed", "", 3));
    assert!(list.is_empty(), "dismissal without option clears all");
}

#[test]
fn manual_priority_of_new_orders() {
    let p = prefabs();
    let reactor = prefab(&p, "operatereactor");
    let leaks = prefab(&p, "fixleaks");
    assert_eq!(orders::new_manual_priority(&[], &reactor), 3);
    let list = vec![order(&p, "fixleaks", "", 3)];
    assert_eq!(orders::new_manual_priority(&list, &reactor), 2);
    let list = vec![order(&p, "operatereactor", "powerup", 3)];
    assert_eq!(orders::new_manual_priority(&list, &leaks), 3);
    let list = vec![
        order(&p, "fixleaks", "", 3),
        order(&p, "rescue", "", 2),
        order(&p, "extinguishfires", "", 1),
    ];
    assert_eq!(orders::new_manual_priority(&list, &reactor), 1);
    assert_eq!(
        orders::new_manual_priority(&list, &prefab(&p, "reportfire")),
        3,
        "assignment priority 100 always lands on top"
    );
}

#[test]
fn option_validity() {
    let p = prefabs();
    assert!(orders::option_valid(&prefab(&p, "fixleaks"), "", false));
    assert!(!orders::option_valid(
        &prefab(&p, "operatereactor"),
        "",
        false
    ));
    assert!(orders::option_valid(
        &prefab(&p, "steer"),
        "maintainposition",
        false
    ));
    assert!(!orders::option_valid(
        &prefab(&p, "steer"),
        "navigateback",
        false
    ));
    assert!(orders::option_valid(
        &prefab(&p, "steer"),
        "navigateback",
        true
    ));
}

fn candidate(id: u16) -> Candidate {
    Candidate {
        id: EntityId(id),
        on_giver_sub: true,
        operating_target: false,
        appropriate_job: false,
        has_order: false,
        preferred_job: false,
        bot: true,
        objective_priority: 0.0,
        skill: 0.0,
        can_hear: true,
    }
}

#[test]
fn quick_assignment_keys() {
    let mut a = candidate(1);
    let mut b = candidate(2);
    assert_eq!(
        orders::quick_assign(&[a.clone(), b.clone()]),
        Some(EntityId(1))
    );
    b.appropriate_job = true;
    assert_eq!(
        orders::quick_assign(&[a.clone(), b.clone()]),
        Some(EntityId(2))
    );
    b.has_order = true;
    a.appropriate_job = true;
    assert_eq!(
        orders::quick_assign(&[a.clone(), b.clone()]),
        Some(EntityId(1))
    );
    a.skill = 10.0;
    b.has_order = false;
    b.skill = 50.0;
    assert_eq!(
        orders::quick_assign(&[a.clone(), b.clone()]),
        Some(EntityId(2))
    );
    b.can_hear = false;
    assert_eq!(
        orders::quick_assign(&[a.clone(), b.clone()]),
        Some(EntityId(1))
    );
    a.can_hear = false;
    assert_eq!(orders::quick_assign(&[a, b]), None);
}

#[test]
fn active_orders_refresh_unignore_fade() {
    let p = prefabs();
    let linked = |_: EntityId, _: EntityId| false;
    let mut list = Vec::new();
    let mut fire = order(&p, "reportfire", "", 3);
    assert!(!orders::add_active(
        &mut list,
        fire.clone(),
        Some(20.0),
        &linked
    ));
    fire.target = OrderTarget::Entity(EntityId(7));
    assert!(orders::add_active(
        &mut list,
        fire.clone(),
        Some(20.0),
        &linked
    ));
    orders::update_active(&mut list, 15.0, &|_| true);
    assert!(orders::add_active(
        &mut list,
        fire.clone(),
        Some(20.0),
        &linked
    ));
    assert_eq!(list.len(), 1);
    assert_eq!(
        list[0].fade_out,
        Some(20.0),
        "a repeated report restarts the fade"
    );
    let mut ignore = order(&p, "ignorethis", "", 3);
    ignore.target = OrderTarget::Entity(EntityId(9));
    orders::add_active(&mut list, ignore.clone(), None, &linked);
    assert_eq!(list.len(), 2);
    let mut unignore = order(&p, "unignorethis", "", 3);
    unignore.target = OrderTarget::Entity(EntityId(9));
    orders::add_active(&mut list, unignore, None, &linked);
    assert_eq!(list.len(), 1);
    orders::update_active(&mut list, 20.0, &|_| true);
    assert!(list.is_empty());
    orders::add_active(&mut list, ignore, None, &linked);
    orders::update_active(&mut list, 1.0, &|id| id != EntityId(9));
    assert!(list.is_empty(), "removed targets drop their entries");
}

#[test]
fn colours_and_sounds() {
    assert_eq!(ChatKind::Radio.color(), [238, 208, 0, 255]);
    assert_eq!(ChatKind::Order.color(), [255, 128, 0, 255]);
    assert_eq!(ChatKind::Default.color(), [190, 198, 205, 255]);
    assert_eq!(ChatKind::Radio.sound(), chat::ChatSound::Radio);
    assert_eq!(ChatKind::Dead.sound(), chat::ChatSound::Dead);
    assert_eq!(ChatKind::Order.sound(), chat::ChatSound::Chat);
}

#[test]
fn garble_amount_rules() {
    let none = |_| Vec::new();
    let a = Ear {
        pos: [0.0, 0.0],
        hull: None,
        sub: None,
    };
    let b = Ear {
        pos: [1100.0, 0.0],
        hull: None,
        sub: None,
    };
    assert_eq!(
        garble_amount(None, Some(&b), 2200.0, 3.0, &none, &|| true),
        0.0
    );
    assert_eq!(
        garble_amount(Some(&a), Some(&a), 2200.0, 3.0, &none, &|| true),
        0.0
    );
    assert!((garble_amount(Some(&a), Some(&b), 2200.0, 3.0, &none, &|| true) - 0.5).abs() < 1e-6);
    assert_eq!(
        garble_amount(Some(&a), Some(&b), 1000.0, 3.0, &none, &|| true),
        1.0
    );
    // Different hulls, not connected, blocked: (d + 100) × f.
    let mut world = bevy_ecs::world::World::new();
    let h1 = world.spawn_empty().id();
    let h2 = world.spawn_empty().id();
    let l = Ear {
        pos: [0.0, 0.0],
        hull: Some(h1),
        sub: None,
    };
    let s = Ear {
        pos: [200.0, 0.0],
        hull: Some(h2),
        sub: None,
    };
    let amount = garble_amount(Some(&l), Some(&s), 2200.0, 3.0, &none, &|| true);
    assert!((amount - 900.0 / 2200.0).abs() < 1e-6);
    let connected = |_| vec![h1];
    let amount = garble_amount(Some(&l), Some(&s), 2200.0, 3.0, &connected, &|| true);
    assert!((amount - 200.0 / 2200.0).abs() < 1e-6);
    let amount = garble_amount(Some(&l), Some(&s), 2200.0, 3.0, &none, &|| false);
    assert!((amount - 200.0 / 2200.0).abs() < 1e-6);
    let amount = garble_amount(Some(&l), Some(&s), 2200.0, 0.0, &none, &|| true);
    assert!(
        (amount - 200.0 / 2200.0).abs() < 1e-6,
        "no obstruction factor"
    );
}

#[test]
fn garble_text_rules() {
    let mut zero = || 0.0;
    assert_eq!(garble_text("hello there", 0.29, &mut zero), "hello there");
    assert_eq!(garble_text("hello there", 1.0, &mut zero), "");
    // Every draw below p: everything after index k becomes '-'.
    assert_eq!(garble_text("hello", 0.5, &mut zero), "he---");
    assert_eq!(garble_text("ab: cdef", 0.5, &mut zero), "ab: ----");
    let mut one = || 0.99;
    assert_eq!(garble_text("hello", 0.5, &mut one), "hello");
    // Tags are removed even when nothing is replaced.
    assert_eq!(
        garble_text("‖color:red‖hi‖end‖ you", 0.5, &mut one),
        "hi you"
    );
}

fn radio(item: u16, pos: [f32; 2], channel: i32) -> chat::Radio {
    chat::Radio {
        item: EntityId(item),
        pos,
        range: 35000.0,
        channel,
        team: "None".into(),
        allow_cross_team: false,
        jammed: false,
        memory: [0; 10],
    }
}

fn speaker(pos: [f32; 2], radios: Vec<chat::Radio>) -> chat::Speaker {
    chat::Speaker {
        ear: Ear {
            pos,
            hull: None,
            sub: None,
        },
        alive: true,
        has_inventory: true,
        impediment: 0.0,
        radios,
    }
}

#[test]
fn heard_text_rules() {
    let none = |_| Vec::new();
    let mut zero = || 0.0;
    let far = speaker([0.0, 0.0], vec![radio(1, [0.0, 0.0], 0)]);
    let me = speaker([5000.0, 0.0], vec![radio(2, [5000.0, 0.0], 0)]);
    // Radio on the same channel: no distance garbling within range.
    let t = chat::heard_text(
        "status",
        ChatKind::Radio,
        Some(&far),
        Some(&me),
        &none,
        &|| false,
        &mut zero,
    );
    assert!(t.len() > 2 && t.starts_with("st"));
    // Another channel: distance speech beyond the speak range → empty.
    let other = speaker([5000.0, 0.0], vec![radio(2, [5000.0, 0.0], 5)]);
    let t = chat::heard_text(
        "status",
        ChatKind::Radio,
        Some(&far),
        Some(&other),
        &none,
        &|| false,
        &mut zero,
    );
    assert!(t.is_empty());
    // A jammed receiver hears nothing over the radio.
    let mut jammed = me.clone();
    jammed.radios[0].jammed = true;
    assert!(!chat::can_hear(
        &jammed,
        Some(&far),
        false,
        &none,
        &|| false,
        &mut zero
    ));
    assert!(chat::can_hear(
        &me,
        Some(&far),
        false,
        &none,
        &|| false,
        &mut zero
    ));
    // A dead listener gets the original text.
    let mut dead = other.clone();
    dead.alive = false;
    let t = chat::heard_text(
        "status",
        ChatKind::Default,
        Some(&far),
        Some(&dead),
        &none,
        &|| false,
        &mut zero,
    );
    assert_eq!(t, "status");
    // Speech impediment shortens the default range.
    let mut mute = speaker([0.0, 0.0], vec![]);
    mute.impediment = 50.0;
    let near = speaker([1200.0, 0.0], vec![]);
    let t = chat::heard_text(
        "hi there",
        ChatKind::Default,
        Some(&mute),
        Some(&near),
        &none,
        &|| false,
        &mut zero,
    );
    assert!(t.is_empty(), "1200 > 2200 × 0.5");
    mute.impediment = 101.0;
    assert!(!chat::can_hear(
        &near,
        Some(&mute),
        false,
        &none,
        &|| false,
        &mut zero
    ));
    assert!(chat::can_hear(
        &near,
        Some(&near),
        true,
        &none,
        &|| false,
        &mut zero
    ));
}

#[test]
fn speech_queue_rules() {
    let mut s = Speech::default();
    let line = |id: Option<&str>, delay: f32| chat::QueuedLine {
        text: "x".into(),
        kind: None,
        delay,
        identifier: id.map(str::to_owned),
    };
    assert!(s.push(line(Some("a"), 1.0), 5.0, 0.0));
    assert!(
        !s.push(line(Some("a"), 0.0), 5.0, 0.0),
        "same identifier queued"
    );
    assert!(s.push(line(None, 0.0), 5.0, 0.0));
    let due = s.due(0.5);
    assert_eq!(due.len(), 1);
    let due = s.due(0.5);
    assert_eq!(due.len(), 1);
    s.record(Some("a"), 1.0);
    assert!(!s.push(line(Some("a"), 0.0), 5.0, 3.0), "sent 2 s ago");
    assert!(
        s.push(line(Some("a"), 0.0), 5.0, 7.0),
        "older than the interval"
    );
}
