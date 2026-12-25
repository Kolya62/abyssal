// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The warning before a round whose perks do not fit its submarines with the install's styles, fonts
//! and texts: nothing leaves its place, and the button stops the round (`docs/specs/net-pvp.md`
//! §5.2). Needs `ABYSSAL_GAME_DIR`; `ABYSSAL_SHOTS=<folder>` writes pictures.

/// Draws a list into a picture; the client's tests share it.
#[path = "../../abyssal/src/view/cpu_paint.rs"]
#[allow(dead_code, missing_docs)]
mod cpu_paint;
mod game_ui;

use abyssal_ui::UiDrawList;
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::net_warning::{StartWarningBox, UselessPerk};
use game_ui::{Game, LANGUAGES, SCREENS, click};

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_warning_fits_in_every_language() {
    let game = Game::load();
    let mut painter = cpu_paint::Painter::from_env();
    let mut problems = Vec::new();
    for language in LANGUAGES {
        for screen in SCREENS {
            let (mut ui, t) = game.screen(language, screen);
            let perk = |id: &str, submarine: &str| UselessPerk {
                name: t.game(&format!("disembarkperk.{id}")),
                category: t.game("perkcategory.turrets"),
                submarine: submarine.to_owned(),
            };
            let long = "The Unsinkable Molly Brown of the Deep II";
            let perks = [
                perk("slotcoilgunturret", "Dugong"),
                perk("largeslotdoublecoilgun", long),
                perk("slotpulselaser", long),
            ];
            let mut warning = StartWarningBox::build(&mut ui, &t, &perks, 15.0);
            warning.show(&mut ui, &t, 9.7);
            for _ in 0..3 {
                ui.update(0.016);
            }
            let name = format!("warning-{language}-{}", screen.0);
            let found = ui.text_problems().into_iter();
            problems.extend(found.map(|p| format!("{name}: {p}")));
            let words = t.game("startggamewarningprogress");
            let words = words.replace("[seconds]", "9");
            let shown = ui.text_places();
            assert!(shown.iter().any(|p| p.0 == words), "{name}: {shown:?}");
            if let Some(p) = &mut painter {
                let mut list = UiDrawList::new(ui.screen());
                ui.draw(&mut list);
                p.save(&list, &name);
            }
            assert!(!warning.stops(&[]));
            let events = click(&mut ui, &t.game("Cancel"));
            assert!(warning.stops(&events), "{name}");
            warning.close(&mut ui);
            ui.update(0.016);
            assert!(ui.text_places().is_empty());
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}
