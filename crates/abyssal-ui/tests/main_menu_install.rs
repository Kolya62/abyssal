// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Main menu geometry with the install's styles against the derived tables
//! of `docs/specs/main-menu.md` §4.6 and §5.3. Needs `ABYSSAL_GAME_DIR`.

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_font::{StyleFile, collect_fonts};
use abyssal_ui::screens::main_menu::{MainMenu, MenuData, MenuTexts, Panel};
use abyssal_ui::screens::settings_menu::{SettingsContext, SettingsMenu, Tab};
use abyssal_ui::screens::xml_layout::XmlContext;
use abyssal_ui::{StyleRegistry, StyleSource, Ui, UiResources};
use abyssal_xml::Document;

struct Keys;
impl MenuTexts for Keys {
    fn game(&self, key: &str) -> String {
        key.to_owned()
    }
    fn own(&self, key: &str, _args: &[(&str, &str)]) -> String {
        key.to_owned()
    }
}

fn install() -> Option<PathBuf> {
    std::env::var_os("ABYSSAL_GAME_DIR").map(PathBuf::from)
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn geometry_matches_the_spec_tables() {
    let root = install().expect("ABYSSAL_GAME_DIR");
    let bytes = std::fs::read(root.join("Content/UI/style.xml")).expect("style.xml");
    let doc = Document::parse_bytes(&bytes).expect("parse style.xml");
    let resolve_root = root.clone();
    let resolve = move |p: &str| -> Option<PathBuf> {
        let path = resolve_root.join(p);
        path.exists().then_some(path)
    };
    let styles = StyleRegistry::build(&[StyleSource {
        root: &doc.root,
        priority: 0,
        resolve: &resolve,
    }]);
    let fonts: HashMap<_, _> = collect_fonts(&[StyleFile {
        root: &doc.root,
        priority: 0,
        resolve: &resolve,
    }]);
    let resources = UiResources {
        styles: Arc::new(styles),
        fonts: Arc::new(fonts),
        install_root: Arc::from(Path::new(&root)),
        language: "English".into(),
        hud_scale: 1.0,
        inventory_scale: 1.0,
        text_scale: 1.0,
    };
    let none = |_: &str| None;
    let data = MenuData {
        tutorials: &[],
        completed: &[],
        credits: None,
        xml: XmlContext {
            language: "English",
            game_version: [1, 15, 40, 0],
            dismissed: &[],
            resolve: &none,
        },
    };
    for (screen, settings_w, right) in [((1920, 1080), 1152, 1824), ((1280, 720), 768, 1216)] {
        let mut ui = Ui::new(resources.clone(), screen).expect("ui");
        let mut menu = MainMenu::build(&mut ui, &Keys, "0", "0", &data);
        let mut actions = Vec::new();
        menu.select(&mut ui, Panel::Settings, &mut actions);
        ui.update(0.0);
        let frame = ui.rect(menu.settings_frame());
        assert_eq!(frame.w, settings_w, "{screen:?} settings width");
        assert_eq!(frame.right(), right, "{screen:?} settings right edge");
        assert_eq!(frame.center()[1], screen.1 as i32 / 2, "{screen:?} centred");
    }
    let mut ui = Ui::new(resources, (1920, 1080)).expect("ui");
    let menu = MainMenu::build(&mut ui, &Keys, "0", "0", &data);
    ui.update(0.0);
    let column = ui.rect(menu.column());
    assert_eq!(column, abyssal_ui::Rect::new(50, 81, 576, 918));

    // Settings menu frame (`settings-menu.md` §2.2).
    let mut actions = Vec::new();
    let mut menu = menu;
    menu.select(&mut ui, Panel::Settings, &mut actions);
    let settings = SettingsMenu::build(
        &mut ui,
        menu.settings_frame(),
        &Keys,
        &abyssal_config::Settings::default(),
        SettingsContext::default(),
        true,
        Tab::Graphics,
    );
    ui.update(0.0);
    ui.update(0.0);
    assert_eq!(
        ui.rect(settings.root()),
        abyssal_ui::Rect::new(672, 108, 1152, 864)
    );
}
