// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! NPC interaction markers with the install's styles and fonts
//! (`npc-interactions.md` §6.1–§6.3, AGENTS.md §5 layout rule): every
//! interaction type with a style resolves its sprite, and the indicator
//! labels (NPC titles, long made-up English, Russian and German values)
//! stay on screen at 1920 × 1080 and 1280 × 720 wherever the icon is.
//! Needs `ABYSSAL_GAME_DIR`.

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_font::{StyleFile, collect_fonts};
use abyssal_ui::hud::character::model::HudCamera;
use abyssal_ui::hud::events::markers::{self, Bubble, IconTarget, label_rect};
use abyssal_ui::{StyleRegistry, StyleSource, Ui, UiDrawList, UiResources};
use abyssal_xml::Document;

fn ui(language: &str, size: (u32, u32)) -> Option<Ui> {
    let root = PathBuf::from(std::env::var_os("ABYSSAL_GAME_DIR")?);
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
    let res = UiResources {
        styles: Arc::new(styles),
        fonts: Arc::new(fonts),
        install_root: Arc::from(Path::new(&root)),
        language: language.into(),
        hud_scale: 1.0,
        inventory_scale: 1.0,
        text_scale: 1.0,
    };
    Some(Ui::new(res, size).expect("ui"))
}

const TYPES: [&str; 7] = [
    "Store",
    "Crew",
    "Upgrade",
    "PurchaseSub",
    "MedicalClinic",
    "Talk",
    "Examine",
];

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn interaction_styles_exist_as_the_spec_lists_them() {
    let Some(ui) = ui("English", (1920, 1080)) else {
        return;
    };
    let styles = &ui.resources().styles;
    for t in TYPES {
        assert!(
            styles
                .style(&format!("CampaignInteractionIcon.{t}"))
                .is_some(),
            "icon {t}"
        );
        let bubble = styles
            .style(&format!("CampaignInteractionBubble.{t}"))
            .is_some();
        // §6.1: no bubble for MedicalClinic and Examine.
        assert_eq!(
            bubble,
            !matches!(t, "MedicalClinic" | "Examine"),
            "bubble {t}"
        );
    }
    let store = styles
        .style("CampaignInteractionIcon.Store")
        .expect("store");
    assert_eq!(
        (store.color.r, store.color.g, store.color.b),
        (206, 162, 138),
        "Store colour (§6.1)"
    );
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn indicator_labels_stay_on_screen() {
    let titles = [
        (
            "English",
            "Human Resources Manager of the Coalition Outpost",
        ),
        ("Russian", "Менеджер по персоналу коалиционного аванпоста"),
        (
            "German",
            "Personalverantwortlicher des Koalitionsaußenpostens",
        ),
    ];
    for size in [(1920u32, 1080u32), (1280, 720)] {
        for (language, title) in titles {
            let Some(mut ui) = ui(language, size) else {
                return;
            };
            let screen = [size.0 as f32, size.1 as f32];
            let camera = HudCamera {
                position: [0.0, 0.0],
                zoom: 1.0,
                screen,
                ..HudCamera::default()
            };
            // Icons all over the screen and beyond it (clamped to the
            // ellipse); nearer than 100 units to the view centre they hide
            // (§6.3).
            let mut list = UiDrawList::default();
            for (px, py) in [
                (-5000.0, 0.0),
                (5000.0, 0.0),
                (0.0, 5000.0),
                (0.0, -5000.0),
                (-930.0, 520.0),
                (900.0, -500.0),
            ] {
                let target = IconTarget {
                    position: [px, py],
                    style: "CampaignInteractionIcon.Crew".to_owned(),
                    label: Some(title.to_owned()),
                    same_hull: false,
                    examine: false,
                    item: false,
                };
                // Where the icon lands: draw once with the mouse far away
                // to find the quad, then measure the label there.
                let before = list.cmds.len();
                markers::draw_icons(
                    &mut ui,
                    &mut list,
                    &camera,
                    [0.0, 0.0],
                    std::slice::from_ref(&target),
                    [-1e6, -1e6],
                );
                assert!(list.cmds.len() > before, "{language} {px},{py}: icon drawn");
                let text = abyssal_ui::hud::character::paint::measure(&mut ui, "Font", title);
                assert!(text[0] > 100.0, "{language}: measured {text:?}");
                for centre in [
                    [20.0, screen[1] / 2.0],
                    [screen[0] - 20.0, screen[1] / 2.0],
                    [screen[0] / 2.0, 2.0],
                    [screen[0] / 2.0, screen[1] - 2.0],
                    [0.1 * screen[0], 0.1 * screen[1]],
                    [0.9 * screen[0], 0.9 * screen[1]],
                ] {
                    let r = label_rect(centre, 35.0, text, screen);
                    assert!(
                        r[0] >= 0.0
                            && r[1] >= 0.0
                            && r[0] + r[2] <= screen[0] + 0.5
                            && r[1] + r[3] <= screen[1] + 0.5,
                        "{language} {size:?}: label {r:?} leaves the screen"
                    );
                }
            }
            // The bubble beside a head is drawn for a styled type.
            let before = list.cmds.len();
            markers::draw_bubbles(
                &mut ui,
                &mut list,
                &camera,
                &[Bubble {
                    head: [0.0, 0.0],
                    style: "CampaignInteractionBubble.Store".to_owned(),
                }],
            );
            assert!(list.cmds.len() > before);
        }
    }
}
