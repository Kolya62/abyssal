// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Store screen tests with hand-written fixtures (`store.md` §9, §10).

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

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
  <GUITextBox color="255,255,255,255"/>
  <ListBoxElement color="0,0,0,0"/>
  <StoreDealIcon color="40,108,46,255"/>
</style>"#;

fn screen(w: u32, h: u32) -> StoreScreen {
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
    StoreScreen::new(res, (w, h)).expect("screen")
}

fn row(item: &str, name: &str, price: i32, quantity: i32, categories: u32) -> StoreRow {
    StoreRow {
        item: item.to_owned(),
        name: name.to_owned(),
        icon: None,
        price,
        undiscounted: None,
        quantity,
        owned: String::new(),
        tooltip: name.to_owned(),
        deal: false,
        categories,
        permitted: true,
        locked: 0,
    }
}

fn model() -> StoreModel {
    let mut m = StoreModel {
        active: true,
        title: "Store".to_owned(),
        store_balance: 5000,
        bank: 8000,
        categories: (1 << 4) | (1 << 7) | (1 << 6),
        deals_info: "info".to_owned(),
        location: "Here".to_owned(),
        revision: 1,
        ..StoreModel::default()
    };
    let mut special = row("fuelrod", "Fuel Rod", 75, 4, 1 << 7);
    special.deal = true;
    special.undiscounted = Some(150);
    m.tabs[0] = TabModel {
        deals: vec![special],
        rows: vec![
            row("fuelrod", "Fuel Rod", 75, 4, 1 << 7),
            row("screwdriver", "Screwdriver", 10, 10, 1 << 6),
            row("revolverround", "Revolver Round", 18, 0, 1 << 4),
            StoreRow {
                locked: 40,
                ..row("rifleblueprint", "A Blueprint", 1000, 1, 1 << 6)
            },
        ],
        categories: (1 << 4) | (1 << 7) | (1 << 6),
        reputation: ("0%".to_owned(), Color::WHITE),
        affordable: true,
        ..TabModel::default()
    };
    m.tabs[1] = TabModel {
        rows: vec![
            row("screwdriver", "Screwdriver", 3, 2, 1 << 6),
            row("fuelrod", "Fuel Rod", 45, 0, 1 << 7),
        ],
        categories: 1 << 6,
        affordable: true,
        ..TabModel::default()
    };
    m
}

fn pump(s: &mut StoreScreen, m: &StoreModel) -> StoreOutput {
    s.update(0.016, m, &Keys)
}

fn click(s: &mut StoreScreen, m: &StoreModel, r: Rect) -> StoreOutput {
    let p = [(r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32];
    s.event(&InputEvent::PointerMoved(p));
    let mut out = pump(s, m);
    s.event(&InputEvent::Button {
        button: MouseButton::Left,
        pressed: true,
    });
    let o = pump(s, m);
    out.actions.extend(o.actions);
    out.sounds.extend(o.sounds);
    s.event(&InputEvent::Button {
        button: MouseButton::Left,
        pressed: false,
    });
    let o = pump(s, m);
    out.actions.extend(o.actions);
    out.sounds.extend(o.sounds);
    out
}

fn control(s: &StoreScreen, f: impl Fn(&Control) -> bool) -> Rect {
    let (id, _) = s
        .built
        .controls
        .iter()
        .find(|(_, c)| f(c))
        .expect("control");
    s.ui.rect(*id)
}

#[test]
fn layout_panels() {
    let mut s = screen(1920, 1080);
    let m = model();
    s.open(&m, &Keys);
    pump(&mut s, &m);
    let parts: HashMap<_, _> = s.parts().into_iter().collect();
    let store = parts["store_panel"];
    let crate_panel = parts["crate_panel"];
    // 45 % of the 95 % container, capped at 560 × xScale on a wide screen.
    assert!(store.w <= 560 && store.w > 400, "{store:?}");
    assert_eq!(store.w, crate_panel.w);
    // Store panel left, crate panel right, both at the bottom.
    assert!(store.x < crate_panel.x);
    assert_eq!(store.y + store.h, crate_panel.y + crate_panel.h);
    // The panels end below the HUD's top button area: 11 + 50 px at
    // 1080p from the container's top (§9.3).
    assert!(store.y >= 27 + 61 - 1, "{store:?}");
    // The crate icon is right of the title, at the panel's right edge.
    let (icon, title) = (parts["crate_icon"], parts["crate_title"]);
    assert!(title.x + title.w <= icon.x, "{title:?} {icon:?}");
    assert!((icon.x + icon.w - (crate_panel.x + crate_panel.w)).abs() <= 1);
    // The filter box has a clear button.
    assert!(parts["filter_clear"].w > 0);
    // A narrow screen uses the larger cap.
    let mut n = screen(1024, 768);
    n.open(&m, &Keys);
    pump(&mut n, &m);
    let p: HashMap<_, _> = n.parts().into_iter().collect();
    assert_eq!(p["store_panel"].w, (650.0 * 1024.0 / 1920.0) as i32);
}

#[test]
fn rows_filters_and_sorting() {
    let mut s = screen(1920, 1080);
    let m = model();
    s.open(&m, &Keys);
    pump(&mut s, &m);
    // Alphabetical; the locked blueprint goes last; the deal group is
    // separate.
    assert_eq!(
        s.visible_rows(StoreTab::Buy),
        vec!["Fuel Rod", "Revolver Round", "Screwdriver", "A Blueprint"]
    );
    // Category: only weapons.
    let (_, b) = *s
        .built
        .categories
        .iter()
        .find(|(c, _)| *c == Some(4))
        .unwrap();
    let r = s.ui.rect(b);
    click(&mut s, &m, r);
    assert_eq!(s.visible_rows(StoreTab::Buy), vec!["Revolver Round"]);
    // The selected category clicked again clears it.
    click(&mut s, &m, r);
    assert_eq!(s.visible_rows(StoreTab::Buy).len(), 4);
    // Search clears the category and filters by name.
    click(&mut s, &m, r);
    s.search = "screw".to_owned();
    s.category = None;
    s.refilter();
    assert_eq!(s.visible_rows(StoreTab::Buy), vec!["Screwdriver"]);
    // Price descending: locked last still.
    s.search.clear();
    s.sort[0] = SortMode::PriceDesc;
    s.build(&m, &Keys);
    assert_eq!(
        s.visible_rows(StoreTab::Buy),
        vec!["Fuel Rod", "Revolver Round", "Screwdriver", "A Blueprint"]
    );
    s.sort[0] = SortMode::PriceAsc;
    s.build(&m, &Keys);
    assert_eq!(
        s.visible_rows(StoreTab::Buy),
        vec!["Screwdriver", "Revolver Round", "Fuel Rod", "A Blueprint"]
    );
}

#[test]
fn sell_tab_hides_rows_without_items() {
    let mut s = screen(1920, 1080);
    let m = model();
    s.open(&m, &Keys);
    pump(&mut s, &m);
    let (_, b) = s.built.tabs[1];
    let r = s.ui.rect(b);
    let out = click(&mut s, &m, r);
    assert!(
        out.actions
            .contains(&StoreAction::TabChanged(StoreTab::Sell))
    );
    assert_eq!(s.tab(), StoreTab::Sell);
    assert_eq!(s.visible_rows(StoreTab::Sell), vec!["Screwdriver"]);
}

#[test]
fn add_buttons_and_sounds() {
    let mut s = screen(1920, 1080);
    let m = model();
    s.open(&m, &Keys);
    pump(&mut s, &m);
    let r = control(&s, |c| {
        *c == Control::Add(StoreTab::Buy, "screwdriver".into())
    });
    let out = click(&mut s, &m, r);
    assert_eq!(
        out.actions,
        vec![StoreAction::Change {
            tab: StoreTab::Buy,
            item: "screwdriver".into(),
            delta: 1
        }]
    );
    assert_eq!(out.sounds, vec![UiSound::Cart]);
    // The out-of-stock row's button is disabled.
    let r = control(&s, |c| {
        *c == Control::Add(StoreTab::Buy, "revolverround".into())
    });
    assert!(click(&mut s, &m, r).actions.is_empty());
    // The locked row's button is disabled too.
    let r = control(&s, |c| {
        *c == Control::Add(StoreTab::Buy, "rifleblueprint".into())
    });
    assert!(click(&mut s, &m, r).actions.is_empty());
}

fn with_crate() -> StoreModel {
    let mut m = model();
    m.tabs[0].crate_rows = vec![CrateRow {
        item: "screwdriver".into(),
        name: "Screwdriver".into(),
        icon: None,
        price: 10,
        quantity: 3,
        max: 10,
        owned: String::new(),
        categories: 1 << 6,
        tooltip: String::new(),
        deal: false,
    }];
    m.tabs[0].total = 30;
    m.revision = 2;
    m
}

#[test]
fn crate_rows_and_purchase_flow() {
    let mut s = screen(1920, 1080);
    let m = with_crate();
    s.open(&m, &Keys);
    pump(&mut s, &m);
    let r = control(&s, |c| {
        *c == Control::Minus(StoreTab::Buy, "screwdriver".into())
    });
    let out = click(&mut s, &m, r);
    assert_eq!(
        out.actions,
        vec![StoreAction::Change {
            tab: StoreTab::Buy,
            item: "screwdriver".into(),
            delta: -1
        }]
    );
    assert_eq!(out.sounds, vec![UiSound::Decrease]);
    let r = control(&s, |c| {
        *c == Control::Remove(StoreTab::Buy, "screwdriver".into())
    });
    let out = click(&mut s, &m, r);
    assert_eq!(
        out.actions,
        vec![StoreAction::Change {
            tab: StoreTab::Buy,
            item: "screwdriver".into(),
            delta: -3
        }]
    );
    // Purchase: ConfirmTransaction, then the delivery box.
    let r = s.ui.rect(s.built.confirm.unwrap());
    let out = click(&mut s, &m, r);
    assert!(out.actions.is_empty());
    assert_eq!(out.sounds, vec![UiSound::ConfirmTransaction]);
    let Some(Prompt::Delivery(b)) = s.prompt.clone() else {
        panic!("no delivery box");
    };
    pump(&mut s, &m);
    // The items aboard change meanwhile: the box stays until it is answered,
    // also with the mouse on it.
    let mut m = m;
    m.revision += 1;
    let to_sub = s.ui.rect(b.buttons()[1]);
    s.event(&InputEvent::PointerMoved([
        to_sub.x as f32 + 5.0,
        to_sub.y as f32 + 5.0,
    ]));
    pump(&mut s, &m);
    assert!(matches!(s.prompt, Some(Prompt::Delivery(_))), "it closed");
    let out = click(&mut s, &m, to_sub);
    assert_eq!(
        out.actions,
        vec![StoreAction::Purchase { immediate: false }]
    );
    assert!(matches!(s.prompt, Some(Prompt::Info(_))));
    // Escape closes the box first, then the screen.
    s.event(&InputEvent::Key {
        key: Key::Escape,
        pressed: true,
        repeat: false,
        code: None,
    });
    pump(&mut s, &m);
    assert!(s.prompt.is_none() && s.is_open());
    s.event(&InputEvent::Key {
        key: Key::Escape,
        pressed: true,
        repeat: false,
        code: None,
    });
    let out = pump(&mut s, &m);
    assert_eq!(out.actions, vec![StoreAction::Closed]);
    assert!(!s.is_open());
}

#[test]
fn unaffordable_crate_disables_confirm() {
    let mut s = screen(1920, 1080);
    let mut m = with_crate();
    m.tabs[0].affordable = false;
    s.open(&m, &Keys);
    pump(&mut s, &m);
    let r = s.ui.rect(s.built.confirm.unwrap());
    assert!(click(&mut s, &m, r).actions.is_empty());
    assert!(s.prompt.is_none());
}

#[test]
fn sell_needs_the_warning() {
    let mut s = screen(1920, 1080);
    let mut m = model();
    m.tabs[1].crate_rows = vec![CrateRow {
        item: "screwdriver".into(),
        name: "Screwdriver".into(),
        icon: None,
        price: 3,
        quantity: 2,
        max: 2,
        owned: String::new(),
        categories: 1 << 6,
        tooltip: String::new(),
        deal: false,
    }];
    s.open(&m, &Keys);
    s.select_tab(StoreTab::Sell, &m, &Keys);
    pump(&mut s, &m);
    let r = s.ui.rect(s.built.confirm.unwrap());
    let out = click(&mut s, &m, r);
    assert_eq!(out.sounds, vec![UiSound::Select]);
    let Some(Prompt::SellWarning(b, StoreTab::Sell)) = s.prompt.clone() else {
        panic!("no warning");
    };
    pump(&mut s, &m);
    let yes = s.ui.rect(b.buttons()[0]);
    assert_ne!(yes, s.ui.rect(b.buttons()[1]));
    let out = click(&mut s, &m, yes);
    assert_eq!(out.actions, vec![StoreAction::Sell(StoreTab::Sell)]);
    assert_eq!(out.sounds, vec![UiSound::ConfirmTransaction]);
}

#[test]
fn right_click_closes_and_currency() {
    let mut s = screen(1920, 1080);
    let m = model();
    s.open(&m, &Keys);
    pump(&mut s, &m);
    s.event(&InputEvent::PointerMoved([10.0, 10.0]));
    pump(&mut s, &m);
    s.event(&InputEvent::Button {
        button: MouseButton::Right,
        pressed: true,
    });
    pump(&mut s, &m);
    s.event(&InputEvent::Button {
        button: MouseButton::Right,
        pressed: false,
    });
    let out = pump(&mut s, &m);
    assert_eq!(out.actions, vec![StoreAction::Closed]);
    assert_eq!(currency(&Keys, 8500), "8,500");
}

fn inside(inner: Rect, outer: Rect) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.x + inner.w <= outer.x + outer.w
        && inner.y + inner.h <= outer.y + outer.h
}

fn overlaps(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// §9.4: every part of a row stays inside the row; the deal price and the
/// struck-through price share the price column (new above old); the deal
/// icon does not cover the name or quantity texts.
#[test]
fn row_parts_stay_inside_their_rows() {
    for (w, h) in [(1920, 1080), (1280, 720), (2560, 1080)] {
        let mut s = screen(w, h);
        let mut m = with_crate();
        m.tabs[0].rows[1].name = "Ein sehr langer Gegenstandsname für Taucheranzüge".to_owned();
        m.tabs[1].deals = vec![StoreRow {
            deal: true,
            undiscounted: Some(45),
            ..row("fuelrod", "Fuel Rod", 90, 1, 1 << 7)
        }];
        // Long prices on every tab and in the crate.
        m.tabs[0].rows[0].price = 12_345;
        m.tabs[0].deals[0].price = 12_345;
        m.tabs[0].deals[0].undiscounted = Some(24_690);
        m.tabs[1].rows[0].price = 12_345;
        m.tabs[0].crate_rows[0].price = 12_345;
        m.tabs[2] = TabModel {
            rows: vec![row("crowbar", "Crowbar", 12_345, 3, 1 << 6)],
            categories: 1 << 6,
            affordable: true,
            ..TabModel::default()
        };
        s.open(&m, &Keys);
        pump(&mut s, &m);
        for st in StoreTab::ALL {
            s.select_tab(st, &m, &Keys);
            pump(&mut s, &m);
            assert!(!s.built.row_parts.is_empty());
            let list = s.ui.rect(s.built.lists[st.index()].unwrap());
            let crate_list = s.ui.rect(s.built.crate_lists[st.index()].unwrap());
            for p in &s.built.row_parts {
                let row = s.ui.rect(p.frame);
                if !s.ui.is_visible(p.frame) || row.w == 0 {
                    continue;
                }
                let frame = if row.x >= crate_list.x {
                    crate_list
                } else {
                    list
                };
                // Horizontally inside the list frame (rows below the view
                // are scrolled, not misplaced).
                let pr = s.ui.rect(p.price);
                assert!(
                    pr.x >= frame.x && pr.x + pr.w <= frame.x + frame.w,
                    "{w}×{h} {st:?}: price {pr:?} outside the list {frame:?}"
                );
                for id in [
                    Some(p.name),
                    Some(p.price),
                    p.old_price,
                    p.deal_icon,
                    Some(p.button),
                ]
                .into_iter()
                .flatten()
                {
                    let r = s.ui.rect(id);
                    assert!(inside(r, row), "{w}×{h} {st:?}: {r:?} outside {row:?}");
                }
                let price = s.ui.rect(p.price);
                assert!(!overlaps(s.ui.rect(p.name), price), "name over price");
                assert!(
                    price.x + price.w <= s.ui.rect(p.button).x,
                    "price under the button"
                );
                if let Some(old) = p.old_price {
                    let old = s.ui.rect(old);
                    assert!(old.y >= price.y + price.h / 2, "old price below the price");
                    assert!(old.x + old.w <= price.x + price.w + 1);
                }
                if let Some(d) = p.deal_icon {
                    let d = s.ui.rect(d);
                    assert!(!overlaps(d, s.ui.rect(p.name)), "deal icon over the name");
                }
            }
        }
    }
}

/// The crate row's number input stays left of the owned label (§9.4).
#[test]
fn crate_number_input_fits() {
    let mut s = screen(1920, 1080);
    let mut m = with_crate();
    m.tabs[0].crate_rows[0].owned = "Owned: 16".to_owned();
    s.open(&m, &Keys);
    pump(&mut s, &m);
    let plus = control(&s, |c| {
        *c == Control::Plus(StoreTab::Buy, "screwdriver".into())
    });
    let minus = control(&s, |c| {
        *c == Control::Minus(StoreTab::Buy, "screwdriver".into())
    });
    let remove = control(&s, |c| {
        *c == Control::Remove(StoreTab::Buy, "screwdriver".into())
    });
    // Plus above minus in the button area right of the box.
    assert!(plus.y + plus.h <= minus.y && plus.x == minus.x);
    assert!(plus.x + plus.w < remove.x);
    assert!(plus.w > 0 && plus.w == plus.h);
    let input = control(
        &s,
        |c| matches!(c, Control::Input(StoreTab::Buy, i, _, _) if i == "screwdriver"),
    );
    assert!(input.w >= 2 * plus.w, "{input:?}");
    assert!(input.x + input.w <= plus.x);
}
