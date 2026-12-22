// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The talent area with a hand-written tree (`talents/06-ui.md`, test
//! plan 1–5).

use std::sync::Arc;

use abyssal_content::jobs::{CharacterInfo, CrewContent, Job, JobsFile};
use abyssal_content::prefab_files::PrefabSource;
use abyssal_content::talents::stats::{StatChange, StatType};
use abyssal_content::talents::{TalentContent, TalentTree};
use abyssal_xml::Document;

use super::model::{MemberTalents, SubTreeView, TalentTreeView, TalentView};
use super::talents::{TalentAction, popup_place, progress_line};
use super::tests::{Keys, menu, open, talent, test_model};
use super::*;
use crate::input::MouseButton;

/// Primary: two of a, b, c (one needed); specialisation: one of d, e or of
/// the showcase s (f, g), then h.
const TREE: &str = r#"<TalentTrees><TalentTree jobidentifier="captain">
  <SubTree identifier="base" type="primary"><TalentOptions maxchosentalents="2" requiredtalents="1">
    <TalentOption identifier="a"/><TalentOption identifier="b"/><TalentOption identifier="c"/></TalentOptions></SubTree>
  <SubTree identifier="spec" requires="base"><TalentOptions><TalentOption identifier="d"/><TalentOption identifier="e"/>
    <ShowCaseTalent identifier="s"><T identifier="f"/><T identifier="g"/></ShowCaseTalent></TalentOptions>
    <TalentOptions><TalentOption identifier="h"/></TalentOptions></SubTree>
</TalentTree></TalentTrees>"#;

fn rules() -> Arc<TalentTree> {
    let trees: &'static Document = Box::leak(Box::new(Document::parse(TREE).expect("tree")));
    let source = PrefabSource {
        root: &trees.root,
        priority: 0,
    };
    let content = TalentContent::build(&[], &[source]);
    Arc::clone(content.tree("captain").expect("tree"))
}

fn info(experience: i32) -> CharacterInfo {
    let jobs = Document::parse(r#"<Jobs><Job identifier="captain"/></Jobs>"#).expect("jobs");
    let file = JobsFile {
        root: &jobs.root,
        package: 0,
    };
    let content = CrewContent::build(&[file], &[], &[]);
    let prefab = Arc::clone(content.jobs.get("captain").expect("job"));
    let mut info = CharacterInfo::with_job(
        "Human",
        "Cap",
        Some(Job {
            prefab,
            variant: 0,
            skills: Vec::new(),
        }),
    );
    info.experience = experience;
    info
}

fn model(info: CharacterInfo) -> TabMenuModel {
    let mut out = test_model();
    let showcase = TalentView {
        showcase: Some(vec![talent("f"), talent("g")]),
        ..talent("s")
    };
    let subtree = |id: &str, primary, stages| SubTreeView {
        identifier: id.into(),
        name: id.into(),
        primary,
        stages,
    };
    out.trees = vec![TalentTreeView {
        job: "captain".into(),
        subtrees: vec![
            subtree(
                "base",
                true,
                vec![vec![talent("a"), talent("b"), talent("c")]],
            ),
            subtree(
                "spec",
                false,
                vec![vec![talent("d"), talent("e"), showcase], vec![talent("h")]],
            ),
        ],
        rules: rules(),
    }];
    out.crew[0].talents = Some(MemberTalents {
        info: Arc::new(info),
        extra: Vec::new(),
    });
    out
}

fn talents_menu(model: &TabMenuModel) -> TabMenu {
    let mut m = menu(1920, 1080);
    open(&mut m, model);
    m.select(Tab::Talents, model, &Keys);
    frame(&mut m, model, TabMenuInput::default());
    m
}

fn frame(m: &mut TabMenu, model: &TabMenuModel, input: TabMenuInput) -> TabMenuOutput {
    let input = TabMenuInput {
        dt: 1.0 / 60.0,
        ..input
    };
    m.update(model, &input, &Keys)
}

fn middle(r: Rect) -> [f32; 2] {
    [r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0]
}

fn press(m: &mut TabMenu, at: Rect, pressed: bool) {
    m.event(&InputEvent::PointerMoved(middle(at)));
    m.event(&InputEvent::Button {
        button: MouseButton::Left,
        pressed,
    });
}

fn click(m: &mut TabMenu, model: &TabMenuModel, node: NodeId) -> Vec<TalentAction> {
    let at = m.ui.rect(node);
    let mut out = Vec::new();
    m.event(&InputEvent::PointerMoved(middle(at)));
    frame(m, model, TabMenuInput::default());
    for pressed in [true, false] {
        press(m, at, pressed);
        out.extend(frame(m, model, TabMenuInput::default()).talents);
    }
    out
}

fn area(m: &TabMenu) -> &talents::Area {
    m.built.talents.as_ref().expect("area")
}

fn button(m: &TabMenu, id: &str) -> NodeId {
    let slot = area(m).slots.iter().find(|s| s.talent.identifier == id);
    slot.expect("slot").button
}

fn choose(m: &mut TabMenu, model: &TabMenuModel, ids: &str) {
    for id in ids.split(' ') {
        click(m, model, button(m, id));
    }
}

fn learned(info: &mut CharacterInfo, ids: &str) {
    for id in ids.split(' ') {
        info.talents.unlocked.insert(id);
    }
}

#[test]
fn clicks_choose_move_and_take_back() {
    // 2850 experience: level 3.
    let model = model(info(2850));
    let mut m = talents_menu(&model);
    let points = |m: &TabMenu| m.ui.wrapped_text(area(m).footer.points);
    assert_eq!(points(&m), "Talent Points: 3");
    choose(&mut m, &model, "d");
    assert!(m.talent_selection().is_empty(), "needs the primary tree");
    choose(&mut m, &model, "a d");
    assert_eq!(m.talent_selection(), ["a", "d"]);
    // One of a stage: the choice moves.
    choose(&mut m, &model, "e h");
    assert_eq!(m.talent_selection(), ["a", "e", "h"]);
    // No points left.
    choose(&mut m, &model, "b");
    assert_eq!(m.talent_selection(), ["a", "e", "h"]);
    // Without its prerequisite nothing of the rest stays.
    choose(&mut m, &model, "a");
    assert!(m.talent_selection().is_empty());
}

#[test]
fn apply_asks_for_the_new_talents_in_order() {
    let mut i = info(2850);
    learned(&mut i, "b");
    let before = model(i.clone());
    let mut m = talents_menu(&before);
    let f = area(&m).footer.clone();
    assert!(!m.ui.is_enabled(f.apply) && !m.ui.is_enabled(f.reset));
    choose(&mut m, &before, "b d h");
    assert_eq!(m.talent_selection(), ["b", "d", "h"]);
    assert!(m.ui.is_enabled(f.apply) && m.ui.is_enabled(f.reset));
    assert!(m.ui.is_flashing(f.apply));
    let done = click(&mut m, &before, f.apply);
    let wanted = TalentAction::Unlock {
        character: 1,
        talents: vec!["d".into(), "h".into()],
    };
    assert_eq!(done, [wanted]);
    learned(&mut i, "d h");
    let after = model(i);
    frame(&mut m, &after, TabMenuInput::default());
    assert!(!m.ui.is_enabled(f.apply));
    assert_eq!(m.ui.wrapped_text(f.points), "Talent Points: 0");
}

#[test]
fn reset_drops_what_is_not_applied() {
    let mut i = info(2850);
    learned(&mut i, "b");
    let model = model(i);
    let mut m = talents_menu(&model);
    choose(&mut m, &model, "d");
    let reset = area(&m).footer.reset;
    assert!(click(&mut m, &model, reset).is_empty());
    assert_eq!(m.talent_selection(), ["b"]);
}

#[test]
fn the_reset_popup_is_held_or_put_off() {
    let mut i = info(2850);
    learned(&mut i, "a d");
    i.talents.refund_points = 1;
    i.talents.reset_count = 1;
    let model = model(i);
    let mut m = talents_menu(&model);
    let [confirm, later] = m.question_buttons().expect("asked at once");
    // A short click is not enough.
    assert!(click(&mut m, &model, confirm).is_empty());
    let at = m.ui.rect(confirm);
    press(&mut m, at, true);
    for _ in 0..95 {
        assert!(
            frame(&mut m, &model, TabMenuInput::default())
                .talents
                .is_empty()
        );
    }
    press(&mut m, at, false);
    let out = frame(&mut m, &model, TabMenuInput::default());
    assert_eq!(out.talents, [TalentAction::Reset { character: 1 }]);
    assert!(m.question_buttons().is_none());

    let mut m2 = talents_menu(&model);
    assert!(m2.question_buttons().is_some());
    let _ = later;
    let [_, later] = m2.question_buttons().expect("asked");
    assert!(click(&mut m2, &model, later).is_empty());
    assert!(m2.question_buttons().is_none());
    m2.select(Tab::Talents, &model, &Keys);
    frame(&mut m2, &model, TabMenuInput::default());
    assert!(m2.question_buttons().is_none(), "not asked again");
    let reset = area(&m2).footer.reset;
    assert_eq!(m2.ui.wrapped_text(reset), "refund");
    click(&mut m2, &model, reset);
    assert!(m2.question_buttons().is_some(), "the button asks");
}

#[test]
fn a_showcase_opens_above_its_icon() {
    assert_eq!(
        popup_place(Rect::new(500, 400, 58, 58), [77, 57]),
        [490, 343]
    );
    let model = model(info(2850));
    let mut m = talents_menu(&model);
    choose(&mut m, &model, "a");
    let popup = area(&m).popups[0].frame;
    let row = m.ui.rect(area(&m).rows[1].background);
    let r = m.ui.rect(popup);
    assert_eq!((r.w, r.h), (row.w / 3, row.h), "two talents");
    let icon = button(&m, "s");
    let quiet = TabMenuInput::default();
    click(&mut m, &model, icon);
    assert!(m.ui.is_visible(popup));
    let (at, above) = (m.ui.rect(popup), m.ui.rect(icon));
    assert_eq!(at.bottom(), above.y);
    // A click inside chooses and leaves it open.
    choose(&mut m, &model, "g");
    frame(&mut m, &model, quiet);
    assert!(m.ui.is_visible(popup));
    assert_eq!(m.talent_selection(), ["a", "g"]);
    // Elsewhere it closes one frame later.
    press(&mut m, Rect::new(10, 700, 2, 2), false);
    frame(&mut m, &model, quiet);
    assert!(m.ui.is_visible(popup));
    frame(&mut m, &model, quiet);
    assert!(!m.ui.is_visible(popup));
}

#[test]
fn texts_of_the_footer_and_the_progress() {
    let mut i = info(2850);
    i.talents
        .saved
        .change(StatType::None, "fixed", StatChange::add(12.0));
    let tracked = TalentView {
        tracked: Some(("fixed".into(), 20.0)),
        ..talent("t")
    };
    assert_eq!(progress_line(&tracked, Some(&i), &Keys), "\n\n12/20");
    i.talents
        .saved
        .change(StatType::None, "fixed", StatChange::add(8.0));
    assert_eq!(progress_line(&tracked, Some(&i), &Keys), "\n\ncompleted");
    assert_eq!(progress_line(&talent("t"), Some(&i), &Keys), "");
    learned(&mut i, "a b d h");
    let model = model(i);
    assert!(!model.talent_dot());
    let m = talents_menu(&model);
    let f = &area(&m).footer;
    assert_eq!(m.ui.wrapped_text(f.experience), "");
    assert!(m.ui.wrapped_text(f.points).contains("alltalentsunlocked"));
}

#[test]
fn the_dot_shows_points_to_spend() {
    assert!(!model(info(0)).talent_dot());
    assert!(model(info(450)).talent_dot());
    assert!(!test_model().talent_dot());
}
