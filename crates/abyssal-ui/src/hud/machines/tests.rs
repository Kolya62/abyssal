// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Layout and binding tests of the machine interfaces without install data.

mod catalog;

use abyssal_core::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use super::*;
use crate::style::StyleRegistry;

fn hud() -> MachineHud {
    let res = UiResources {
        styles: Arc::new(StyleRegistry::build(&[])),
        fonts: Arc::new(HashMap::default()),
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
        in_use: None,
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

/// A press on a slot belongs to the inventory: the window stays (reported
/// from play 2026-12-22: it followed the mouse, so the item always fell back
/// into its own slot).
#[test]
fn a_press_on_a_slot_does_not_drag_the_window() {
    let mut h = hud();
    let m = model(
        PanelKind::Pump(PumpModel::default()),
        r#"<GuiFrame relativesize="0.25,0.2" minsize="420,220" anchor="Center" style="ItemUI"/>"#,
        HudProps::default(),
    );
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let before = rects(&h)["frame"];
    for (mouse, held, down) in [
        ([730.0, 640.0], true, true),
        ([1030.0, 640.0], true, false),
        ([1030.0, 640.0], false, false),
    ] {
        h.event(&InputEvent::PointerMoved(mouse));
        let input = MachineInput {
            mouse,
            primary_held: held,
            primary_down: down,
            on_inventory: true,
            ..MachineInput::default()
        };
        h.update(&input, Some(&m), &NoTexts);
    }
    assert_eq!(rects(&h)["frame"], before);
}

/// The expected results stand side by side inside the window, also after
/// more was put in (reported from play 2026-12-22: only the first one was
/// seen, the others were below the edge).
#[test]
fn deconstruction_results_stand_in_a_row() {
    let entry = |id: &str, amount| PreviewEntry {
        identifier: id.into(),
        amount,
        icon: None,
        color: Color::WHITE,
        tooltip: String::new(),
    };
    let mut d = DeconstructorModel {
        button_text: "Deconstruct".into(),
        info_text: String::new(),
        info_area_width: 0.0,
        simultaneous: false,
        active: false,
        progress: 0.0,
        powered: true,
        input: None,
        output: None,
        input_empty: false,
        non_deconstructable_slot: None,
        occupied: Vec::new(),
        button_enabled: true,
        show_output: true,
        preview: Vec::new(),
    };
    let mut h = hud();
    for n in [1, 3, 14] {
        d.preview = (0..n).map(|k| entry(&format!("m{k}"), 12)).collect();
        let m = model(
            PanelKind::Deconstructor(Box::new(d.clone())),
            r#"<GuiFrame relativesize="0.25,0.37" anchor="Center" style="ItemUI"/>"#,
            HudProps::default(),
        );
        for _ in 0..3 {
            h.update(&MachineInput::default(), Some(&m), &NoTexts);
        }
        let frame = rects(&h)["frame"];
        let Panel::Deconstructor(p) = &h.open[0].panel else {
            panic!("another panel");
        };
        let shown: Vec<Rect> = p.entry_rects(&h.ui);
        assert_eq!(shown.len(), n);
        for r in &shown {
            assert!(r.w > 0 && r.h > 0, "{r:?}");
            assert!(
                r.x >= frame.x && r.right() <= frame.right(),
                "{r:?} {frame:?}"
            );
            assert!(
                r.y >= frame.y && r.bottom() <= frame.bottom(),
                "{r:?} {frame:?}"
            );
            assert_eq!(r.y, shown[0].y);
        }
        assert!(
            shown.windows(2).all(|w| w[0].right() <= w[1].x + 1),
            "{shown:?}"
        );
    }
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

fn nav_terminal() -> MachineModel {
    let steering_frame = r#"<GuiFrame relativesize="0.55,0.59" anchor="Center" style="OuterGlow" color="0,0,0,0.8" relativeoffset="0.14,-0.05" draggable="false"/>"#;
    let sonar_frame = r#"<GuiFrame relativesize="0.55,0.59" anchor="Center" relativeoffset="0.14,-0.05" draggable="false"/>"#;
    let props = |layer| HudProps {
        allow_ui_overlap: true,
        hud_layer: layer,
        ..HudProps::default()
    };
    let mut m = model(
        PanelKind::Steering(Box::default()),
        steering_frame,
        props(-1),
    );
    m.panels[0].component = 1;
    m.panels.push(PanelModel {
        component: 2,
        frame: frame(sonar_frame),
        props: props(-2),
        kind: PanelKind::Sonar(Box::new(SonarModel {
            zoom: 1.0,
            range: 10_000.0,
            signal: 1.0,
            steering: Some(SteeringView::default()),
            ..SonarModel::default()
        })),
    });
    m
}

#[test]
fn nav_terminal_rectangles_at_1080p() {
    // machine-interfaces.md §6.8.
    let mut h = hud();
    let m = nav_terminal();
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let r = rects(&h);
    assert!(
        near(r["sonar_view"], Rect::new(700, 139, 694, 694)),
        "{:?}",
        r["sonar_view"]
    );
    assert!(
        near(r["sonar_box"], Rect::new(1382, 168, 348, 203)),
        "{:?}",
        r["sonar_box"]
    );
    assert!(
        near(r["sonar_switch"], Rect::new(1407, 199, 59, 69)),
        "{:?}",
        r["sonar_switch"]
    );
    assert!(
        near(r["passive_light"], Rect::new(1466, 206, 208, 24)),
        "{:?}",
        r["passive_light"]
    );
    assert!(
        near(r["active_light"], Rect::new(1466, 237, 208, 24)),
        "{:?}",
        r["active_light"]
    );
    assert!(
        near(r["zoom_slider"], Rect::new(1511, 280, 149, 24)),
        "{:?}",
        r["zoom_slider"]
    );
    assert!(
        near(r["directional_switch"], Rect::new(1407, 318, 89, 24)),
        "{:?}",
        r["directional_switch"]
    );
    assert!(
        near(r["steering_box"], Rect::new(1408, 372, 348, 229)),
        "{:?}",
        r["steering_box"]
    );
    assert!(
        near(r["steering_switch"], Rect::new(1433, 403, 59, 69)),
        "{:?}",
        r["steering_switch"]
    );
    assert!(
        near(r["manual_light"], Rect::new(1492, 410, 238, 24)),
        "{:?}",
        r["manual_light"]
    );
    assert!(
        near(r["maintain_radio"], Rect::new(1480, 475, 205, 30)),
        "{:?}",
        r["maintain_radio"]
    );
    assert!(
        near(r["status_box"], Rect::new(1382, 602, 348, 203)),
        "{:?}",
        r["status_box"]
    );
    assert!(
        near(r["docking_box"], Rect::new(1467, 633, 210, 203)),
        "{:?}",
        r["docking_box"]
    );
    assert!(
        near(r["dock_button"], Rect::new(1509, 674, 126, 121)),
        "{:?}",
        r["dock_button"]
    );
    assert!(
        near(r["nudge_up"], Rect::new(1523, 633, 98, 34)),
        "{:?}",
        r["nudge_up"]
    );
}

/// SN6: with `RightLayout` the view stands left as on a nav terminal, the
/// control box (its own size) top right.
#[test]
fn a_sonar_monitor_can_have_the_terminal_layout() {
    let mut h = hud();
    let m = model(
        PanelKind::Sonar(Box::new(SonarModel {
            zoom: 1.0,
            range: 10_000.0,
            signal: 1.0,
            right_layout: true,
            ..SonarModel::default()
        })),
        r#"<GuiFrame relativesize="0.6,0.60" anchor="Center" relativeoffset="0.12,-0.05" style="OuterGlow" color="0,0,0,0.8"/>"#,
        HudProps::default(),
    );
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let r = rects(&h);
    // 1.09 × the smaller side of 1152 × 648.
    let view = r["sonar_view"];
    assert!(near(view, Rect::new(614, 133, 706, 706)), "{view:?}");
    let control = r["sonar_box"];
    assert!(near(control, Rect::new(1357, 162, 380, 259)), "{control:?}");
}

#[test]
fn sonar_monitor_rectangles_at_1080p() {
    // §8.3.
    let mut h = hud();
    let m = model(
        PanelKind::Sonar(Box::new(SonarModel {
            zoom: 1.0,
            range: 10_000.0,
            signal: 1.0,
            ..SonarModel::default()
        })),
        r#"<GuiFrame relativesize="0.6,0.60" anchor="Center" relativeoffset="0.12,-0.05" style="OuterGlow" color="0,0,0,0.8"/>"#,
        HudProps::default(),
    );
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let r = rects(&h);
    assert!(
        near(r["frame"], Rect::new(614, 162, 1152, 648)),
        "{:?}",
        r["frame"]
    );
    assert!(
        near(r["sonar_box"], Rect::new(614, 551, 380, 259)),
        "{:?}",
        r["sonar_box"]
    );
    assert!(
        near(r["sonar_switch"], Rect::new(639, 582, 66, 95)),
        "{:?}",
        r["sonar_switch"]
    );
    assert!(
        near(r["zoom_slider"], Rect::new(754, 695, 165, 33)),
        "{:?}",
        r["zoom_slider"]
    );
    assert!(
        near(r["sonar_view"], Rect::new(1164, 357, 453, 453)),
        "{:?}",
        r["sonar_view"]
    );
}

#[test]
fn linked_frame_copies_the_offset_of_its_component() {
    // §2.4 step 4: the steering frame (`linkuitocomponent="Sonar"`) is not
    // laid out itself; it copies the sonar frame's screen offset.
    let mut h = hud();
    let mut m = nav_terminal();
    let off_screen = r#"<GuiFrame relativesize="0.55,0.59" anchor="Center" relativeoffset="0.4,0" draggable="false"/>"#;
    for p in &mut m.panels {
        p.frame = frame(off_screen);
    }
    m.panels[0].props.link_ui_to_component = Some("Sonar".to_owned());
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let frames: Vec<Rect> = h
        .debug_rects()
        .into_iter()
        .filter(|(n, _)| n == "frame")
        .map(|(_, r)| r)
        .collect();
    assert_eq!(frames.len(), 2);
    assert_eq!(frames[0], frames[1]);
    // The sonar frame was clamped into the screen.
    assert!(frames[1].right() <= 1920, "{:?}", frames[1]);
}

fn click_at(h: &mut MachineHud, m: &MachineModel, x: f32, y: f32) {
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
        h.update(&input, Some(m), &NoTexts);
    }
}

#[test]
fn reactor_help_opens_and_closes_the_infographic() {
    // §5.6: the help button opens it; the close button (200 × 50, above the
    // frame's top right corner) closes it.
    let mut h = hud();
    let m = model(
        PanelKind::Reactor(Box::new(ReactorModel {
            fuel_inventory: Some(InvKey(3)),
            ..ReactorModel::default()
        })),
        REACTOR_FRAME,
        HudProps::default(),
    );
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let help = rects(&h)["help"];
    click_at(&mut h, &m, help.x as f32 + 5.0, help.y as f32 + 5.0);
    let r = rects(&h);
    let close = r["infographic_close"];
    let frame = r["frame"];
    assert_eq!((close.w, close.h), (200, 50));
    assert_eq!(close.right(), frame.right());
    assert_eq!(close.bottom(), frame.y - 50);
    click_at(&mut h, &m, close.x as f32 + 10.0, close.y as f32 + 10.0);
    assert!(!rects(&h).contains_key("infographic_close"));
}

fn move_to(h: &mut MachineHud, m: &MachineModel, x: f32, y: f32) {
    h.event(&InputEvent::PointerMoved([x, y]));
    let input = MachineInput {
        mouse: [x, y],
        ..MachineInput::default()
    };
    h.update(&input, Some(m), &NoTexts);
}

#[test]
fn switches_lose_their_hover_state() {
    use crate::style::State;
    // Hover over a switch, then move away: back to the normal state
    // (also after a click toggled it).
    let mut h = hud();
    let m = nav_terminal();
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    for name in ["sonar_switch", "steering_switch", "directional_switch"] {
        let r = rects(&h)[name];
        let (x, y) = ((r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32);
        move_to(&mut h, &m, x, y);
        assert_eq!(h.debug_state(name), Some(State::Hover), "{name}");
        move_to(&mut h, &m, 5.0, 5.0);
        assert_eq!(
            h.debug_state(name),
            Some(State::None),
            "{name} after leaving"
        );
        click_at(&mut h, &m, x, y);
        move_to(&mut h, &m, 5.0, 5.0);
        move_to(&mut h, &m, 6.0, 5.0);
        assert_ne!(
            h.debug_state(name),
            Some(State::Hover),
            "{name} after a click"
        );
        assert_ne!(
            h.debug_state(name),
            Some(State::HoverSelected),
            "{name} after a click"
        );
    }
}

const PUMP_REPAIR_FRAME: &str = r#"<GuiFrame relativesize="0.2,0.16" minsize="400,180" maxsize="480,280" anchor="Center" relativeoffset="-0.1,0.27" style="ItemUI" />"#;

fn repair_model(condition: f32) -> RepairModel {
    RepairModel {
        header: "Mechanical repairs".into(),
        skills: vec![RepairSkillLine {
            name: "Mechanical".into(),
            required: 55,
            required_exact: 55.0,
            level: 30.0,
        }],
        condition,
        max_condition: 100.0,
        default_max: 100.0,
        ..RepairModel::default()
    }
}

/// Runs press-and-release at a point; returns the actions of both frames.
fn press_release(h: &mut MachineHud, m: &MachineModel, x: f32, y: f32) -> Vec<MachineAction> {
    let mut out = Vec::new();
    move_to(h, m, x, y);
    for (pressed, held, down) in [(true, true, true), (false, false, false)] {
        h.event(&InputEvent::Button {
            button: crate::input::MouseButton::Left,
            pressed,
        });
        let input = MachineInput {
            mouse: [x, y],
            primary_held: held,
            primary_down: down,
            ..MachineInput::default()
        };
        out.extend(h.update(&input, Some(m), &NoTexts).actions);
    }
    out
}

/// `machine-interfaces.md` §14 scenario K and `repair.md` §8: the pump's
/// repair frame at 1080p, the bar (60 %) and Repair button (40 %) row.
#[test]
fn repair_interface_layout() {
    let mut h = hud();
    let m = model(
        PanelKind::Repair(Box::new(repair_model(40.0))),
        PUMP_REPAIR_FRAME,
        HudProps::default(),
    );
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let r = rects(&h);
    assert_eq!(r["frame"], Rect::new(568, 741, 400, 180));
    // The group: 80 % × 75 % of the frame (320 × 135), centred, stretched.
    // Without fonts the text lines are 0 high; the hidden extra row is out
    // of the layout, so the header (15 %) and the bar row (20 %) share the
    // height with two 5 % gaps: the bar row gets 0.2 ÷ 0.35 × (135 − …).
    let (bar, button, header) = (r["bar"], r["repair"], r["header"]);
    assert_eq!(header.x, 608);
    assert!(bar.h > 27, "stretched: {bar:?}");
    // Bar row spacing 2 % of 320: the bar 60 % and the button 40 % of 313.6.
    assert_eq!((bar.x, bar.w), (608, 188));
    assert_eq!(button.x, bar.right() + 6);
    assert!((button.w - 125).abs() <= 1, "{button:?}");
    assert_eq!((button.y, button.h), (bar.y, bar.h));
    assert!(header.bottom() <= bar.y);

    // A traitor sees Sabotage: the extra row joins the layout below the bar.
    let m = model(
        PanelKind::Repair(Box::new(RepairModel {
            traitor: true,
            ..repair_model(40.0)
        })),
        PUMP_REPAIR_FRAME,
        HudProps::default(),
    );
    let mut h = hud();
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let r = rects(&h);
    assert!(r["bar"].h < bar.h, "the bar row shrinks for the extra row");
    assert!(r["extra"].y >= r["bar"].bottom());
    assert_eq!(
        r["sabotage"].w, r["extra"].w,
        "Sabotage alone fills the row"
    );
}

/// `repair.md` §7.2, §7.6, §8: releasing Repair asks to start; once the
/// viewer repairs, a press is a quick-time press; a full item's button is
/// disabled.
#[test]
fn repair_interface_buttons() {
    let mut h = hud();
    let mut m = model(
        PanelKind::Repair(Box::new(repair_model(40.0))),
        PUMP_REPAIR_FRAME,
        HudProps::default(),
    );
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let b = rects(&h)["repair"];
    let (x, y) = (b.x as f32 + 10.0, b.y as f32 + 10.0);
    let start = MachineAction::Repair {
        item: 7,
        component: 0,
        request: RepairRequest::Start(RepairUiAction::Repair),
    };
    assert_eq!(press_release(&mut h, &m, x, y), vec![start]);
    // Repairing: the press is the quick-time press, the release starts
    // nothing.
    let repairing = RepairModel {
        action: RepairUiAction::Repair,
        viewer_is_fixer: true,
        quick_time: Some(QuickTimeView {
            position: 0.3,
            ..QuickTimeView::default()
        }),
        ..repair_model(40.0)
    };
    m.panels[0].kind = PanelKind::Repair(Box::new(repairing));
    assert_eq!(
        press_release(&mut h, &m, x, y),
        vec![MachineAction::Repair {
            item: 7,
            component: 0,
            request: RepairRequest::QuickTimePress,
        }]
    );
    // Someone else repairs, or the item is full: disabled.
    let other = RepairModel {
        action: RepairUiAction::Repair,
        ..repair_model(40.0)
    };
    m.panels[0].kind = PanelKind::Repair(Box::new(other));
    assert!(press_release(&mut h, &m, x, y).is_empty());
    m.panels[0].kind = PanelKind::Repair(Box::new(repair_model(100.0)));
    assert!(press_release(&mut h, &m, x, y).is_empty());
}

/// `repair.md` §8: the fill colour runs red → orange → green; above the
/// default max the reputation colours take over; the overlay shows the
/// percentage only there.
#[test]
fn repair_fill_colours() {
    let h = hud();
    let ui = h.ui();
    let c = |f: f32| repair_fill_color(ui, f);
    // The GUI colour slots (`gui.Red`, `gui.Orange`, `gui.Green`).
    let named = |n: &str| ui.resources().styles.color(n).expect("slot");
    assert_eq!(c(0.0), named("Red"));
    assert_eq!(c(0.5), named("Orange"));
    assert_eq!(c(1.0), named("Green"));
    assert_eq!(
        c(1.5),
        named("Green"),
        "above the default max: full and green"
    );
    // §8 step 2: slider colours and the bar flash during the cooldown.
    let m = repair_model(40.0);
    let white = Color::WHITE;
    let rest = QuickTimeView::default();
    assert_eq!(
        repair_slider_color(ui, &m, &rest),
        white,
        "a press would fail"
    );
    let near = QuickTimeView {
        position: 0.3,
        ..rest
    };
    assert_eq!(
        repair_slider_color(ui, &m, &near),
        white.lerp(named("Green"), 0.5),
        "a press would succeed"
    );
    let ok = QuickTimeView {
        cooldown: 0.5,
        last_success: true,
        ..near
    };
    assert_eq!(repair_slider_color(ui, &m, &ok), named("Green"));
    let bad = QuickTimeView {
        last_success: false,
        ..ok
    };
    let red = named("Red");
    let half = |v: u8| (f32::from(v) * 0.5) as u8;
    assert_eq!(
        repair_slider_color(ui, &m, &bad),
        Color::rgba(half(red.r), half(red.g), half(red.b), half(red.a))
    );
    assert_eq!(
        repair_bar_color(ui, &m, &ok),
        white,
        "the flash starts white"
    );
    let mid = QuickTimeView {
        cooldown: 0.25,
        ..ok
    };
    assert_eq!(
        repair_bar_color(ui, &m, &mid),
        named("Green"),
        "then the slider colour"
    );
    let end = QuickTimeView {
        cooldown: 0.0,
        ..ok
    };
    assert_eq!(
        repair_bar_color(ui, &m, &end),
        c(0.4),
        "then the bar colour"
    );
    let mut m = repair_model(110.0);
    m.max_condition = 120.0;
    assert_eq!(repair_overlay_text(&m).as_deref(), Some("110%"));
    assert_eq!(repair_overlay_text(&repair_model(100.0)), None);
}

/// The nav terminal with the autopilot on and location names.
fn autopilot_terminal(selected: usize, docking: bool) -> MachineModel {
    let mut m = nav_terminal();
    m.panels[0].kind = PanelKind::Steering(Box::new(SteeringModel {
        powered: true,
        autopilot: true,
        maintain_pos: selected == 0,
        level_selected: [selected == 1, selected == 2],
        level_names: [Some("Start".into()), Some("End".into())],
        docking_mode: docking,
        zoom: 2.0,
        ..SteeringModel::default()
    }));
    if let PanelKind::Sonar(s) = &mut m.panels[1].kind {
        s.steering = Some(SteeringView {
            powered: true,
            autopilot: true,
            destination: match selected {
                0 => None,
                1 => Some((LevelEnd::Start, None)),
                _ => Some((LevelEnd::End, None)),
            },
            component: 1,
            ..SteeringView::default()
        });
    }
    m
}

/// Presses and releases the left button on element `name`; the steering
/// actions and sounds of these frames.
fn press(h: &mut MachineHud, m: &MachineModel, name: &str) -> (Vec<SteeringAction>, Vec<UiSound>) {
    let r = rects(h)[name];
    // Inside the tick box itself, left of the label.
    let at = if name.ends_with("radio") {
        [(r.x + r.h / 2) as f32, (r.y + r.h / 2) as f32]
    } else {
        [(r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32]
    };
    let (mut actions, mut sounds) = (Vec::new(), Vec::new());
    for (pressed, held) in [(None, false), (Some(true), true), (Some(false), false)] {
        h.event(&match pressed {
            None => InputEvent::PointerMoved(at),
            Some(pressed) => InputEvent::Button {
                button: crate::input::MouseButton::Left,
                pressed,
            },
        });
        let input = MachineInput {
            mouse: at,
            primary_held: held,
            primary_down: held,
            ..MachineInput::default()
        };
        let out = h.update(&input, Some(m), &NoTexts);
        sounds.extend(out.sounds);
        for a in out.actions {
            if let MachineAction::Steering(_, _, s) = a {
                actions.push(s);
            }
        }
    }
    (actions, sounds)
}

/// `engine-steering.md` §7.4, `machine-interfaces.md` §6.3, §16: a click on
/// another destination selects it, one on the selected box only makes the
/// tick sound; the mode switch has its own sound.
#[test]
fn destination_boxes_and_sounds() {
    use SteeringDestination::{Level, Maintain};
    let mut h = hud();
    let m = autopilot_terminal(0, false);
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    for (name, d) in [
        ("start_radio", Level(LevelEnd::Start)),
        ("end_radio", Level(LevelEnd::End)),
    ] {
        let (actions, sounds) = press(&mut h, &m, name);
        assert_eq!(actions, [SteeringAction::Destination(d)], "{name}");
        assert_eq!(sounds, [UiSound::TickBox], "{name}");
    }
    let (actions, sounds) = press(&mut h, &m, "maintain_radio");
    assert_eq!(actions, []);
    assert_eq!(sounds, [UiSound::TickBox]);
    let m = autopilot_terminal(2, false);
    let (actions, _) = press(&mut h, &m, "maintain_radio");
    assert_eq!(actions, [SteeringAction::Destination(Maintain)]);
    let (actions, sounds) = press(&mut h, &m, "steering_switch");
    assert_eq!(actions, [SteeringAction::Autopilot(false)]);
    assert_eq!(sounds, [UiSound::UiSwitch]);
}

/// §6.5: a nudge button moves the position by 500 px ÷ zoom.
#[test]
fn nudge_buttons_move_the_position() {
    let mut h = hud();
    let m = autopilot_terminal(0, true);
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let (actions, _) = press(&mut h, &m, "nudge_up");
    assert_eq!(actions, [SteeringAction::Nudge([0.0, 250.0])]);
}

/// §6.6: a click in the view moves the position to maintain; with a level
/// destination it only changes the (unused) steering input.
#[test]
fn view_clicks_keep_the_level_destination() {
    let mut h = hud();
    let m = autopilot_terminal(0, false);
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let (actions, _) = press(&mut h, &m, "sonar_view");
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, SteeringAction::Position(_))),
        "{actions:?}"
    );
    let m = autopilot_terminal(2, false);
    let (actions, _) = press(&mut h, &m, "sonar_view");
    assert!(!actions.is_empty());
    assert!(
        actions
            .iter()
            .all(|a| matches!(a, SteeringAction::Input(_))),
        "{actions:?}"
    );
}

/// The nav terminal's texts stay in their elements with the install's
/// fonts and texts and a very long location name.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn autopilot_texts_fit_in_every_language() {
    use std::path::PathBuf;
    struct Texts(HashMap<String, String>);
    impl HudTexts for Texts {
        fn text(&self, tag: &str) -> Option<String> {
            self.0.get(&tag.to_lowercase()).cloned()
        }
    }
    let root = PathBuf::from(std::env::var_os("ABYSSAL_GAME_DIR").expect("ABYSSAL_GAME_DIR"));
    let bytes = std::fs::read(root.join("Content/UI/style.xml")).expect("style.xml");
    let doc = abyssal_xml::Document::parse_bytes(&bytes).expect("style.xml");
    let base = root.clone();
    let resolve = move |p: &str| Some(base.join(p)).filter(|p| p.exists());
    let styles = Arc::new(StyleRegistry::build(&[crate::StyleSource {
        root: &doc.root,
        priority: 0,
        resolve: &resolve,
    }]));
    let fonts: HashMap<_, _> = abyssal_font::collect_fonts(&[abyssal_font::StyleFile {
        root: &doc.root,
        priority: 0,
        resolve: &resolve,
    }]);
    let fonts = Arc::new(fonts);
    let mut problems = Vec::new();
    for language in ["English", "Russian", "German"] {
        let mut map = HashMap::default();
        let dir = root.join("Content/Texts").join(language);
        for f in std::fs::read_dir(&dir).expect("texts").flatten() {
            let Ok(d) = abyssal_xml::Document::parse_bytes(&std::fs::read(f.path()).expect("file"))
            else {
                continue;
            };
            for c in &d.root.children {
                map.entry(c.name.to_lowercase())
                    .or_insert_with(|| c.text.clone().unwrap_or_default().replace("\\n", "\n"));
            }
        }
        let texts = Texts(map);
        assert!(texts.text("SteeringMaintainPos").is_some(), "{language}");
        for size in [(1920, 1080), (1280, 720)] {
            let res = UiResources {
                styles: Arc::clone(&styles),
                fonts: Arc::clone(&fonts),
                install_root: Arc::from(root.as_path()),
                language: language.into(),
                hud_scale: 1.0,
                inventory_scale: 1.0,
                text_scale: 1.0,
            };
            let mut h = MachineHud::new(res, size).expect("hud");
            for (selected, docking) in [(0, false), (1, false), (2, true)] {
                let mut m = autopilot_terminal(selected, docking);
                m.hud_area = Rect::new(0, 61, size.0 as i32, size.1 as i32 - 172);
                m.language = language.into();
                let long = "Nordwestliche Forschungsstation Überraschungsschlucht".to_owned();
                if let PanelKind::Steering(s) = &mut m.panels[0].kind {
                    s.level_names = [Some(long.clone()), Some(long.clone())];
                }
                if let PanelKind::Sonar(s) = &mut m.panels[1].kind
                    && let Some(v) = &mut s.steering
                {
                    v.ice_spire = true;
                    if let Some(d) = &mut v.destination {
                        d.1 = Some(long.clone());
                    }
                }
                for _ in 0..2 {
                    h.update(&MachineInput::default(), Some(&m), &texts);
                }
                for (name, r, t) in h.debug_texts() {
                    // A line is up to 3 px higher than its glyphs, so a
                    // 16 px light label (1280 × 720) still shows whole.
                    if t[0] > r.w as f32 + 1.0 || t[1] > r.h as f32 + 3.0 {
                        problems.push(format!(
                            "{language} {size:?} {selected} {name}: {t:?} in {r:?}"
                        ));
                    }
                }
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

const PLANTER_FRAME: &str = r#"<GuiFrame relativesize="0.2,0.455" minsize="450,341" anchor="CenterLeft" relativeoffset="0.05,-0.05" style="ItemUI"/>"#;

fn growing() -> PlanterModel {
    PlanterModel {
        levels: [0.5, 0.25, 0.1],
        target: Some(80.0),
        powered: true,
        can_empty: true,
        plant: Some(PlanterPlant {
            name: "bean".into(),
            vines: 5,
            vine_fraction: 0.2,
            health: 0.9,
            optimal: true,
            ..PlanterPlant::default()
        }),
        ..PlanterModel::default()
    }
}

fn click(h: &mut MachineHud, m: &MachineModel, at: Rect) -> Vec<MachineAction> {
    let p = [(at.x + at.w / 2) as f32, (at.y + at.h / 2) as f32];
    let button = |pressed| InputEvent::Button {
        button: crate::input::MouseButton::Left,
        pressed,
    };
    let mut out = Vec::new();
    for (e, held) in [
        (InputEvent::PointerMoved(p), false),
        (button(true), true),
        (button(false), false),
    ] {
        h.event(&e);
        let input = MachineInput {
            mouse: p,
            primary_held: held,
            ..MachineInput::default()
        };
        out.extend(h.update(&input, Some(m), &NoTexts).actions);
    }
    out
}

#[test]
fn planter_panel_works() {
    let mut h = hud();
    let show = |p: PlanterModel| {
        let kind = PanelKind::Planter(Box::new(p));
        model(kind, PLANTER_FRAME, HudProps::default())
    };
    let m = show(growing());
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let r = rects(&h);
    let inside = |r: Rect, f: Rect| {
        r.x >= f.x && r.y >= f.y && r.right() <= f.right() && r.bottom() <= f.bottom()
    };
    for n in ["slot", "water", "salt", "target", "uproot", "empty"] {
        assert!(r[n].w > 0 && inside(r[n], r["frame"]), "{n}: {:?}", r[n]);
    }
    let (item, slot) = h.seed_slot().expect("slot");
    assert!(item == 7 && slot.w == slot.h && inside(slot, r["slot"]));
    assert_eq!(slot.right(), r["slot"].right());
    // The buttons.
    assert_eq!(click(&mut h, &m, r["uproot"]), [MachineAction::Uproot(7)]);
    assert_eq!(
        click(&mut h, &m, r["empty"]),
        [MachineAction::EmptyPlanter(7)]
    );
    // Not while somebody works on it.
    let busy = show(PlanterModel {
        busy: true,
        ..growing()
    });
    h.update(&MachineInput::default(), Some(&busy), &NoTexts);
    assert_eq!(click(&mut h, &busy, r["uproot"]), []);
    // A click beside the bar moves it one step.
    let actions = click(&mut h, &m, r["target"]);
    assert!(
        matches!(actions[..], [MachineAction::PlanterTarget(7, v)] if (v - 70.0).abs() < 0.1),
        "{actions:?}"
    );
}

const GUN_PANEL_FRAME: &str =
    r#"<GuiFrame relativesize="0.18,0.15" minsize="250,130" anchor="Center" style="ItemUI" />"#;
const LAUNCH_FRAME: &str = r#"<GuiFrame relativesize="0.25,0.52" minsize="360,420" maxsize="480,560" anchor="Center" draggable="false" />"#;

/// The control panel of turrets: its button fires while it is held, its
/// knob turns to where the mouse is.
#[test]
fn a_gun_panel_turns_and_fires() {
    let mut h = hud();
    let show = |ready: bool| {
        let kind = PanelKind::GunPanel(Box::new(GunPanelModel {
            label: "Panel".into(),
            button: "Fire".into(),
            shows_battery: true,
            charge: Some((0.5, ready)),
            ready,
            ..GunPanelModel::default()
        }));
        model(kind, GUN_PANEL_FRAME, HudProps::default())
    };
    let m = show(true);
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let r = rects(&h);
    let (knob, button) = (r["knob"], r["button"]);
    assert!(
        knob.right() <= button.x && knob.w > 40 && button.w > 80,
        "{r:?}"
    );
    let press = |h: &mut MachineHud, m: &MachineModel, at: [f32; 2]| {
        let button = |pressed| InputEvent::Button {
            button: crate::input::MouseButton::Left,
            pressed,
        };
        h.event(&InputEvent::PointerMoved(at));
        h.update(&MachineInput::default(), Some(m), &NoTexts);
        h.event(&button(true));
        let input = MachineInput {
            mouse: at,
            primary_held: true,
            primary_down: true,
            dt: 0.016,
            ..MachineInput::default()
        };
        let out = h.update(&input, Some(m), &NoTexts);
        h.event(&button(false));
        h.update(&MachineInput::default(), Some(m), &NoTexts);
        out.actions
    };
    let centre = |r: Rect| [r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0];
    let fired = press(&mut h, &m, centre(button));
    assert!(
        fired.contains(&MachineAction::GunPanel(7, 0, true)),
        "{fired:?}"
    );
    // To the right of the middle of the knob: a quarter of a turn.
    let c = centre(knob);
    let turned = press(&mut h, &m, [c[0] + 20.0, c[1]]);
    let to = turned.iter().find_map(|a| match a {
        MachineAction::GunPanelTurn(7, 0, to) => Some(*to),
        _ => None,
    });
    assert!((to.expect("it turns") - 90.0).abs() < 1.0, "{turned:?}");
    // Without power nobody fires.
    let m = show(false);
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let fired = press(&mut h, &m, centre(button));
    assert!(
        !fired.contains(&MachineAction::GunPanel(7, 0, true)),
        "{fired:?}"
    );
}

/// The panel's parts stay in its frame and apart from each other, with the
/// install's fonts and a long name.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_gun_panel_fits_in_every_language() {
    let install = Install::load();
    let mut problems = Vec::new();
    for language in ["English", "Russian", "German"] {
        let texts = install.texts(language);
        let t = |k: &str| texts.text(k).expect("a text");
        let long = format!("{LONG_NAME} {LONG_NAME}");
        for label in ["Прибор с длинным именем", LONG_NAME, &long] {
            for size in [(1920, 1080), (1280, 720)] {
                let kind = PanelKind::GunPanel(Box::new(GunPanelModel {
                    label: label.to_owned(),
                    button: t("tutorial.basics.fire"),
                    shows_battery: true,
                    charge: Some((0.5, true)),
                    ready: true,
                    ..GunPanelModel::default()
                }));
                let mut h = MachineHud::new(install.resources(language), size).expect("hud");
                let m = model(kind, GUN_PANEL_FRAME, HudProps::default());
                h.update(&MachineInput::default(), Some(&m), &texts);
                let r = rects(&h);
                let f = r["frame"];
                for n in ["label", "knob", "button", "battery"] {
                    let p = r[n];
                    if p.intersect(f) != p || p.is_empty() {
                        problems.push(format!("{language} {size:?}: {n} {p:?} not in {f:?}"));
                    }
                }
                for (a, b) in [
                    ("label", "knob"),
                    ("label", "button"),
                    ("button", "battery"),
                ] {
                    if r[a].bottom() > r[b].y {
                        problems.push(format!("{language} {size:?}: {a} over {b}: {r:?}"));
                    }
                }
                for (n, inside, [w, _]) in h.debug_texts() {
                    if w > inside.w as f32 + 1.0 {
                        problems.push(format!(
                            "{language} {size:?}: {n} is {w} wide in {inside:?}"
                        ));
                    }
                }
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

/// The rocket's button: the first click opens the lid, the second launches
/// half a second later, and nothing more happens after that.
#[test]
fn the_rocket_launches_after_two_clicks() {
    let mut h = hud();
    let show = |launched| {
        let tooltip = "Launch".into();
        let kind = PanelKind::Launch(Box::new(LaunchModel { tooltip, launched }));
        model(kind, LAUNCH_FRAME, HudProps::default())
    };
    let m = show(false);
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    let button = rects(&h)["button"];
    let sound = |s| MachineAction::DeviceSound(7, 0, s);
    assert_eq!(click(&mut h, &m, button), [sound(DeviceSound::Lid)]);
    let down = [sound(DeviceSound::Press), sound(DeviceSound::Launch)];
    assert_eq!(click(&mut h, &m, button), down);
    let wait = |h: &mut MachineHud, m: &MachineModel, dt: f32| {
        let input = MachineInput {
            dt,
            ..MachineInput::default()
        };
        h.update(&input, Some(m), &NoTexts).actions
    };
    assert_eq!(wait(&mut h, &m, 0.2), []);
    assert_eq!(wait(&mut h, &m, 0.4), [MachineAction::Launch(7, 0)]);
    assert_eq!(wait(&mut h, &m, 0.4), []);
    // The lid stays open, and the button down.
    h.update(&MachineInput::default(), None, &NoTexts);
    let m = show(true);
    h.update(&MachineInput::default(), Some(&m), &NoTexts);
    assert_eq!(click(&mut h, &m, button), []);
}

#[test]
fn a_planters_health_takes_a_while_to_judge() {
    let mut h = hud();
    let kind = PanelKind::Planter(Box::new(growing()));
    let m = model(kind, PLANTER_FRAME, HudProps::default());
    let mut told = |seconds: f32| {
        let input = MachineInput {
            dt: seconds,
            ..MachineInput::default()
        };
        h.update(&input, Some(&m), &NoTexts);
        h.debug_words("health").expect("a text")
    };
    assert_eq!(told(0.1), "planter.plant.evaluating");
    assert_eq!(told(4.0), "planter.plant.evaluating");
    assert_eq!(told(2.0), "planter.plant.health.excellent.improving");
}

/// Texts, styles and fonts of the install.
struct Install {
    root: std::path::PathBuf,
    styles: Arc<StyleRegistry>,
    fonts: Arc<HashMap<&'static str, abyssal_font::FontDef>>,
}

struct InstallTexts(HashMap<String, String>);

impl HudTexts for InstallTexts {
    fn text(&self, tag: &str) -> Option<String> {
        self.0.get(&tag.to_lowercase()).cloned()
    }
}

/// The folder of Home & Harbor.
const DLC: &str = "DLC/Home & Harbor";

impl Install {
    fn load() -> Self {
        let root = std::env::var_os("ABYSSAL_GAME_DIR").expect("ABYSSAL_GAME_DIR");
        let root = std::path::PathBuf::from(root);
        let bytes = std::fs::read(root.join("Content/UI/style.xml")).expect("style.xml");
        let doc = abyssal_xml::Document::parse_bytes(&bytes).expect("style.xml");
        let base = root.clone();
        let resolve = move |p: &str| {
            let p = p.replace("%ModDir%", DLC);
            Some(base.join(p)).filter(|p| p.exists())
        };
        let source = |root| crate::StyleSource {
            root,
            priority: 0,
            resolve: &resolve,
        };
        let dlc = std::fs::read(root.join(DLC).join("Content/UI/style.xml"));
        let dlc = dlc.map(|b| abyssal_xml::Document::parse_bytes(&b).expect("style.xml"));
        let mut sources = vec![source(&doc.root)];
        sources.extend(dlc.iter().map(|d| source(&d.root)));
        let styles = StyleRegistry::build(&sources);
        let fonts = abyssal_font::collect_fonts(&[abyssal_font::StyleFile {
            root: &doc.root,
            priority: 0,
            resolve: &resolve,
        }]);
        Self {
            root,
            styles: Arc::new(styles),
            fonts: Arc::new(fonts),
        }
    }

    fn texts(&self, language: &str) -> InstallTexts {
        let mut map = HashMap::default();
        let own = std::fs::read_dir(self.root.join("Content/Texts").join(language));
        let dlc = std::fs::read_dir(self.root.join(DLC).join("Content/Texts").join(language));
        // The DLC may be missing.
        let dlc = dlc.into_iter().flatten().flatten();
        for f in own.expect("texts").flatten().chain(dlc) {
            let bytes = std::fs::read(f.path()).expect("file");
            let Ok(d) = abyssal_xml::Document::parse_bytes(&bytes) else {
                continue;
            };
            for c in &d.root.children {
                map.entry(c.name.to_lowercase())
                    .or_insert_with(|| c.text.clone().unwrap_or_default().replace("\\n", "\n"));
            }
        }
        InstallTexts(map)
    }

    fn resources(&self, language: &str) -> UiResources {
        UiResources {
            styles: Arc::clone(&self.styles),
            fonts: Arc::clone(&self.fonts),
            install_root: Arc::from(self.root.as_path()),
            language: language.into(),
            hud_scale: 1.0,
            inventory_scale: 1.0,
            text_scale: 1.0,
        }
    }
}

const LONG_NAME: &str = "Überraschungsbohnenranke";

/// The planter's and the research station's texts stay in their elements
/// with the install's fonts and texts.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn planter_and_station_texts_fit_in_every_language() {
    let install = Install::load();
    let mut problems = Vec::new();
    for language in ["English", "Russian", "German"] {
        let texts = install.texts(language);
        let mut shown = Vec::new();
        for (vines, fraction, health) in [(1, 0.0, 0.9), (4, 0.2, 0.7), (20, 0.9, 0.1)] {
            for (optimal, powered, decayed) in [
                (true, true, false),
                (false, false, false),
                (false, true, true),
            ] {
                let mut p = growing();
                p.powered = powered;
                p.forbidden = true;
                let plant = p.plant.as_mut().expect("plant");
                plant.name = LONG_NAME.into();
                (plant.vines, plant.vine_fraction) = (vines, fraction);
                (plant.health, plant.optimal, plant.decayed) = (health, optimal, decayed);
                plant.light = PlanterSupply::Low;
                shown.push((PanelKind::Planter(Box::new(p)), PLANTER_FRAME));
            }
        }
        let empty = PlanterModel {
            plant: None,
            powered: false,
            ..growing()
        };
        shown.push((PanelKind::Planter(Box::new(empty)), PLANTER_FRAME));
        for (button, info) in [
            ("research", "research.infotext"),
            ("refine", "refine.infotext"),
            ("refine", "refine.missingitem"),
            ("combine", "combine.missingitem"),
            ("invalidinput", "novalidcombination"),
        ] {
            let t = |k: &str| texts.text(&format!("researchstation.{k}")).expect("text");
            let kind = PanelKind::Deconstructor(Box::new(DeconstructorModel {
                button_text: t(button),
                info_text: t(info)
                    .replace("[taintedprobability]", "100")
                    .replace("[itemname]", LONG_NAME),
                info_area_width: 0.5,
                simultaneous: true,
                active: false,
                progress: 0.0,
                powered: true,
                input: None,
                output: None,
                input_empty: false,
                non_deconstructable_slot: None,
                occupied: Vec::new(),
                button_enabled: true,
                show_output: false,
                preview: Vec::new(),
            }));
            shown.push((
                kind,
                r#"<GuiFrame relativesize="0.3,0.3" style="ItemUI" anchor="Center"/>"#,
            ));
        }
        for size in [(1920, 1080), (1280, 720)] {
            for (kind, frame) in &shown {
                let mut h = MachineHud::new(install.resources(language), size).expect("hud");
                let mut m = model(kind.clone(), frame, HudProps::default());
                m.hud_area = Rect::new(0, 61, size.0 as i32, size.1 as i32 - 172);
                m.language = language.into();
                // Long enough to judge the plant's health.
                for dt in [0.0, 0.1, 6.0, 0.1, 0.1] {
                    let input = MachineInput {
                        dt,
                        ..MachineInput::default()
                    };
                    h.update(&input, Some(&m), &texts);
                }
                for (name, r, t) in h.debug_texts() {
                    if t[0] > r.w as f32 + 1.0 || t[1] > r.h as f32 + 3.0 {
                        let words = h.debug_words(&name);
                        problems.push(format!(
                            "{language} {size:?} {name}: {t:?} in {r:?} {words:?}"
                        ));
                    }
                }
            }
        }
    }
    problems.sort();
    problems.dedup();
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

/// `fabricators.md` §8.8: the output slot flashes while the machine stands
/// still with something in it, and stops when it works again (reported from
/// play 2026-12-23: it went on flashing).
#[test]
fn the_output_flashes_only_while_the_fabricator_stands_still() {
    let mut h = hud();
    let mut flashes = |state: FabState| {
        let m = model(
            PanelKind::Fabricator(Box::new(FabricatorModel {
                state,
                running: (state != FabState::Stopped).then_some(1),
                output: Some(InvKey(5)),
                output_has_items: true,
                ..fabricator_model()
            })),
            r#"<GuiFrame relativesize="0.4,0.6" style="ItemUI" anchor="Center" />"#,
            HudProps::default(),
        );
        let mut n = 0;
        for _ in 0..40 {
            let input = MachineInput {
                dt: 0.1,
                ..MachineInput::default()
            };
            h.update(&input, Some(&m), &NoTexts);
            n += h.take_highlights().len();
        }
        n
    };
    assert!(flashes(FabState::Stopped) >= 3);
    assert_eq!(flashes(FabState::Active), 0);
    assert_eq!(flashes(FabState::Paused), 0);
    assert!(flashes(FabState::Stopped) >= 3);
}

/// The numbers on a deconstructor's expected results are shown whole
/// (reported from play 2026-12-23: only the icons were seen).
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn deconstruction_counts_are_shown_whole() {
    let install = Install::load();
    for language in ["English", "Russian", "German"] {
        let texts = install.texts(language);
        for size in [(1920, 1080), (1280, 720)] {
            let mut h = MachineHud::new(install.resources(language), size).expect("hud");
            let kind = PanelKind::Deconstructor(Box::new(DeconstructorModel {
                button_text: "OK".into(),
                info_text: String::new(),
                info_area_width: 0.0,
                simultaneous: false,
                active: false,
                progress: 0.0,
                powered: true,
                input: None,
                output: None,
                input_empty: false,
                non_deconstructable_slot: None,
                occupied: Vec::new(),
                button_enabled: true,
                show_output: true,
                preview: [1, 2, 12, 96]
                    .map(|amount| PreviewEntry {
                        identifier: format!("m{amount}"),
                        amount,
                        icon: None,
                        color: Color::WHITE,
                        tooltip: String::new(),
                    })
                    .to_vec(),
            }));
            let frame = r#"<GuiFrame relativesize="0.25,0.37" style="ItemUI" anchor="Center"/>"#;
            let mut m = model(kind, frame, HudProps::default());
            m.hud_area = Rect::new(0, 61, size.0 as i32, size.1 as i32 - 172);
            m.language = language.into();
            for _ in 0..3 {
                h.update(&MachineInput::default(), Some(&m), &texts);
            }
            let counts: Vec<_> = h
                .debug_texts()
                .into_iter()
                .filter(|(name, _, _)| name.contains("count"))
                .collect();
            assert_eq!(counts.len(), 8, "{language} {size:?}: number and shadow");
            for (name, r, t) in counts {
                assert!(
                    t[0] > 4.0 && t[0] <= r.w as f32 + 1.0 && t[1] <= r.h as f32 + 3.0,
                    "{language} {size:?} {name}: {t:?} in {r:?}"
                );
            }
            // The number is drawn after its icon, and nothing over it.
            let mut list = UiDrawList::default();
            h.draw(&mut list, Some(&m));
            let words = list
                .cmds
                .iter()
                .filter(|c| matches!(c, crate::draw::DrawCmd::Text { .. }))
                .count();
            assert!(words >= 8, "{language} {size:?}: {words} texts drawn");
        }
    }
}

/// So do those of the plant information of the goggles, and the panel
/// stays on the screen.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn plant_information_fits_in_every_language() {
    use crate::hud::character::plant_info::{Level, PlantFacts, PlantInfo, frame, text_rects};
    let install = Install::load();
    let level = Level {
        value: 0.123,
        range: Some([0.2, 0.8]),
    };
    let effects = [
        "salinitydamage",
        "overfertilized",
        "toodry",
        "notenoughlight",
        "underfertilized",
        "optimal",
    ];
    let info = PlantInfo {
        water: level,
        fertilizer: level,
        salinity: [3.5, 1.0],
        light: Some(level),
        plant: Some(PlantFacts {
            name: LONG_NAME.into(),
            health: [1234.5, 12345.6],
            effects: effects.map(|k| (k, -12.34)).to_vec(),
            oxygen: 1234.56,
            products: vec![LONG_NAME.into(); 4],
            rate: 1234.56,
            ..PlantFacts::default()
        }),
    };
    for language in ["English", "Russian", "German"] {
        let texts = install.texts(language);
        for size in [(1920, 1080), (1280, 720)] {
            let mut ui = Ui::new(install.resources(language), size).expect("ui");
            let panel = frame(&mut ui, &info, &texts);
            assert!(panel.x >= 0 && panel.y >= 0 && panel.right() <= size.0 as i32);
            assert!(
                panel.bottom() <= size.1 as i32,
                "{language} {size:?} {panel:?}"
            );
            for (cell, t) in text_rects(&mut ui, &info, &texts) {
                let c = cell.to_f32();
                assert!(cell.x >= panel.x && cell.right() <= panel.right());
                assert!(
                    t[0] >= c[0] - 0.5 && t[0] + t[2] <= c[0] + c[2] + 0.5 && t[3] <= c[3] + 6.0,
                    "{language} {size:?}: {t:?} in {c:?}"
                );
            }
        }
    }
}

const SINGULARITY_FRAME: &str = r#"<GuiFrame relativesize="0.55,0.50" minsize="700,350" maxsize="2688,1166" anchor="Center" relativeoffset="0.1,0" style="ItemUI"/>"#;

fn singularity(automatic: bool) -> MachineModel {
    let kind = PanelKind::Singularity(Box::new(SingularityModel {
        feeding: [40.0, 100.0],
        containment: [70.0, 30.0],
        most: 65.0,
        output: 123_456.0,
        load: 123_456.0,
        power_on: true,
        automatic,
        strength: 100.0,
        instability: 1.43,
        fuel_use: 9.0,
        shape: [0.25, 0.5],
        curves: [vec![100.0; 100], vec![80.0; 50]],
        fuel_inventory: Some(InvKey(3)),
        ..SingularityModel::default()
    }));
    model(kind, SINGULARITY_FRAME, HudProps::default())
}

/// The sliders show and set the right things; on automatic only the
/// containment can be set.
#[test]
fn the_sliders_of_a_singularity_reactor() {
    let act = |a| MachineAction::Reactor(7, a);
    for automatic in [false, true] {
        let mut h = hud();
        let m = singularity(automatic);
        h.update(&MachineInput::default(), Some(&m), &NoTexts);
        assert_eq!(h.embedded().len(), 1);
        let r = rects(&h);
        let mut keyed = Vec::new();
        for arrow in 0..4 {
            let mut keys = MachineKeys::default();
            keys.arrows[arrow] = true;
            [keys.left, keys.right, keys.up, keys.down] = keys.arrows;
            let p = r["padded"];
            let input = MachineInput {
                mouse: [p.x as f32 + 3.0, p.y as f32 + 3.0],
                keys,
                dt: 0.1,
                ..MachineInput::default()
            };
            let out = h.update(&input, Some(&m), &NoTexts);
            assert!(out.disable_controls);
            keyed.extend(
                out.actions
                    .into_iter()
                    .filter(|a| !matches!(a, MachineAction::Reactor(_, ReactorAction::KeepActive))),
            );
        }
        if automatic {
            assert_eq!(keyed, []);
            continue;
        }
        // Left: more amplitude; right: less; up: more offset; down: less.
        let want = [
            ReactorAction::SetAmplitude(0.35),
            ReactorAction::SetAmplitude(0.15),
            ReactorAction::SetOffset(0.7),
            ReactorAction::SetOffset(0.3),
        ];
        for (got, want) in keyed.iter().zip(want) {
            let value = |a: &MachineAction| match a {
                MachineAction::Reactor(_, ReactorAction::SetAmplitude(v)) => (0, *v),
                MachineAction::Reactor(_, ReactorAction::SetOffset(v)) => (1, *v),
                other => panic!("{other:?}"),
            };
            let (got, want) = (value(got), value(&act(want)));
            assert!(
                got.0 == want.0 && (got.1 - want.1).abs() < 1e-3,
                "{got:?} {want:?}"
            );
        }
        assert_eq!(keyed.len(), 4);
    }
}

/// The lamp with its label and the power button stand inside their frame,
/// one under the other.
fn power_problems(at: &str, r: &HashMap<String, Rect>) -> Vec<String> {
    let names = ["power_row", "power_frame", "power_light", "power_button"];
    let [row, frame, light, button] = names.map(|n| r[n]);
    let mut out = Vec::new();
    let parts = [
        ("frame", frame, row),
        ("label", light, frame),
        ("button", button, frame),
    ];
    for (n, p, of) in parts {
        if p.intersect(of) != p || p.h < 10 {
            out.push(format!("{at}: the power {n} {p:?} in {of:?}"));
        }
    }
    if light.bottom() > button.y {
        out.push(format!(
            "{at}: the label {light:?} over the button {button:?}"
        ));
    }
    out
}

/// Nothing that is drawn in the frame of the power button goes over the
/// edge of its row.
fn drawn_over_the_row(
    at: &str,
    h: &mut MachineHud,
    m: &MachineModel,
    r: &HashMap<String, Rect>,
) -> Vec<String> {
    let [row, frame] = ["power_row", "power_frame"].map(|n| r[n].to_f32());
    let [right, bottom] = [0, 1].map(|k| row[k] + row[k + 2]);
    let mut list = UiDrawList::default();
    h.draw(&mut list, Some(m));
    let mut seen = 0;
    let mut out = Vec::new();
    for c in &list.cmds {
        let crate::draw::DrawCmd::Quad { dst: d, .. } = c else {
            continue;
        };
        let inside = |k: usize| d[k] >= frame[k] && d[k] < frame[k] + frame[k + 2];
        if !inside(0) || !inside(1) {
            continue;
        }
        seen += 1;
        if d[0] + d[2] > right + 1.0 || d[1] + d[3] > bottom + 1.0 {
            out.push(format!("{at}: {d:?} is drawn over {row:?}"));
        }
    }
    if seen < 3 {
        out.push(format!("{at}: only {seen} pictures in the row"));
    }
    out
}

/// The same for the ordinary reactor.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_power_button_of_a_reactor_fits_in_every_language() {
    let install = Install::load();
    let mut problems = Vec::new();
    for language in ["English", "Russian", "German"] {
        let texts = install.texts(language);
        for size in [(1920, 1080), (1280, 720)] {
            let kind = PanelKind::Reactor(Box::default());
            let m = model(kind, REACTOR_FRAME, HudProps::default());
            let mut h = MachineHud::new(install.resources(language), size).expect("hud");
            h.update(&MachineInput::default(), Some(&m), &texts);
            let (at, r) = (format!("{language} {size:?}"), rects(&h));
            problems.extend(power_problems(&at, &r));
            problems.extend(drawn_over_the_row(&at, &mut h, &m, &r));
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}

/// Everything fits, also in the guide and under the infographic.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_singularity_reactor_fits_in_every_language() {
    let install = Install::load();
    let mut problems = Vec::new();
    for language in ["English", "Russian", "German"] {
        let texts = install.texts(language);
        for size in [(1920, 1080), (1280, 720)] {
            for press in ["", "dummies", "help"] {
                let mut h = MachineHud::new(install.resources(language), size).expect("hud");
                let mut m = singularity(false);
                m.hud_area = Rect::new(0, 40, size.0 as i32, size.1 as i32 - 120);
                h.update(&MachineInput::default(), Some(&m), &texts);
                let r = rects(&h);
                if !press.is_empty() {
                    click(&mut h, &m, r[press]);
                }
                for _ in 0..3 {
                    h.update(&MachineInput::default(), Some(&m), &texts);
                }
                assert_eq!(press == "help", rects(&h).contains_key("close"));
                let at = format!("{language} {size:?} {press}");
                problems.extend(h.ui().text_problems().iter().map(|p| format!("{at}: {p}")));
                problems.extend(h.book_problems().iter().map(|p| format!("{at}: {p}")));
                problems.extend(power_problems(&at, &r));
                // The guide has arrows that go over it.
                if !at.ends_with("help") {
                    problems.extend(drawn_over_the_row(&at, &mut h, &m, &r));
                }
                let f = r["frame"];
                for n in [
                    "feeding",
                    "containment",
                    "amplitude",
                    "offset",
                    "field",
                    "graph",
                ] {
                    let p = r[n];
                    if p.intersect(f) != p || p.w < 10 || p.h < 10 {
                        problems.push(format!("{at}: {n} {p:?} in {f:?}"));
                    }
                }
            }
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}
