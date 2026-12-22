// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What refusals look like, with the install's texts and fonts: the messages
//! at the top (`character-hud.md` §10.5) and the hover texts of machines for
//! people (§10.1), in three languages and two window sizes.
//! `ABYSSAL_SHOTS=<dir>` writes pictures.

use abyssal_font::TextRenderer;
use abyssal_ui::hud::character::focus;
use abyssal_ui::hud::character::paint;
use abyssal_ui::hud::character::world::Messages;
use abyssal_ui::{DrawCmd, UiDrawList};

use super::*;

const MESSAGES: [&str; 10] = [
    "AccessDenied",
    "DoorMsgCannotOpen",
    "ItemMsgUnauthorizedAccess",
    "ItemMsgAlreadyHasCharacterFail",
    "ItemMsgNotEnoughSpaceCharacterFail",
    "ItemMsgPutCharacterFail",
    "Warning.RequiresUserIntactHand",
    "Warning.RequiresUserIntactHands",
    "Warning.NothingToAmputate",
    "Warning.RequiresLimbSelection",
];

/// Top and bottom of what is drawn of one line, from its origin: the line
/// box is higher than the message area on a small window, the letters are
/// not.
fn ink(font: &abyssal_font::ResolvedFont, text: &str) -> [f32; 2] {
    let mut renderer = TextRenderer::new().expect("text");
    let text = TextRenderer::prepare(font, text);
    let spec = font.face_for(&text).expect("face").clone();
    let face = renderer.face(&spec).expect("face");
    let base = face.baseline() as f32;
    let mut out = [f32::MAX, f32::MIN];
    for c in text.chars() {
        if let Ok(Some(g)) = face.glyph(c) {
            let top = base - g.top as f32;
            out = [out[0].min(top), out[1].max(top + g.rect[3] as f32)];
        }
    }
    out
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn refusals_fit_the_screen() {
    let install = abyssal_platform::GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let mut painter = crate::view::cpu_paint::Painter::from_env();
    for language in ["English", "Russian", "German"] {
        for size in [(1920u32, 1080u32), (1280, 720)] {
            let settings = Settings {
                language: Some(language.to_owned()),
                ..Settings::default()
            };
            let mut view = HudView::new(&content, &settings, size).expect("view");
            let area = view.hud.layout().messages;
            let bounds = [
                area.x as f32,
                area.y as f32,
                area.right() as f32,
                area.bottom() as f32,
            ];
            for key in MESSAGES {
                let text = view.text_or_raw(key);
                assert_ne!(text, key, "{language} has {key}");
                let [w, h] = paint::measure(&mut view.ui, "LargeFont", &text);
                assert!(h > 0.0);
                let mut messages = Messages::default();
                assert!(messages.add(&text, PURE_RED, None));
                // Wide ones run through the area, the others rest inside.
                let (mut left, mut right, mut rested) = (f32::MAX, f32::MIN, false);
                for frame in 0..700 {
                    let ui = &mut view.ui;
                    let mut m = |s: &str| paint::measure(ui, "LargeFont", s)[0];
                    messages.update(area.w as f32, 1.0 / 60.0, &mut m);
                    let mut list = UiDrawList::new(size);
                    messages.draw(&mut view.ui, &mut list, area);
                    let mut clipped = false;
                    for cmd in &list.cmds {
                        match cmd {
                            DrawCmd::Clip(c) => clipped = *c == Some(area.to_f32()),
                            DrawCmd::Text {
                                font, text, origin, ..
                            } => {
                                assert!(clipped, "never outside the area");
                                left = left.min(origin[0]);
                                right = right.max(origin[0] + w);
                                rested |= origin[0] >= bounds[0] && origin[0] + w <= bounds[2];
                                if frame != 60 {
                                    continue;
                                }
                                let [top, bottom] = ink(font, text);
                                let y = origin[1].trunc();
                                let inside = y + top >= bounds[1] && y + bottom <= bounds[3];
                                assert!(inside, "{language} {size:?} {key}: {top}..{bottom}");
                            }
                            _ => {}
                        }
                    }
                    if let Some(p) = &mut painter
                        && frame == 60
                        && ["DoorMsgCannotOpen", "AccessDenied"].contains(&key)
                    {
                        p.save(&list, &format!("notice-{key}-{language}-{}", size.0));
                    }
                }
                let ran = left <= bounds[0] - w + 40.0 && right >= bounds[2];
                assert!(
                    if w <= area.w as f32 { rested } else { ran },
                    "{language} {key}"
                );
            }
            // Hover texts beside a machine in the middle of the screen, on
            // either side of it.
            for key in ["ItemMsgPutInside", "ItemMsgTakeOut"] {
                let line = view.text_or_raw(key);
                assert_ne!(line, key);
                let name = view.text_or_raw("EntityName.deconstructor");
                let lines = [(name, Color::WHITE), (line, Color::WHITE)];
                for dir in [-1, 1] {
                    let ui = &mut view.ui;
                    let mut m = |font: &'static str, s: &str| paint::measure(ui, font, s);
                    let at = [size.0 as f32 / 2.0, size.1 as f32 / 2.0];
                    let laid = focus::layout_texts(at, true, 100.0, dir, 1.0, &lines, &mut m);
                    assert_eq!(laid.len(), 2);
                    for l in laid {
                        let [w, h] = paint::measure(&mut view.ui, l.font, &l.text);
                        let inside = l.pos[0] >= 0.0
                            && l.pos[1] >= 0.0
                            && l.pos[0] + w <= size.0 as f32
                            && l.pos[1] + h <= size.1 as f32;
                        assert!(inside, "{language} {size:?} {}", l.text);
                    }
                }
            }
        }
    }
}

/// The "give in" button (`character-hud.md` §9): inside the screen, its text
/// inside the button.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn giving_in_fits_its_button() {
    use abyssal_ui::hud::character::give_in::GiveInUi;
    let install = abyssal_platform::GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let mut painter = crate::view::cpu_paint::Painter::from_env();
    for language in ["English", "Russian", "German"] {
        for size in [(1920u32, 1080u32), (1280, 720)] {
            let settings = Settings {
                language: Some(language.to_owned()),
                ..Settings::default()
            };
            let view = HudView::new(&content, &settings, size).expect("view");
            let (text, help) = (
                view.text_or_raw("GiveInButton"),
                view.text_or_raw("GiveInHelpSingleplayer"),
            );
            assert_ne!(text, "GiveInButton", "{language}");
            assert_ne!(help, "GiveInHelpSingleplayer", "{language}");
            let mut ui =
                GiveInUi::new(view.ui.resources().clone(), size, &text, &help).expect("button");
            assert_eq!(ui.height(), 0, "hidden");
            ui.show(true);
            ui.update(0.016);
            let (r, t) = (ui.rect(), ui.text_size());
            assert!(
                r.w >= 150 && r.x >= 0 && r.right() <= size.0 as i32,
                "{r:?}"
            );
            assert!(ui.height() >= 20 && r.y >= 0 && r.bottom() < 100, "{r:?}");
            assert!(
                t[0] > 0.0 && t[0] <= r.w as f32,
                "{language} {size:?}: {t:?} in {r:?}"
            );
            let mut list = UiDrawList::new(size);
            ui.draw(&mut list);
            assert!(!list.cmds.is_empty());
            if let Some(p) = &mut painter {
                p.save(&list, &format!("give-in-{language}-{}", size.0));
            }
        }
    }
}
