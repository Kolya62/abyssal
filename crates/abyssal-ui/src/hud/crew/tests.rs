// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tests of the crew HUD rules (geometry, switching, order icons, chat,
//! objectives).

use std::sync::Arc;

use super::chat::{self, History, Popup};
use super::layout::*;
use super::list::{self, Row};
use super::objectives::{Mark, ObjectiveList};
use super::*;
use crate::hud::character::HudLayout;

fn hud(w: u32, h: u32) -> HudLayout {
    HudLayout::new(w, h, 1.0, 1.0, h as i32 - 30, 46)
}

fn r(x: i32, y: i32, w: i32, h: i32) -> Rect {
    Rect::new(x, y, w, h)
}

#[test]
fn top_buttons_1080p() {
    let b = top_buttons(&hud(1920, 1080), [111, 66]);
    assert_eq!(
        b,
        [r(11, 16, 67, 40), r(89, 16, 67, 40), r(167, 16, 67, 40)]
    );
}

#[test]
fn row_sizes_at_three_resolutions() {
    let l = CrewListLayout::new(&hud(1920, 1080));
    assert_eq!(l.area, r(11, 72, 400, 566));
    assert_eq!(l.scroll_bar.w, 25);
    assert_eq!((l.row_w, l.row_h), (364, 47));
    assert_eq!(l.row(0, 0), r(47, 72, 364, 47));
    assert_eq!(l.row(1, 0).y, 72 + 57);
    // The 10th row needs scrolling: 10 × 57 = 570 > 566.
    assert_eq!(l.max_scroll(9), 0);
    assert_eq!(l.max_scroll(10), 4);
    assert_eq!(row_size(246, 379, 7, 0.667), (239, 32));
    assert_eq!(row_size(504, 758, 14, 1.333), (490, 63));
}

#[test]
fn row_elements_1080p() {
    let rl = RowLayout::new(364, 47, 2);
    assert_eq!(rl.command, r(0, 0, 31, 31));
    assert_eq!(rl.padding, r(0, 0, 11, 47));
    assert_eq!(rl.job, Some(r(16, 5, 37, 37)));
    assert_eq!(rl.name, r(58, 0, 91, 47));
    assert_eq!(rl.line, r(154, 12, 2, 23));
    assert_eq!(rl.orders, r(161, 5, 112, 37));
    assert_eq!(rl.extra, r(278, 5, 75, 37));
    assert_eq!(rl.speaking, r(278, 9, 29, 29));
    assert_eq!(rl.objective, r(278, 5, 37, 37));
    assert_eq!(rl.icon_w, 33);
    assert_eq!(order_list_width(1, 112), 39);
    assert_eq!(order_list_width(2, 112), 78);
    assert_eq!(order_list_width(3, 112), 118);
    assert!(
        RowLayout::new(200, 32, 2).job.is_none(),
        "no job icon below 220 px"
    );
}

#[test]
fn chat_box_1080p() {
    let c = ChatLayout::new(&hud(1920, 1080), 5, 0);
    assert_eq!(c.frame, r(11, 799, 445, 270));
    assert_eq!(c.holder, r(11, 799, 445, 236));
    assert_eq!(c.list, r(11, 805, 445, 224));
    assert_eq!(c.channel, r(11, 752, 445, 47));
    assert_eq!(c.bottom, r(11, 1036, 445, 33));
    assert_eq!(c.toggle, r(456, 1030, 72, 39));
    assert_eq!(c.reports, r(466, 799, 42, 231));
    assert_eq!(c.new_messages, r(11, 1016, 445, 20));
    let ys: Vec<i32> = (0..5).map(|i| c.report_button(i).y).collect();
    assert_eq!(ys, vec![799, 846, 893, 940, 987]);
    assert_eq!(c.popup_offset, 522);
}

#[test]
fn wheel_positions() {
    let s = WheelSizes::new(1.0);
    assert_eq!(
        (s.node, s.ret, s.assignment, s.distance),
        (100, 48, 64, 150)
    );
    // Categories at 1080p: (804, 384), (1016, 384), (1016, 596), (804, 596)
    // as rectangles around the centre (960, 540).
    let tl: Vec<[i32; 2]> = category_offsets(4, 150.0)
        .into_iter()
        .map(|o| [960 + o[0] - 50, 540 + o[1] - 50])
        .collect();
    assert_eq!(tl, vec![[804, 384], [1016, 384], [1016, 596], [804, 596]]);
    // Movement from the root: return node at (−68, 68), bearing 135°.
    let b = bearing([0, 0], [-68, 68]);
    assert!((b - 135.0).abs() < 1e-3);
    let o = option_offsets(4, b, 150.0);
    assert_eq!(o, vec![[-133, -68], [23, -148], [148, -23], [68, 133]]);
    // Shortcut fan below the centre: one node straight down.
    assert_eq!(shortcut_offsets(1, 150), vec![[0, 202 + 112]]);
    assert_eq!(assignment_offsets(1, 150).len(), 1);
    assert_eq!(assignment_offsets(7, 150).len(), 7);
    assert_eq!(assignment_offsets(12, 150).len(), 9);
}

fn member(id: u16) -> MemberModel {
    MemberModel {
        id,
        name: format!("m{id}"),
        job: String::new(),
        job_name: String::new(),
        job_color: Color::WHITE,
        job_icon: None,
        head: None,
        alive: true,
        incapacitated: false,
        removed: false,
        player_team: true,
        hears_c: true,
        orders: Vec::new(),
        tooltip: String::new(),
        objective: None,
        highlight: None,
        voice: None,
        accuse: None,
    }
}

#[test]
fn switching_rules() {
    let rows = [1, 2, 3];
    let all = |_| true;
    assert_eq!(list::switch_target(&rows, Some(1), true, &all), Some(1));
    assert_eq!(
        list::switch_target(&rows, Some(3), true, &all),
        Some(0),
        "wraps"
    );
    assert_eq!(list::switch_target(&rows, Some(1), false, &all), Some(2));
    assert_eq!(list::switch_target(&rows, None, true, &all), Some(0));
    assert_eq!(
        list::switch_target(&rows, Some(9), true, &all),
        Some(0),
        "C without row"
    );
    let not2 = |id| id != 2;
    assert_eq!(list::switch_target(&rows, Some(1), true, &not2), Some(2));
    let none = |_| false;
    assert_eq!(list::switch_target(&rows, Some(1), true, &none), Some(0));
    assert_eq!(list::switch_target(&[], None, true, &all), None);
    // Clicks refuse dead and unconscious members; the keys do not check.
    let mut m = member(1);
    assert!(list::click_allowed(&m, true));
    assert!(!list::click_allowed(&m, false));
    m.incapacitated = true;
    assert!(!list::click_allowed(&m, true));
    m.incapacitated = false;
    m.alive = false;
    assert!(!list::click_allowed(&m, true));
    m.alive = true;
    m.player_team = false;
    assert!(!list::click_allowed(&m, true));
}

#[test]
fn crew_list_sort_and_death() {
    let mut rows = vec![Row_new(1), Row_new(2), Row_new(3)];
    let idx = |id: u16| match id {
        1 => Some(2),
        2 => Some(-1),
        _ => None,
    };
    let renumbered = list::sort_by_index(&mut rows, &idx);
    assert_eq!(renumbered, vec![(2, 0), (1, 1), (3, 2)]);
    let mut l = CrewList::default();
    l.add(1);
    l.add(1);
    l.add(2);
    assert_eq!(l.rows.len(), 2);
    l.died(1);
    assert_eq!(l.rows[0].death, Some(0.0));
}

#[allow(non_snake_case)]
fn Row_new(id: u16) -> Row {
    Row {
        id,
        current: Vec::new(),
        previous: Vec::new(),
        death: None,
        speaking: 0.0,
    }
}

fn icon(id: &str, priority: i32) -> OrderIcon {
    OrderIcon {
        identifier: id.to_owned(),
        option: String::new(),
        priority,
        giver: None,
        icon: None,
        color: Color::WHITE,
        tooltip: String::new(),
        colored_when_controlling_giver: false,
        dismissal: id == "dismissed",
    }
}

fn ids(v: &[OrderIcon]) -> Vec<&str> {
    v.iter().map(|i| i.identifier.as_str()).collect()
}

#[test]
fn order_icons_previous_and_cap() {
    let mut row = Row_new(1);
    row.orders_changed(&[icon("fixleaks", 3)], Some(&icon("fixleaks", 3)));
    assert_eq!(ids(&row.current), vec!["fixleaks"]);
    // A higher order pushes fix leaks down; icons sorted by priority.
    row.orders_changed(
        &[icon("rescue", 3), icon("fixleaks", 2)],
        Some(&icon("rescue", 3)),
    );
    assert_eq!(ids(&row.current), vec!["rescue", "fixleaks"]);
    // Dismissing fix leaks makes it a previous order.
    let mut d = icon("dismissed", 3);
    d.option = "fixleaks".into();
    row.orders_changed(&[icon("rescue", 3)], Some(&d));
    assert_eq!(ids(&row.current), vec!["rescue"]);
    assert_eq!(ids(&row.previous), vec!["fixleaks"]);
    // Re-issuing it removes the previous icon.
    row.orders_changed(
        &[icon("fixleaks", 3), icon("rescue", 2)],
        Some(&icon("fixleaks", 3)),
    );
    assert_eq!(ids(&row.current), vec!["fixleaks", "rescue"]);
    assert!(row.previous.is_empty());
    // Three current orders leave no room for previous icons.
    row.orders_changed(
        &[icon("wait", 3), icon("fixleaks", 2), icon("rescue", 1)],
        Some(&icon("wait", 3)),
    );
    assert_eq!(row.current.len(), 3);
    row.add_previous(icon("steer", 1));
    assert!(row.previous.is_empty());
}

#[test]
fn chat_prefixes_and_colours() {
    assert_eq!(
        chat::split_prefix("r; hello"),
        (Some("r".into()), "hello".into())
    );
    assert_eq!(chat::split_prefix("hello"), (None, "hello".into()));
    assert_eq!(
        chat::split_prefix(" x ;  hi"),
        (Some("x".into()), "hi".into())
    );
    assert!(chat::wants_radio("hello", true));
    assert!(!chat::wants_radio("hello", false));
    assert!(chat::wants_radio("radio; hello", false));
    assert!(
        !chat::wants_radio("x; hello", true),
        "unknown prefix goes out as default"
    );
    assert_eq!(chat::input_color("r; a", false, true), chat::RADIO_COLOR);
    assert_eq!(chat::input_color("a", true, true), chat::DEAD_COLOR);
    assert_eq!(chat::input_color("a", true, false), chat::RADIO_COLOR);
    assert_eq!(chat::input_color("a", false, false), chat::DEFAULT_COLOR);
    let line = ChatLine {
        sender: "A".into(),
        sender_job_color: Some(Color::rgba(0, 0, 0, 255)),
        text: "x".into(),
        color: Color::WHITE,
        time: "[12:00] ".into(),
        sound: UiSound::ChatMessage,
    };
    assert_eq!(line.sender_color(), Color::rgba(63, 63, 63, 255));
}

#[test]
fn chat_history() {
    let mut h = History::default();
    h.store("one");
    h.store("two");
    h.store("two");
    h.store("r;   ");
    assert_eq!(h.browse("typing", true).as_deref(), Some("two"));
    assert_eq!(h.browse("two", true).as_deref(), Some("one"));
    assert_eq!(h.browse("one", true), None, "no wrap-around");
    assert_eq!(h.browse("one", false).as_deref(), Some("two"));
    assert_eq!(h.browse("two", false).as_deref(), Some("typing"));
}

#[test]
fn popup_timers() {
    let p = |h: i32| Popup {
        line: ChatLine {
            sender: String::new(),
            sender_job_color: None,
            text: String::new(),
            color: Color::WHITE,
            time: String::new(),
            sound: UiSound::ChatMessage,
        },
        timer: 0.0,
        x: 0,
        y: 0,
        size: [100, h],
        wrapped: String::new(),
    };
    let mut v = vec![p(20), p(20), p(20), p(20)];
    chat::step_popups(&mut v, 0.5, 522, 10);
    // The first advances by count ÷ 2; the others are capped at 1.
    assert!((v[0].timer - 1.0).abs() < 1e-6);
    assert!((v[1].timer - 0.5).abs() < 1e-6);
    chat::step_popups(&mut v, 1.0, 522, 10);
    assert!((v[1].timer - 1.0).abs() < 1e-6);
    assert_eq!(v[1].x, 522);
    for _ in 0..10 {
        chat::step_popups(&mut v, 0.5, 522, 10);
    }
    assert!(v.len() < 4, "the first one leaves after 5.2 s");
}

#[test]
fn chat_open_state() {
    let mut c = ChatBox::new(true);
    c.toggle();
    assert!(!c.open && !c.preference);
    c.toggle();
    c.auto_hide(true);
    assert!(!c.open && c.preference);
    c.auto_hide(false);
    assert!(c.open);
}

#[test]
fn objective_states() {
    let mut o = ObjectiveList::default();
    assert!(o.all_completed());
    o.add("a", "A", None, true);
    o.add("b", "B", None, false);
    o.add("a1", "A1", Some("a"), true);
    o.add("a2", "A2", Some("a"), true);
    o.add("x", "X", Some("unknown"), true);
    let order: Vec<&str> = o.segments.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(order, vec!["a", "a1", "a2", "b", "x"]);
    o.add_if_not_found("a", "again", None, true);
    assert_eq!(o.segments.len(), 5);
    assert!(!o.complete("b"), "cannot be completed");
    assert!(o.complete("a"));
    assert!(!o.complete("a"), "twice does nothing");
    assert_eq!(o.segments[0].mark, Mark::Completed);
    assert!(o.fail("b"));
    assert_eq!(o.segments[3].mark, Mark::Failed);
    assert!(o.remove("x"));
    o.update(1.0);
    assert!(o.is_active("x"), "still active while fading");
    o.update(0.6);
    assert!(!o.is_active("x"));
    assert!(!o.remove("nothing"));
    o.reset();
    assert!(o.segments.is_empty());
    // Row geometry: indentation of children, spacing s.
    o.add("a", "A", None, true);
    o.add("a1", "A1", Some("a"), true);
    let rows = o.rows(r(1451, 72, 458, 776), 18, &[18, 36]);
    assert_eq!(rows[0], (r(1469, 72, 440, 18), r(1451, 72, 18, 18)));
    assert_eq!(rows[1], (r(1487, 108, 422, 36), r(1469, 108, 18, 18)));
}

#[test]
fn bubble_duration() {
    assert!((bubbles::duration("") - 1.0).abs() < 1e-6);
    assert!((bubbles::duration(&"x".repeat(50)) - 4.5).abs() < 1e-6);
    assert!((bubbles::duration(&"x".repeat(300)) - 8.0).abs() < 1e-6);
}

#[test]
fn channel_panel_layout_1080p() {
    let c = ChatLayout::new(&hud(1920, 1080), 5, 0);
    let l = ChannelLayout::new(c.channel);
    assert_eq!(l.left, r(33, 758, 36, 33));
    assert_eq!(l.field, r(73, 758, 91, 33));
    assert_eq!(l.right, r(168, 758, 36, 33));
    assert_eq!(l.presets, r(208, 762, 146, 25));
    assert_eq!(l.memory, r(358, 756, 73, 37));
    assert_eq!(l.preset(0).x, 208);
    assert_eq!(l.preset(9).right(), 354);
}

#[test]
fn channel_panel_rules() {
    use super::channel::{ChannelState, RadioModel, channel_text, parse_channel};
    let mut radio = RadioModel {
        item: 7,
        channel: 5,
        memory: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
        jammed: false,
    };
    let mut st = ChannelState::default();
    st.sync(Some(&radio));
    assert_eq!(st.shown, 5);
    assert!(st.preset_selected(&radio, 5));
    assert!(!st.preset_selected(&radio, 4));
    // A plain preset click sets the preset's channel.
    assert_eq!(st.preset_click(&radio, 3), (None, 3));
    // Memory mode: presets deselected, preset 0 locked, the click stores
    // the field's channel and sets it.
    st.memory_click();
    assert!(!st.preset_selected(&radio, 5));
    assert!(!st.preset_enabled(0) && st.preset_enabled(1));
    st.shown = 42;
    assert_eq!(st.preset_click(&radio, 4), (Some((4, 42)), 42));
    assert!(!st.memory_mode);
    // A click outside the strip cancels and restores the display.
    st.memory_click();
    st.shown = 99;
    st.cancel(&radio);
    assert!(!st.memory_mode);
    assert_eq!(st.shown, 5);
    // The radio changes: the field follows.
    radio.item = 8;
    radio.channel = 12;
    st.sync(Some(&radio));
    assert_eq!(st.shown, 12);
    assert_eq!(parse_channel("abc"), 0);
    assert_eq!(parse_channel("20000"), 10_000);
    assert_eq!(parse_channel("0042"), 42);
    assert_eq!(channel_text(7), "0007");
}

/// `objectives-hud.md` §4.1, `round-flow.md` §7.6: an objective that cannot
/// be completed keeps nobody (the first outpost's "leave the outpost").
#[test]
fn what_cannot_be_completed_is_not_waited_for() {
    use super::objectives::SyncRow;
    let row = |id, can_complete, completed| SyncRow {
        id,
        text: "x",
        parent: "",
        can_complete,
        completed,
        failed: false,
        removing: false,
    };
    let mut list = ObjectiveList::default();
    list.sync(&[row("supplies", true, false), row("leave", false, false)]);
    assert!(!list.all_done());
    list.sync(&[row("supplies", true, true), row("leave", false, false)]);
    assert!(list.all_done());
}

/// `event-actions.md` §11.6: an event points at an order; while the command
/// interface shows only categories, its category flashes.
#[test]
fn an_event_points_at_an_order() {
    use super::command::{CategoryDef, CommandWheel, Node, NodeKind, OrderDef, OrderHighlight};
    let category = |name: &str| CategoryDef {
        name: name.into(),
        tooltip: String::new(),
        icon: None,
        color: Color::WHITE,
    };
    let order = |id: &str| OrderDef {
        id: id.into(),
        name: id.into(),
        category: Some(1),
        icon: None,
        color: Color::WHITE,
        options: Vec::new(),
        manual: false,
        crew_wide: false,
        report: false,
        hidden: false,
        must_set_target: true,
        needs_items: true,
        appropriate_jobs: Vec::new(),
        preferred_jobs: Vec::new(),
    };
    let data = WheelData {
        categories: vec![category("Emergency"), category("Operate")],
        orders: vec![order("steer"), order("operateweapons")],
        ..WheelData::default()
    };
    let show = |kinds: Vec<NodeKind>| {
        let options = kinds.into_iter().map(|k| Node::new(k, [0, 0], 100));
        let mut w = CommandWheel::default();
        w.open = true;
        w.options = options.collect();
        w
    };
    let gun = |target| NodeKind::Order {
        order: 1,
        option: None,
        target,
    };
    let lit = |w: &CommandWheel| {
        let on = w.options.iter().enumerate().filter(|(_, n)| n.flash > 0.0);
        on.map(|(i, _)| i).collect::<Vec<_>>()
    };
    let mut any = OrderHighlight {
        order: "operateweapons".into(),
        category: "Operate".into(),
        ..OrderHighlight::default()
    };
    let mut w = show(vec![NodeKind::Category(0), NodeKind::Category(1)]);
    assert!(w.highlight(&data, &any));
    assert_eq!(lit(&w), [1]);
    let steer = NodeKind::Order {
        order: 0,
        option: None,
        target: None,
    };
    let mut w = show(vec![steer, gun(None)]);
    assert!(w.highlight(&data, &any));
    assert_eq!(lit(&w), [1]);
    // The guns themselves, all of them.
    any.targets = Some(vec![7, 9]);
    any.multiple = true;
    let mut w = show(vec![gun(Some(7)), gun(Some(8)), gun(Some(9))]);
    assert!(w.highlight(&data, &any));
    assert_eq!(lit(&w), [0, 2]);
    // Closed: nothing.
    w.open = false;
    assert!(!w.highlight(&data, &any));
}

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

/// §7.1: the key opens the command interface, but not while the selected
/// item (the circuit box, which pans with the same button) or an inventory
/// under the mouse keeps it.
#[test]
fn the_command_key_can_be_kept_by_an_item() {
    let input = CrewInput {
        keys: CrewKeys {
            command_held: true,
            ..CrewKeys::default()
        },
        ..CrewInput::default()
    };
    for off in [true, false] {
        let mut ui = ui();
        let mut hud = CrewHud::new(1920, 1080, 1.0, 1.0, true, true);
        let model = CrewModel {
            can_issue: true,
            hud_shown: true,
            command_key_off: off,
            ..CrewModel::default()
        };
        hud.update(&mut ui, &model, &input, &[]);
        assert_eq!(hud.command.open, !off);
    }
}

/// `net-voice.md` §7.3, §7.4: players on a server show when they speak and can be muted.
#[test]
fn players_speak_and_are_muted_in_the_crew_list() {
    let mut ui = ui();
    let mut hud = CrewHud::new(1920, 1080, 1.0, 1.0, true, true);
    let player = |id, menu: Option<&str>| MemberModel {
        voice: Some(voice::MemberVoice {
            muted: None,
            menu: menu.map(str::to_owned),
        }),
        ..member(id)
    };
    let model = CrewModel {
        controlled: Some(1),
        hud_shown: true,
        list_shown: true,
        members: vec![player(1, None), player(2, Some("Mute")), member(3)],
        ..CrewModel::default()
    };
    for id in 1..=3 {
        hud.list.add(id);
        hud.list.row_mut(id).expect("row").speaking = 1.0;
    }
    let quiet = CrewInput {
        dt: 0.25,
        ..CrewInput::default()
    };
    hud.update(&mut ui, &model, &quiet, &[]);
    let levels: Vec<f32> = hud.list.rows.iter().map(|r| r.speaking).collect();
    assert_eq!(levels, [0.75, 0.75, 0.0], "a bot never shows the icon");

    // A right click beside the order icons, on the name.
    let right_click = |hud: &CrewHud, row: usize| {
        let r = hud.list.row_rect(&hud.list_layout(), row, hud.layout.p);
        let name = hud.row_layout().name;
        CrewInput {
            mouse: [(r.x + name.x + 3) as f32, r.center()[1] as f32],
            secondary_clicked: true,
            ..CrewInput::default()
        }
    };
    for (row, opens) in [(0, false), (2, false), (1, true)] {
        let input = right_click(&hud, row);
        ui.input(&crate::input::InputEvent::PointerMoved(input.mouse));
        hud.update(&mut ui, &model, &input, &[]);
        assert_eq!(ui.context_menu_open(), opens, "row {row}");
    }
    // A click now belongs to the menu, not to the row below it.
    let click = CrewInput {
        primary_down: true,
        primary_clicked: true,
        secondary_clicked: false,
        ..right_click(&hud, 1)
    };
    let out = hud.update(&mut ui, &model, &click, &[]);
    assert_eq!((out.actions, out.mouse_on_ui), (Vec::new(), true));
    let menu = hud.player_menu.expect("still open");
    let chosen = [UiEvent::MenuChosen(menu.node(), 0)];
    let out = hud.update(&mut ui, &model, &quiet, &chosen);
    let mute = CrewAction::Mute {
        character: 2,
        muted: true,
    };
    assert_eq!(out.actions, [mute]);
}

/// `chat.md` §10.4.
#[test]
fn who_speaks_has_one_bubble_that_follows_them() {
    let mut b = Bubbles::default();
    let blue = Color::rgba(0, 0, 255, 255);
    b.show_textless(7, Color::WHITE, 1.25, [10.0, 200.0]);
    b.update(0.5, &|_| Some([20.0, 200.0]));
    b.show_textless(7, blue, 1.25, [20.0, 200.0]);
    assert_eq!(b.textless.len(), 1);
    let t = b.textless[0];
    assert_eq!((t.color, t.lifetime), (blue, 1.25));
    assert_eq!((t.previous[0], t.position), (10.0, [20.0, 183.0]));
    b.update(1.0, &|_| Some([20.0, 200.0]));
    b.show_textless(7, blue, 0.1, [20.0, 200.0]);
    assert!(
        (b.textless[0].lifetime - 0.25).abs() < 1e-6,
        "never shorter"
    );
    b.update(0.1, &|_| None);
    assert!(b.textless.is_empty(), "gone with its character");
}
