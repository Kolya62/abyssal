// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tests of the hints: which may appear when, and (with the install) the
//! box's layout with every hint's text.

use super::*;

fn rules() -> Rules {
    let doc = abyssal_xml::Document::parse(
        r#"<h><one/><reminder timebeforereminders="100" remindercooldown="20">
        <characterchange/><commandinterface/><tabmenu/><toolbelt/></reminder></h>"#,
    )
    .unwrap();
    Rules {
        file: HintFile::parse(&doc.root),
        ..Rules::default()
    }
}

#[test]
fn a_hint_appears_once_a_round_and_never_when_ignored() {
    let mut r = rules();
    assert!(r.may_show("One", &[]));
    assert!(!r.may_show("two", &[]), "not in the file");
    assert!(!r.may_show("one", &["one".to_owned()]));
    r.done("one");
    assert!(!r.may_show("one", &[]));
}

#[test]
fn reminders_wait_and_follow_each_other() {
    let mut r = rules();
    let sea = ReminderState::default();
    r.time = 99.0;
    assert_eq!(r.reminder(sea, &[]), None);
    r.time = 100.0;
    let id = |r: &Rules, s| r.reminder(s, &[]).map(|(id, _)| id);
    assert_eq!(id(&r, sea), Some("reminder.characterchange"));
    r.done("reminder.characterchange");
    r.last_reminder = Some(100.0);
    r.time = 119.0;
    assert_eq!(id(&r, sea), None);
    r.time = 120.0;
    assert_eq!(id(&r, sea), Some("reminder.commandinterface"));
    let outpost = ReminderState {
        outpost: true,
        toolbelt: true,
    };
    assert_eq!(id(&r, outpost), Some("reminder.tabmenu"));
    r.done("reminder.tabmenu");
    assert_eq!(id(&r, outpost), Some("reminder.toolbelt"));
}

#[test]
fn ticks_change_the_settings_and_can_be_taken_back() {
    let mut g = GameplaySettings::default();
    apply(&mut g, "A.B", HintAction::DontShowAgain(true));
    apply(&mut g, "a.b", HintAction::DontShowAgain(true));
    assert_eq!(g.ignored_hints, ["a.b"]);
    apply(&mut g, "a.b", HintAction::DontShowAgain(false));
    assert!(g.ignored_hints.is_empty());
    apply(&mut g, "a.b", HintAction::DisableHints(true));
    assert!(g.disable_in_game_hints);
}

/// Every hint of the install in three languages and two window sizes:
/// nothing sticks out of the box. `ABYSSAL_SHOTS=<dir>` writes pictures.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn every_hint_fits_its_box() {
    let install = abyssal_platform::GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    assert!(content.hints.hints.len() > 50);
    let mut painter = crate::view::cpu_paint::Painter::from_env();
    for language in ["English", "Russian", "German"] {
        for size in [(1920, 1080), (1280, 720)] {
            let settings = Settings {
                language: Some(language.to_owned()),
                ..Settings::default()
            };
            let mut view = HintView::new(&content, &settings, size, true).expect("view");
            let ids: Vec<String> = content.hints.hints.iter().map(|h| h.id.clone()).collect();
            let mut shown = 0;
            for id in ids {
                if !view.show(want(id.clone(), Until::Dismissed), &[]) {
                    continue;
                }
                shown += 1;
                let bad = view.shown.text_problems();
                assert!(bad.is_empty(), "{id} {language} {size:?}: {bad:?}");
                if let Some(p) = &mut painter
                    && id == "onstartedinteracting.item.navterminal"
                {
                    let mut list = UiDrawList::new(size);
                    view.draw(&mut list);
                    p.save(&list, &format!("hint-{language}-{}", size.0));
                }
            }
            assert!(shown > 45, "{shown} texts in {language}");
        }
    }
}

/// "Hide" works with and without "disable hints" ticked: the box slides out
/// even though no hint may appear any more.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_hidden_hint_slides_out_with_hints_off() {
    use abyssal_ui::MouseButton;

    let install = abyssal_platform::GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let sub = abyssal_xml::Document::parse(
        r#"<Submarine name="T" gameversion="1.15.40.0"><Hull ID="1" rect="-100,100,200,200"/></Submarine>"#,
    )
    .expect("sub");
    let mut world = abyssal_sim::World::new();
    world
        .load_submarine(&sub.root, &content.prefabs, [0.0; 2])
        .expect("loads");
    let sim = Simulation::new(&world, &content.prefabs, abyssal_sim::SimOptions::default());
    let still = HintFrame {
        dt: 0.1,
        paused: true,
        controlled: None,
        objectives: false,
        hits: &[],
        held: &[],
        mouse_on_ui: false,
        command_open: false,
        tab_open: false,
        map_open: false,
        health_open: false,
        outpost: false,
        transition: TransitionKind::None,
        at_outpost: [false; 2],
        checkpoint: None,
        helped: None,
    };
    for off in [false, true] {
        let mut view =
            HintView::new(&content, &Settings::default(), (1920, 1080), true).expect("view");
        let id = "onstartedcontrolling.job.captain".to_owned();
        assert!(view.show(want(id, Until::Dismissed), &[]));
        let gameplay = GameplaySettings {
            disable_in_game_hints: off,
            ..GameplaySettings::default()
        };
        let run = |view: &mut HintView, frames: usize| {
            for _ in 0..frames {
                view.frame(&sim, &content, &gameplay, &still, None, &mut Vec::new());
            }
        };
        run(&mut view, 30);
        assert!(view.shown.is_open(), "it stays until it is hidden");
        let at = view.shown.dismiss_at().expect("a button");
        view.event(&InputEvent::PointerMoved(at));
        run(&mut view, 1);
        for pressed in [true, false] {
            view.event(&InputEvent::Button {
                button: MouseButton::Left,
                pressed,
            });
            run(&mut view, 1);
        }
        assert!(!view.shown.is_open(), "hints off: {off}");
        run(&mut view, 30);
        assert!(!view.shown.visible(), "hints off: {off}");
    }
}
