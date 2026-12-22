// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

use std::path::PathBuf;

use super::*;

fn slide(text: &str) -> Slide {
    Slide {
        text: text.to_owned(),
        portrait: None,
        fade_in: [0.0, 2.0],
        fade_out: 2.0,
        text_fade_in: [2.0, 3.0],
        press_key_delay: 4.0,
    }
}

fn show(n: usize) -> Slideshow {
    Slideshow {
        identifier: "campaignstart".to_owned(),
        slides: (0..n).map(|i| slide(&i.to_string())).collect(),
    }
}

fn opening(n: usize) -> Cinematic {
    let show = show(n);
    let texts = SlideTexts {
        font: None,
        slides: Vec::new(),
        press_key: String::new(),
        background: None,
    };
    // An outpost 4000 wide on a 1920 screen: 0.8 × 1920 ÷ 4000.
    Cinematic::first_round(Some((&show, texts)), [0.0, 1000.0, 4000.0, 2000.0], 1920)
}

const MAN: [f32; 2] = [3000.0, 500.0];

/// Runs `seconds` in steps of a tick with nothing pressed.
fn run(c: &mut Cinematic, seconds: f32) -> Shot {
    let mut shot = c.update(0.0, false, false, MAN, MAN);
    for _ in 0..(seconds * 60.0).round() as usize {
        shot = c.update(1.0 / 60.0, false, false, MAN, MAN);
    }
    shot
}

/// Slides wait for a key; the world stands still until the last text was
/// read, then the camera waits a second and goes to the character.
#[test]
fn the_first_round_shows_slides_and_pans() {
    let mut c = opening(2);
    assert!((run(&mut c, 1.0).zoom - 0.384).abs() < 1e-5);
    assert!(c.pauses() && c.sight() == 0.0);
    for _ in 0..2 {
        // Too early: the text appears at once; then on to the next slide.
        c.update(0.1, true, false, MAN, MAN);
        // However long it takes, nothing goes on without a key.
        c.update(60.0, false, false, MAN, MAN);
        assert!(c.pauses());
        c.update(0.1, true, false, MAN, MAN);
    }
    assert!(!c.pauses(), "the last text was shown");
    let shot = run(&mut c, 0.9);
    assert_eq!(shot.position, [2000.0, 0.0], "still over the outpost");
    let shot = run(&mut c, 2.6);
    assert!(
        (shot.position[0] - 2500.0).abs() < 20.0,
        "half-way: {shot:?}"
    );
    assert_eq!(c.sight(), 0.0);
    run(&mut c, 2.0);
    assert!(c.sight() > 0.4 && c.sight() < 0.6, "{}", c.sight());
    let shot = run(&mut c, 0.7);
    assert!(c.done());
    assert_eq!((shot.position, shot.zoom), (MAN, 1.0));
}

/// Escape ends the pan; without a slideshow it starts at once.
#[test]
fn a_loaded_campaign_pans_in_and_can_be_skipped() {
    let mut c = Cinematic::later_round(MAN);
    assert!((run(&mut c, 0.0).zoom - 0.5).abs() < 1e-6);
    assert!(!c.pauses());
    c.update(0.1, true, true, MAN, MAN);
    let shot = run(&mut c, 0.2);
    assert!(c.done() && c.sight() == 1.0);
    assert_eq!(shot.zoom, 1.0);
}

/// The start of the pan moves along with its target.
#[test]
fn the_pan_follows_a_moving_target() {
    let start = Shot {
        position: [0.0, 0.0],
        zoom: 1.0,
    };
    let pan = Pan::new(start, [100.0, 0.0], 0.5, 0.0);
    assert_eq!(pan.shot([150.0, 10.0], [500.0, 0.0]).position, [50.0, 10.0]);
}

/// The end: the picture covers the screen when the action follows.
#[test]
fn a_round_ends_under_the_picture_of_its_destination() {
    let picture = SpriteDef {
        texture_raw: String::new(),
        texture: Some(Arc::from(PathBuf::from("town.png"))),
        source: [0.0, 0.0, 200.0, 100.0],
        origin: [0.5; 2],
        size: [1.0; 2],
        depth: 0.0,
        can_flip: [true; 2],
        flip: [false; 2],
        color: [255; 4],
    };
    let from = Shot {
        position: [0.0; 2],
        zoom: 1.0,
    };
    let action = ViewAction::EndRound(TransitionKind::Leave);
    let mut c = Cinematic::closing(from, MAN, Some(picture), action);
    assert!(c.pauses());
    run(&mut c, 2.5);
    let mut list = UiDrawList::new((1000, 800));
    c.draw(&mut list, 0.0, 1.0);
    let [_, abyssal_ui::DrawCmd::Quad { dst, color, .. }] = list.cmds.as_slice() else {
        panic!("black and the picture: {:?}", list.cmds);
    };
    // 200 × 100 covers 1000 × 800 at 8 times its size.
    assert_eq!(*dst, [-300.0, 0.0, 1600.0, 800.0]);
    assert!((color[3] - 0.5).abs() < 0.01);
    let shot = run(&mut c, 2.7);
    assert!(c.done());
    assert_eq!((shot.zoom, c.action()), (0.5, Some(action)));
}
