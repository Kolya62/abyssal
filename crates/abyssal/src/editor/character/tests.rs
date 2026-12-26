// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The character editor with the install's content. Run with `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal
//! --bin abyssal editor::character -- --ignored`; `ABYSSAL_SHOTS=<folder>` writes pictures.

use abyssal_ui::MouseButton;

use super::super::tests::{content, whole_picture};
use super::*;

const SIZE: (u32, u32) = (1920, 1080);

fn open(content: &Content, language: &str, size: (u32, u32), species: &str) -> CharacterEditor {
    let settings = Settings {
        language: Some(language.to_owned()),
        ..Settings::default()
    };
    CharacterEditor::new(content, &settings, size, Some(species)).expect("the editor")
}

struct Hand<'a>(&'a mut CharacterEditor);

impl Hand<'_> {
    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.0.update(TICK, false);
            // The looks of the character are made with the picture.
            let _ = self.0.world(false);
        }
    }

    fn go(&mut self, at: [f32; 2]) {
        self.0.event(&InputEvent::PointerMoved(at));
        self.frames(1);
    }

    fn button(&mut self, pressed: bool) {
        let button = MouseButton::Left;
        self.0.event(&InputEvent::Button { button, pressed });
        self.frames(1);
    }

    fn drag(&mut self, from: [f32; 2], to: [f32; 2]) {
        self.go(from);
        self.button(true);
        for part in [0.3, 0.7, 1.0] {
            self.go([0, 1].map(|i| from[i] + (to[i] - from[i]) * part));
        }
        self.button(false);
        self.frames(2);
    }

    fn key(&mut self, key: &str) {
        for pressed in [true, false] {
            self.0.event(&InputEvent::Key {
                key: Key::Character(key.to_lowercase()),
                pressed,
                repeat: false,
                code: Some(key.to_owned()),
            });
            self.frames(1);
        }
    }
}

fn place(e: &CharacterEditor) -> [f32; 2] {
    e.snapshot().expect("a character").collider.position
}

fn text(e: &CharacterEditor, file: File) -> String {
    let files = e.files.as_ref().expect("files");
    String::from_utf8(files.doc(file).to_bytes()).expect("a text")
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_character_walks_runs_and_swims_for_ever() {
    let content = content();
    let mut e = open(&content, "English", SIZE, "human");
    let mut hand = Hand(&mut e);
    hand.frames(60);
    let start = place(hand.0);
    assert!(hand.0.snapshot().expect("me").on_ground, "{start:?}");
    hand.0.act(Action::Option(AUTO_MOVE, true));
    let length = hand.0.room.length;
    let (mut way, mut last) = (0.0, start[0]);
    let mut lowest = start[1];
    for _ in 0..1_200 {
        hand.frames(1);
        let now = place(hand.0);
        // Over the end of a floor it is moved back by its length.
        let by = now[0] - last;
        way += if by < -length / 2.0 { by + length } else { by };
        last = now[0];
        lowest = lowest.min(now[1]);
        assert!((now[0] - hand.0.room.start[0]).abs() < length * 1.1);
    }
    assert!(way > length * 1.5, "walked {way} px");
    assert!(
        start[1] - lowest < 40.0,
        "it fell from {} to {lowest}",
        start[1]
    );
    hand.0.set_kind(AnimationType::Run);
    hand.frames(120);
    assert!(hand.0.snapshot().expect("me").on_ground);
    hand.0.set_kind(AnimationType::SwimFast);
    hand.frames(120);
    let me = hand.0.snapshot().expect("me");
    assert!(me.in_water && me.alive && me.collider.position[1] > 3_000.0);
    // Back on the floor.
    hand.key("E");
    assert_eq!(hand.0.kind, AnimationType::Walk);
    hand.frames(60);
    assert!(hand.0.snapshot().expect("me").on_ground);
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn values_reach_the_character_and_go_back() {
    let content = content();
    let mut e = open(&content, "English", SIZE, "crawler");
    let mut hand = Hand(&mut e);
    hand.frames(30);
    // An animation has another value at once.
    hand.0.act(Action::Mode(Some(ANIMATION)));
    hand.frames(2);
    let files = hand.0.files.as_mut().expect("files");
    let block = files.blocks(View::Animation(0), &[]).remove(0);
    let speed = { block.sections.iter().flat_map(|(_, l)| l) }
        .find(|(f, _)| f.name == "MovementSpeed")
        .expect("a speed")
        .0;
    assert!(files.set(&block, speed, "7"));
    hand.0.edited(File::Animation(0));
    let of = |e: &CharacterEditor| {
        let params = e.characters.animation("crawler", AnimationType::Walk);
        params.expect("a walk").common.movement_speed
    };
    assert_eq!(of(hand.0), 7.0);
    hand.0.step_back(true);
    assert_ne!(of(hand.0), 7.0);

    // A limb that is chosen on the sheet, and the size of its part.
    hand.0.act(Action::Mode(Some(LIMBS)));
    hand.frames(3);
    let view = hand.0.sheet_view().expect("a sheet");
    let limb = 0;
    let (r, _) = hand.0.on_sheet(&view, limb).expect("a part");
    let place = hand.0.place_of(limb).expect("its element");
    hand.0.choose(place);
    hand.frames(2);
    let old = hand.0.source_of(place).expect("a part");
    let corner = [r[0] + r[2] + 4.0, r[1] + r[3] + 4.0];
    let step = view_scale(hand.0) * 20.0;
    hand.drag(corner, [corner[0] + step, corner[1] + step]);
    let new = hand.0.source_of(place).expect("a part");
    assert!((new[2] - old[2] - 20.0).abs() <= 2.0, "{old:?} {new:?}");
    assert!((new[3] - old[3] - 20.0).abs() <= 2.0, "{old:?} {new:?}");
    assert_eq!(new[..2], old[..2]);
    // One drag is one change.
    hand.0.step_back(true);
    assert_eq!(hand.0.source_of(place), Some(old));

    // The game's own files stay as they are.
    let written = text(hand.0, File::Ragdoll);
    hand.0.step_back(false);
    assert_ne!(text(hand.0, File::Ragdoll), written);
    hand.0.act(Action::SaveAll);
    assert!(hand.0.shout.as_ref().is_some_and(|s| !s.good));
    assert!(hand.0.files.as_ref().is_some_and(Files::is_changed));
    assert!(hand.0.changed.is_empty());
}

fn view_scale(e: &mut CharacterEditor) -> f32 {
    let view = e.sheet_view().expect("a sheet");
    let (r, _) = e.on_sheet(&view, 0).expect("a part");
    r[2] / e.sheet_part(0).expect("a part")[2]
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_joint_is_turned_and_moved() {
    let content = content();
    let mut e = open(&content, "English", SIZE, "human");
    let mut hand = Hand(&mut e);
    hand.0.act(Action::Option(FREEZE, true));
    hand.0.act(Action::Mode(Some(JOINTS)));
    hand.0.act(Action::Show(SHEET, false));
    // The character glides into the middle of what is free.
    hand.frames(120);
    let shot = hand.0.shot().expect("a picture");
    let places = hand.0.files.as_ref().expect("files").places("joint");
    let place = places[0];
    let joint = hand.0.joint_of(place).expect("a joint").clone();
    let (at, _) = hand.0.anchor(&shot, &joint, false).expect("an end");
    let at = shot.at(at);
    // The end moves with the mouse, whatever joint lies there on top.
    hand.drag(at, [at[0] + 12.0, at[1]]);
    let chosen = hand.0.chosen.clone();
    assert_eq!(chosen.len(), 1);
    assert!(text(hand.0, File::Ragdoll).contains("Limb2Anchor="));
    hand.frames(40);
    assert!(hand.0.me.is_some() && hand.0.due.is_none());
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_copy_is_the_players_own() {
    let content = content();
    let mut e = open(&content, "English", SIZE, "crawler");
    let folder = std::env::temp_dir().join(format!("abyssal-species-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    e.mods = Some(folder.clone());
    let hand = Hand(&mut e);
    hand.0.copy("");
    hand.0.copy("Human");
    assert!(hand.0.again.is_none() && !folder.exists());
    hand.0.copy("my crawler");
    assert_eq!(hand.0.again.as_deref(), Some("Mycrawler"));
    assert_eq!(hand.0.changed, [folder.join("Mycrawler/filelist.xml")]);
    // Now it may be saved, and the game's files are not touched.
    assert!(hand.0.is_own());
    hand.0.save();
    assert!(hand.0.shout.as_ref().is_some_and(|s| s.good));
    assert!(hand.0.changed.iter().all(|m| m.is_file()));
    // The game reads it as a species of its own.
    let settings = Settings {
        game: abyssal_config::GameSettings {
            extra_mod_dirs: vec![folder.clone()],
            ..Default::default()
        },
        ..Settings::default()
    };
    let mods = crate::play::scan_mods(&content.install, &settings).expect("mods");
    let found = mods.packages.iter().find(|p| p.name == "Mycrawler");
    let package = found.expect("the new package");
    assert!(
        package.fatal_errors.is_empty(),
        "{:?}",
        package.fatal_errors
    );
    let _ = std::fs::remove_dir_all(&folder);
}

/// Everything that is wrong with the look of a state.
fn problems(e: &mut CharacterEditor, name: &str) -> Vec<String> {
    e.update(TICK, false);
    let _ = e.world(false);
    let mut list = UiDrawList::new(e.size);
    e.draw(&mut list);
    if let Some(mut p) = crate::view::cpu_paint::Painter::from_env() {
        p.save(&list, &format!("species-{name}"));
    }
    let free = e.screen.free_parts();
    let mut all = [e.ui.text_problems(), e.ui.frame_problems(&free)].concat();
    let mut parts = e.screen.parts();
    parts.extend(e.panel_frame());
    let shown: Vec<_> = { parts.into_iter() }
        .filter(|id| e.ui.is_visible(*id))
        .map(|id| e.ui.rect(id))
        .collect();
    for (i, a) in shown.iter().enumerate() {
        for b in &shown[..i] {
            let both = a.intersect(*b);
            if both.w > 2 && both.h > 2 {
                all.push(format!("a panel at {a:?} covers one at {b:?}"));
            }
        }
    }
    all.into_iter().map(|p| format!("{name}: {p}")).collect()
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_screen_fits_in_every_language() {
    let content = content();
    let mut wrong = Vec::new();
    for language in ["English", "Russian", "German"] {
        for size in [SIZE, (1280, 720)] {
            let mut e = open(&content, language, size, "crawler");
            let mut look = |e: &mut CharacterEditor, name: &str| {
                wrong.extend(problems(e, &format!("{name}-{language}-{}", size.0)));
            };
            Hand(&mut e).frames(20);
            look(&mut e, "none");
            for (i, name) in ["character", "ragdoll", "limbs", "joints", "animation"]
                .iter()
                .enumerate()
            {
                e.act(Action::Mode(Some(i)));
                Hand(&mut e).frames(2);
                look(&mut e, name);
            }
            e.act(Action::Mode(Some(LIMBS)));
            let first = e.files.as_ref().expect("files").places("limb")[0];
            e.choose(first);
            for i in [COLLIDERS, SKELETON, ARMOUR, TARGETS] {
                e.act(Action::Show(i, true));
            }
            Hand(&mut e).frames(2);
            look(&mut e, "chosen");
            e.act(Action::Show(PARAMETERS, false));
            Hand(&mut e).frames(2);
            look(&mut e, "sheet");
            e.act(Action::Copy);
            look(&mut e, "copy");
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR) and Vulkan"]
fn the_character_is_drawn_in_its_room() {
    let content = content();
    for (species, size) in [("human", SIZE), ("mudraptor", (1280, 720))] {
        let mut e = open(&content, "Russian", size, species);
        let mut hand = Hand(&mut e);
        hand.frames(60);
        let picture = whole_picture(hand.0, size);
        let back = *picture.get_pixel(size.0 / 2, size.1 / 8);
        // Around the middle there is a body, and under it the floor.
        let of = |y: std::ops::Range<u32>| {
            let all = (size.0 * 2 / 5..size.0 * 3 / 5).flat_map(|x| y.clone().map(move |y| (x, y)));
            all.filter(|(x, y)| *picture.get_pixel(*x, *y) != back)
                .count()
        };
        if let Some(shots) = std::env::var_os("ABYSSAL_SHOTS") {
            let path = std::path::Path::new(&shots).join(format!("species-whole-{species}.png"));
            picture.save(path).expect("a file");
        }
        assert!(of(size.1 * 2 / 5..size.1 * 3 / 5) > 2_000, "no {species}");
        assert!(of(size.1 * 3 / 5..size.1 * 4 / 5) > 10_000, "no floor");
        hand.0.act(Action::Mode(Some(LIMBS)));
        hand.0.act(Action::Show(COLLIDERS, true));
        hand.frames(90);
        let picture = whole_picture(hand.0, size);
        if let Some(shots) = std::env::var_os("ABYSSAL_SHOTS") {
            let path = std::path::Path::new(&shots).join(format!("species-limbs-{species}.png"));
            picture.save(path).expect("a file");
        }
    }
}
