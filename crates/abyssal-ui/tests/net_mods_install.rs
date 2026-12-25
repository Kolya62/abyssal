// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The question whether to download the server's mods and the download itself
//! with the install's styles, fonts and texts: nothing leaves its place, and
//! the buttons do what they say (`docs/specs/net-mods.md` §4). Needs
//! `ABYSSAL_GAME_DIR`; `ABYSSAL_SHOTS=<folder>` writes pictures.

/// Draws a list into a picture; the client's tests share it.
#[path = "../../abyssal/src/view/cpu_paint.rs"]
#[allow(dead_code, missing_docs)]
mod cpu_paint;
mod game_ui;

use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::net_mods::*;
use abyssal_ui::{Ui, UiDrawList};
use game_ui::{Game, LANGUAGES, SCREENS, click};

fn missing(name: &str, version: &str, own: Option<&str>, remark: ModRemark) -> MissingMod {
    MissingMod {
        name: name.into(),
        version: version.into(),
        own_version: own.map(str::to_owned),
        can_be_downloaded: remark != ModRemark::Dlc,
        remark,
        link: (remark != ModRemark::NotOnWorkshop).then(|| format!("https://example.org/{name}")),
    }
}

fn mods() -> Vec<MissingMod> {
    vec![
        missing("Home & Harbor", "1.0.0", None, ModRemark::Dlc),
        MissingMod {
            can_be_downloaded: false,
            ..missing(
                "A mod with a plugin and a rather long name for its column",
                "12.345.6789",
                None,
                ModRemark::OnWorkshop,
            )
        },
        missing("Lamps", "1.0.1", Some("1.0.0"), ModRemark::UpdateAvailable),
        missing("Лампы", "1.0.0", Some("1.0.0"), ModRemark::HashMismatch),
        missing("Lampen", "1.0.0", Some("2.0.0"), ModRemark::ServerOutdated),
        missing("Lampes", "beta", Some("alpha-very-old"), ModRemark::Other),
        missing("Lámparas", "1.0.0", None, ModRemark::NotOnWorkshop),
    ]
}

fn look(
    ui: &mut Ui,
    painter: &mut Option<cpu_paint::Painter>,
    name: &str,
    problems: &mut Vec<String>,
) {
    for _ in 0..3 {
        ui.update(0.016);
    }
    problems.extend(
        ui.text_problems()
            .into_iter()
            .map(|p| format!("{name}: {p}")),
    );
    if let Some(p) = painter {
        let mut list = UiDrawList::new(ui.screen());
        ui.draw(&mut list);
        p.save(&list, name);
    }
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_question_and_the_download_fit_in_every_language() {
    let game = Game::load();
    let mut painter = cpu_paint::Painter::from_env();
    let mut problems = Vec::new();
    for language in LANGUAGES {
        for screen in SCREENS {
            let name = |what: &str| format!("mods-{what}-{}-{}", language, screen.0);
            for (what, server_sends, mods) in [
                ("question", true, mods()),
                ("refused", false, mods()),
                ("one", true, mods().split_off(6)),
            ] {
                let (mut ui, t) = game.screen(language, screen);
                let data = ModQuestionData { server_sends, mods };
                let question = ModQuestion::build(&mut ui, &t, &data);
                look(&mut ui, &mut painter, &name(what), &mut problems);
                let download = t.game("ModDownload.DownloadFromServer");
                if what == "one" {
                    let events = click(&mut ui, &download);
                    assert_eq!(question.update(&events), Some(ModAnswer::Download));
                } else if server_sends {
                    let events = click(&mut ui, &download);
                    assert_eq!(question.update(&events), None, "there is a plugin");
                    let page = t.game("ModDownload.OpenSteamPage");
                    let events = click(&mut ui, &page);
                    let link = "https://example.org/Home & Harbor".to_owned();
                    assert_eq!(question.update(&events), Some(ModAnswer::OpenLink(link)));
                }
                let events = click(&mut ui, &t.game("Cancel"));
                assert_eq!(question.update(&events), Some(ModAnswer::Leave));
                question.close(&mut ui);
                ui.update(0.016);
                assert!(ui.text_places().is_empty());
            }

            let (mut ui, t) = game.screen(language, screen);
            let names: Vec<String> = mods().into_iter().map(|m| m.name).collect();
            let server = "Ünterseeboot Крабовая Банка — friendly crew wanted, EU 24/7";
            let progress = ModProgress::build(&mut ui, &t, server, &names);
            let mut states = vec![ModState::Waiting; names.len()];
            states[0] = ModState::Here;
            states[1] = ModState::Coming {
                part: 0.37,
                text: "123.45 MB / 333.33 MB".into(),
            };
            progress.show(&mut ui, &states);
            look(&mut ui, &mut painter, &name("progress"), &mut problems);
            let events = click(&mut ui, &t.game("Disconnect"));
            assert!(progress.wants_to_leave(&events));
        }
    }
    assert!(problems.is_empty(), "{problems:#?}");
}
