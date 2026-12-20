// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Layout and binding tests of the machine interfaces without install data.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use super::*;
use crate::style::StyleRegistry;

fn hud() -> MachineHud {
    let res = UiResources {
        styles: Arc::new(StyleRegistry::build(&[])),
        fonts: Arc::new(HashMap::new()),
        install_root: Arc::from(Path::new("/nonexistent")),
        language: "English".into(),
        hud_scale: 1.0,
        inventory_scale: 1.0,
        text_scale: 1.0,
    };
    MachineHud::new(res, (1920, 1080)).expect("hud")
}

struct NoTexts;

impl HudTexts for NoTexts {
    fn text(&self, _tag: &str) -> Option<String> {
        None
    }
}

fn frame(xml: &str) -> GuiFrameDef {
    let doc = abyssal_xml::Document::parse(xml).expect("xml");
    GuiFrameDef::parse(&doc.root).expect("frame")
}

fn model(kind: PanelKind, frame_xml: &str, props: HudProps) -> MachineModel {
    MachineModel {
        item: 7,
        title: String::new(),
        panels: vec![PanelModel {
            component: 0,
            frame: frame(frame_xml),
            props,
            kind,
        }],
        hud_area: Rect::new(0, 61, 1920, 908),
        disallowed: Vec::new(),
        language: "English".into(),
        texts: FrameTexts::default(),
    }
}

fn rects(h: &MachineHud) -> HashMap<String, Rect> {
    h.debug_rects().into_iter().collect()
}

fn near(a: Rect, b: Rect) -> bool {
    (a.x - b.x).abs() <= 2
        && (a.y - b.y).abs() <= 2
        && (a.w - b.w).abs() <= 2
        && (a.h - b.h).abs() <= 2
}

const REACTOR_FRAME: &str = r#"<GuiFrame relativesize="0.5,0.45" minsize="700,350" maxsize="2688,1166" anchor="Center" relativeoffset="0.1,0" style="ItemUI" />"#;

#[test]
fn reactor_rectangles_at_1080p() {
    let mut h = hud();
    let m = model(
        PanelKind::Reactor(Box::new(ReactorModel {
            fuel_inventory: Some(InvKey(3)),
            ..ReactorModel::default()
        })),
        REACTOR_FRAME,
        HudProps::default(),
    );
    let out = h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let r = rects(&h);
    // §5.4, exact rows.
    assert_eq!(r["frame"], Rect::new(672, 297, 960, 486));
    assert_eq!(r["padded"], Rect::new(697, 328, 910, 430));
    assert_eq!(r["help"], Rect::new(1605, 302, 22, 22));
    assert_eq!(r["drag_icon"], Rect::new(672, 304, 960, 14));
    assert_eq!(r["settings"], Rect::new(677, 302, 22, 22));
    assert_eq!(
        h.embedded(),
        vec![(InvKey(3), Rect::new(582, 328, 46, 308))]
    );
    // Derived ±1 rows (layout groups).
    let expect = [
        ("fission_slider", Rect::new(697, 617, 244, 30)),
        ("turbine_slider", Rect::new(946, 617, 244, 30)),
        ("fission_meter", Rect::new(697, 466, 244, 145)),
        ("turbine_meter", Rect::new(946, 466, 244, 145)),
        ("graph", Rect::new(1280, 471, 309, 238)),
        ("boost_up", Rect::new(1218, 424, 38, 38)),
        ("temp_meter", Rect::new(1218, 465, 38, 251)),
        ("boost_down", Rect::new(1218, 718, 38, 38)),
    ];
    for (name, want) in expect {
        assert!(near(r[name], want), "{name}: {:?} vs {want:?}", r[name]);
    }
    // The reactor is kept active every HUD update.
    assert!(
        out.actions
            .contains(&MachineAction::Reactor(7, ReactorAction::KeepActive))
    );
}

#[test]
fn reactor_lights_and_buttons() {
    let mut m = ReactorModel {
        power_on: true,
        temperature: 95.0,
        optimal_temperature: [40.0, 60.0],
        allowed_temperature: [30.0, 70.0],
        output: 2000.0,
        load: 1000.0,
        fission_rate: 50.0,
        previous_fuel: 20.0,
        meltdown_delay: 120.0,
        condition: 100.0,
        ..ReactorModel::default()
    };
    let on = reactor::ReactorLights::compute(&m, true);
    assert!(on.critical_heat && on.critical_output && !on.critical_low);
    // Overheating, high output, low fuel; not fuel-out (20 ≥ 0.5).
    assert_eq!(
        on.buttons,
        [false, false, true, false, true, true, false, false]
    );
    let off_phase = reactor::ReactorLights::compute(&m, false);
    assert!(!off_phase.critical_heat && off_phase.buttons == [false; 8]);
    // Meltdown lights steadily past half the delay; SCRAM when off and hot.
    m.meltdown_timer = 61.0;
    m.power_on = false;
    let l = reactor::ReactorLights::compute(&m, false);
    assert!(l.buttons[3] && l.buttons[7]);
}

#[test]
fn reactor_sliders_map_to_targets() {
    let mut h = hud();
    let m = model(
        PanelKind::Reactor(Box::new(ReactorModel {
            power_on: true,
            ..ReactorModel::default()
        })),
        REACTOR_FRAME,
        HudProps::default(),
    );
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let slider = rects(&h)["fission_slider"];
    // Drag the fission slider's bar to the right end.
    let y = (slider.y + slider.h / 2) as f32;
    let x0 = (slider.x + 5) as f32;
    let steps = [
        (InputEvent::PointerMoved([x0, y]), false),
        (
            InputEvent::Button {
                button: crate::input::MouseButton::Left,
                pressed: true,
            },
            true,
        ),
        (
            InputEvent::PointerMoved([(slider.right() - 2) as f32, y]),
            true,
        ),
    ];
    let mut actions = Vec::new();
    for (ev, held) in steps {
        h.event(&ev);
        let input = MachineInput {
            mouse: [x0, y],
            primary_held: held,
            ..MachineInput::default()
        };
        actions.extend(h.update(&input, Some(&m), &NoTexts).actions);
    }
    assert!(
        actions.iter().any(|a| matches!(a,
            MachineAction::Reactor(7, ReactorAction::SetFission(v)) if *v > 99.0)),
        "{actions:?}"
    );
}

#[test]
fn pump_frame_and_battery_overlap_layout() {
    let mut h = hud();
    let m = model(
        PanelKind::Pump(PumpModel::default()),
        r#"<GuiFrame relativesize="0.25,0.2" minsize="420,220" anchor="Center" style="ItemUI"/>"#,
        HudProps::default(),
    );
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let r = rects(&h);
    assert_eq!(r["frame"], Rect::new(720, 430, 480, 220));
    assert_eq!(r["drag_icon"], Rect::new(720, 437, 480, 14));
    assert_eq!(r["settings"], Rect::new(725, 435, 22, 22));
}

#[test]
fn dragging_moves_the_frame_and_keeps_the_offset() {
    let mut h = hud();
    let m = model(
        PanelKind::Pump(PumpModel::default()),
        r#"<GuiFrame relativesize="0.25,0.2" minsize="420,220" anchor="Center" style="ItemUI"/>"#,
        HudProps::default(),
    );
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let start = [730.0, 640.0];
    let frames = [
        (start, true, true),
        ([1030.0, 640.0], true, false),
        ([1030.0, 640.0], false, false),
    ];
    for (mouse, held, down) in frames {
        h.event(&InputEvent::PointerMoved(mouse));
        let input = MachineInput {
            mouse,
            primary_held: held,
            primary_down: down,
            ..MachineInput::default()
        };
        h.update(&input, Some(&m), &NoTexts);
    }
    assert_eq!(rects(&h)["frame"].x, 1020);
    // Rebuilt (re-selected): the saved offset is kept.
    h.update(&MachineInput::default(), None, &NoTexts);
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    assert_eq!(rects(&h)["frame"].x, 1020);
}

#[test]
fn closing_by_a_press_outside() {
    let mut h = hud();
    let m = model(
        PanelKind::Engine(EngineModel {
            min_thrust: -100.0,
            ..EngineModel::default()
        }),
        r#"<GuiFrame relativesize="0.2,0.18" minsize="450,200" anchor="Center" style="ItemUI"/>"#,
        HudProps::default(),
    );
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    assert_eq!(rects(&h)["frame"], Rect::new(735, 440, 450, 200));
    h.event(&InputEvent::PointerMoved([100.0, 100.0]));
    let out = h.update(
        &MachineInput {
            mouse: [100.0, 100.0],
            primary_down: true,
            primary_held: true,
            ..MachineInput::default()
        },
        Some(&m),
        &NoTexts,
    );
    assert!(out.close);
    let out = h.update(
        &MachineInput {
            escape: true,
            mouse: [960.0, 540.0],
            ..MachineInput::default()
        },
        Some(&m),
        &NoTexts,
    );
    assert!(out.close);
}

fn recipe(hash: u32, categories: u32) -> RecipeView {
    RecipeView {
        hash,
        label: format!("r{hash}"),
        name: format!("r{hash}"),
        description: String::new(),
        target: format!("t{hash}"),
        icon: None,
        icon_color: Color::WHITE,
        categories,
        requires_recipe: false,
        hide_if_no_recipe: false,
        hide_for_non_traitors: false,
        skills: Vec::new(),
        skill_sum: 0.0,
        price: 0,
        money: 0,
        base_time: 10.0,
        requirements: Vec::new(),
        max_amount: 8,
        amount: 1,
    }
}

fn fabricator_model() -> FabricatorModel {
    let recipes = vec![recipe(1, 1 << 2), recipe(2, 1 << 3), recipe(3, 1 << 7)];
    FabricatorModel {
        states: vec![RecipeState::default(); recipes.len()],
        recipes: Arc::new(recipes),
        show_sort: true,
        show_available_only: true,
        show_categories: true,
        create_text: "Create".into(),
        limit_text: "Sold out".into(),
        state: FabState::Stopped,
        running: None,
        progress: 0.0,
        remaining: 0.0,
        amount_remaining: 0,
        input: Some(InvKey(1)),
        input_capacity: 5,
        output: Some(InvKey(2)),
        output_has_items: false,
        input_items: vec![None; 5],
        input_tags: vec![Vec::new(); 5],
        input_counts: vec![0; 5],
        output_fits: vec![true; 3],
        available: Vec::new(),
        traitor: false,
        viewer: Some(1),
    }
}

#[test]
fn fabricator_layout_at_1080p() {
    let mut h = hud();
    let m = model(
        PanelKind::Fabricator(Box::new(fabricator_model())),
        r#"<GuiFrame relativesize="0.4,0.6" style="ItemUI" anchor="Center" />"#,
        HudProps::default(),
    );
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let r = rects(&h);
    for (k, v) in &r {
        eprintln!("{k}: {v:?}");
    }
    // fabricators.md §8.9.
    assert_eq!(r["frame"], Rect::new(576, 216, 768, 648));
    assert!(
        near(r["padded"], Rect::new(596, 249, 729, 583)),
        "{:?}",
        r["padded"]
    );
    assert!(
        near(r["inner"], Rect::new(596, 278, 729, 553)),
        "{:?}",
        r["inner"]
    );
    assert!(
        (r["main"].x - 637).abs() <= 3 && (r["main"].w - 688).abs() <= 3,
        "{:?}",
        r["main"]
    );
}

#[test]
fn fabricator_row_click_selects_and_start_asks_to_fabricate() {
    let mut h = hud();
    let mut fm = fabricator_model();
    fm.states[0].can = true;
    let m = model(
        PanelKind::Fabricator(Box::new(fm)),
        r#"<GuiFrame relativesize="0.4,0.6" style="ItemUI" anchor="Center" />"#,
        HudProps::default(),
    );
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let list = rects(&h)["list"];
    let click = |h: &mut MachineHud, x: f32, y: f32| {
        let mut actions = Vec::new();
        for (ev, held, down) in [
            (InputEvent::PointerMoved([x, y]), false, false),
            (
                InputEvent::Button {
                    button: crate::input::MouseButton::Left,
                    pressed: true,
                },
                true,
                true,
            ),
            (
                InputEvent::Button {
                    button: crate::input::MouseButton::Left,
                    pressed: false,
                },
                false,
                false,
            ),
        ] {
            h.event(&ev);
            let input = MachineInput {
                mouse: [x, y],
                primary_held: held,
                primary_down: down,
                ..MachineInput::default()
            };
            let out = h.update(&input, Some(&m), &NoTexts);
            assert!(!out.close, "closed by a click inside");
            actions.extend(out.actions);
        }
        actions
    };
    // The first row (after the first category label).
    let y = (list.y + 40 + 20) as f32;
    click(&mut h, (list.x + 20) as f32, y);
    let start = rects(&h)["start"];
    let actions = click(
        &mut h,
        (start.x + start.w / 2) as f32,
        (start.y + start.h / 2) as f32,
    );
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, MachineAction::StartFabrication { .. })),
        "{actions:?}"
    );
}

fn monitor_model() -> MonitorModel {
    MonitorModel {
        powered: true,
        in_sub: true,
        enable: [true; 3],
        show_hull_integrity: true,
        borders: [0.0, 0.0, 4662.0, 1236.0],
        ..MonitorModel::default()
    }
}

#[test]
fn status_monitor_rectangles_at_1080p() {
    // status-monitor.md §5.3, default layout.
    let mut h = hud();
    let m = model(
        PanelKind::Monitor(Box::new(monitor_model())),
        r#"<GuiFrame relativesize="0.5,0.5" anchor="Center" style="ItemUI"/>"#,
        HudProps::default(),
    );
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let r = rects(&h);
    assert_eq!(r["frame"], Rect::new(480, 270, 960, 540));
    assert_eq!(r["row"], Rect::new(505, 298, 455, 40));
    assert_eq!(r["hull_button"], Rect::new(505, 298, 113, 40));
    assert_eq!(r["electrical_button"].x, 618);
    assert_eq!(r["finder_button"].x, 731);
    assert_eq!(r["bottom"], Rect::new(733, 742, 455, 40));
    assert_eq!(r["map"], Rect::new(505, 338, 910, 404));
    assert_eq!(r["back"], Rect::new(505, 341, 910, 404));
    assert_eq!(r["front"], Rect::new(505, 341, 910, 404));
    assert_eq!(r["search_row"], Rect::new(619, 742, 682, 40));
    assert_eq!(r["search"], Rect::new(619, 742, 682, 40));
}

#[test]
fn status_monitor_alternative_layout_rectangles() {
    // §5.3 alternative layout (Humpback, with the nav terminal).
    let mut h = hud();
    let m = model(
        PanelKind::Monitor(Box::new(monitor_model())),
        r#"<GuiFrame relativesize="0.2725,0.3" anchor="CenterLeft" pivot="BottomLeft" relativeoffset="0.1,-0.001" style="ItemUI"/>"#,
        HudProps::default(),
    );
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let r = rects(&h);
    assert_eq!(r["frame"], Rect::new(192, 215, 523, 324));
    assert_eq!(r["hull_button"], Rect::new(217, 243, 59, 40));
    assert_eq!(r["bottom"], Rect::new(335, 471, 236, 40));
    assert_eq!(r["map"], Rect::new(217, 283, 473, 188));
    assert_eq!(r["back"], Rect::new(217, 286, 473, 188));
}
