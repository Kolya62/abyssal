// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The shipyard's windows with hand-written submarines
//! (`campaign-ui/03-upgrades-shipyard.md` §8.4–§8.7).

use std::path::PathBuf;

use abyssal_formats::sub_info::SubInfo;

use super::*;
use crate::input::MouseButton;
use crate::style::{StyleRegistry, StyleSource};

struct Keys;

impl MenuTexts for Keys {
    fn game(&self, key: &str) -> String {
        key.to_owned()
    }
    fn own(&self, key: &str, _args: &[(&str, &str)]) -> String {
        key.to_owned()
    }
}

const STYLE: &str = r#"<style>
  <GUIButton color="255,255,255,255"/>
  <GUIFrame color="255,255,255,255"/>
  <GUITickBox color="255,255,255,255"/>
</style>"#;

fn screen(size: (u32, u32), m: &ShipyardModel) -> ShipyardScreen {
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
    let mut s = ShipyardScreen::new(res, size).expect("window");
    s.open(m);
    s.update(0.016, m, &Keys);
    s.update(0.016, m, &Keys);
    s
}

fn ship(name: &str, attributes: &str, owned: bool) -> Ship {
    let xml = format!(r#"<Submarine name="{name}" type="Player" class="Scout" {attributes}/>"#);
    let doc = abyssal_xml::Document::parse(&xml).expect("fixture");
    Ship {
        info: SubInfo::from_root(Path::new("x.sub"), &doc.root),
        vanilla: true,
        label: SubLabel {
            name: name.to_owned(),
            ..SubLabel::default()
        },
        preview: None,
        price: 5000,
        owned,
        requirement: None,
    }
}

fn model(kind: Kind, ships: Vec<Ship>) -> ShipyardModel {
    ShipyardModel {
        revision: 1,
        kind,
        balance: 10_000,
        funds: Default::default(),
        ships,
        current: "a".to_owned(),
        current_label: "a".to_owned(),
        ..ShipyardModel::default()
    }
}

fn click(s: &mut ShipyardScreen, m: &ShipyardModel, r: Option<Rect>) -> Vec<ShipyardAction> {
    let [x, y] = r.expect("something to click").center();
    s.event(&InputEvent::PointerMoved([x as f32, y as f32]));
    s.update(0.5, m, &Keys);
    let mut out = Vec::new();
    for pressed in [true, false] {
        s.event(&InputEvent::Button {
            button: MouseButton::Left,
            pressed,
        });
        out.extend(s.update(0.016, m, &Keys).0);
    }
    s.update(0.016, m, &Keys);
    out
}

fn yes(s: &mut ShipyardScreen, m: &ShipyardModel) -> Vec<ShipyardAction> {
    let r = s.first_answer();
    click(s, m, r)
}

#[test]
fn a_submarine_is_bought_with_or_without_changing() {
    let outfitted = r#"ismanuallyoutfitted="true""#;
    let ships = ["b", "c", "d", "e", "f"];
    let m = model(
        Kind::Shop,
        ships.iter().map(|n| ship(n, outfitted, false)).collect(),
    );
    let mut s = screen((1920, 1080), &m);
    assert_eq!(s.selected(), Some("b"));
    let r = s.display_of(1);
    click(&mut s, &m, r);
    assert_eq!(s.selected(), Some("c"));
    let [buy, ..] = s.buttons_at();
    assert_eq!(click(&mut s, &m, buy), []);
    assert_eq!(yes(&mut s, &m), [ShipyardAction::Buy("c".to_owned())]);
    let [_, confirm, transfer, _] = s.buttons_at();
    click(&mut s, &m, confirm);
    let with = ShipyardAction::BuyAndSwitch("c".to_owned(), true);
    assert_eq!(yes(&mut s, &m), [with]);
    click(&mut s, &m, transfer);
    click(&mut s, &m, confirm);
    let without = ShipyardAction::BuyAndSwitch("c".to_owned(), false);
    assert_eq!(yes(&mut s, &m), [without]);
    // The next page starts with its first one.
    let next = s.page_button(1);
    click(&mut s, &m, next);
    assert_eq!(s.selected(), Some("f"));
    s.event(&InputEvent::Key {
        key: Key::Left,
        pressed: true,
        repeat: false,
        code: None,
    });
    s.update(0.016, &m, &Keys);
    assert_eq!((s.selected(), s.page), (Some("e"), 0));
}

#[test]
fn money_and_reputation_are_needed() {
    let mut m = model(Kind::Shop, vec![ship("b", "", false)]);
    m.balance = 4999;
    let mut s = screen((1920, 1080), &m);
    let [buy, ..] = s.buttons_at();
    click(&mut s, &m, buy);
    assert_eq!(yes(&mut s, &m), [], "only a notice");
    assert!(s.first_answer().is_none());
    m.balance = 5000;
    m.ships[0].requirement = Some("40 needed".to_owned());
    m.revision += 1;
    s.update(0.016, &m, &Keys);
    click(&mut s, &m, buy);
    assert_eq!(yes(&mut s, &m), []);
}

#[test]
fn leaving_the_things_behind_asks_again() {
    let m = model(
        Kind::Terminal,
        vec![
            ship("a", "", true),
            ship("b", r#"noitems="true""#, true),
            ship("c", "", true),
        ],
    );
    let mut s = screen((1280, 720), &m);
    assert_eq!(s.selected(), Some("a"));
    let [buy, confirm, transfer, close] = s.buttons_at();
    assert!(buy.is_none() && transfer.is_none() && close.is_none());
    click(&mut s, &m, confirm);
    assert!(s.first_answer().is_none(), "it is the current one");
    let r = s.display_of(1);
    click(&mut s, &m, r);
    let [_, confirm, transfer, _] = s.buttons_at();
    click(&mut s, &m, transfer);
    click(&mut s, &m, confirm);
    assert_eq!(yes(&mut s, &m), [], "nothing in it");
    let go = ShipyardAction::Switch("b".to_owned(), false);
    assert_eq!(yes(&mut s, &m), [go]);
    let r = s.display_of(2);
    click(&mut s, &m, r);
    let [_, confirm, ..] = s.buttons_at();
    click(&mut s, &m, confirm);
    let go = ShipyardAction::Switch("c".to_owned(), false);
    assert_eq!(yes(&mut s, &m), [go], "it has everything");
}

#[test]
fn going_back_moves_nothing() {
    let mut m = model(
        Kind::Terminal,
        vec![ship("a", "", true), ship("b", "", true)],
    );
    m.pending = Some(("b".to_owned(), true));
    let mut s = screen((1920, 1080), &m);
    assert_eq!(s.selected(), Some("b"));
    let r = s.display_of(0);
    click(&mut s, &m, r);
    let [_, confirm, transfer, _] = s.buttons_at();
    assert!(transfer.is_none());
    click(&mut s, &m, confirm);
    let back = ShipyardAction::Switch("a".to_owned(), false);
    assert_eq!(yes(&mut s, &m), [back]);
}

#[test]
fn an_empty_shipyard_says_so() {
    let m = model(Kind::Shop, Vec::new());
    let mut s = screen((1920, 1080), &m);
    assert_eq!(s.selected(), None);
    let [_, confirm, _, close] = s.buttons_at();
    assert_eq!(click(&mut s, &m, confirm), []);
    assert_eq!(click(&mut s, &m, close), [ShipyardAction::Closed]);
    assert!(!s.is_open());
}
