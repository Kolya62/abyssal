// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The store of a city with the install's items (`store.md` §9): every text
//! ends inside its row in three languages, cut ones with "...".

use super::*;
use crate::view::store::StoreView;

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_store_fits_in_every_language() {
    let content = load();
    let dir = Folder::new("store");
    for language in LANGUAGES {
        for size in SIZES {
            let mut game = Game::new(&content, &dir, language, size, 5000);
            let round = &mut game.round;
            let goods = abyssal_world::store::campaign::content_of(&game.content);
            let mut rng = abyssal_core::random::MtRandom::from_u32(1);
            if let Some(s) = round.session.as_mut() {
                abyssal_world::store::campaign::ensure_current(&mut s.map, &goods, &mut rng);
            }
            let mut store = StoreView::new(
                &content,
                &settings(language),
                size,
                &round.records,
                &round.sim,
            )
            .expect("the store");
            let prefabs = &content.prefabs;
            let me = round.sim.controlled();
            let key = Some("merchantcity");
            let session = round.session.as_mut();
            store
                .open(key, session, &round.sim, prefabs, me)
                .expect("opens");
            for _ in 0..3 {
                store.update(DT, round.session.as_mut(), &mut round.sim, prefabs, me);
            }
            let problems = store.layout_problems();
            assert!(problems.is_empty(), "{language} {size:?}: {problems:#?}");
            let picture = |store: &mut StoreView, name: &str| {
                if let Some(mut p) = crate::view::cpu_paint::Painter::from_env() {
                    let mut list = UiDrawList::new(size);
                    store.draw(&mut list);
                    p.save(&list, &format!("{name}-{language}-{}", size.0));
                }
            };
            picture(&mut store, "store");
            // Ammunition: the longest names.
            let k = size.1 as f32 / 1080.0;
            store.event(&InputEvent::PointerMoved([420.0 * k, 320.0 * k]));
            for pressed in [true, false] {
                let button = MouseButton::Left;
                store.update(DT, round.session.as_mut(), &mut round.sim, prefabs, me);
                store.event(&InputEvent::Button { button, pressed });
            }
            let word = match language {
                "Russian" => "для",
                "German" => "munition",
                _ => "ammo",
            };
            store.update(DT, round.session.as_mut(), &mut round.sim, prefabs, me);
            store.event(&InputEvent::Text(word.to_owned()));
            for _ in 0..3 {
                store.update(DT, round.session.as_mut(), &mut round.sim, prefabs, me);
            }
            picture(&mut store, "store-ammo");
            // All of them into the crate, whose rows are narrower.
            let column = if size.0 == 1920 { 503.0 } else { 335.0 };
            for y in [460.0f32, 540.0, 620.0, 700.0, 780.0, 860.0, 940.0] {
                store.event(&InputEvent::PointerMoved([column, y * k]));
                for pressed in [true, false] {
                    let button = MouseButton::Left;
                    store.update(DT, round.session.as_mut(), &mut round.sim, prefabs, me);
                    store.event(&InputEvent::Button { button, pressed });
                }
                // Before the pointer goes on: a click ends where it began.
                store.update(DT, round.session.as_mut(), &mut round.sim, prefabs, me);
            }
            for _ in 0..3 {
                store.update(DT, round.session.as_mut(), &mut round.sim, prefabs, me);
            }
            let trade = &round.session.as_ref().expect("a campaign").trade;
            let lines = trade.crate_lines("merchantcity", abyssal_world::store::Tab::Buy);
            assert!(!lines.is_empty(), "{language} {size:?}: the crate is empty");
            let problems = store.layout_problems();
            assert!(problems.is_empty(), "{language} {size:?}: {problems:#?}");
            picture(&mut store, "store-crate");
        }
    }
}
