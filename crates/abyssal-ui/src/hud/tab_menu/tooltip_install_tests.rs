// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Talent tool tips with the install's talents, texts, styles and fonts:
//! drawn as rich text (no raw `‖color:…‖` tags, user report 2026-12-21)
//! and inside their box, at 1920×1080 and 1280×720, in English, Russian
//! and German (`docs/specs/tab-menu.md` §8.3, AGENTS.md §5); plain
//! component tooltips keep `‖…‖` tags as written (`gui-layout.md` §7).
//! Also the Mission tab's entries (§6.5) with long texts.
//! Needs `ABYSSAL_GAME_DIR`.

use abyssal_core::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use abyssal_content::prefab_files::PrefabSource;
use abyssal_content::talents::TalentContent;
use abyssal_font::{StyleFile, collect_fonts};
use abyssal_xml::Document;

use super::character::talent_tooltip;
use super::model::{MissionEntry, TalentView};
use super::tests::{campaign_model, open};
use super::{Tab, TabMenu};
use crate::draw::{DrawCmd, UiDrawList};
use crate::input::InputEvent;
use crate::rect::Rect;
use crate::style::{StyleRegistry, StyleSource};
use crate::text::Alignment;
use crate::ui::{Layout, StyleRef, Ui, UiResources};

const JOBS: [&str; 6] = [
    "Assistant",
    "Captain",
    "Doctor",
    "Engineer",
    "Mechanic",
    "Security",
];

fn doc(path: &Path) -> Document {
    Document::parse_bytes(&std::fs::read(path).expect("read")).expect("parse")
}

fn resources(root: &Path, language: &str) -> UiResources {
    let style = doc(&root.join("Content/UI/style.xml"));
    let resolve_root = root.to_path_buf();
    let resolve = move |p: &str| -> Option<PathBuf> {
        let path = resolve_root.join(p);
        path.exists().then_some(path)
    };
    let styles = StyleRegistry::build(&[StyleSource {
        root: &style.root,
        priority: 0,
        resolve: &resolve,
    }]);
    let fonts: HashMap<_, _> = collect_fonts(&[StyleFile {
        root: &style.root,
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

/// The language's texts (lower-case keys), English filling the gaps.
fn texts(root: &Path, language: &str) -> HashMap<String, String> {
    let mut out = HashMap::default();
    for lang in ["English", language] {
        let dir = root.join("Content/Texts").join(lang);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let d = doc(&e.path());
            for el in &d.root.children {
                out.insert(el.name.to_lowercase(), el.inner_text());
            }
        }
    }
    out
}

fn talents(root: &Path) -> TalentContent {
    let docs: Vec<Document> = JOBS
        .iter()
        .map(|j| doc(&root.join(format!("Content/Talents/{j}/Talents{j}.xml"))))
        .collect();
    let trees = doc(&root.join("Content/Talents/TalentTrees.xml"));
    let sources: Vec<PrefabSource<'_>> = docs
        .iter()
        .map(|d| PrefabSource {
            root: &d.root,
            priority: 0,
        })
        .collect();
    TalentContent::build(
        &sources,
        &[PrefabSource {
            root: &trees.root,
            priority: 0,
        }],
    )
}

/// A drawn text run: its text, origin and whether it has rich colours.
type DrawnText = (String, [f32; 2], bool);

/// The bounding box of the tool tip's background quads and its text run.
fn drawn(list: &UiDrawList) -> (Rect, Option<DrawnText>, &DrawCmd) {
    let mut bounds: Option<[f32; 4]> = None;
    let mut text = None;
    let mut last = None;
    for cmd in &list.cmds {
        match cmd {
            DrawCmd::Quad { dst, .. } => {
                let [x, y, w, h] = *dst;
                bounds = Some(match bounds {
                    None => [x, y, x + w, y + h],
                    Some([a, b, c, d]) => [a.min(x), b.min(y), c.max(x + w), d.max(y + h)],
                });
            }
            DrawCmd::Text {
                text: t,
                origin,
                colors,
                ..
            } => {
                text = Some((t.clone(), *origin, colors.is_some()));
                last = Some(cmd);
            }
            _ => {}
        }
    }
    let [a, b, c, d] = bounds.expect("tool tip background");
    (
        Rect::new(a as i32, b as i32, (c - a) as i32, (d - b) as i32),
        text,
        last.expect("tool tip text"),
    )
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn talent_tooltips_are_rich_and_fit_their_box() {
    let root = PathBuf::from(std::env::var_os("ABYSSAL_GAME_DIR").expect("ABYSSAL_GAME_DIR"));
    let content = talents(&root);
    assert!(content.errors.is_empty(), "{:?}", content.errors);
    for language in ["English", "Russian", "German"] {
        let texts = texts(&root, language);
        let lookup = |k: &str| texts.get(&k.to_lowercase()).cloned();
        let views: Vec<TalentView> = content
            .talents
            .iter()
            .map(|p| TalentView {
                identifier: p.identifier.clone(),
                name: p.display_name(&lookup),
                description: p.description_text(&lookup),
                icon: None,
                color_override: None,
                tracked: None,
                showcase: None,
            })
            .collect();
        // The talent of the user's screenshot has coloured values.
        let leader = views
            .iter()
            .find(|v| v.identifier == "inspirationalleader")
            .expect("inspirationalleader");
        assert!(
            leader.description.contains('\u{2016}'),
            "{}",
            leader.description
        );
        for size in [(1920, 1080), (1280, 720)] {
            let mut ui = Ui::new(resources(&root, language), size).expect("ui");
            // A talent button with its tool tip, the mouse on it (the
            // component tool tip path, `gui-layout.md` §7).
            let (x, y) = (size.0 as i32 / 3, size.1 as i32 / 4);
            let button = ui.button(
                None,
                Layout::abs(60, 60).offset(x, y),
                "",
                Alignment::CENTER,
                StyleRef::None,
            );
            ui.recompute();
            ui.input(&InputEvent::PointerMoved([
                x as f32 + 30.0,
                y as f32 + 30.0,
            ]));
            for view in &views {
                ui.set_rich_tooltip(
                    button,
                    Some(talent_tooltip(view, None, &super::tests::Keys)),
                );
                ui.update(0.016);
                let mut list = UiDrawList::default();
                ui.draw_tooltip_layer(&mut list);
                let (rect, text, cmd) = drawn(&list);
                let (text, origin, rich) = text.expect("text");
                let id = &view.identifier;
                assert!(
                    !text.contains('\u{2016}') && !text.contains("color:"),
                    "{language} {size:?} {id}: raw tags in {text:?}"
                );
                assert!(rich, "{language} {id}: the name is coloured");
                let DrawCmd::Text { font, .. } = cmd else {
                    unreachable!()
                };
                let font = font.clone();
                let (w, h) = ui.text_renderer().measure(&font, &text).expect("measure");
                let inside = origin[0] >= rect.x as f32
                    && origin[1] >= rect.y as f32
                    && origin[0] + w <= rect.right() as f32 + 0.5
                    && origin[1] + h <= rect.bottom() as f32 + 0.5;
                assert!(
                    inside,
                    "{language} {size:?} {id}: text {origin:?}+{w}x{h} outside {rect:?}"
                );
                assert!(
                    rect.right() <= size.0 as i32 && rect.bottom() <= size.1 as i32,
                    "{language} {size:?} {id}: box {rect:?} off screen"
                );
            }
        }
    }
}

/// A plain component tooltip shows its text as written, tags included,
/// like the original's plain strings; the same text set as a rich tooltip
/// is parsed (`gui-layout.md` §7).
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn plain_tooltips_show_tags_raw_and_rich_ones_parse_them() {
    let root = PathBuf::from(std::env::var_os("ABYSSAL_GAME_DIR").expect("ABYSSAL_GAME_DIR"));
    let mut ui = Ui::new(resources(&root, "English"), (1920, 1080)).expect("ui");
    let button = ui.button(
        None,
        Layout::abs(60, 60).offset(600, 300),
        "",
        Alignment::CENTER,
        StyleRef::None,
    );
    ui.recompute();
    ui.input(&InputEvent::PointerMoved([630.0, 330.0]));
    let tip = "Speed \u{2016}color:gui.green\u{2016}+25%\u{2016}end\u{2016}";
    let draw = |ui: &mut Ui| {
        ui.update(0.016);
        let mut list = UiDrawList::default();
        ui.draw_tooltip_layer(&mut list);
        let (_, text, _) = drawn(&list);
        text.expect("text")
    };
    ui.set_tooltip(button, Some(tip.to_owned()));
    let (text, _, rich) = draw(&mut ui);
    assert_eq!(text, tip, "plain: as written");
    assert!(!rich, "plain: one colour");
    ui.set_rich_tooltip(button, Some(tip.to_owned()));
    let (text, _, rich) = draw(&mut ui);
    assert_eq!(text, "Speed +25%");
    assert!(rich, "rich: coloured range");
    // Setting a plain tooltip again drops the rich flag.
    ui.set_tooltip(button, Some(tip.to_owned()));
    assert_eq!(draw(&mut ui).0, tip);
}

/// Long texts make the entry higher; none leaves it or covers the next.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn mission_texts_stay_in_their_entry() {
    let root = PathBuf::from(std::env::var_os("ABYSSAL_GAME_DIR").expect("ABYSSAL_GAME_DIR"));
    let long = "Ladungsübergabebestätigung ".repeat(30);
    let mut model = campaign_model();
    let entry = MissionEntry {
        header: long.clone(),
        difficulty: 3,
        texts: vec![long.clone(), "Short.".into(), long],
        ..MissionEntry::default()
    };
    if let Some(v) = &mut model.mission {
        v.missions = Some(vec![entry.clone(), entry]);
    }
    for size in [(1920, 1080), (1280, 720)] {
        let mut m = TabMenu::new(resources(&root, "German"), size).expect("menu");
        m.selected = Tab::Mission;
        open(&mut m, &model);
        // An entry: a column of the name, the difficulty and three texts.
        let mut columns = Vec::new();
        let mut open_nodes = vec![m.built.holder.expect("holder")];
        while let Some(id) = open_nodes.pop() {
            let children = m.ui.children(id);
            if children.len() == 5 && m.ui.children(children[1]).len() == 4 {
                columns.push(id);
            }
            open_nodes.extend(children);
        }
        assert_eq!(columns.len(), 2, "{size:?}");
        for c in columns {
            let row = m.ui.rect(m.ui.node_parent(c).expect("a row"));
            let mut bottom = row.y;
            for t in m.ui.children(c) {
                let r = m.ui.rect(t);
                assert!(r.h > 0);
                assert!(
                    r.y >= bottom
                        && r.bottom() <= row.bottom()
                        && r.x >= row.x
                        && r.right() <= row.right() + 1,
                    "{size:?}: {r:?} outside {row:?} or over {bottom}"
                );
                bottom = r.bottom();
            }
        }
    }
}
