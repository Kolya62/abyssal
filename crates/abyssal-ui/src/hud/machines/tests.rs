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
