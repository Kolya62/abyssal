// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A click on the picture of a submarine in the New Game panel opens its
//! full-screen preview (`docs/specs/campaign-setup.md` §4.6), on the
//! install. `ABYSSAL_SHOTS=<folder>` writes pictures.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use abyssal_config::Settings;
use abyssal_platform::GameInstall;
use abyssal_ui::screens::new_game::{NewGameAction, NewGamePanel};
use abyssal_ui::{
    Anchor, InputEvent, Key, Layout, MouseButton, StyleRef, Ui, UiDrawList, UiResources,
};

use super::Texts;
use crate::view::sub_preview::{PreviewSource, ScreenPreview, SubPreview};

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_picture_opens_the_preview() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let mut painter = crate::view::cpu_paint::Painter::from_env();
    for language in ["English", "Russian", "German"] {
        let texts = Texts {
            game: abyssal_l10n::TextStore::build(&content.text_files, language),
            own: abyssal_l10n::fluent::Localizer::new(Some(language)),
        };
        for size in [(1920, 1080), (1280, 720)] {
            let about = format!("{language}-{}", size.1);
            let resources = UiResources {
                styles: Arc::new(content.styles.clone()),
                fonts: Arc::new(content.fonts.clone()),
                install_root: Arc::from(Path::new(&content.install_root)),
                language: language.to_owned(),
                hud_scale: 1.0,
                inventory_scale: 1.0,
                text_scale: 1.0,
            };
            let mut ui = Ui::new(resources.clone(), size).expect("ui");
            let frame = Layout::rel(0.6, 0.75).anchor(Anchor::Center);
            let frame = ui.frame(None, frame, StyleRef::Named("GUIFrame"));
            let mut data = content.new_game.clone();
            data.save_folder = std::env::temp_dir().join("abyssal-no-saves");
            let mut panel = NewGamePanel::build(&mut ui, frame, &texts, data);
            panel.open(&mut ui, &texts);
            let mut step = |ui: &mut Ui, events: &[InputEvent]| {
                events.iter().for_each(|e| ui.input(e));
                let events = ui.update(0.02);
                panel.update(ui, &events, 0.02, &texts)
            };
            for _ in 0..3 {
                step(&mut ui, &[]);
            }
            let click = |pressed| InputEvent::Button {
                button: MouseButton::Left,
                pressed,
            };
            // The picture is in the upper right of the panel; look for the
            // spot that reacts.
            let f = ui.rect(frame);
            let at = [
                f.x as f32 + f.w as f32 * 0.75,
                f.y as f32 + f.h as f32 * 0.25,
            ];
            step(&mut ui, &[InputEvent::PointerMoved(at)]);
            step(&mut ui, &[]);
            step(&mut ui, &[click(true)]);
            let mut actions = step(&mut ui, &[click(false)]);
            actions.extend(step(&mut ui, &[]));
            let Some(NewGameAction::Preview(index)) = actions.first() else {
                panic!("{about}: {} other actions", actions.len());
            };
            let sub = &content.new_game.subs[*index];
            let source = PreviewSource {
                prefabs: Arc::clone(&content.prefabs),
                root: Arc::from(Path::new(&content.install_root)),
            };
            let preview =
                SubPreview::open(&source, resources, size, &texts, &sub.info, sub.vanilla);
            let mut preview =
                ScreenPreview::new(preview.expect("opens"), &Settings::default().controls);
            preview.event(&InputEvent::PointerMoved(at));
            let started = Instant::now();
            while preview.inner().is_waiting() {
                assert!(started.elapsed().as_secs() < 60, "no picture");
                std::thread::sleep(Duration::from_millis(5));
                assert!(!preview.update(&texts, 0.016).0);
            }
            let problems = preview.inner().window().layout_problems();
            assert!(problems.is_empty(), "{about}: {problems:?}");
            let mut list = UiDrawList::new(size);
            ui.draw_layers(&mut list, &mut |_, _, _| {});
            let below = list.cmds.len();
            preview.draw(&mut list);
            // The pointer is over it, so the last thing drawn is the cursor.
            assert!(list.cmds.len() > below + 500, "{about}");
            if let Some(p) = &mut painter {
                p.save(&list, &format!("new-game-preview-{about}"));
            }
            // Escape closes it.
            preview.event(&InputEvent::Key {
                key: Key::Escape,
                pressed: true,
                repeat: false,
                code: Some("Escape".to_owned()),
            });
            assert!(preview.update(&texts, 0.016).0);
            assert_eq!(preview.pointer(), Some(at));
        }
    }
}
