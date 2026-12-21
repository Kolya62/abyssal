// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `loading-screen.md` §15 unit tests (hand-written data only).

use super::*;

#[test]
fn startup_progress_mapping() {
    // Core only: the core covers [0.01, 1.0].
    let core = StartupProgress { regular: 0 };
    assert_eq!(core.core_range(), (0.01, 1.0));
    assert_eq!(StartupProgress::state(0.01), 1.69);
    assert_eq!(StartupProgress::state(1.0), 70.0);
    // Core + 2 mods: N = 3.
    let p = StartupProgress { regular: 2 };
    let (s, e) = p.core_range();
    assert!((s - 0.01).abs() < 1e-6 && (e - 0.34).abs() < 1e-6);
    let (a, b) = p.regular_range(0);
    let (c, d) = p.regular_range(1);
    assert!((a - 0.34).abs() < 1e-6 && (b - 0.67).abs() < 1e-6);
    assert!((c - b).abs() < 1e-6 && (d - 1.0).abs() < 1e-6);
    // First file reports 0, the last (n − 1)/n.
    assert_eq!(StartupProgress::file_fraction(0, 4), 0.0);
    assert_eq!(StartupProgress::file_fraction(3, 4), 0.75);
}

#[test]
fn status_texts() {
    let l = "Loading...";
    let p = "Press any key to continue";
    assert_eq!(status_text(-1.0, l, p), "LOADING...");
    assert_eq!(status_text(0.0, l, p), "LOADING... 0 %");
    assert_eq!(status_text(37.5, l, p), "LOADING... 38 %");
    assert_eq!(status_text(70.0, l, p), "LOADING... 70 %");
    assert_eq!(status_text(100.0, l, p), "PRESS ANY KEY TO CONTINUE");
    assert_eq!(status_text(37.0, "Загрузка...", p), "ЗАГРУЗКА... 37 %");
    assert_eq!(status_text(37.0, "", p), " 37 %");
}

#[test]
fn close_rule_truth_table() {
    let input = |key_held, clicked, focused| CloseInput {
        key_held,
        clicked,
        focused,
    };
    assert!(!should_close(99.0, false, input(true, true, true)));
    assert!(should_close(100.0, false, input(false, false, false)));
    assert!(!should_close(100.0, true, input(false, false, true)));
    assert!(should_close(100.0, true, input(true, false, true)));
    assert!(should_close(100.0, true, input(false, true, true)));
    assert!(!should_close(100.0, true, input(true, true, false)));
}

#[test]
fn tick_pacing_runs_at_about_half_speed() {
    for (fps, expected) in [(144.0, 30.0), (60.0, 30.0), (25.0, 25.0), (10.0, 10.0)] {
        let mut c = LoadingClock::default();
        let frames = (fps * 10.0) as usize;
        let ticks = (0..frames).filter(|_| c.frame(1.0 / fps)).count();
        let per_second = ticks as f64 / 10.0;
        assert!(
            (per_second - expected).abs() <= 1.5,
            "{fps} fps: {per_second} ticks/s"
        );
        assert!((c.total - ticks as f64 * STEP).abs() < 1e-9);
    }
}

#[test]
fn background_choice() {
    let types = vec![
        PortraitSource {
            use_in_random: false,
            portraits: vec!["end"],
        },
        PortraitSource {
            use_in_random: true,
            portraits: vec![],
        },
        PortraitSource {
            use_in_random: true,
            portraits: vec!["city1", "city2"],
        },
    ];
    // First draw picks the type (index among eligible), the second the
    // portrait.
    let mut seq = vec![1, 5].into_iter();
    let mut int = |_| seq.next().unwrap_or(0);
    assert_eq!(choose_background(&types, &[], &mut int), Some("city2"));
    // A chosen type without portraits gives the default.
    let mut seq = vec![0, 5].into_iter();
    let mut int = |_| seq.next().unwrap_or(0);
    assert_eq!(choose_background(&types, &[], &mut int), None);
    // The first mission with portraits overrides.
    let missions = vec![vec![], vec!["m1", "m2"], vec!["m3"]];
    let mut seq = vec![1, 0, 3].into_iter();
    let mut int = |_| seq.next().unwrap_or(0);
    assert_eq!(choose_background(&types, &missions, &mut int), Some("m2"));
    assert_eq!(choose_background::<&str>(&[], &[], &mut |_| 0), None);
}

#[test]
fn decoration_frames_and_quads() {
    assert_eq!(MAP_SHEET.cell(), [341, 128]);
    assert_eq!(GRAPH_SHEET.cell(), [256, 73]);
    for (d, map, graph) in [(0.0, 0, 0), (0.5, 15, 20), (0.999, 29, 39), (1.0, 29, 39)] {
        assert_eq!(MAP_SHEET.frame(d), map);
        assert_eq!(GRAPH_SHEET.frame(d), graph);
    }
    assert_eq!(MAP_SHEET.cell_rect(7), [341.0, 128.0, 341.0, 128.0]);
    assert_eq!(
        GRAPH_SHEET.cell_rect(5),
        [1025.0 + 256.0, 1259.0 + 73.0, 256.0, 73.0]
    );
    // 1920×1080: map x 1559.8…1900.8, y 10.8…138.8.
    let m = map_quad(1920.0, 1080.0);
    assert!((m[0] - 1559.8).abs() < 0.01 && (m[0] + m[2] - 1900.8).abs() < 0.01);
    assert!((m[1] - 10.8).abs() < 0.01 && (m[1] + m[3] - 138.8).abs() < 0.01);
    // The graph sits wholly above Y₂ (128-px origin quirk).
    let g = graph_quad(1920.0, 1080.0, 848.0);
    assert_eq!(g[1], 720.0);
    assert_eq!(g[1] + g[3], 793.0);
    let g = graph_quad(1280.0, 720.0, 560.0);
    assert!((g[1] - (560.0 - 128.0 * 720.0 / 1080.0)).abs() < 1e-3);
    assert_eq!(
        flip([10.0, 20.0, 5.0, 6.0], true, true),
        [15.0, 26.0, -5.0, -6.0]
    );
    // T = 0: all Perlin values 0.5 → map frame 15, graph frame 20.
    let d = decoration_noise(0.0);
    assert_eq!((MAP_SHEET.frame(d), GRAPH_SHEET.frame(d)), (15, 20));
}

#[test]
fn readout_bands() {
    let strings = vec!["ONE".to_owned(), "TWO".to_owned()];
    let mut int = |max: i32| max - 1;
    assert_eq!(readout_step(0.1, "", &strings, &mut int), "TWO");
    // Without the fixed strings: random characters.
    assert_eq!(readout_step(0.1, "", &[], &mut int), "999999999");
    assert_eq!(readout_step(0.25, "", &strings, &mut |_| 0), "AAAAAAAAA");
    assert_eq!(readout_step(0.4, "", &strings, &mut |_| 7), "07 07 07 07");
    assert_eq!(readout_step(0.7, "kept", &strings, &mut int), "kept");
}

#[test]
fn picker_order_positions_and_hover() {
    let langs = ["Russian", "English", "German", "Brazilian Portuguese"]
        .map(|l| (l.to_owned(), l.to_owned()))
        .to_vec();
    let order: Vec<String> = picker_order(langs).into_iter().map(|(i, _)| i).collect();
    assert_eq!(
        order,
        ["English", "Brazilian Portuguese", "German", "Russian"]
    );
    assert_eq!(picker_position(0, 13, 1920.0, 1080.0), [96.0, 324.0]);
    let p = picker_position(2, 13, 1920.0, 1080.0);
    assert!((p[1] - (324.0 + 2.0 * 540.0 / 13.0)).abs() < 1e-3);
    assert_eq!(picker_font_px(1080.0), 30);
    assert_eq!(picker_font_px(720.0), 20);
    assert!(!strictly_inside([10.0, 10.0], [10.0, 10.0], [5.0, 5.0]));
    assert!(strictly_inside([11.0, 11.0], [10.0, 10.0], [5.0, 5.0]));
    assert!(!strictly_inside([15.0, 12.0], [10.0, 10.0], [5.0, 5.0]));
    assert!(has_cjk("日本語") && has_cjk("한국어") && !has_cjk("Русский"));
}

#[test]
fn tip_freezes_and_repicks() {
    let mut s = LoadingScreen::new(Path::new("/nonexistent"), (1920, 1080));
    s.offer_tips(&[]);
    assert_eq!(s.tip(), None);
    s.offer_tips(&["first".to_owned()]);
    s.offer_tips(&["second".to_owned()]);
    assert_eq!(s.tip(), Some("first"));
    s.repick_tip(&["andra".to_owned()]);
    assert_eq!(s.tip(), Some("andra"));
}

#[test]
fn draws_without_install_files() {
    let mut s = LoadingScreen::new(Path::new("/nonexistent"), (1280, 720));
    s.frozen_time = Some(0.0);
    let mut list = UiDrawList::new((1280, 720));
    s.draw(&mut list, [0.0, 0.0]);
    // Only the blend switches: nothing else can be drawn.
    assert_eq!(
        list.cmds,
        [DrawCmd::Additive(true), DrawCmd::Additive(false)]
    );
}

/// An in-game load shows a new tip (loading-screen §2.3): opening clears
/// the previous one, so the round's tip must be picked after opening.
#[test]
fn a_round_load_keeps_the_tip_picked_after_opening() {
    let mut s = LoadingScreen::new(Path::new("/nonexistent"), (1920, 1080));
    s.offer_tips(&["Startup tip".to_owned()]);
    assert_eq!(s.tip(), Some("Startup tip"));
    s.open_for_round(true, None);
    assert_eq!(s.tip(), None, "opening clears the old tip");
    s.repick_tip(&["Round tip".to_owned()]);
    assert_eq!(s.tip(), Some("Round tip"));
}
