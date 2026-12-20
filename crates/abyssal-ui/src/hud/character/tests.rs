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
        fonts: Arc::new(std::collections::HashMap::new()),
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
        can_grab: false,
        can_heal: true,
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
