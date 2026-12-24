// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The end of the campaign with the install's slides, texts and credits
//! (`round-flow.md` §15). Run with `ABYSSAL_GAME_DIR=<install> cargo test -p
//! abyssal --bin abyssal play::ending -- --ignored`;
//! `ABYSSAL_SHOTS=<folder>` writes pictures.

use abyssal_platform::GameInstall;

use super::*;

/// Long steps: the credits are a big list for a debug build.
const DT: f32 = 1.0 / 10.0;

fn press(e: &mut Ending) {
    e.event(&InputEvent::Button {
        button: MouseButton::Left,
        pressed: false,
    });
}

/// Runs `seconds`; whether everything was shown.
fn run_for(e: &mut Ending, seconds: f32) -> bool {
    (0..(seconds / DT) as u32).any(|_| e.update(DT))
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn slides_then_credits_then_the_next_run() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let mut painter = crate::view::cpu_paint::Painter::from_env();
    for language in ["English", "Russian", "German"] {
        let settings = Settings {
            language: Some(language.to_owned()),
            ..Settings::default()
        };
        for size in [(1920, 1080), (1280, 720)] {
            let mut e =
                Ending::new(&content, &settings, size, Some("Humpback"), None).expect("ending");
            let mut shot = |e: &mut Ending, name: &str| {
                let mut list = UiDrawList::new(size);
                e.draw(&mut list, true);
                if let Some(p) = &mut painter {
                    p.save(&list, &format!("ending-{name}-{language}-{}", size.0));
                }
                list.cmds.len()
            };
            let slides = e.parts().0.expect("the ending has slides");
            assert!(slides.texts_fit(size), "{language} {size:?}");
            // The mouse moved once, long before the credits.
            let middle = [size.0 as f32 / 2.0, size.1 as f32 / 2.0];
            e.event(&InputEvent::PointerMoved(middle));
            // Its cursor lies over the slides too.
            let cursor_shows = |e: &mut Ending| {
                let mut with = UiDrawList::new(size);
                e.draw(&mut with, true);
                let mut without = UiDrawList::new(size);
                e.draw(&mut without, false);
                assert_eq!(with.cmds.len(), without.cmds.len() + 1, "no cursor");
            };
            for slide in 1..=3 {
                assert!(e.slideshow());
                assert!(!run_for(&mut e, 14.0));
                shot(&mut e, &format!("slide{slide}"));
                cursor_shows(&mut e);
                press(&mut e);
            }
            assert!(!run_for(&mut e, 2.5), "the last picture fades out");
            assert!(!e.slideshow());
            assert!(!run_for(&mut e, 30.0), "the credits take a while");
            shot(&mut e, "credits");
            // The cursor shows although the mouse rested the whole time.
            cursor_shows(&mut e);
            // `close` lies on the screen with its text inside, and ends it.
            let credits = e.parts().1;
            let b = credits.close_button();
            assert!(b.w > 0 && b.x + b.w <= size.0 as i32 && b.y + b.h <= size.1 as i32);
            assert_eq!(credits.layout_problems(), Vec::<String>::new());
            let at = [b.x as f32 + 5.0, b.y as f32 + 5.0];
            e.event(&InputEvent::PointerMoved(at));
            e.update(DT);
            e.event(&InputEvent::Button {
                button: MouseButton::Left,
                pressed: true,
            });
            e.update(DT);
            press(&mut e);
            assert!(run_for(&mut e, 0.3), "close ends the credits");
        }
    }
    // Nobody presses anything after the slides: the credits end by themselves.
    let mut e =
        Ending::new(&content, &Settings::default(), (1920, 1080), None, None).expect("ending");
    for _ in 0..3 {
        run_for(&mut e, 14.0);
        press(&mut e);
    }
    run_for(&mut e, 2.5);
    let mut minutes = 0;
    while !run_for(&mut e, 60.0) {
        minutes += 1;
        assert!(minutes < 60, "the credits never end");
    }
    println!("credits: between {minutes} and {} minutes", minutes + 1);
}
