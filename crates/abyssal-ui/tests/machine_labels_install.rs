// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Long labels in machine interfaces with the install's fonts: the
//! auto-scale and normalize rule (`machine-interfaces.md` §2.8) shrinks
//! them to their blocks (the junction box's Russian labels overflowed).
//! Needs `ABYSSAL_GAME_DIR`.

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_font::{StyleFile, collect_fonts};
use abyssal_ui::hud::machines::frame::normalize;
use abyssal_ui::{Alignment, Layout, StyleRef, StyleRegistry, StyleSource, Ui, UiResources};
use abyssal_xml::Document;

fn ui(language: &str) -> Option<Ui> {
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
    Some(Ui::new(res, (1920, 1080)).expect("ui"))
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn long_left_labels_of_digital_displays_fit_their_blocks() {
    let Some(mut ui) = ui("Russian") else { return };
    // The junction box's text column (§10.4): 232 × 52 per display, the
    // left label 40 % of it in `LargeFont`. Made-up long Cyrillic words.
    let column = ui.frame(None, Layout::abs(232, 104), StyleRef::None);
    let mut labels = Vec::new();
    for (i, s) in ["Длинноеслово", "Ещёдлиннееслово"].iter().enumerate()
    {
        let row = ui.frame(
            Some(column),
            Layout::abs(232, 52).offset(0, 52 * i as i32),
            StyleRef::None,
        );
        let l = ui.text(
            Some(row),
            Layout::rel(0.4, 1.0),
            s,
            Alignment::CENTER_RIGHT,
            StyleRef::Named("GUITextBlock"),
        );
        ui.set_text_options(l, Some("LargeFont"), false, None);
        labels.push(l);
    }
    ui.recompute();
    let before = ui.text_width(labels[1]);
    let w = ui.rect(labels[1]).w as f32;
    assert!(before > w, "the fixture must overflow at scale 1");
    normalize(&mut ui, &labels);
    for l in &labels {
        let r = ui.rect(*l);
        assert!(
            ui.text_width(*l) <= r.w as f32 + 0.5,
            "{} > {}",
            ui.text_width(*l),
            r.w
        );
        assert!(ui.text_scale(*l) < 1.0);
    }
    // Normalized: one common scale.
    assert_eq!(ui.text_scale(labels[0]), ui.text_scale(labels[1]));
}
