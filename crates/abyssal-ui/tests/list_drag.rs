// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! List box selection modes, dragging and moving a drag to another list
//! (`docs/specs/gui-layout.md` §6, §10.7.1, §10.7.2), with style-less
//! frames as items (no install needed).

use abyssal_core::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use abyssal_ui::{
    DragMode, Layout, NodeId, SelectMode, StyleRef, StyleRegistry, Ui, UiEvent, UiResources,
};
use abyssal_ui::{InputEvent, Modifiers, MouseButton};

fn ui() -> Ui {
    let resources = UiResources {
        styles: Arc::new(StyleRegistry::build(&[])),
        fonts: Arc::new(HashMap::default()),
        install_root: Arc::from(Path::new("/nonexistent")),
        language: "English".into(),
        hud_scale: 1.0,
        inventory_scale: 1.0,
        text_scale: 1.0,
    };
    Ui::new(resources, (1000, 1000)).expect("ui")
}

/// A list of `n` items, 100 px apart, filling a 200×1000 box at `x`.
fn list(ui: &mut Ui, x: i32, n: usize) -> (NodeId, Vec<NodeId>) {
    let canvas = ui.canvas();
    let l = ui.list_box(
        Some(canvas),
        Layout::abs(200, 1000).offset(x, 0),
        StyleRef::None,
    );
    ui.set_list_select_mode(l, SelectMode::RequireShift);
    ui.set_list_drag(l, DragMode::OutsideBox, true, None, None);
    let content = ui.list_content(l);
    let items = (0..n)
        .map(|_| ui.frame(Some(content), Layout::abs(200, 100), StyleRef::None))
        .collect();
    ui.update(0.016);
    (l, items)
}

fn step(ui: &mut Ui, events: &[InputEvent]) -> Vec<UiEvent> {
    for e in events {
        ui.input(e);
    }
    ui.update(0.016)
}

fn moved(x: f32, y: f32) -> InputEvent {
    InputEvent::PointerMoved([x, y])
}

fn button(pressed: bool) -> InputEvent {
    InputEvent::Button {
        button: MouseButton::Left,
        pressed,
    }
}

fn click(ui: &mut Ui, x: f32, y: f32) -> Vec<UiEvent> {
    step(ui, &[moved(x, y)]);
    step(ui, &[button(true)]);
    step(ui, &[button(false)])
}

#[test]
fn plain_click_selects_one_ctrl_toggles_shift_ranges() {
    let mut ui = ui();
    let (l, items) = list(&mut ui, 0, 5);
    click(&mut ui, 50.0, 150.0);
    assert_eq!(ui.list_selection(l), vec![items[1]]);
    step(
        &mut ui,
        &[InputEvent::Modifiers(Modifiers {
            ctrl: true,
            ..Modifiers::default()
        })],
    );
    click(&mut ui, 50.0, 350.0);
    assert_eq!(ui.list_selection(l), vec![items[1], items[3]]);
    step(
        &mut ui,
        &[InputEvent::Modifiers(Modifiers {
            shift: true,
            ..Modifiers::default()
        })],
    );
    click(&mut ui, 50.0, 450.0);
    // Range from the anchor (first entry) to the clicked item.
    assert_eq!(
        ui.list_selection(l),
        vec![items[1], items[2], items[3], items[4]]
    );
}

/// A box above this interface took the press; the release alone comes down
/// here, where the mouse was last seen on a button.
#[test]
fn a_release_without_its_press_is_no_click() {
    let mut ui = ui();
    let canvas = ui.canvas();
    let b = ui.button(
        Some(canvas),
        Layout::abs(100, 40),
        "",
        abyssal_ui::Alignment::CENTER,
        StyleRef::None,
    );
    ui.update(0.016);
    let clicked = |events: &[UiEvent]| events.contains(&UiEvent::Clicked(b));
    step(&mut ui, &[moved(50.0, 20.0), button(true)]);
    assert!(clicked(&step(&mut ui, &[button(false)])));
    assert!(!clicked(&step(&mut ui, &[button(false)])));
    assert!(!clicked(&step(&mut ui, &[])));
    // Both within one frame count.
    assert!(clicked(&step(&mut ui, &[button(true), button(false)])));
}

#[test]
fn dragging_reorders_within_the_list() {
    let mut ui = ui();
    let (l, items) = list(&mut ui, 0, 4);
    step(&mut ui, &[moved(50.0, 50.0)]);
    step(&mut ui, &[button(true)]);
    assert_eq!(ui.list_dragged(l), Some(items[0]));
    // Mouse two slots further down.
    for y in [120.0, 260.0, 260.0] {
        step(&mut ui, &[moved(50.0, y)]);
    }
    let events = step(&mut ui, &[button(false)]);
    assert!(events.contains(&UiEvent::Reordered(l)));
    assert_eq!(ui.list_dragged(l), None);
    assert_eq!(
        ui.list_items(l),
        vec![items[1], items[2], items[0], items[3]]
    );
}

#[test]
fn a_drag_moves_to_another_list() {
    let mut ui = ui();
    let (a, a_items) = list(&mut ui, 0, 3);
    let (b, b_items) = list(&mut ui, 500, 2);
    step(&mut ui, &[moved(50.0, 50.0)]);
    step(&mut ui, &[button(true)]);
    step(&mut ui, &[moved(550.0, 50.0)]);
    ui.hand_over_list_drag(a, b);
    assert_eq!(ui.list_dragged(a), None);
    assert_eq!(ui.list_dragged(b), Some(a_items[0]));
    assert_eq!(ui.list_items(a), vec![a_items[1], a_items[2]]);
    step(&mut ui, &[moved(550.0, 40.0)]);
    step(&mut ui, &[moved(550.0, 40.0)]);
    step(&mut ui, &[button(false)]);
    // Dropped at the top of B.
    assert_eq!(ui.list_items(b), vec![a_items[0], b_items[0], b_items[1]]);
    assert_eq!(ui.list_selection(b), vec![a_items[0]]);
}

#[test]
fn second_click_in_time_is_a_double_click() {
    let mut ui = ui();
    let _ = list(&mut ui, 0, 2);
    let first = click(&mut ui, 50.0, 50.0);
    assert!(
        first
            .iter()
            .any(|e| matches!(e, UiEvent::MouseClicked { double: false, .. }))
    );
    let second = click(&mut ui, 52.0, 50.0);
    assert!(
        second
            .iter()
            .any(|e| matches!(e, UiEvent::MouseClicked { double: true, .. }))
    );
}
