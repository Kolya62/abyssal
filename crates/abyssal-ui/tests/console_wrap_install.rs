// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Console rows are as tall as their wrapped text (user report 2026-12-21:
//! long console lines were drawn over the following rows), with the
//! install's styles and fonts, at 1920×1080 and 1280×720, in English,
//! Russian and German (`docs/specs/debug-console.md` §2.2, AGENTS.md §5).
//! Needs `ABYSSAL_GAME_DIR`.

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_font::{StyleFile, collect_fonts};
use abyssal_ui::console::window::{ConsoleWindow, WindowTexts};
use abyssal_ui::console::{ConsoleConfig, colors};
use abyssal_ui::console::{ConsoleCore, Stamp};
use abyssal_ui::{StyleRegistry, StyleSource, UiResources};
use abyssal_xml::Document;

fn resources(root: &Path, language: &str) -> UiResources {
    let bytes = std::fs::read(root.join("Content/UI/style.xml")).expect("style.xml");
    let doc = Document::parse_bytes(&bytes).expect("parse style.xml");
    let resolve_root = root.to_path_buf();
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
    UiResources {
        styles: Arc::new(styles),
        fonts: Arc::new(fonts),
        install_root: Arc::from(root),
        language: language.into(),
        hud_scale: 1.0,
        inventory_scale: 1.0,
        text_scale: 1.0,
    }
}

/// Messages like the ones of the user's screenshot: event dumps of a few
/// hundred characters, long words and short lines.
fn messages() -> Vec<String> {
    let objective = |id: &str, text: &str| {
        format!(
            "ObjectiveView {{ id: \"tutorial.campaign.objective_{id}\", text: \"{text}\", \
             parent: \"\", completed: false, failed: false, removing: false }}"
        )
    };
    vec![
        "event ui: short".to_owned(),
        format!(
            "event ui: Objectives([{}, {}])",
            objective("missions", "Найти способ заработать деньги"),
            objective("supplies", "Добыть припасы для подлодки")
        ),
        "font warm-up: 19 faces in 192 ms".to_owned(),
        "Donaudampfschifffahrtsgesellschaftskapitänsmützenabzeichenherstellungsbetrieb ".repeat(6),
        "Найти способ заработать деньги, добыть припасы для подлодки. ".repeat(8),
        "first world frame drawn".to_owned(),
    ]
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn console_rows_hold_their_wrapped_text() {
    let root = PathBuf::from(std::env::var_os("ABYSSAL_GAME_DIR").expect("ABYSSAL_GAME_DIR"));
    for language in ["English", "Russian", "German"] {
        for size in [(1920, 1080), (1280, 720)] {
            let core = ConsoleCore::new(ConsoleConfig::default(), Box::new(Stamp::default));
            let mut console = ConsoleWindow::new(
                core,
                resources(&root, language),
                size,
                WindowTexts::default(),
            )
            .expect("console");
            for m in messages() {
                console.core.print(&m, colors::WHITE);
            }
            console.core.set_open(true);
            let provider = |_: &str| None;
            console.update(0.016, false, &provider);
            console.update(0.016, false, &provider);
            let rows = console.row_layout();
            let first = rows.first().map(|(r, _)| r.y).unwrap_or_default();
            let mut multi_line = 0;
            let mut bottom = first;
            for (row, texts) in &rows {
                assert!(
                    row.y >= bottom,
                    "{language} {size:?}: row at {} overlaps the previous one ending at {bottom}",
                    row.y
                );
                bottom = row.y + row.h;
                for t in texts {
                    assert!(
                        t.y + t.h <= row.y + row.h && t.y >= row.y,
                        "{language} {size:?}: text {t:?} sticks out of its row {row:?}"
                    );
                    if t.h > 30 {
                        multi_line += 1;
                    }
                }
            }
            assert!(
                multi_line >= 3,
                "{language} {size:?}: the long lines wrap ({rows:?})"
            );
        }
    }
}
