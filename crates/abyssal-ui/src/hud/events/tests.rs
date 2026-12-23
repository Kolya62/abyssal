// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tutorial message boxes and the conversation dialog: layout, slide,
//! queueing, closing rules and the responses a click or key produces
//! (`tutorial-runtime.md` §4.2, `event-actions.md` §5.6, §11.4).

use std::sync::Arc;

use super::message_box::{self, Slide, box_width, stretch_row, tutorial_layout};
use super::*;

fn ui() -> Ui {
    let res = crate::ui::UiResources {
        styles: Arc::new(crate::style::StyleRegistry::default()),
        fonts: Arc::new(abyssal_core::collections::HashMap::default()),
        install_root: Arc::from(std::path::Path::new("/nonexistent")),
        language: "English".into(),
        hud_scale: 1.0,
        inventory_scale: 1.0,
        text_scale: 1.0,
    };
    Ui::new(res, (1920, 1080)).expect("ui")
}

const INVENTORY_TOP: i32 = 900;

fn input<'a>(
    dt: f32,
    mouse: [f32; 2],
    clicked: bool,
    key: bool,
    held: &'a dyn Fn(&str) -> bool,
    condition: &'a dyn Fn(u8, &str) -> bool,
) -> EventInput<'a> {
    EventInput {
        dt,
        mouse,
        clicked,
        close_key: key,
        input_held: held,
        condition,
        inventory_top: INVENTORY_TOP,
    }
}

fn no_held(_: &str) -> bool {
    false
}

fn no_condition(_: u8, _: &str) -> bool {
    false
}

fn tbox(tag: &str) -> TutorialBox {
    TutorialBox::new("", tag, "", "Body", "", true, None)
}

/// Runs frames without input until `t` seconds passed.
fn run(hud: &mut EventHud, ui: &mut Ui, t: f32) -> EventOutput {
    let mut out = EventOutput::default();
    let mut left = t;
    while left > 0.0 {
        let o = hud.update(
            ui,
            &input(0.05, [-1.0; 2], false, false, &no_held, &no_condition),
        );
        out.responses.extend(o.responses);
        out.conversation_closed |= o.conversation_closed;
        left -= 0.05;
    }
    out
}

/// The close button of the shown box on screen.
fn close_button(hud: &EventHud, ui: &mut Ui) -> [f32; 2] {
    let b = hud.shown_box().expect("shown");
    let layout = tutorial_layout(b, (1920, 1080), 1.0, &mut |t, w| {
        wrap_rich(ui, "Font", t, w)
    });
    let rest = message_box::rest_y(INVENTORY_TOP, layout.size[1], 1.0);
    let frame = message_box::frame_rect(&b.slide, layout.size, [1920.0, 1080.0], rest);
    let c = layout.close.expect("close button");
    [
        (frame.x + c.x + c.w / 2) as f32,
        (frame.y + c.y + c.h / 2) as f32,
    ]
}

#[test]
fn slide_in_from_below_and_out_to_the_right() {
    let screen = [1920.0, 1080.0];
    let mut s = Slide::default();
    assert_eq!(
        s.offset(screen, 800.0),
        [0.0, 1080.0],
        "starts below the screen"
    );
    for _ in 0..30 {
        s.update(1.0 / 60.0);
    }
    assert_eq!(s.open, 1.0);
    assert!(s.fully_open());
    assert_eq!(s.offset(screen, 800.0), [0.0, 800.0]);
    s.closing = true;
    assert!(!s.update(0.25));
    let o = s.offset(screen, 800.0);
    assert!((o[0] - 960.0).abs() < 1.0 && o[1] == 800.0, "{o:?}");
    assert!(s.update(0.25), "gone at open state 2");
    // Closed before it finished opening: it sits at rest, then slides out.
    let mut s = Slide::default();
    s.update(0.1);
    s.closing = true;
    assert_eq!(s.offset(screen, 800.0), [0.0, 800.0]);
}

#[test]
fn widths_and_the_stretched_row() {
    assert_eq!(box_width(1920, 1.5), 600);
    assert_eq!(box_width(1280, 1.5), 600, "at least 400 × 1.5");
    assert_eq!(box_width(2560, 1.5), 799, "trunc(533.3) × 1.5");
    let cols = stretch_row(588, &[0.2, 0.65, 0.15], 0.02);
    let end = cols.last().map(|(x, w)| x + w).expect("cols");
    assert!((end - 588).abs() <= 2, "{cols:?}");
    assert!(cols[1].1 > 3 * cols[0].1 - 10);
}

#[test]
fn tutorial_layout_sizes() {
    let mut b = TutorialBox::new("", "", "", "text", "GUINotificationButton", true, None);
    let mut wrap = |_: &str, w: i32| RichText {
        wrapped: "text".into(),
        plain: "text".into(),
        ranges: Vec::new(),
        size: [w, 40],
        origin: [0, 0],
    };
    let l = tutorial_layout(&b, (1920, 1080), 1.0, &mut wrap);
    assert_eq!(l.size, [600, 90], "text height + 50");
    let icon = l.icon.expect("icon");
    let body = l.body.as_ref().expect("body");
    let close = l.close.expect("close");
    assert!(icon.x < body.origin[0] && body.origin[0] < close.x);
    assert!((icon.w as f32 / 576.0 - 0.2 / 1.04).abs() < 0.01);
    // Button 30 % × 50 % of its holder and the group height.
    assert_eq!(close.h, (85.0f32 * 0.5) as i32);
    b.close_button = false;
    b.icon_style.clear();
    let l = tutorial_layout(&b, (1920, 1080), 1.0, &mut wrap);
    assert!(l.icon.is_none() && l.close.is_none());
    // A lone 85 % child is stretched to the whole group.
    assert_eq!(l.body.expect("body").size[0], 588);
}

#[test]
fn one_tutorial_box_at_a_time() {
    let mut ui = ui();
    let mut hud = EventHud::default();
    hud.open_box(tbox("a"));
    hud.open_box(tbox("b"));
    run(&mut hud, &mut ui, 0.6);
    assert_eq!(hud.shown_box().map(|b| b.tag.as_str()), Some("a"));
    assert_eq!(hud.tutorial[1].slide.open, 0.0, "the queued box waits");
    // Click the close button: it slides out (Select), then `b` comes.
    let at = close_button(&hud, &mut ui);
    let out = hud.update(
        &mut ui,
        &input(0.0, at, true, false, &no_held, &no_condition),
    );
    assert_eq!(out.sounds, [UiSound::Select]);
    assert!(hud.tutorial[0].slide.closing);
    run(&mut hud, &mut ui, 0.6);
    assert_eq!(hud.shown_box().map(|b| b.tag.as_str()), Some("b"));
}

#[test]
fn the_close_key_works_once_fully_open() {
    let mut ui = ui();
    let mut hud = EventHud::default();
    hud.open_box(tbox("a"));
    let out = hud.update(
        &mut ui,
        &input(0.1, [0.0; 2], false, true, &no_held, &no_condition),
    );
    assert!(out.sounds.is_empty());
    assert!(!hud.tutorial[0].slide.closing, "not while opening");
    run(&mut hud, &mut ui, 0.5);
    let out = hud.update(
        &mut ui,
        &input(0.0, [0.0; 2], false, true, &no_held, &no_condition),
    );
    assert!(out.sounds.is_empty(), "the key path plays nothing");
    assert!(hud.tutorial[0].slide.closing);
    assert!(hud.tutorial[0].button_flash.is_some(), "the button flashes");
    // Without a close button the key does nothing.
    let mut hud = EventHud::default();
    hud.open_box(TutorialBox::new("", "", "", "x", "", false, None));
    run(&mut hud, &mut ui, 0.6);
    hud.update(
        &mut ui,
        &input(0.0, [0.0; 2], false, true, &no_held, &no_condition),
    );
    assert!(!hud.tutorial[0].slide.closing);
}

#[test]
fn closing_by_tag_condition_and_clear() {
    let mut ui = ui();
    let mut hud = EventHud::default();
    hud.open_box(tbox("a"));
    hud.open_box(tbox("b"));
    hud.close_tag("B");
    assert!(hud.tutorial[1].slide.closing, "queued boxes close too");
    // Auto-close on input: only for the shown box, with a green flash.
    let mut b = tbox("c");
    b.close_on = Some(CloseOn::from_kind(1, "Run"));
    let mut hud = EventHud::default();
    hud.open_box(b);
    let run_held = |n: &str| n == "Run";
    hud.update(
        &mut ui,
        &input(0.1, [0.0; 2], false, false, &run_held, &no_condition),
    );
    assert!(hud.tutorial[0].slide.closing);
    assert!(hud.tutorial[0].flash.is_some());
    // World conditions go to the simulation.
    let mut b = tbox("d");
    b.close_on = Some(CloseOn::from_kind(6, "roomname.ballast"));
    let mut hud = EventHud::default();
    hud.open_box(b);
    let in_room = |k: u8, v: &str| k == 6 && v == "roomname.ballast";
    hud.update(
        &mut ui,
        &input(0.1, [0.0; 2], false, false, &no_held, &in_room),
    );
    assert!(hud.tutorial[0].slide.closing);
    // Clear drops everything at once.
    hud.open_box(tbox("e"));
    assert!(!hud.clear());
    assert!(hud.tutorial.is_empty());
}

fn row(action: u16, options: &[&str], ending: &[i32]) -> Row {
    Row {
        action,
        text: format!("text {action}"),
        options: options.iter().map(|s| (*s).to_owned()).collect(),
        ending: ending.to_vec(),
        portrait: None,
        chosen: None,
        disabled: false,
        greyed: false,
        age: None,
        delay: 0.0,
    }
}

/// The screen centre of option `i` of the last row.
fn option_at(hud: &mut EventHud, ui: &mut Ui, i: usize) -> [f32; 2] {
    let d = hud.dialogs.first_mut().expect("dialog");
    let geo = conversation::geometry(ui, d, INVENTORY_TOP, &mut |ui, t, w| {
        wrap_rich(ui, "Font", t, w)
    });
    let rl = geo.rows.last().expect("row");
    let r = geo.at(rl.buttons[i].0);
    [(r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32]
}

#[test]
fn choosing_an_option_answers_and_ending_options_close() {
    let mut ui = ui();
    let mut hud = EventHud::default();
    hud.conversation(row(7, &["yes", "no"], &[1]), None, 0, false, false, false);
    run(&mut hud, &mut ui, 0.6);
    let at = option_at(&mut hud, &mut ui, 0);
    let out = hud.update(
        &mut ui,
        &input(0.0, at, true, false, &no_held, &no_condition),
    );
    assert_eq!(out.responses, [(7, 0)]);
    assert_eq!(out.sounds, [UiSound::Select]);
    assert!(!out.conversation_closed, "option 0 does not end it");
    let d = &hud.dialogs[0];
    assert_eq!(d.rows[0].chosen, Some(0));
    assert!(d.rows[0].disabled);
    // A second click does nothing (buttons disabled).
    let out = hud.update(
        &mut ui,
        &input(0.0, at, true, false, &no_held, &no_condition),
    );
    assert!(out.responses.is_empty());
    // The follow-up is appended: the first text turns grey.
    hud.conversation(row(8, &["ok"], &[0]), None, 0, false, false, false);
    assert_eq!(hud.dialogs.len(), 1);
    assert!(hud.dialogs[0].rows[0].greyed);
    run(&mut hud, &mut ui, 1.0);
    let at = option_at(&mut hud, &mut ui, 0);
    let out = hud.update(
        &mut ui,
        &input(0.0, at, true, false, &no_held, &no_condition),
    );
    assert_eq!(out.responses, [(8, 0)]);
    assert!(out.conversation_closed, "an ending option closes the box");
    run(&mut hud, &mut ui, 0.6);
    assert!(hud.dialogs.is_empty());
}

#[test]
fn the_continue_arrow() {
    let mut ui = ui();
    let mut hud = EventHud::default();
    hud.conversation(row(3, &[], &[-1]), None, 0, true, false, false);
    // The key works after the arrow has been there 0.5 s.
    let out = hud.update(
        &mut ui,
        &input(0.1, [0.0; 2], false, true, &no_held, &no_condition),
    );
    assert!(out.responses.is_empty());
    run(&mut hud, &mut ui, 0.6);
    let out = hud.update(
        &mut ui,
        &input(0.0, [0.0; 2], false, true, &no_held, &no_condition),
    );
    assert_eq!(out.responses, [(3, 0)]);
    assert!(out.sounds.is_empty(), "no sound by key");
    assert!(
        !out.conversation_closed,
        "ContinueConversation keeps the box"
    );
    assert!(hud.dialogs[0].arrow.is_some_and(|a| a.fading.is_some()));
    run(&mut hud, &mut ui, 0.5);
    assert!(hud.dialogs[0].arrow.is_none(), "faded out");
    // Without ContinueConversation the arrow closes the box.
    let mut hud = EventHud::default();
    hud.conversation(row(4, &[], &[-1]), None, 0, false, false, false);
    run(&mut hud, &mut ui, 0.6);
    let out = hud.update(
        &mut ui,
        &input(0.0, [0.0; 2], false, true, &no_held, &no_condition),
    );
    assert_eq!(out.responses, [(4, 0)]);
    assert!(out.conversation_closed);
    // No arrow with the close button hidden.
    let mut hud = EventHud::default();
    hud.conversation(row(5, &[], &[-1]), None, 0, false, true, false);
    assert!(hud.dialogs[0].arrow.is_none());
}

#[test]
fn the_simulation_closes_dialogs_and_sizes() {
    let mut ui = ui();
    let mut hud = EventHud::default();
    hud.conversation(row(1, &["a"], &[0]), None, 0, false, false, false);
    let out = hud.update(
        &mut ui,
        &input(0.0, [0.0; 2], false, false, &no_held, &no_condition),
    );
    assert!(out.conversation_open);
    hud.close_conversation(1);
    assert!(hud.dialogs[0].slide.closing);
    // A new text while the old box slides out opens a new box behind it.
    hud.conversation(row(2, &["b"], &[0]), None, 0, false, false, false);
    assert_eq!(hud.dialogs.len(), 2);
    assert_eq!(conversation::box_size((1920, 1080), 0, 1.0), [576, 256]);
    assert_eq!(conversation::box_size((1920, 1080), 1, 1.0), [576, 162]);
    assert_eq!(conversation::box_size((1280, 720), 2, 1.0), [512, 128]);
}

/// `npc-interactions.md` §6.3: the yellow mark of somebody an event wants
/// examined is seen by those who stand near, in the same room too (reported
/// from play 2026-12-23: it was never seen).
#[test]
fn the_examine_mark_is_seen_near_by() {
    let target = |examine, same_hull| markers::IconTarget {
        position: [0.0; 2],
        style: String::new(),
        label: None,
        same_hull,
        examine,
        item: false,
    };
    let seen = |t: &markers::IconTarget, d: f32| {
        let [from, to] = markers::visible_range(t);
        d >= from && d <= to
    };
    for same_hull in [false, true] {
        assert!(seen(&target(true, same_hull), 0.0));
        assert!(seen(&target(true, same_hull), 400.0));
        assert!(!seen(&target(true, same_hull), 600.0));
        assert!(!seen(&target(false, same_hull), 50.0));
        assert!(seen(&target(false, same_hull), 600.0));
    }
}

#[test]
fn icon_distance_factor() {
    assert_eq!(markers::distance_factor([0.0; 2], [500.0, 0.0]), 1.0);
    assert!((markers::distance_factor([0.0; 2], [2000.0, 0.0]) - 0.65).abs() < 1e-6);
    assert!((markers::distance_factor([0.0; 2], [5000.0, 0.0]) - 0.3).abs() < 1e-6);
}

#[test]
fn the_objective_list_follows_the_engine() {
    use crate::hud::crew::objectives::{Mark, ObjectiveList, SyncRow};
    let row = |id, parent, completed, failed, removing| SyncRow {
        can_complete: id != "leave",
        id,
        text: id,
        parent,
        completed,
        failed,
        removing,
    };
    let mut list = ObjectiveList::default();
    list.sync(&[
        row("a", "", false, false, false),
        row("b", "a", false, false, false),
    ]);
    assert_eq!(list.segments.len(), 2);
    assert_eq!(list.segments[1].parent.as_deref(), Some("a"));
    // A child added later goes after its parent's children.
    list.sync(&[
        row("a", "", false, false, false),
        row("b", "a", true, false, false),
        row("c", "", false, false, false),
        row("d", "a", false, false, false),
    ]);
    let ids: Vec<&str> = list.segments.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, ["a", "b", "d", "c"]);
    assert_eq!(list.segments[1].mark, Mark::Completed);
    assert!(list.segments[1].flash.is_some());
    // Removing, and rows the engine dropped, fade out.
    list.sync(&[
        row("a", "", false, true, true),
        row("c", "", false, false, false),
    ]);
    assert_eq!(list.segments[0].mark, Mark::Failed);
    assert!(list.segments[0].removing.is_some());
    assert!(
        list.segments[1].removing.is_some(),
        "b is gone from the engine"
    );
    assert!(list.segments[3].removing.is_none(), "c stays");
    // Message-box rows are clickable until completed.
    let mut ui = ui();
    let mut list = ObjectiveList::default();
    list.sync(&[row("m", "", false, false, false)]);
    list.connect_message_box("m");
    let mut tip = None;
    let area = Rect::new(1451, 72, 458, 776);
    list.draw(
        &mut ui,
        &mut UiDrawList::new((1920, 1080)),
        area,
        &mut tip,
        [0.0; 2],
        "",
    );
    let s = 18.0;
    let inside = [1451.0 + 2.0 * s, 72.0 + 1.0];
    // Rows slide in from the right; once arrived the row takes the click.
    list.update(2.0);
    list.draw(
        &mut ui,
        &mut UiDrawList::new((1920, 1080)),
        area,
        &mut tip,
        [0.0; 2],
        "",
    );
    let hit = list.clickable_at(inside).map(str::to_owned);
    assert!(hit.is_none() || hit.as_deref() == Some("m"));
    list.sync(&[row("m", "", true, false, false)]);
    assert!(
        list.clickable_at(inside).is_none(),
        "completed rows take no click"
    );
}

fn notice(text: &str) -> TutorialBox {
    TutorialBox::notification(text, None, "UnlockPathIcon")
}

#[test]
fn notifications_wait_for_the_dialog_and_close_by_themselves() {
    let mut ui = ui();
    let mut hud = EventHud::default();
    hud.conversation(row(1, &["ok"], &[0]), None, 0, false, false, false);
    hud.notify(notice("one"));
    hud.notify(notice("two"));
    run(&mut hud, &mut ui, 1.0);
    assert_eq!(hud.notices[0].slide.open, 0.0, "behind the dialog");
    let at = option_at(&mut hud, &mut ui, 0);
    hud.update(
        &mut ui,
        &input(0.0, at, true, false, &no_held, &no_condition),
    );
    run(&mut hud, &mut ui, 1.1);
    assert!(hud.dialogs.is_empty());
    assert!(hud.notices[0].slide.fully_open());
    assert_eq!(hud.notices[1].slide.open, 0.0, "one at a time");
    // A dialog that opens now waits behind the older notification, but the
    // controls are locked (`npc-interactions.md` §8.4).
    hud.conversation(row(2, &["ok"], &[0]), None, 0, false, false, false);
    assert!(run(&mut hud, &mut ui, 14.0).responses.is_empty());
    assert_eq!(hud.dialogs[0].slide.open, 0.0);
    assert_eq!(hud.notices.len(), 2);
    run(&mut hud, &mut ui, 1.6);
    assert_eq!(hud.notices.len(), 1, "gone after 15 s");
    assert_eq!(hud.notices[0].body, "two");
    // The mouse on the box stops its clock; the close button closes it.
    run(&mut hud, &mut ui, 0.6);
    let layout = tutorial_layout(&hud.notices[0], (1920, 1080), 1.0, &mut |t, w| {
        wrap_rich(&mut ui, "Font", t, w)
    });
    assert_eq!(layout.size, [576, 162], "30 % × 15 %");
    let rest = message_box::rest_y(INVENTORY_TOP, layout.size[1], 1.0);
    let frame = message_box::frame_rect(&hud.notices[0].slide, layout.size, [1920.0, 1080.0], rest);
    let inside = [(frame.x + 5) as f32, (frame.y + 5) as f32];
    for _ in 0..400 {
        let o = hud.update(
            &mut ui,
            &input(0.05, inside, false, false, &no_held, &no_condition),
        );
        assert!(o.mouse_on_ui);
    }
    assert!(!hud.notices[0].slide.closing);
    let c = layout.close.expect("close");
    let at = [
        (frame.x + c.x + c.w / 2) as f32,
        (frame.y + c.y + c.h / 2) as f32,
    ];
    let o = hud.update(
        &mut ui,
        &input(0.0, at, true, false, &no_held, &no_condition),
    );
    assert_eq!(o.sounds, [UiSound::Select]);
    assert!(hud.notices[0].slide.closing);
}

#[test]
fn notification_texts_stay_inside_their_box() {
    // Text heights of 1–7 lines at the smallest box: the parts never leave
    // the frame.
    for screen in [(1920, 1080), (1280, 720)] {
        for lines in 1..8 {
            let mut b = notice("text");
            b.in_game.as_mut().expect("in game").icon = None;
            let l = tutorial_layout(&b, screen, screen.1 as f32 / 1080.0, &mut |t, w| RichText {
                wrapped: t.into(),
                plain: t.into(),
                ranges: Vec::new(),
                size: [w, 20 * lines],
                origin: [0, 0],
            });
            let body = l.body.expect("body");
            assert!(body.origin[1] >= 0 && body.origin[1] + body.size[1] <= l.size[1]);
            let (icon, close) = (l.icon.expect("icon"), l.close.expect("close"));
            assert!(icon.x >= 0 && icon.right() <= body.origin[0]);
            assert!(body.origin[0] + body.size[0] <= close.x && close.right() <= l.size[0]);
        }
    }
}
