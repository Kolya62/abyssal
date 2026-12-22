// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The graphics page of the settings menu with the install's styles, fonts
//! and texts: our own image quality settings fit under the original's
//! (`docs/specs/settings-menu.md` §4). `ABYSSAL_SHOTS=<folder>` writes
//! pictures.

use std::path::Path;
use std::sync::Arc;

use abyssal_config::{AntiAliasing, Settings};
use abyssal_platform::GameInstall;
use abyssal_ui::screens::settings_menu::{SettingsContext, SettingsMenu, Tab};
use abyssal_ui::{Anchor, Layout, StyleRef, Ui, UiDrawList, UiResources};

use super::Texts;

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_graphics_page_fits_in_every_language() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let mut painter = crate::view::cpu_paint::Painter::from_env();
    let mut settings = Settings::default();
    settings.graphics.anti_aliasing = AntiAliasing::Smaa;
    let context = SettingsContext {
        resolutions: vec![(1280, 720), (1920, 1080)],
        displays: vec!["DP-1".to_owned()],
        ..SettingsContext::default()
    };
    for language in ["English", "Russian", "German"] {
        let texts = Texts {
            game: abyssal_l10n::TextStore::build(&content.text_files, language),
            own: abyssal_l10n::fluent::Localizer::new(Some(language)),
        };
        for size in [(1920, 1080), (1280, 720)] {
            let resources = UiResources {
                styles: Arc::new(content.styles.clone()),
                fonts: Arc::new(content.fonts.clone()),
                install_root: Arc::from(Path::new(&content.install_root)),
                language: language.to_owned(),
                hud_scale: 1.0,
                inventory_scale: 1.0,
                text_scale: 1.0,
            };
            let mut ui = Ui::new(resources, size).expect("ui");
            // The frame of the main menu (`settings-menu.md` §2.2).
            let frame = Layout::rel(0.6, 0.8).anchor(Anchor::Center);
            let frame = ui.frame(None, frame, StyleRef::None);
            let tab = Tab::Graphics;
            let menu = SettingsMenu::build(
                &mut ui,
                frame,
                &texts,
                &settings,
                context.clone(),
                true,
                tab,
            );
            ui.update(0.0);
            ui.update(0.0);
            let problems = menu.layout_problems(&ui, tab);
            assert!(problems.is_empty(), "{language} {size:?}: {problems:#?}");
            if let Some(p) = &mut painter {
                let mut list = UiDrawList::new(size);
                ui.draw(&mut list);
                p.save(&list, &format!("settings-{language}-{}", size.0));
            }
        }
    }
}
