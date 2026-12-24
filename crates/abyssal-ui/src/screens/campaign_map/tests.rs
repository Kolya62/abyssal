// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The map screen with hand-written fixtures: opening and closing,
//! choosing a destination, ticking missions, the limit, Start and its
//! questions, hovering and the cursor. Texts are checked on the install
//! (`crates/abyssal/src/view/campaign_map_tests.rs`).

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};

use abyssal_content::campaign_map::MapLook;

use super::*;
use crate::style::{CursorKind, StyleRegistry, StyleSource};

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
  <GUIFrame color="255,255,255,255"/>
  <GUIButton color="255,255,255,255"/>
  <GUIButtonLarge color="255,255,255,255"><Size height="45"/></GUIButtonLarge>
  <GUITickBox color="200,200,200,200"><Size height="30"/></GUITickBox>
  <GUIToolTip color="255,255,255,255"/>
  <GUIMessageBox color="0,0,0,128"><GUIFrame color="255,255,255,255"/></GUIMessageBox>
</style>"#;

fn screen_of(size: (u32, u32)) -> CampaignMapScreen {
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
    let content = CampaignMapContent {
        look: MapLook {
            zoom: [1.0, 1.4],
            icon_size: 50.0,
            ..MapLook::default()
        },
        ..CampaignMapContent::default()
    };
    let keys = ["A", "D", "W", "S"].map(str::to_owned);
    CampaignMapScreen::new(res, size, Arc::new(content), keys).expect("screen")
}

fn screen() -> CampaignMapScreen {
    screen_of((1920, 1080))
}

/// The party at 0; 1 and 2 (locked) beside it, 3 behind 1.
fn model() -> MapModel {
    let l = |name: &str, x: f32, y: f32| LocationModel {
        name: name.to_owned(),
        position: [x, y],
        discovered: true,
        visited: true,
        ..LocationModel::default()
    };
    let c = |a, b, locked| ConnectionModel {
        ends: [a, b],
        locked,
        has_level: true,
        ..ConnectionModel::default()
    };
    MapModel {
        revision: 1,
        size: [4000.0, 1200.0],
        columns: vec![String::new(); 8],
        locations: vec![
            l("Home", 2000.0, 600.0),
            l("Near", 2200.0, 600.0),
            l("Gate", 1800.0, 600.0),
            l("Far", 2400.0, 700.0),
        ],
        connections: vec![c(0, 1, false), c(0, 2, true), c(1, 3, false)],
        start: Some(0),
        displayed: Some(0),
        current: Some(0),
        can_start: true,
        ..MapModel::default()
    }
}

fn mission(index: usize, ticked: bool) -> MissionRow {
    MissionRow {
        id: (0, index),
        name: format!("Mission {index}"),
        ticked: Some(ticked),
        difficulty: 2,
        texts: vec!["reward".into(), "description".into()],
        ..MissionRow::default()
    }
}

/// The model with location 1 chosen and three missions, one ticked.
fn chosen() -> MapModel {
    let inside = MissionRow {
        id: (1, 0),
        name: "Inside".into(),
        next_location: true,
        ..MissionRow::default()
    };
    MapModel {
        revision: 2,
        selected: Some(1),
        selected_connection: Some(0),
        panel: PanelModel {
            missions: vec![
                mission(0, true),
                mission(1, false),
                mission(2, false),
                inside,
            ],
            count: 1,
            max: 2,
            ..PanelModel::default()
        },
        ..model()
    }
}

/// A frame as the client runs it.
fn frame(s: &mut CampaignMapScreen, m: &MapModel) -> MapOutput {
    let out = s.update(0.016, m, &Keys);
    let mut list = UiDrawList::new((1920, 1080));
    s.draw(&mut list, m, &Keys);
    s.draw_cursor(&mut list);
    out
}

/// Opens the map and lets the first zoom settle.
fn opened(m: &MapModel) -> CampaignMapScreen {
    let mut s = screen();
    s.open(false);
    for _ in 0..120 {
        frame(&mut s, m);
    }
    s
}

fn press(button: MouseButton, pressed: bool) -> InputEvent {
    InputEvent::Button { button, pressed }
}

fn click(s: &mut CampaignMapScreen, m: &MapModel, at: [f32; 2]) -> MapOutput {
    s.event(&InputEvent::PointerMoved(at));
    let mut out = frame(s, m);
    for down in [true, false] {
        s.event(&press(MouseButton::Left, down));
        let o = frame(s, m);
        out.actions.extend(o.actions);
        out.sounds.extend(o.sounds);
    }
    out
}

fn centre(r: Rect) -> [f32; 2] {
    r.center().map(|v| v as f32)
}

fn on_screen(s: &CampaignMapScreen, m: &MapModel, location: usize) -> [f32; 2] {
    let area = s.ui.rect(s.built.as_ref().unwrap().map);
    let view = s.view.as_ref().unwrap();
    view.screen(area, m.locations[location].position)
}

fn panel(s: &CampaignMapScreen) -> &Panel {
    &s.built.as_ref().unwrap().panel.as_ref().unwrap().1
}

fn escape(s: &mut CampaignMapScreen) {
    s.event(&InputEvent::Key {
        key: Key::Escape,
        pressed: true,
        repeat: false,
        code: Some("Escape".into()),
    });
}

#[test]
fn the_tab_and_the_panel_have_their_sizes() {
    // §1, §2 at GUI scale 1 (the fixture has no `ItemUI` frame to cap the
    // margin).
    let s = opened(&chosen());
    let b = s.built.as_ref().unwrap();
    assert_eq!(s.ui.rect(b.map), Rect::new(121, 82, 1678, 916));
    let p = s.ui.rect(b.panel_frame);
    assert_eq!((p.w, p.h), (587, 687));
    assert_eq!(p.right(), 1799 - 10);
    assert!(s.ui.is_visible(b.panel_frame));
    // The panel's parts stay inside it and do not overlap.
    let panel = panel(&s);
    let (list, start) = (s.ui.rect(panel.list), s.ui.rect(panel.start));
    assert!(
        list.y > p.y && list.bottom() <= start.y,
        "{list:?} {start:?}"
    );
    assert!(start.bottom() <= p.bottom() && start.right() <= p.right());
    // Without a destination there is no panel.
    let s = opened(&model());
    let b = s.built.as_ref().unwrap();
    assert!(!s.ui.is_visible(b.panel_frame) && b.panel.is_none());
}

#[test]
fn a_click_on_a_neighbour_selects_it() {
    let m = model();
    let mut s = opened(&m);
    let at = on_screen(&s, &m, 1);
    assert_eq!(click(&mut s, &m, at).actions, [MapAction::Select(Some(1))]);
    // Not the party's location, one further away, or the empty map.
    for i in [0, 3] {
        let at = on_screen(&s, &m, i);
        assert!(click(&mut s, &m, at).actions.is_empty(), "{i}");
    }
    let at = on_screen(&s, &m, 1);
    assert!(click(&mut s, &m, [at[0], at[1] - 200.0]).actions.is_empty());
    // The one that is selected already.
    let m = chosen();
    let mut s = opened(&m);
    let at = on_screen(&s, &m, 1);
    assert!(click(&mut s, &m, at).actions.is_empty());
}

/// §3.3 step 13: after the console command a double click takes the party
/// to any location that is shown, with Alt into its level; a click beside
/// them clears the destination.
#[test]
fn a_double_click_teleports_when_allowed() {
    let mut m = model();
    let to = 1;
    for (allowed, alt) in [(false, false), (true, false), (true, true)] {
        m.teleport = allowed;
        let mut s = opened(&m);
        let at = on_screen(&s, &m, to);
        let key = |pressed| InputEvent::Key {
            key: Key::Other(String::new()),
            pressed,
            repeat: false,
            code: Some("LeftAlt".to_owned()),
        };
        if alt {
            s.event(&key(true));
        }
        let mut actions = click(&mut s, &m, at).actions;
        assert!(
            !actions
                .iter()
                .any(|a| matches!(a, MapAction::Teleport { .. }))
        );
        actions = click(&mut s, &m, at).actions;
        let jump = MapAction::Teleport { to, load: alt };
        assert_eq!(actions.contains(&jump), allowed, "{actions:?}");
        // Beside everything.
        let area = s.ui.rect(s.built.as_ref().expect("built").map);
        let corner = [area.x as f32 + 3.0, area.y as f32 + 3.0];
        let out = click(&mut s, &m, corner);
        assert_eq!(out.actions.contains(&MapAction::Select(None)), allowed);
    }
}

#[test]
fn a_locked_connection_only_explains_itself() {
    let m = model();
    let mut s = opened(&m);
    let at = on_screen(&s, &m, 2);
    assert!(click(&mut s, &m, at).actions.is_empty());
    assert!(s.asking());
    // The box takes the clicks; its button closes it.
    let near = on_screen(&s, &m, 1);
    assert!(click(&mut s, &m, near).actions.is_empty());
    let ok = s.question.as_ref().unwrap().1.buttons()[0];
    let r = s.ui.rect(ok);
    let out = click(&mut s, &m, centre(r));
    assert!(out.actions.is_empty() && !s.asking());
    assert_eq!(out.sounds, [UiSound::Select]);
    assert!(s.is_open());
}

#[test]
fn missions_are_ticked_by_box_or_row() {
    let m = chosen();
    let mut s = opened(&m);
    let rows = panel(&s).rows.clone();
    assert_eq!(rows.len(), 4);
    let r = s.ui.rect(rows[1].tick.unwrap());
    let out = click(&mut s, &m, centre(r));
    assert_eq!(out.actions, [MapAction::Tick((0, 1), true)]);
    assert_eq!(out.sounds, [UiSound::TickBox]);
    // Anywhere else on the row: silent.
    let r = s.ui.rect(rows[0].frame);
    let at = [r.right() as f32 - 30.0, r.bottom() as f32 - 6.0];
    let out = click(&mut s, &m, at);
    assert_eq!(out.actions, [MapAction::Tick((0, 0), false)]);
    assert!(out.sounds.is_empty(), "{:?}", out.sounds);
    // A mission in the next location cannot be ticked.
    assert_eq!(rows[3].tick, None);
}

#[test]
fn at_the_limit_only_ticked_missions_react() {
    let mut m = chosen();
    m.panel.missions[1].ticked = Some(true);
    m.panel.full = true;
    let mut s = opened(&m);
    let rows = panel(&s).rows.clone();
    let ticks: Vec<bool> = rows
        .iter()
        .filter_map(|r| Some(s.ui.is_enabled(r.tick?)))
        .collect();
    assert_eq!(ticks, [true, true, false]);
    let r = s.ui.rect(rows[2].tick.unwrap());
    assert!(click(&mut s, &m, centre(r)).actions.is_empty());
    let r = s.ui.rect(rows[2].frame);
    let at = [r.right() as f32 - 30.0, r.bottom() as f32 - 6.0];
    assert!(click(&mut s, &m, at).actions.is_empty());
    let r = s.ui.rect(rows[1].tick.unwrap());
    assert_eq!(
        click(&mut s, &m, centre(r)).actions,
        [MapAction::Tick((0, 1), false)]
    );
}

#[test]
fn a_level_being_played_cannot_be_started() {
    let mut m = chosen();
    m.panel.playing = true;
    let mut s = opened(&m);
    let p = panel(&s).clone();
    assert!(!s.ui.is_visible(p.start));
    let r = s.ui.rect(p.rows[1].tick.unwrap());
    assert!(click(&mut s, &m, centre(r)).actions.is_empty());
}

#[test]
fn start_needs_someone_to_control() {
    let mut m = chosen();
    let mut s = opened(&m);
    let start = centre(s.ui.rect(panel(&s).start));
    let out = click(&mut s, &m, start);
    assert_eq!(out.actions, [MapAction::Start]);
    assert_eq!(out.sounds, [UiSound::Select]);
    m.can_start = false;
    frame(&mut s, &m);
    assert!(click(&mut s, &m, start).actions.is_empty());
}

#[test]
fn questions_answer_yes_or_no() {
    let m = chosen();
    let mut s = opened(&m);
    let words = || ["yes".to_owned(), "no".to_owned()];
    s.ask(7, "", "nomissionprompt", words());
    frame(&mut s, &m);
    let button = |s: &CampaignMapScreen, i: usize| {
        centre(s.ui.rect(s.question.as_ref().unwrap().1.buttons()[i]))
    };
    let at = button(&s, 1);
    assert!(click(&mut s, &m, at).actions.is_empty());
    assert!(!s.asking());
    s.ask(7, "", "nomissionprompt", words());
    frame(&mut s, &m);
    let at = button(&s, 0);
    assert_eq!(click(&mut s, &m, at).actions, [MapAction::Confirmed(7)]);
    // Escape means no and leaves the map open.
    s.ask(7, "", "nomissionprompt", words());
    escape(&mut s);
    assert!(frame(&mut s, &m).actions.is_empty());
    assert!(!s.asking() && s.is_open());
    // A question also works without the map (the fuel check).
    let mut s = screen();
    s.ask(3, "h", "t", words());
    assert!(s.blocks_input() && !s.is_open());
    frame(&mut s, &m);
    let at = button(&s, 0);
    assert_eq!(click(&mut s, &m, at).actions, [MapAction::Confirmed(3)]);
    assert!(!s.blocks_input());
}

#[test]
fn escape_and_the_secondary_button_close_the_map() {
    let m = model();
    let mut s = opened(&m);
    escape(&mut s);
    assert_eq!(frame(&mut s, &m).actions, [MapAction::Closed]);
    assert!(!s.blocks_input());
    let mut s = opened(&m);
    s.event(&press(MouseButton::Right, true));
    frame(&mut s, &m);
    s.event(&press(MouseButton::Right, false));
    assert_eq!(frame(&mut s, &m).actions, [MapAction::Closed]);
    // A map that must be used stays; Escape goes to the pause menu.
    let mut s = screen();
    s.open(true);
    frame(&mut s, &m);
    let key = InputEvent::Key {
        key: Key::Escape,
        pressed: true,
        repeat: false,
        code: None,
    };
    assert!(!s.captures(&key));
    escape(&mut s);
    assert!(frame(&mut s, &m).actions.is_empty() && s.is_forced());
    s.close();
    assert!(!s.is_forced());
}

#[test]
fn the_party_somewhere_new_discovers_it_once() {
    let mut m = model();
    m.displayed = Some(3);
    m.locations[3].discovered = false;
    let mut s = screen();
    s.open(false);
    assert_eq!(frame(&mut s, &m).actions, [MapAction::Discover(3)]);
    assert!(frame(&mut s, &m).actions.is_empty());
    // Arriving at the selected destination clears the selection.
    m.selected = Some(3);
    m.locations[3].discovered = true;
    assert_eq!(frame(&mut s, &m).actions, [MapAction::Select(None)]);
}

#[test]
fn hovering_shows_the_information_after_a_moment() {
    let m = model();
    let mut s = opened(&m);
    let at = on_screen(&s, &m, 1);
    s.event(&InputEvent::PointerMoved(at));
    for _ in 0..20 {
        frame(&mut s, &m);
    }
    assert_eq!(s.view.as_ref().unwrap().hovered, Some(1));
    assert!(s.overlay.is_none(), "0.3 s");
    for _ in 0..20 {
        frame(&mut s, &m);
    }
    let o = s.overlay.as_ref().expect("the box");
    assert_eq!(o.location, 1);
    let r = s.ui.rect(o.frame);
    // The map sways a little under the resting mouse.
    let near = |v: i32, m: f32| (v as f32 - m - 25.0).abs() < 8.0;
    assert!(near(r.x, at[0]) && near(r.y, at[1]), "{r:?} {at:?}");
    // It stays while the mouse moves onto it and goes with the mouse.
    s.event(&InputEvent::PointerMoved([at[0] + 40.0, r.y as f32 + 2.0]));
    for _ in 0..5 {
        frame(&mut s, &m);
    }
    assert!(s.overlay.is_some());
    s.event(&InputEvent::PointerMoved([at[0], at[1] - 200.0]));
    for _ in 0..3 {
        frame(&mut s, &m);
    }
    assert!(s.overlay.is_none());
}

#[test]
fn the_map_is_dragged_and_zoomed_only_under_the_mouse() {
    let m = chosen();
    let mut s = opened(&m);
    let offset = |s: &CampaignMapScreen| s.view.as_ref().unwrap().offset;
    let empty = on_screen(&s, &m, 2);
    let empty = [empty[0], empty[1] - 200.0];
    let before = offset(&s);
    s.event(&InputEvent::PointerMoved(empty));
    frame(&mut s, &m);
    s.event(&press(MouseButton::Left, true));
    frame(&mut s, &m);
    s.event(&InputEvent::PointerMoved([empty[0] + 50.0, empty[1]]));
    frame(&mut s, &m);
    let moved = offset(&s)[0] - before[0];
    let on = s.ui.mouse_on() == s.built.as_ref().map(|b| b.map);
    assert!(
        (moved - 50.0).abs() < 1.0,
        "{moved} on map {on}, {:?}",
        s.view
    );
    s.event(&press(MouseButton::Left, false));
    frame(&mut s, &m);
    // The wheel zooms here, but not over the panel.
    let target = |s: &CampaignMapScreen| s.view.as_ref().unwrap().target;
    s.event(&InputEvent::Wheel(1.0));
    frame(&mut s, &m);
    assert!((target(&s) - 1.24).abs() < 0.001);
    let p = s.ui.rect(s.built.as_ref().unwrap().panel_frame);
    s.event(&InputEvent::PointerMoved([
        p.x as f32 + 8.0,
        p.y as f32 + 8.0,
    ]));
    frame(&mut s, &m);
    s.event(&InputEvent::Wheel(1.0));
    frame(&mut s, &m);
    assert!((target(&s) - 1.24).abs() < 0.001);
    // Held movement keys pan; losing the focus releases them.
    let before = offset(&s);
    s.event(&InputEvent::Key {
        key: Key::Character("d".into()),
        pressed: true,
        repeat: false,
        code: Some("D".into()),
    });
    frame(&mut s, &m);
    let moved = offset(&s);
    assert!(moved[0] < before[0] - 5.0, "{before:?} {moved:?}");
    s.event(&InputEvent::Focused(false));
    frame(&mut s, &m);
    assert_eq!(offset(&s), moved);
}

#[test]
fn the_view_and_the_news_outlive_the_screen() {
    let m = model();
    let mut a = opened(&m);
    a.news.push(News::new("text".into(), Some(1)));
    frame(&mut a, &m);
    let state = a.state();
    let mut b = screen();
    b.set_state(state.clone());
    b.open(false);
    assert_eq!(b.state().news, state.news);
    frame(&mut b, &m);
    let zoom = b.view.as_ref().unwrap().zoom;
    assert!((zoom - 1.0).abs() < 0.01, "no zooming out again: {zoom}");
    // A move is shown when the map opens next.
    b.follow([(0, 1)]);
    frame(&mut b, &m);
    assert!(b.view.as_ref().unwrap().animating());
}

#[test]
fn the_party_marker_stands_above_or_on_the_way() {
    let mut m = model();
    assert_eq!(indicator(&m, 0, [2000.0, 600.0]), [2000.0, 635.0]);
    m.level = Some([0, 1]);
    assert_eq!(indicator(&m, 0, [2000.0, 600.0]), [2040.0, 600.0]);
    assert_eq!(indicator(&m, 1, [2200.0, 600.0]), [2160.0, 600.0]);
}

#[test]
fn a_smaller_window_rebuilds_the_tab() {
    let m = chosen();
    let mut s = opened(&m);
    s.ask(1, "", "text", ["yes".into(), "no".into()]);
    s.event(&InputEvent::Resized(1280, 720));
    frame(&mut s, &m);
    let b = s.built.as_ref().unwrap();
    let r = s.ui.rect(b.map);
    assert!(r.w < 1152 && r.right() < 1280 && r.bottom() < 720, "{r:?}");
    assert!(s.asking(), "the question stays");
}

/// The screen draws the cursor itself, last, wherever the mouse is, from
/// the first frame on.
#[test]
fn the_cursor_is_always_there() {
    let mut s = screen();
    // The pointer rested since before the map opened.
    s.track_pointer(&InputEvent::PointerMoved([700.0, 500.0]));
    s.open(false);
    for m in [model(), chosen()] {
        for _ in 0..3 {
            s.update(0.016, &m, &Keys);
            assert_eq!(s.ui.pointer(), Some([700.0, 500.0]));
        }
    }
    assert_eq!(s.ui.cursor_kind(), CursorKind::Default);
    let start = centre(s.ui.rect(panel(&s).start));
    s.event(&InputEvent::PointerMoved(start));
    frame(&mut s, &chosen());
    assert_eq!(s.ui.cursor_kind(), CursorKind::Hand);
}

/// The icon of a mission whose time ran out travels to the end of its way
/// and is gone there; one that never moved is gone at once (§5.6).
#[test]
fn icons_of_ended_missions_finish_their_way() {
    let mark = |ended| MissionMark {
        mission: "convoy".into(),
        locations: [0, 1],
        name: "Convoy".into(),
        destination: String::new(),
        icon: None,
        color: Color::WHITE,
        scale: 0.5,
        rotate: false,
        pulsate: false,
        moves_to: Some(1.0),
        arrives_in: None,
        ended,
    };
    let mut m = model();
    m.connections[0].missions = vec![mark(false)];
    m.revision += 1;
    let mut s = opened(&m);
    let run = |s: &mut CampaignMapScreen, m: &MapModel, seconds: u32| {
        for _ in 0..seconds * 60 {
            frame(s, m);
        }
    };
    let before = s.state().mission_icons[0].2;
    run(&mut s, &m, 2);
    let at = s.state().mission_icons[0].2;
    assert!(
        (at - before - 0.2).abs() < 0.01,
        "a tenth per second: {before} {at}"
    );
    m.connections[0].missions = vec![mark(true)];
    m.revision += 1;
    run(&mut s, &m, 1);
    assert_eq!(s.state().mission_icons.len(), 1, "still on its way");
    run(&mut s, &m, 8);
    assert!(s.state().mission_icons.is_empty(), "arrived");
    // Never seen before it ended: no icon at all.
    let mut s = opened(&m);
    run(&mut s, &m, 1);
    assert!(s.state().mission_icons.is_empty());
}

/// Two different things to do, one of them impossible now, and a message.
#[test]
fn a_choice_confirms_either_answer() {
    let m = model();
    let mut s = opened(&m);
    let ask = |s: &mut CampaignMapScreen, may: bool| {
        let answers = [(7, "leave".to_owned(), may), (8, "undock".to_owned(), true)];
        s.choose("what now", answers);
        frame(s, &m);
    };
    let button = |s: &CampaignMapScreen, i| s.answer_button(i).unwrap().map(|v| v as f32);
    for (i, id) in [(0, 7), (1, 8)] {
        ask(&mut s, true);
        assert!(s.asks(id));
        let at = button(&s, i);
        assert_eq!(click(&mut s, &m, at).actions, [MapAction::Confirmed(id)]);
        assert!(!s.asking());
    }
    ask(&mut s, false);
    let at = button(&s, 0);
    assert!(click(&mut s, &m, at).actions.is_empty());
    assert!(s.asking(), "a disabled button does nothing");
    s.withdraw(9);
    assert!(s.asking(), "that was not asked");
    s.withdraw(8);
    assert!(!s.asking());
    s.tell("news", "text", "OK".to_owned());
    frame(&mut s, &m);
    let at = button(&s, 0);
    assert!(click(&mut s, &m, at).actions.is_empty() && !s.asking());
}

/// The list of the shortcuts: nothing to take until a place is chosen, and
/// it gives way to a destination's panel.
#[test]
fn a_shortcut_is_chosen_from_the_list() {
    let way = |to: usize, own: bool| WayRow {
        to,
        name: format!("Place {to}"),
        distance: "1.5 km".into(),
        color: own.then_some(Color::WHITE),
        ..WayRow::default()
    };
    let m = MapModel {
        shortcuts: Some(vec![way(3, true), way(1, false)]),
        ..model()
    };
    let mut s = opened(&m);
    s.open_shortcuts(&m, None, &Keys);
    frame(&mut s, &m);
    let middle = |r: Option<Rect>| r.expect("a part").center().map(|v| v as f32);
    let [row, go, leave] = s.shortcut_list(1).expect("the list");
    assert!(click(&mut s, &m, middle(go)).actions.is_empty());
    click(&mut s, &m, middle(row));
    let done = click(&mut s, &m, middle(go)).actions;
    assert_eq!(done, [MapAction::Shortcut(1)]);
    click(&mut s, &m, middle(leave));
    assert!(s.shortcut_list(1).is_none());
    // Chosen on the map: it can be taken at once.
    s.open_shortcuts(&m, Some(3), &Keys);
    frame(&mut s, &m);
    let done = click(&mut s, &m, middle(go)).actions;
    assert_eq!(done, [MapAction::Shortcut(3)]);
    let other = MapModel {
        shortcuts: m.shortcuts.clone(),
        ..chosen()
    };
    frame(&mut s, &other);
    assert!(s.shortcut_list(1).is_none());
    // The first shortcut the crew has found leads nowhere yet.
    let m = MapModel {
        revision: 9,
        shortcuts: Some(Vec::new()),
        ..model()
    };
    frame(&mut s, &m);
    s.open_shortcuts(&m, None, &Keys);
    let [row, go, leave] = s.shortcut_list(1).expect("the list");
    assert!(row.is_none() && go.is_none());
    frame(&mut s, &m);
    click(&mut s, &m, middle(leave));
    assert!(s.shortcut_list(1).is_none());
}
