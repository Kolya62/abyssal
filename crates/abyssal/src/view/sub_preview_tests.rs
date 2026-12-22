// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The submarine preview (`tab-menu.md` §5.1a): rooms on a fixture, and with
//! the install the whole window in three languages and two window sizes.

use abyssal_config::Settings;

use super::*;

#[test]
fn linked_hulls_are_one_room() {
    let doc = abyssal_xml::Document::parse(
        r#"<Submarine name="T" gameversion="1.15.40.0">
          <Hull ID="1" rect="0,100,100,100" roomname="roomname.bridge"/>
          <Hull ID="2" rect="100,100,100,100" roomname="roomname.bridge" linked="1"/>
          <Hull ID="3" rect="200,100,50,100"/>
          <Hull ID="4" rect="300,100,50,100" roomname="roomname.engine"/>
        </Submarine>"#,
    )
    .expect("fixture");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &MapPrefabs::default(), [0.0; 2])
        .expect("loads");
    let rooms = rooms(&world);
    let shape: Vec<(&str, usize)> = rooms
        .iter()
        .map(|r| (r.name.as_str(), r.hulls.len()))
        .collect();
    assert_eq!(shape, [("roomname.bridge", 2), ("roomname.engine", 1)]);
    let [a, b] = [rooms[0].hulls[0], rooms[0].hulls[1]];
    assert_eq!((b[0] - a[0], b[1], a[2]), (100.0, a[1], 100.0));
}

/// `ABYSSAL_SHOTS=<dir>` writes pictures.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_preview_shows_the_submarine_in_every_language() {
    use crate::view::tab_menu::TabMenuView;
    let install = abyssal_platform::GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    for language in ["English", "Russian", "German"] {
        for size in [(1920u32, 1080u32), (1280, 720)] {
            let settings = Settings {
                language: Some(language.to_owned()),
                ..Settings::default()
            };
            let sub = Path::new("Humpback");
            let mut menu = TabMenuView::new(&content, &settings, size, sub).expect("menu");
            menu.open_preview();
            let shown = menu.preview().expect("open");
            let texts = crate::view::tab_menu::Texts::of(&content, language);
            let started = std::time::Instant::now();
            while shown.is_waiting() {
                assert!(started.elapsed().as_secs() < 60, "no picture");
                std::thread::sleep(std::time::Duration::from_millis(5));
                shown.update(&texts, 0.016, PreviewKeys::default(), false);
            }
            let problems = shown.window().layout_problems();
            assert!(problems.is_empty(), "{language} {size:?}: {problems:?}");
            // What the mouse is on counts from the next update on.
            let point = |shown: &mut SubPreview, x: f32, y: f32| {
                let at = [size.0 as f32 * x, size.1 as f32 * y];
                shown.event(&InputEvent::PointerMoved(at));
                for _ in 0..3 {
                    shown.update(&texts, 0.016, PreviewKeys::default(), false);
                }
            };
            let save = |shown: &mut SubPreview, name: &str| {
                let mut list = UiDrawList::new(size);
                shown.draw(&mut list, true);
                assert!(list.cmds.len() > 500, "{}", list.cmds.len());
                if let Some(mut p) = crate::view::cpu_paint::Painter::from_env() {
                    p.save(&list, &format!("{name}-{language}-{}", size.0));
                }
            };
            point(shown, 0.5, 0.52);
            assert!(!shown.window().specs_shown());
            save(shown, "preview");
            // On the title.
            point(shown, 0.115, 0.123);
            assert!(shown.window().specs_shown());
            save(shown, "preview-specs");
            // Escape closes it, not the menu.
            assert!(shown.update(&texts, 0.016, PreviewKeys::default(), true));
        }
    }
}
