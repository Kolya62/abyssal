// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

use abyssal_config::Settings;
use abyssal_platform::GameInstall;
use abyssal_steam::fake::FakeNetwork;
use abyssal_steam::{Steam, SteamId};
use abyssal_ui::{InputEvent, Layout, MouseButton, StyleRef, UiDrawList, UiResources};

use super::*;
use crate::play::client::Texts;

#[test]
fn marks_of_steam_are_left_out() {
    let text = "[h1]Slow Things[/h1]\nBy [b]somebody[/b], see [url=https://example.org/a]here[/url].\n\n\n\
                [list][*]a snail [*]another[/list][img]https://example.org/p.png[/img]Keys: [Shift] and [E]";
    let expected =
        "Slow Things\n\nBy somebody, see here.\n\n• a snail • another\nKeys: [Shift] and [E]";
    assert_eq!(plain(text), expected);
    assert_eq!(plain("no end [b"), "no end [b");
    assert_eq!(plain("[img]never closed"), "");
    assert_eq!(plain(""), "");
}

#[test]
fn the_state_of_an_item_has_one_word() {
    let state = |progress, folder: Option<&str>, outdated| ItemState {
        item: 1,
        subscribed: true,
        outdated,
        progress,
        folder: folder.map(PathBuf::from),
    };
    assert_eq!(status(None), Status::Not);
    let alien = ItemState {
        subscribed: false,
        ..state(None, Some("/a"), false)
    };
    assert_eq!(status(Some(&alien)), Status::Not);
    assert_eq!(
        status(Some(&state(Some((1, 4)), None, false))),
        Status::Loading(0.25)
    );
    assert_eq!(
        status(Some(&state(Some((0, 0)), Some("/a"), true))),
        Status::Loading(0.0)
    );
    assert_eq!(
        status(Some(&state(None, None, false))),
        Status::Loading(0.0)
    );
    assert_eq!(status(Some(&state(None, Some("/a"), true))), Status::Old);
    assert_eq!(status(Some(&state(None, Some("/a"), false))), Status::Here);
}

const ME: SteamId = SteamId(76_561_197_960_265_999);

/// The popular mods in a page as large as that of the settings, with a stand-in for Steam.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_mod_is_found_and_subscribed_to_in_every_language() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let mut painter = crate::view::cpu_paint::Painter::from_env();
    let mut problems = Vec::new();
    for language in ["English", "Russian", "German"] {
        for size in [(1920u32, 1080u32), (1280, 720)] {
            let settings = Settings {
                language: Some(language.to_owned()),
                ..Settings::default()
            };
            let texts = Texts::new(&content, &settings);
            let net = FakeNetwork::new();
            for id in 1..=60 {
                let long = "A mod with a very long name that its maker could not make any shorter";
                let item = WorkshopItem {
                    id,
                    title: if id == 1 {
                        long.to_owned()
                    } else {
                        format!("Slow Things {id}")
                    },
                    description: "[h1]What it does[/h1]\nMuch. ".repeat(40),
                    tags: [
                        "monster",
                        "item assembly",
                        "gameplay mechanics",
                        "medical",
                        "total conversion",
                    ]
                    .map(str::to_owned)
                    .to_vec(),
                    size: 123_456_789,
                    subscribers: 1_234_567,
                    ..WorkshopItem::default()
                };
                net.add_item(item, (id != 2).then(|| format!("/items/{id}").into()));
            }
            let (steam, mut worker) = Steam::by_hand(Box::new(net.account(ME, "Ann")));
            worker.turn();
            let mut seat = Seat::with(steam);
            let resources = UiResources {
                styles: Arc::clone(&content.styles),
                fonts: Arc::clone(&content.fonts),
                install_root: Arc::from(content.install_root.as_path()),
                language: language.to_owned(),
                hud_scale: 1.0,
                inventory_scale: 1.0,
                text_scale: 1.0,
            };
            let mut ui = Ui::new(resources, size).expect("ui");
            let canvas = ui.canvas();
            let at = Layout::rel(0.524, 0.653).anchor(abyssal_ui::Anchor::Center);
            let page = ui.frame(Some(canvas), at, StyleRef::Named("GUIFrame"));
            ui.recompute();
            let mut workshop = Workshop::with_pictures(&mut ui, page, &texts, None);
            let installed = ui.frame(Some(page), Layout::rel(0.1, 0.1), StyleRef::None);
            let mut changes = 0;
            let mut frames = |ui: &mut Ui, workshop: &mut Workshop, count: u32| {
                for _ in 0..count {
                    let events = ui.update(0.1);
                    let start = |_: &mut Seat| {};
                    let now = (&mut *ui, &events[..], &texts as &dyn MenuTexts);
                    changes += u32::from(workshop.update(now, installed, &mut seat, &start, 0.1));
                    worker.turn();
                }
                changes
            };
            let words = |ui: &Ui| {
                ui.text_places()
                    .into_iter()
                    .map(|(t, _)| t.to_lowercase())
                    .collect::<Vec<_>>()
            };
            let mut click = |ui: &mut Ui, workshop: &mut Workshop, node: NodeId| {
                let at = ui.rect(node).center().map(|v| v as f32);
                ui.input(&InputEvent::PointerMoved(at));
                frames(ui, workshop, 1);
                for pressed in [true, false] {
                    let button = MouseButton::Left;
                    ui.input(&InputEvent::Button { button, pressed });
                    frames(ui, workshop, 1);
                }
                frames(ui, workshop, 20)
            };
            let [_, popular] = workshop.page().tabs();
            let before = click(&mut ui, &mut workshop, popular);
            assert!(workshop.page().is_shown() && !ui.is_visible(installed));
            assert_eq!(workshop.page().facts().items.len(), 50);
            assert_eq!(workshop.page().facts().page, (1, 2));
            let mut look = |ui: &mut Ui, name: &str| {
                let mut list = UiDrawList::new(size);
                ui.draw(&mut list);
                let name = format!("workshop-{name}-{language}-{}", size.0);
                if let Some(p) = &mut painter {
                    p.save(&list, &name);
                }
                let all = [ui.text_problems(), ui.frame_problems(&[])].concat();
                problems.extend(all.into_iter().map(|p| format!("{name}: {p}")));
            };
            look(&mut ui, "list");
            // The first one is complete at once, the second one never.
            let mut after = before;
            for id in [1, 2] {
                let row = workshop.page().row(id).expect("its row");
                click(&mut ui, &mut workshop, row);
                let [subscribe, ..] = workshop.page().buttons().expect("buttons");
                after = click(&mut ui, &mut workshop, subscribe);
            }
            assert_eq!(after, before + 1);
            let shown = words(&ui);
            assert!(
                shown.contains(&texts.game("WorkshopItemInstalled").to_lowercase()),
                "{shown:?}"
            );
            assert!(
                shown.contains(&texts.game("WorkshopItemUnsubscribe").to_lowercase()),
                "{shown:?}"
            );
            look(&mut ui, "subscribed");
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}
