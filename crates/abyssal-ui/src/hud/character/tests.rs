// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tests of the status icons and the health window state machine with
//! hand-written affliction fixtures (`character-hud.md` §23.1 items 2, 3,
//! 5, 7, 8).

use abyssal_content::afflictions::{AfflictionFile, AfflictionPrefabs};
use abyssal_xml::Document;

use super::health::{EntryKind, displayed_afflictions, merged, status_list};
use super::limbs;
use super::model::{HudAffliction, HudHealth, HudLimb};
use super::*;

fn reg() -> AfflictionPrefabs {
    let doc = Document::parse(
        r#"<Afflictions>
            <Affliction identifier="pressure" maxstrength="100"/>
            <Affliction identifier="oxygenlow" maxstrength="200" showiconthreshold="30"/>
            <Affliction identifier="bleeding" limbspecific="true" maxstrength="100"/>
            <Affliction identifier="burn" limbspecific="true" maxstrength="100"/>
            <Affliction identifier="buff" isbuff="true" maxstrength="100"/>
            <Affliction identifier="hidden" maxstrength="10" hideiconafterdelay="true"/>
            <Affliction identifier="noicon" maxstrength="100"/>
        </Afflictions>"#,
    )
    .expect("fixture");
    AfflictionPrefabs::build(&[AfflictionFile {
        root: &doc.root,
        priority: 0,
        file: "test.xml".to_owned(),
    }])
}

fn a(
    reg: &AfflictionPrefabs,
    id: &str,
    strength: f32,
    dps: f32,
    limb: Option<usize>,
) -> HudAffliction {
    HudAffliction {
        prefab: reg.index(id).expect(id),
        strength,
        dps,
        limb_health: limb,
        vitality_decrease: if id == "buff" { -strength } else { strength },
        multiplier: 1.0,
    }
}

fn health(afflictions: Vec<HudAffliction>) -> HudHealth {
    HudHealth {
        character: 1,
        name: "Tester".into(),
        vitality: 100.0,
        max_vitality: 100.0,
        min_vitality: -100.0,
        alive: true,
        afflictions,
        limbs: vec![HudLimb::default(); 6],
        main_limb_health: Some(1),
        uses_window: true,
        ..HudHealth::default()
    }
}

#[test]
fn merged_sums_per_prefab() {
    let r = reg();
    let list = vec![
        a(&r, "bleeding", 10.0, 1.0, Some(0)),
        a(&r, "bleeding", 15.0, 0.5, Some(2)),
        a(&r, "burn", 5.0, 0.0, Some(2)),
    ];
    let m = merged(&list);
    assert_eq!(m.len(), 2);
    assert_eq!(m[0].strength, 25.0);
    assert_eq!(m[0].dps, 1.5);
}

#[test]
fn status_list_order_and_thresholds() {
    let r = reg();
    let icon = |p: usize| r.prefabs[p].identifier != "noicon";
    let mut h = health(vec![
        a(&r, "bleeding", 20.0, 2.0, Some(0)),
        a(&r, "burn", 30.0, 0.0, Some(1)),
        a(&r, "buff", 50.0, 0.0, None),
        a(&r, "noicon", 50.0, 0.0, None),
        a(&r, "oxygenlow", 10.0, 0.0, None),
    ]);
    h.in_pressure = true;
    h.hull_oxygen = Some(40.0);
    let shown = displayed_afflictions(&r, &h.afflictions, &icon);
    let ids: Vec<&str> = shown
        .iter()
        .map(|x| r.prefabs[x.prefab].identifier.as_str())
        .collect();
    // No icon → skipped; oxygenlow below its threshold 30 → not displayed.
    // Ascending by dps, then by weighted strength (buff 0.5 < burn 3).
    assert_eq!(ids, ["buff", "burn", "bleeding"]);
    let status = status_list(&r, &h, &shown);
    let kinds: Vec<EntryKind> = status.iter().map(|s| s.kind).collect();
    assert_eq!(
        kinds,
        [
            EntryKind::Pressure,
            EntryKind::OxygenLow,
            EntryKind::Displayed,
            EntryKind::Displayed,
            EntryKind::Displayed
        ]
    );
    // Oxygen at 50 or more: no low-oxygen entry; no hull: no entry either.
    h.hull_oxygen = Some(60.0);
    assert!(
        status_list(&r, &h, &shown)
            .iter()
            .all(|s| s.kind != EntryKind::OxygenLow)
    );
    h.hull_oxygen = None;
    assert!(
        status_list(&r, &h, &shown)
            .iter()
            .all(|s| s.kind != EntryKind::OxygenLow)
    );
}

fn ui() -> Option<Ui> {
    let res = crate::ui::UiResources {
        styles: Arc::new(crate::style::StyleRegistry::default()),
        fonts: Arc::new(abyssal_core::collections::HashMap::default()),
        install_root: Arc::from(std::path::Path::new("/nonexistent")),
        language: "English".into(),
        hud_scale: 1.0,
        inventory_scale: 1.0,
        text_scale: 1.0,
    };
    Ui::new(res, (1920, 1080)).ok()
}

#[test]
fn icons_hide_after_delay_and_sort() {
    let Some(ui) = ui() else {
        return;
    };
    let r = reg();
    let icon = |_: usize| true;
    let tip = |_: &StatusEntry| String::new();
    let h = health(vec![
        a(&r, "hidden", 5.0, 0.0, None),
        a(&r, "bleeding", 20.0, 2.0, Some(0)),
    ]);
    let mut bar = HealthBar::default();
    let dt = 1.0 / 60.0;
    for _ in 0..60 {
        bar.tick(&ui, &r, &h, &icon, &tip, true, dt);
    }
    // Sorted by the status list: "hidden" (dps 0) first = rightmost.
    let ids: Vec<&str> = bar
        .row
        .iter()
        .map(|i| r.prefabs[i.prefab].identifier.as_str())
        .collect();
    assert_eq!(ids, ["hidden", "bleeding"]);
    assert!(bar.row[1].flash > 0.0, "dps > 1 flashes");
    for _ in 0..(5 * 60) {
        bar.tick(&ui, &r, &h, &icon, &tip, true, dt);
    }
    assert_eq!(bar.row.len(), 1);
    assert_eq!(bar.hidden_row.len(), 1, "moved to the hidden row after 5 s");
    // The affliction ends: its icon is removed from either row.
    let h2 = health(vec![a(&r, "bleeding", 20.0, 2.0, Some(0))]);
    for _ in 0..40 {
        bar.tick(&ui, &r, &h2, &icon, &tip, true, dt);
    }
    assert!(bar.hidden_row.is_empty());
}

#[test]
fn shadow_follows_after_the_delay_and_pulses() {
    let Some(ui) = ui() else {
        return;
    };
    let r = reg();
    let icon = |_: usize| true;
    let tip = |_: &StatusEntry| String::new();
    let mut h = health(Vec::new());
    let mut bar = HealthBar::default();
    let dt = 1.0 / 60.0;
    bar.tick(&ui, &r, &h, &icon, &tip, true, dt);
    assert_eq!(bar.shadow, 1.0);
    h.vitality = 50.0;
    bar.attacked();
    for _ in 0..30 {
        bar.tick(&ui, &r, &h, &icon, &tip, true, dt);
    }
    assert_eq!(bar.shadow, 1.0, "held during the 1 s delay");
    assert!(bar.bar_scale >= 1.0);
    for _ in 0..45 {
        bar.tick(&ui, &r, &h, &icon, &tip, true, dt);
    }
    assert!(bar.shadow < 1.0 && bar.shadow > 0.5, "{}", bar.shadow);
    for _ in 0..60 {
        bar.tick(&ui, &r, &h, &icon, &tip, true, dt);
    }
    assert!((bar.shadow - 0.5).abs() < 1e-4);
    assert_eq!(bar.bar_scale, 1.0, "pulsation over");
}

fn model_with(own: HudHealth) -> CharHudModel {
    CharHudModel {
        afflictions: Arc::new(reg()),
        own: Some(own),
        allow_input: true,
        ..CharHudModel::default()
    }
}

#[test]
fn health_key_state_machine() {
    let mut hud = CharacterHud::new(1920, 1080, 1.0, 1.0, 46);
    let mut model = model_with(health(Vec::new()));
    // No focus: the own window opens.
    assert_eq!(hud.health_key(&model), HealthKey::OpenedOwn);
    assert!(hud.window_open());
    assert_eq!(hud.window_owner(), Some(1));
    // Any window open: closed.
    assert_eq!(
        hud.health_key(&model),
        HealthKey::Closed { deselect: false }
    );
    assert!(!hud.window_open());
    // A focused character: the interaction update gets the key, and
    // selecting it opens its window on the left.
    model.focus_character = Some(FocusCharacter {
        character: 9,
        position: [0.0; 2],
        name: "Other".into(),
        name_color: Color::WHITE,
        can_play: false,
        can_grab: false,
        can_heal: true,
        title: None,
        hint: None,
    });
    assert_eq!(hud.health_key(&model), HealthKey::Pass);
    hud.after_interaction(Some(1), Some(9), None, true, true);
    assert_eq!(hud.window_owner(), Some(9));
    // Its window closes with the key and deselects it.
    assert_eq!(hud.health_key(&model), HealthKey::Closed { deselect: true });
    // A deselected character's window closes by itself.
    hud.after_interaction(Some(1), Some(9), None, true, true);
    assert!(hud.window_open());
    hud.after_interaction(Some(1), None, Some(9), false, true);
    assert!(!hud.window_open());
    // No input allowed: the key does nothing.
    model.allow_input = false;
    model.focus_character = None;
    assert_eq!(hud.health_key(&model), HealthKey::Pass);
}

#[test]
fn limb_colours_and_auto_selection() {
    let r = reg();
    let mut h = health(vec![
        a(&r, "bleeding", 20.0, 2.0, Some(2)),
        a(&r, "burn", 3.0, 0.0, Some(3)),
        a(&r, "buff", 50.0, 0.0, Some(4)),
    ]);
    // Torso (2): negative 20 → c1 = c2 = lerp(Orange, Red, 0.8).
    let (c1, c2) = limbs::limb_colors(&r, &h, 2, true);
    assert_eq!(c1, c2);
    assert_eq!((c1.r, c1.g, c1.b), (255, 33, 0));
    // A value in (0, 5) counts as 10.
    let (c1, _) = limbs::limb_colors(&r, &h, 3, true);
    assert_eq!((c1.r, c1.g), (255, 99));
    // Buffs: positive = 0.2 × 50 = 10 → lerp(Orange, Lime, 0.4).
    let (c1, c2) = limbs::limb_colors(&r, &h, 4, true);
    assert_eq!(c1, c2);
    assert_eq!((c1.r, c1.g, c1.b), (153, 201, 0));
    // Nothing: orange.
    assert_eq!(
        limbs::limb_colors(&r, &h, 0, true).0,
        Color::rgba(255, 165, 0, 255)
    );
    // Dead: 0.75 toward black.
    h.alive = false;
    let (c1, _) = limbs::limb_colors(&r, &h, 0, true);
    assert_eq!((c1.r, c1.g), (63, 41));
    h.alive = true;
    let ind = |_: abyssal_content::characters::LimbType| Some(2usize);
    assert_eq!(limbs::auto_select(&r, &h, &ind), Some(2));
    // Every limb of the torso severed: the next damaged limb health.
    h.limbs[2].all_severed = true;
    assert_eq!(limbs::auto_select(&r, &h, &ind), Some(3));
    // Nothing at all: the main limb.
    let h = health(Vec::new());
    assert_eq!(limbs::auto_select(&r, &h, &ind), Some(1));
}

/// §13.3 regression: the HUD update runs on the model built before the
/// frame's ticks (the previous frame's camera, and the barrel aimed at the
/// previous frame's cursor); the model is then moved to this frame (camera
/// and barrel after the ticks, aimed at this frame's cursor) and drawn. The
/// crosshair must be placed from the drawn model: placed in the update it
/// trails the pointer by a frame whenever the cursor or the view moves
/// (here the cursor moves 16 px and the camera 7 px per frame).
#[test]
fn crosshair_is_placed_with_the_drawn_frame() {
    let Some(mut ui) = ui() else {
        return;
    };
    let mouse = [1250.0, 420.0];
    let cell = |x: f32, y: f32| crate::hud::inventory::Icon {
        texture: Arc::from(std::path::Path::new("crosshairs.png")),
        source: [x, y, 256.0, 256.0],
        origin: [0.5, 0.5],
    };
    // A frame's model: the barrel 300 px left of and 80 px below the cursor
    // on screen, its line through `aimed` (the cursor of that frame).
    let frame = |camera_x: f32, aimed: [f32; 2]| {
        let camera = HudCamera {
            position: [camera_x, 200.0],
            zoom: 1.3,
            screen: [1920.0, 1080.0],
            ..HudCamera::default()
        };
        let barrel = camera.to_world([mouse[0] - 300.0, mouse[1] + 80.0]);
        let target = camera.to_world(aimed);
        let mut model = model_with(health(Vec::new()));
        model.camera = camera;
        model.crosshair = Some(CrosshairModel {
            crosshair: Some(cell(0.0, 256.0)),
            pointer: Some(cell(256.0, 256.0)),
            scale: 0.2,
            barrel,
            rotation: (target[1] - barrel[1]).atan2(target[0] - barrel[0]),
            spread: 2.0f32.to_radians(),
            reloading: false,
            active: true,
            pointer_at_cursor_scale: false,
        });
        model
    };
    let mut hud = CharacterHud::new(1920, 1080, 1.0, 1.0, 46);
    let input = CharHudInput {
        mouse,
        dt: 1.0 / 60.0,
        ..CharHudInput::default()
    };
    let out = hud.update(
        &mut ui,
        &frame(1000.0, [mouse[0] - 15.0, mouse[1] + 6.0]),
        &input,
    );
    assert!(out.hide_cursor, "an active crosshair hides the cursor");
    let drawn = frame(1007.0, mouse);
    struct NoTexts;
    impl HudTexts for NoTexts {
        fn text(&self, _: &str) -> Option<String> {
            None
        }
    }
    let mut list = UiDrawList::new((1920, 1080));
    hud.draw_prompts(&mut ui, &mut list, &drawn, &NoTexts);
    let centres: Vec<[f32; 2]> = list
        .cmds
        .iter()
        .filter_map(|c| match c {
            crate::draw::DrawCmd::Quad { dst, .. } => {
                Some([dst[0] + dst[2] / 2.0, dst[1] + dst[3] / 2.0])
            }
            _ => None,
        })
        .collect();
    assert_eq!(centres.len(), 2, "crosshair and pointer");
    for q in centres {
        assert!(
            (q[0] - mouse[0]).abs() < 0.01 && (q[1] - mouse[1]).abs() < 0.01,
            "not concentric with the cursor: {q:?}"
        );
    }
}

/// `level-rendering.md` §20 item 7: marks in the world follow a view that
/// turns.
#[test]
fn a_turned_view_turns_the_marks() {
    let camera = HudCamera {
        position: [100.0, 50.0],
        zoom: 2.0,
        rotation: std::f32::consts::FRAC_PI_2,
        ..HudCamera::default()
    };
    // Right of the centre is below it when turned a quarter clockwise.
    let s = camera.to_screen([110.0, 50.0]);
    assert!(
        (s[0] - 960.0).abs() < 1e-3 && (s[1] - 560.0).abs() < 1e-3,
        "{s:?}"
    );
    let back = camera.to_world(s);
    assert!((back[0] - 110.0).abs() < 1e-3 && (back[1] - 50.0).abs() < 1e-3);
}

struct NoTexts;

impl HudTexts for NoTexts {
    fn text(&self, _: &str) -> Option<String> {
        None
    }
}

/// The prosthesis panel (§7.3 item 7): its tick box, what it hides, and who
/// may see it.
#[test]
fn the_prosthesis_panel_is_ticked_on_and_off() {
    use abyssal_content::prefabs::inventory::slot;
    let Some(mut ui) = ui() else { return };
    let mut hud = CharacterHud::new(1920, 1080, 1.0, 1.0, 46);
    let mut own = health(Vec::new());
    let icon = crate::hud::inventory::Icon {
        texture: Arc::from(std::path::Path::new("x.png")),
        source: [0.0, 0.0, 126.0, 374.0],
        origin: [0.5, 0.5],
    };
    own.limbs[2].sprite = Some(icon);
    own.limbs[2].area = [80.0, 180.0, 30.0, 40.0];
    own.prosthetic_limbs = vec![(slot::RIGHT_HAND_PROSTHETIC, 2), (slot::HEAD, 99)];
    own.panel_access = true;
    let mut model = model_with(own);
    assert_eq!(hud.health_key(&model), HealthKey::OpenedOwn);
    assert!(hud.health_panel(&model).is_none());
    // The quick action opens it with a flash half a second later.
    hud.open_panel(1, 1);
    let idle = CharHudInput {
        dt: 0.3,
        ..CharHudInput::default()
    };
    hud.update(&mut ui, &model, &idle);
    assert!(hud.window().is_some_and(|w| w.panel && !w.flashing()));
    hud.update(&mut ui, &model, &idle);
    let w = hud.window().expect("open");
    assert!(w.flashing());
    // No limb is chosen meanwhile.
    assert_eq!((w.selected, w.hovered), (None, None));
    let panel = hud.health_panel(&model).expect("a panel");
    assert_eq!(panel.owner, 1);
    let frame = hud.window_frame().expect("open");
    assert_eq!(panel.limbs.len(), 1, "a limb health that is not there");
    let limb = panel.limbs[0].1;
    assert!(frame.contains([limb.x as f32, limb.y as f32]) && limb.w > 0);
    // A click on the box: the press counts too.
    let mut list = UiDrawList::new((1920, 1080));
    hud.draw_health(&mut ui, &mut list, &model, &NoTexts);
    let r = hud.window().and_then(|w| w.tick);
    let r = r.expect("the tick box");
    let mut click = CharHudInput {
        mouse: [r.x as f32 + 1.0, r.y as f32],
        primary_clicked: true,
        dt: 0.01,
        ..CharHudInput::default()
    };
    // Released there after a drag: nothing.
    assert!(hud.update(&mut ui, &model, &click).actions.is_empty());
    click.primary_down = true;
    let out = hud.update(&mut ui, &model, &click);
    assert_eq!(out.actions, [WindowAction::Panel]);
    assert_eq!(out.sounds, [UiSound::TickBox]);
    assert!(hud.health_panel(&model).is_none());
    // Somebody who may not look into the pockets does not see it.
    hud.update(&mut ui, &model, &click);
    assert!(hud.health_panel(&model).is_some());
    if let Some(o) = &mut model.own {
        o.panel_access = false;
    }
    hud.update(&mut ui, &model, &idle);
    assert!(hud.health_panel(&model).is_none());
    hud.draw_health(&mut ui, &mut list, &model, &NoTexts);
    assert!(hud.window().is_some_and(|w| w.tick.is_none()));
}
