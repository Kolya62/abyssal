// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The hiring window with hand-written people
//! (`campaign-ui/02-crew-hiring.md` §3–§8, §11).

use std::path::{Path, PathBuf};

use super::*;
use crate::input::{Key, MouseButton};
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
</style>"#;

fn screen(size: (u32, u32)) -> HiringScreen {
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
    let mut s = HiringScreen::new(res, size, None).expect("window");
    s.open();
    s
}

fn person(id: usize, name: &str, job: &str, salary: i32, skill: f32) -> Person {
    Person {
        id,
        name: name.to_owned(),
        original_name: name.to_owned(),
        job: job.to_owned(),
        trusted: true,
        skill: Some(skill),
        salary,
        price: salary,
        ..Person::default()
    }
}

fn model() -> HiringModel {
    HiringModel {
        revision: 1,
        balance: 1000,
        funds: Default::default(),
        candidates: Some(vec![
            person(1, "Cid", "Mechanic", 300, 40.0),
            person(2, "Ann", "Mechanic", 500, 60.0),
            person(3, "Bob", "Captain", 400, 50.0),
        ]),
        pending: vec![person(9, "Zed", "Medic", 600, 30.0)],
        crew: vec![person(0, "Eve", "Engineer", 100, 20.0)],
        crew_size: 2,
        crew_max: 16,
        total: 600,
        location: "Here".to_owned(),
        ..HiringModel::default()
    }
}

fn frame(s: &mut HiringScreen, m: &HiringModel) -> (Vec<HiringAction>, Vec<UiSound>) {
    s.update(0.016, m, &Keys)
}

fn point(s: &mut HiringScreen, m: &HiringModel, r: Rect) {
    let [x, y] = r.center();
    s.event(&InputEvent::PointerMoved([x as f32, y as f32]));
    frame(s, m);
}

fn click(s: &mut HiringScreen, m: &HiringModel, r: Rect) -> (Vec<HiringAction>, Vec<UiSound>) {
    point(s, m, r);
    // Long enough not to be a double click.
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
    out
}

fn escape(s: &mut HiringScreen, m: &HiringModel) -> Vec<HiringAction> {
    s.event(&InputEvent::Key {
        key: Key::Escape,
        pressed: true,
        repeat: false,
        code: None,
    });
    frame(s, m).0
}

fn order(mode: SortMode, people: &[Person]) -> Vec<usize> {
    sorted(people, mode).iter().map(|p| p.id).collect()
}

#[test]
fn people_are_sorted_with_the_unreachable_last() {
    let mut people = model().candidates.unwrap_or_default();
    assert_eq!(order(SortMode::Job, &people), [3, 2, 1]);
    assert_eq!(order(SortMode::PriceAsc, &people), [1, 3, 2]);
    assert_eq!(order(SortMode::PriceDesc, &people), [2, 3, 1]);
    assert_eq!(order(SortMode::SkillAsc, &people), [1, 3, 2]);
    assert_eq!(order(SortMode::SkillDesc, &people), [2, 3, 1]);
    people[2].trusted = false;
    assert_eq!(order(SortMode::Job, &people), [2, 1, 3]);
    assert_eq!(order(SortMode::PriceDesc, &people), [2, 1, 3]);
}

#[test]
fn rows_have_the_heights_and_columns_of_the_spec() {
    for (size, height, panel) in [((1920, 1080), 55, 560), ((1280, 720), 36, 373)] {
        let m = model();
        let mut s = screen(size);
        frame(&mut s, &m);
        let (row, button) = s.row(List::Candidates, 1).expect("row");
        assert_eq!(row.h, height);
        assert!(button.x > row.x && button.right() <= row.right());
        let p = s.built.panels.expect("panels");
        let (left, right) = (s.window.ui.rect(p[0]), s.window.ui.rect(p[1]));
        assert!((left.w - panel).abs() <= 1, "{left:?}");
        assert_eq!(left.w, right.w);
        // The container is 95 % of the window.
        assert_eq!(left.x, (size.0 as f32 * 0.025) as i32);
        assert!((right.right() - (size.0 as f32 * 0.975) as i32).abs() <= 1);
        assert_eq!(s.layout_problems(), Vec::<String>::new());
    }
}

#[test]
fn hiring_buttons_ask_and_sound() {
    let m = model();
    let mut s = screen((1920, 1080));
    frame(&mut s, &m);
    let (_, add) = s.row(List::Candidates, 2).expect("row");
    let out = click(&mut s, &m, add);
    assert_eq!(out, (vec![HiringAction::Add(2)], vec![UiSound::Cart]));
    let (_, remove) = s.row(List::Pending, 9).expect("row");
    assert_eq!(click(&mut s, &m, remove).0, [HiringAction::Remove(9)]);
    let hire = s.validate_button().expect("button");
    assert_eq!(
        click(&mut s, &m, hire),
        (
            vec![HiringAction::Validate],
            vec![UiSound::ConfirmTransaction]
        )
    );
    // Too expensive: the button is off.
    let poor = HiringModel {
        revision: 2,
        balance: 599,
        ..model()
    };
    frame(&mut s, &poor);
    assert_eq!(click(&mut s, &poor, hire).0, []);
    // Nobody pending: off too.
    let nobody = HiringModel {
        revision: 3,
        pending: Vec::new(),
        total: 0,
        ..model()
    };
    frame(&mut s, &nobody);
    assert_eq!(click(&mut s, &nobody, hire).0, []);
}

#[test]
fn a_full_crew_and_distrust_switch_the_button_off() {
    let mut m = model();
    m.crew_size = 15;
    let mut s = screen((1920, 1080));
    frame(&mut s, &m);
    let (_, add) = s.row(List::Candidates, 2).expect("row");
    assert_eq!(click(&mut s, &m, add).0, []);
    m = model();
    m.revision = 2;
    if let Some(c) = &mut m.candidates {
        c[1].trusted = false;
    }
    frame(&mut s, &m);
    let (_, add) = s.row(List::Candidates, 2).expect("row");
    assert_eq!(click(&mut s, &m, add).0, []);
}

#[test]
fn money_dims_a_row_only_after_the_reputation_changed() {
    let mut m = model();
    m.balance = 450;
    let mut s = screen((1920, 1080));
    frame(&mut s, &m);
    assert!(s.dimmed.is_empty());
    m.reputation_changes = 1;
    frame(&mut s, &m);
    assert_eq!(s.dimmed, HashSet::from_iter([2]));
    // It can be hired all the same.
    let (_, add) = s.row(List::Candidates, 2).expect("row");
    assert_eq!(click(&mut s, &m, add).0, [HiringAction::Add(2)]);
}

#[test]
fn firing_asks_first() {
    let m = model();
    let mut s = screen((1920, 1080));
    frame(&mut s, &m);
    let (_, fire) = s.row(List::Crew, 0).expect("row");
    assert_eq!(click(&mut s, &m, fire).0, []);
    frame(&mut s, &m);
    let yes = s.first_answer().expect("a question");
    // Escape only answers no.
    assert_eq!(escape(&mut s, &m), []);
    assert!(s.is_open() && s.first_answer().is_none());
    click(&mut s, &m, fire);
    assert!(s.first_answer().is_some());
    assert_eq!(click(&mut s, &m, yes).0, [HiringAction::Fire(0)]);
    // The last one of the crew stays.
    let alone = HiringModel {
        revision: 2,
        crew_size: 1,
        ..model()
    };
    frame(&mut s, &alone);
    click(&mut s, &alone, fire);
    assert!(s.first_answer().is_none());
}

#[test]
fn a_nickname_must_be_new_and_not_empty() {
    let m = model();
    let mut s = screen((1920, 1080));
    frame(&mut s, &m);
    let (row, _) = s.row(List::Crew, 0).expect("row");
    let name = Rect::new(row.x + 20, row.y + 10, 40, 20);
    click(&mut s, &m, name);
    let (text, confirm) = s.name_box().expect("the dialog");
    assert_eq!(click(&mut s, &m, confirm).0, []);
    assert!(s.name_box().is_some(), "an empty name is refused");
    let write = |s: &mut HiringScreen, t: &str| {
        click(s, &m, text);
        s.event(&InputEvent::Text(t.to_owned()));
        frame(s, &m);
    };
    write(&mut s, "Eve");
    assert_eq!(click(&mut s, &m, confirm).0, []);
    write(&mut s, " II");
    let out = click(&mut s, &m, confirm).0;
    assert_eq!(
        out,
        [HiringAction::Rename(List::Crew, 0, "Eve II".to_owned())]
    );
    assert!(s.name_box().is_none());
    // Candidates have no pen: their names are clicked in vain.
    let (row, _) = s.row(List::Candidates, 1).expect("row");
    click(&mut s, &m, Rect::new(row.x + 20, row.y + 10, 40, 20));
    assert!(s.name_box().is_none());
}

#[test]
fn the_preview_stays_in_the_window() {
    let mut m = model();
    let people = m.candidates.get_or_insert_default();
    for i in 0..12 {
        people.push(person(20 + i, &format!("P{i}"), "Worker", 10, 1.0));
    }
    let mut s = screen((1280, 720));
    frame(&mut s, &m);
    for (list, id) in [
        (List::Candidates, 20),
        (List::Candidates, 31),
        (List::Crew, 0),
    ] {
        let (row, _) = s.row(list, id).expect("row");
        point(&mut s, &m, row);
        frame(&mut s, &m);
        let (l, i, node) = s.preview.expect("a preview");
        assert_eq!((l, i), (list, id));
        let r = s.window.ui.rect(node);
        assert!(
            r.x >= 0 && r.y >= 0 && r.right() <= 1280 && r.bottom() <= 720,
            "{r:?}"
        );
        assert!(r.intersect(row).is_empty(), "beside the lists");
    }
    s.event(&InputEvent::PointerMoved([640.0, 5.0]));
    frame(&mut s, &m);
    assert!(s.preview.is_none());
}

#[test]
fn escape_and_the_right_button_close() {
    let m = model();
    let mut s = screen((1920, 1080));
    frame(&mut s, &m);
    assert_eq!(escape(&mut s, &m), [HiringAction::Closed]);
    assert!(!s.is_open());
    s.open();
    frame(&mut s, &m);
    let mut out = Vec::new();
    for pressed in [true, false] {
        s.event(&InputEvent::Button {
            button: MouseButton::Right,
            pressed,
        });
        out.extend(frame(&mut s, &m).0);
    }
    assert_eq!(out, [HiringAction::Closed]);
}

/// `net-campaign.md` §7.3.1.
#[test]
fn a_bench_has_its_own_buttons() {
    let mut m = model();
    m.benches = true;
    m.crew.push(Person {
        bench: true,
        ..person(1, "Abe", "Captain", 100, 20.0)
    });
    m.pending.push(Person {
        bench: true,
        ..person(8, "Yan", "Medic", 0, 10.0)
    });
    let mut s = screen((1280, 720));
    frame(&mut s, &m);
    assert_eq!(s.layout_problems(), Vec::<String>::new());
    let bench = |s: &HiringScreen, list, id| s.bench_button(list, id).expect("a button");
    let at = bench(&s, List::Candidates, 3);
    let (row, add) = s.row(List::Candidates, 3).expect("row");
    assert!(
        add.right() <= at.x && at.right() <= row.right(),
        "side by side"
    );
    assert_eq!(
        click(&mut s, &m, at),
        (vec![HiringAction::AddToBench(3)], vec![UiSound::Cart])
    );
    for (list, id) in [
        (List::Pending, 9),
        (List::Pending, 8),
        (List::Crew, 0),
        (List::Crew, 1),
    ] {
        let at = bench(&s, list, id);
        assert_eq!(
            click(&mut s, &m, at).0,
            [HiringAction::Bench(id)],
            "{list:?}"
        );
    }
    // Whoever sits is below the others.
    let y = |s: &HiringScreen, id| s.row(List::Crew, id).expect("row").0.y;
    assert!(y(&s, 0) < y(&s, 1));

    // Active service is full with the one who is to join it: there is still room on the bench.
    m.revision = 2;
    m.crew_size = 15;
    frame(&mut s, &m);
    let (_, add) = s.row(List::Candidates, 3).expect("row");
    assert_eq!(click(&mut s, &m, add).0, []);
    let at = bench(&s, List::Candidates, 3);
    assert_eq!(click(&mut s, &m, at).0, [HiringAction::AddToBench(3)]);
    for (list, id, moves) in [
        (List::Pending, 9, true),
        (List::Pending, 8, false),
        (List::Crew, 0, true),
        (List::Crew, 1, false),
    ] {
        let at = bench(&s, list, id);
        let done = click(&mut s, &m, at).0;
        assert_eq!(done == [HiringAction::Bench(id)], moves, "{list:?} {id}");
    }

    // The last one in active service stays, the others can go.
    m.revision = 3;
    m.crew_size = 1;
    frame(&mut s, &m);
    let (_, fire) = s.row(List::Crew, 0).expect("row");
    click(&mut s, &m, fire);
    assert!(s.first_answer().is_none());
    let (_, fire) = s.row(List::Crew, 1).expect("row");
    click(&mut s, &m, fire);
    assert!(s.first_answer().is_some());
}

#[test]
fn whoever_may_not_hire_only_looks() {
    let mut m = model();
    m.benches = true;
    m.looks_on = true;
    let mut s = screen((1920, 1080));
    frame(&mut s, &m);
    let mut all = Vec::new();
    for (list, id) in [(List::Candidates, 2), (List::Pending, 9), (List::Crew, 0)] {
        let (row, last) = s.row(list, id).expect("row");
        all.push(last);
        all.push(s.bench_button(list, id).expect("a button"));
        all.push(Rect::new(row.x + 20, row.y + 10, 40, 20));
    }
    all.push(s.validate_button().expect("button"));
    for at in all {
        assert_eq!(click(&mut s, &m, at).0, []);
        assert!(s.first_answer().is_none() && s.name_box().is_none());
    }
}

#[test]
fn both_ways_of_joining_are_told_in_one_box() {
    let mut m = model();
    let mut s = screen((1920, 1080));
    s.hired(
        "Here",
        &["crewhiredmessage", "crewhiredmessage.reservebench"],
        &Keys,
    );
    m.revision = 2;
    frame(&mut s, &m);
    let ok = s.first_answer().expect("the box");
    assert_eq!(s.layout_problems(), Vec::<String>::new());
    assert_eq!(click(&mut s, &m, ok).0, []);
    assert!(s.first_answer().is_none());
}
