// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The upgrade window with a hand-written submarine
//! (`campaign-ui/03-upgrades-shipyard.md` §2–§7).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::*;
use crate::input::MouseButton;
use crate::style::{StyleRegistry, StyleSource};

struct Keys;

impl MenuTexts for Keys {
    fn game(&self, key: &str) -> String {
        match key {
            "currencyformat" => "[credits] mk".to_owned(),
            "upgrades.progressformat" => "[level]/[maxlevel]".to_owned(),
            _ => key.to_owned(),
        }
    }
    fn own(&self, key: &str, _args: &[(&str, &str)]) -> String {
        key.to_owned()
    }
}

const STYLE: &str = r#"<style>
  <GUIButton color="255,255,255,255"/>
  <GUIFrame color="255,255,255,255"/>
  <ListBoxElement color="0,0,0,0"/>
  <UpgradeUIFrame color="255,255,255,242"/>
</style>"#;

fn screen(size: (u32, u32)) -> RefitScreen {
    let doc = abyssal_xml::Document::parse(STYLE).expect("style fixture");
    let resolve = |_: &str| -> Option<PathBuf> { None };
    let styles = StyleRegistry::build(&[StyleSource {
        root: &doc.root,
        priority: 0,
        resolve: &resolve,
    }]);
    let res = UiResources {
        styles: Arc::new(styles),
        fonts: Arc::new(HashMap::default()),
        install_root: Arc::from(Path::new("/nonexistent")),
        language: "English".into(),
        hud_scale: 1.0,
        inventory_scale: 1.0,
        text_scale: 1.0,
    };
    let mut s = RefitScreen::new(res, size).expect("window");
    s.open();
    s
}

fn module(id: usize, level: i32) -> Module {
    Module {
        id,
        name: format!("module {id}"),
        description: "It gets better and better. ".repeat(20),
        price: 1000,
        level,
        max: 3,
        applies: true,
        can_buy: level < 3,
        increase: 20.0,
        materials: vec![Material {
            kinds: vec![("steel".to_owned(), None)],
            amount: 5,
            enough: true,
        }],
        ..Module::default()
    }
}

fn model() -> RefitModel {
    let item = |x: f32, swappable| PlanItem {
        rect: [x, 0.4, 0.05, 0.1],
        swappable,
        name: format!("item at {x}"),
        ..PlanItem::default()
    };
    let choice = |item, price, bought| Choice {
        item,
        name: format!("gun {item}"),
        price,
        full_price: 5000,
        bought,
        ..Choice::default()
    };
    let slot = |id, plan, state| Slot {
        id,
        plan: Some(plan),
        state,
        label: format!("slot {id}"),
        item: "gun".to_owned(),
        title: "gun".to_owned(),
        name: "gun".to_owned(),
        leads: true,
        can_uninstall: true,
        choices: vec![choice(1, 5000, false), choice(2, 0, true)],
        ..Slot::default()
    };
    RefitModel {
        revision: 1,
        balance: 4000,
        funds: Default::default(),
        refused: false,
        sub: SubLabel {
            name: "Test".to_owned(),
            ..SubLabel::default()
        },
        plan: Plan {
            size: [2000.0, 1000.0],
            rooms: vec![[0.1, 0.1, 0.5, 0.5]],
            edges: vec![([0.0, 0.0], [1.0, 0.0])],
            items: vec![item(0.2, true), item(0.5, true), item(0.8, false)],
            ..Plan::default()
        },
        categories: vec![
            Category {
                name: "all".to_owned(),
                enabled: true,
                modules: vec![module(1, 0)],
                items: vec![0, 1, 2],
                breadth: 7,
                ..Category::default()
            },
            Category {
                name: "guns".to_owned(),
                enabled: true,
                modules: vec![module(2, 3), module(3, 1)],
                items: vec![0, 1],
                breadth: 1,
                ..Category::default()
            },
            Category {
                name: "walls".to_owned(),
                wall: true,
                enabled: true,
                modules: vec![module(4, 0)],
                breadth: 0,
                ..Category::default()
            },
        ],
        slots: vec![
            slot(10, 0, SlotState::Installed),
            slot(11, 1, SlotState::Pending),
        ],
        repairs: vec![
            RepairOffer {
                what: Repair::Hull,
                price: 600,
                needed: true,
            },
            RepairOffer {
                what: Repair::Items,
                price: 9000,
                needed: true,
            },
            RepairOffer {
                what: Repair::Shuttles,
                price: 1000,
                needed: false,
            },
        ],
    }
}

fn click(s: &mut RefitScreen, m: &RefitModel, r: Rect) -> (Vec<RefitAction>, Vec<UiSound>) {
    let [x, y] = r.center();
    s.event(&InputEvent::PointerMoved([x as f32, y as f32]));
    s.update(0.5, m, &Keys);
    let mut out = (Vec::new(), Vec::new());
    for pressed in [true, false] {
        s.event(&InputEvent::Button {
            button: MouseButton::Left,
            pressed,
        });
        let o = s.update(0.016, m, &Keys);
        out.0.extend(o.0);
        out.1.extend(o.1);
    }
    // The list comes to rest.
    for _ in 0..90 {
        out.0.extend(s.update(0.016, m, &Keys).0);
    }
    out
}

fn show(s: &mut RefitScreen, m: &RefitModel, tab: Tab) {
    let r = s.tab_button(tab).expect("a button");
    click(s, m, r);
    assert_eq!(s.tab, tab);
}

fn order(s: &mut RefitScreen, m: &RefitModel, action: &RefitAction) -> Vec<RefitAction> {
    let r = s.button_of(action).expect("a button");
    assert_eq!(click(s, m, r).0, [], "first it asks");
    let Some(yes) = s.first_answer() else {
        return Vec::new();
    };
    click(s, m, yes).0
}

#[test]
fn an_upgrade_is_bought_after_a_question() {
    let m = model();
    let mut s = screen((1920, 1080));
    s.update(0.016, &m, &Keys);
    let buy = RefitAction::Buy(1);
    assert_eq!(order(&mut s, &m, &buy), [buy]);
    // The second category: one module is full, the other is not.
    let entry = s.entry_of(1).expect("an entry");
    let out = click(&mut s, &m, entry);
    assert_eq!(out.1, [UiSound::Select]);
    assert_eq!(s.chosen(), 1);
    assert_eq!(order(&mut s, &m, &RefitAction::Buy(2)), []);
    assert_eq!(
        order(&mut s, &m, &RefitAction::Buy(3)),
        [RefitAction::Buy(3)]
    );
}

#[test]
fn items_on_the_plan_choose_the_narrowest_category() {
    let m = model();
    let mut s = screen((1280, 720));
    s.update(0.016, &m, &Keys);
    let gun = s.plan_item(1).expect("on the plan");
    click(&mut s, &m, gun);
    assert_eq!(s.chosen(), 1, "guns only");
    let other = s.plan_item(2).expect("on the plan");
    click(&mut s, &m, other);
    assert_eq!(s.chosen(), 0);
    show(&mut s, &m, Tab::Customize);
    let gun = s.plan_item(1).expect("on the plan");
    click(&mut s, &m, gun);
    assert_eq!(s.chosen(), 1, "its slot");
}

#[test]
fn the_wheel_turns_the_list() {
    let m = model();
    let mut s = screen((1920, 1080));
    s.update(0.016, &m, &Keys);
    let [x, y] = s.built.column.center();
    s.event(&InputEvent::PointerMoved([x as f32, y as f32]));
    for (notches, chosen) in [(-1.0, 1), (-1.0, 2), (-1.0, 2), (1.0, 1)] {
        s.event(&InputEvent::Wheel(notches));
        s.update(0.016, &m, &Keys);
        assert_eq!(s.chosen(), chosen);
    }
}

#[test]
fn exchanges_need_the_money_unless_paid() {
    let m = model();
    let mut s = screen((1920, 1080));
    s.update(0.016, &m, &Keys);
    show(&mut s, &m, Tab::Customize);
    let paid = RefitAction::Swap(10, 2);
    assert_eq!(order(&mut s, &m, &RefitAction::Swap(10, 1)), [], "5000");
    let list = s.built.list.expect("a list");
    s.window.ui.set_list_scroll(list, 1.0);
    s.update(0.016, &m, &Keys);
    assert_eq!(order(&mut s, &m, &paid), [paid]);
    s.window.ui.set_list_scroll(list, 0.0);
    s.update(0.016, &m, &Keys);
    let out = RefitAction::Uninstall(10);
    assert_eq!(order(&mut s, &m, &out), [out]);
}

#[test]
fn only_what_is_needed_and_affordable_is_repaired() {
    let m = model();
    let mut s = screen((1920, 1080));
    s.update(0.016, &m, &Keys);
    show(&mut s, &m, Tab::Maintenance);
    let hull = RefitAction::Repair(Repair::Hull);
    assert_eq!(order(&mut s, &m, &hull), [hull]);
    for what in [Repair::Items, Repair::Shuttles] {
        assert_eq!(order(&mut s, &m, &RefitAction::Repair(what)), []);
    }
}

#[test]
fn the_plan_tells_what_is_under_the_mouse() {
    let m = model();
    let mut s = screen((1920, 1080));
    s.update(0.016, &m, &Keys);
    let [x, y] = s.plan_item(0).expect("on the plan").center();
    s.event(&InputEvent::PointerMoved([x as f32, y as f32]));
    s.update(0.016, &m, &Keys);
    s.update(0.016, &m, &Keys);
    assert_eq!(s.hovered, Some(Hovered::Item(0)));
    let tip = s.built.tip.expect("a tooltip");
    assert_eq!(s.window.ui.rect(tip).x, x + 20);
    // The top edge of the hull.
    let r = s.built.plan;
    s.event(&InputEvent::PointerMoved([
        (r.x + r.w * 7 / 10) as f32,
        r.y as f32 + 4.0,
    ]));
    s.update(0.016, &m, &Keys);
    s.update(0.016, &m, &Keys);
    assert_eq!(s.hovered, Some(Hovered::Wall));
}

#[test]
fn escape_first_answers_the_question() {
    let m = model();
    let mut s = screen((1920, 1080));
    s.update(0.016, &m, &Keys);
    let r = s.button_of(&RefitAction::Buy(1)).expect("a button");
    click(&mut s, &m, r);
    assert!(s.first_answer().is_some());
    let escape = InputEvent::Key {
        key: Key::Escape,
        pressed: true,
        repeat: false,
        code: None,
    };
    s.event(&escape);
    assert_eq!(s.update(0.016, &m, &Keys).0, []);
    assert!(s.first_answer().is_none() && s.is_open());
    s.event(&escape);
    assert_eq!(s.update(0.016, &m, &Keys).0, [RefitAction::Closed]);
    assert!(!s.is_open());
}
