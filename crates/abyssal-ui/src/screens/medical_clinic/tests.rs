// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The clinic's window with hand-written patients
//! (`campaign-ui/04-medical-clinic.md` §2, §4–§6, §8).

use std::path::{Path, PathBuf};

use abyssal_content::afflictions::{AfflictionFile, AfflictionPrefabs};

use super::*;
use crate::input::{Key, MouseButton};
use crate::style::{StyleRegistry, StyleSource};

struct Keys;

impl MenuTexts for Keys {
    fn game(&self, key: &str) -> String {
        match key {
            "currencyformat" => "[credits] mk".to_owned(),
            "percentageformat" => "[value] %".to_owned(),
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
</style>"#;

fn screen(size: (u32, u32)) -> ClinicScreen {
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
    let mut s = ClinicScreen::new(res, size, None).expect("window");
    s.open();
    s
}

fn affliction(id: &str, strength: u16, price: u16) -> Treatable {
    let xml =
        format!(r#"<Afflictions><Affliction identifier="{id}" maxstrength="100"/></Afflictions>"#);
    let doc = abyssal_xml::Document::parse(&xml).expect("fixture");
    let all = AfflictionPrefabs::build(&[AfflictionFile {
        root: &doc.root,
        priority: 0,
        file: String::new(),
    }]);
    let prefab = all
        .prefabs
        .iter()
        .find(|p| p.identifier == id)
        .expect("just defined");
    Treatable {
        prefab: Arc::new(prefab.clone()),
        icon: None,
        name: id.to_owned(),
        description: "It hurts a lot and it goes on hurting. ".repeat(12),
        severity: "bad".to_owned(),
        strength,
        vitality: 5,
        price,
    }
}

fn model() -> ClinicModel {
    let ids = ["a", "b", "c", "d"];
    ClinicModel {
        revision: 1,
        updates: 1,
        balance: 100,
        funds: Default::default(),
        total: 0,
        crew: vec![
            Patient {
                id: 7,
                name: "Ann".to_owned(),
                job: "Captain".to_owned(),
                health: 41.5,
                afflictions: ids
                    .iter()
                    .zip(1..)
                    .map(|(id, k)| affliction(id, k * 10, k * 11))
                    .collect(),
                ..Patient::default()
            },
            Patient {
                id: 8,
                name: "Bo".to_owned(),
                health: 100.0,
                ..Patient::default()
            },
        ],
        waiting: Vec::new(),
    }
}

/// The model after treatments were put on Ann's list.
fn with(m: &ClinicModel, ids: &[&str]) -> ClinicModel {
    let mut m = m.clone();
    m.revision += 1;
    m.updates += 1;
    m.crew[0].pending = m.crew[0]
        .afflictions
        .iter()
        .filter(|a| ids.contains(&a.name.as_str()))
        .cloned()
        .collect();
    m.total = m.crew[0].pending.iter().map(|a| i32::from(a.price)).sum();
    m.waiting = if ids.is_empty() { Vec::new() } else { vec![7] };
    m
}

fn frame(s: &mut ClinicScreen, m: &ClinicModel) -> (Vec<ClinicAction>, Vec<UiSound>) {
    s.update(0.016, m, &Keys)
}

fn click(s: &mut ClinicScreen, m: &ClinicModel, r: Rect) -> (Vec<ClinicAction>, Vec<UiSound>) {
    let [x, y] = r.center();
    s.event(&InputEvent::PointerMoved([x as f32, y as f32]));
    s.update(0.5, m, &Keys);
    let mut out = (Vec::new(), Vec::new());
    for pressed in [true, false] {
        s.event(&InputEvent::Button {
            button: MouseButton::Left,
            pressed,
        });
        let o = frame(s, m);
        out.0.extend(o.0);
        out.1.extend(o.1);
    }
    frame(s, m);
    out
}

fn names(a: &ClinicAction) -> Vec<&str> {
    match a {
        ClinicAction::Add(_, l) => l.iter().map(|t| t.name.as_str()).collect(),
        _ => Vec::new(),
    }
}

#[test]
fn the_list_beside_somebody_adds_treatments() {
    let m = model();
    let mut s = screen((1920, 1080));
    frame(&mut s, &m);
    assert!(s.add_button(0).is_none());
    let ann = s.entry_of(7).expect("an entry");
    let out = click(&mut s, &m, ann);
    assert_eq!(out, (Vec::new(), vec![UiSound::Select]));
    let add = s.add_button(1).expect("a row");
    let out = click(&mut s, &m, add);
    assert_eq!(out.1, [UiSound::Cart]);
    assert_eq!(names(&out.0[0]), ["b"]);
    // It is on the list: its button is off, the others go together.
    let m = with(&m, &["b"]);
    frame(&mut s, &m);
    assert_eq!(click(&mut s, &m, add).0, []);
    let all = s.treat_all_button().expect("a button");
    assert_eq!(names(&click(&mut s, &m, all).0[0]), ["a", "c", "d"]);
    let m = with(&m, &["a", "b", "c", "d"]);
    frame(&mut s, &m);
    assert_eq!(click(&mut s, &m, all).0, []);
    let remove = s.remove_button(7, "a").expect("a button");
    assert_eq!(
        click(&mut s, &m, remove),
        (
            vec![ClinicAction::Remove(7, "a".to_owned())],
            vec![UiSound::Cart]
        )
    );
}

#[test]
fn an_open_list_keeps_its_values() {
    let mut m = model();
    let mut s = screen((1920, 1080));
    frame(&mut s, &m);
    let ann = s.entry_of(7).expect("an entry");
    click(&mut s, &m, ann);
    // Stronger, but the same ones: nothing changes.
    m.crew[0].afflictions[0].price = 99;
    m.revision += 1;
    frame(&mut s, &m);
    let price = |s: &ClinicScreen, k: usize| s.popup.as_ref().expect("open").rows[k].price;
    assert_eq!(price(&s, 0), 11);
    // One gone, one new: the old rows stay as they were, "treat all" adds
    // the current values.
    m.crew[0].afflictions.remove(1);
    m.crew[0].afflictions.push(affliction("e", 5, 55));
    m.revision += 1;
    frame(&mut s, &m);
    let p = s.popup.as_ref().expect("open");
    let rows: Vec<&str> = p.rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(rows, ["a", "c", "d", "e"]);
    assert_eq!((price(&s, 0), price(&s, 3)), (11, 55));
    assert_eq!(s.popup.as_ref().map(|p| p.all[0].price), Some(99));
    // Whoever dies takes the list along.
    m.crew.remove(0);
    m.revision += 1;
    frame(&mut s, &m);
    assert!(s.popup.is_none());
}

#[test]
fn the_buttons_follow_money_and_list() {
    let m = model();
    let mut s = screen((1920, 1080));
    frame(&mut s, &m);
    let [everyone, heal, clear] = s.buttons().expect("buttons");
    assert_eq!(
        click(&mut s, &m, everyone),
        (vec![ClinicAction::TreatEveryone], vec![UiSound::Select])
    );
    assert_eq!(click(&mut s, &m, heal).0, [], "nothing to heal");
    let m = with(&m, &["a"]);
    frame(&mut s, &m);
    assert_eq!(
        click(&mut s, &m, heal),
        (vec![ClinicAction::Heal], vec![UiSound::ConfirmTransaction])
    );
    assert_eq!(click(&mut s, &m, clear).0, [ClinicAction::Clear]);
    let mut m = with(&m, &["a", "b", "c", "d"]);
    m.total = 101;
    frame(&mut s, &m);
    assert_eq!(click(&mut s, &m, heal).0, [], "too expensive");
    // Nobody is hurt.
    m.crew[0].afflictions.clear();
    m.revision += 1;
    frame(&mut s, &m);
    assert_eq!(click(&mut s, &m, everyone).0, []);
}

#[test]
fn a_refreshed_row_shows_the_strength() {
    let m = with(&model(), &["a"]);
    let mut s = screen((1920, 1080));
    frame(&mut s, &m);
    assert!(s.old_rows.is_empty());
    let m = with(&m, &["a", "b"]);
    frame(&mut s, &m);
    assert_eq!(s.old_rows, HashSet::from_iter([(7, "a".to_owned())]));
    // A new layout starts over.
    s.event(&InputEvent::Resized(1280, 720));
    frame(&mut s, &m);
    assert!(s.old_rows.is_empty());
}

#[test]
fn everything_fits_and_the_list_stays_in_the_window() {
    for size in [(1920, 1080), (1280, 720)] {
        let mut m = with(&model(), &["a", "b", "c"]);
        for i in 0..12 {
            m.crew.push(Patient {
                id: 20 + i,
                name: format!("Somebody with a name that goes on and on {i}"),
                job: "Mechanic".to_owned(),
                afflictions: vec![affliction("a", 1, 1)],
                ..Patient::default()
            });
        }
        let mut s = screen(size);
        frame(&mut s, &m);
        assert_eq!(s.layout_problems(), Vec::<String>::new());
        let low = s.entry_of(26).expect("an entry");
        click(&mut s, &m, low);
        let list = s.window.ui.rect(s.built.popup.expect("a list"));
        assert_eq!(list.bottom(), size.1 as i32, "pushed up");
        let panel = s.window.ui.rect(s.built.panel.expect("the crew"));
        assert_eq!(list.x, panel.right());
        let ann = s.entry_of(7).expect("an entry");
        click(&mut s, &m, ann);
        assert_eq!(s.layout_problems(), Vec::<String>::new());
    }
}

#[test]
fn messages_and_escape() {
    let m = model();
    let mut s = screen((1920, 1080));
    frame(&mut s, &m);
    s.notify("medicalclinic.insufficientfunds", &Keys);
    let escape = |s: &mut ClinicScreen| {
        s.event(&InputEvent::Key {
            key: Key::Escape,
            pressed: true,
            repeat: false,
            code: None,
        });
        frame(s, &m).0
    };
    frame(&mut s, &m);
    assert!(s.notice.is_some());
    assert_eq!(escape(&mut s), [], "the message goes first");
    assert!(s.notice.is_none() && s.is_open());
    assert_eq!(escape(&mut s), [ClinicAction::Closed]);
    assert!(!s.is_open());
}
