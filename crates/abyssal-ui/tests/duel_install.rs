// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a player sees of a round between two teams, with the install's styles, fonts and texts: the
//! score, the tab menu with two crews, the summary (`docs/specs/net-pvp.md` §6). Needs
//! `ABYSSAL_GAME_DIR`; `ABYSSAL_SHOTS=<folder>` writes pictures.

/// Draws a list into a picture; the client's tests share it.
#[path = "../../abyssal/src/view/cpu_paint.rs"]
#[allow(dead_code, missing_docs)]
mod cpu_paint;
mod game_ui;

use abyssal_ui::hud::crew::{Score, ScoreBoard, TeamHeading};
use abyssal_ui::hud::tab_menu::model::DuelTeam;
use abyssal_ui::hud::tab_menu::{
    GameMode, JobView, MemberView, TabMenu, TabMenuInput, TabMenuModel,
};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::round_summary::{
    GREEN, RED, RoundSummaryUi, SummaryCrewRow, SummaryMissionRow, SummaryModel, SummaryTeam,
};
use abyssal_ui::{Color, InputEvent, MouseButton, Rect, UiDrawList};
use game_ui::{Game, LANGUAGES, SCREENS, Texts};

const WIDEST: &str = "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW";
const JOB: Color = Color::rgba(120, 200, 230, 255);

fn title(t: &Texts, k: usize) -> String {
    t.game(["missionteam1.pvpmission", "missionteam2.pvpmission"][k])
}

fn team(t: &Texts, k: usize, counts: bool) -> SummaryTeam {
    let row = |name: &str, own: bool| SummaryCrewRow {
        name: name.to_owned(),
        job: t.game("JobName.securityofficer"),
        icon: None,
        name_color: JOB,
        status: t.game("CauseOfDeathDescription.Unknown"),
        status_color: RED,
        own,
        counts: counts.then(|| ["128".to_owned(), "1024".to_owned()]),
        accused: None,
    };
    let result = [("pvpmode.victory", GREEN), ("pvpmode.defeat", RED)][k];
    SummaryTeam {
        title: title(t, k),
        result: Some((t.game(result.0), result.1)),
        crew: vec![
            row(WIDEST, false),
            row("Captain Longbeard", k == 0),
            row("Ann", false),
        ],
        counts,
    }
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_summary_has_room_for_two_crews() {
    let game = Game::load();
    let mut painter = cpu_paint::Painter::from_env();
    for language in LANGUAGES {
        for screen in SCREENS {
            for counts in [true, false] {
                let (resources, t) = game.words(language);
                let mut ui = RoundSummaryUi::new(resources, screen).expect("ui");
                let model = SummaryModel {
                    header: t.game("RoundSummaryRoundHasEnded"),
                    teams: Some([0, 1].map(|k| team(&t, k, counts))),
                    missions: vec![SummaryMissionRow {
                        header: t.game("missionname.kingofthehull_beaconstation"),
                        texts: vec![t.game("missionsuccess.kingofthehull_beaconstation")],
                        state: Some(true),
                        ..SummaryMissionRow::default()
                    }],
                    close: t.game("Close"),
                    ..SummaryModel::default()
                };
                ui.open(&model, &t);
                ui.update(0.016, false);
                ui.skip_animation();
                if let Some(p) = &mut painter {
                    let mut list = UiDrawList::new(screen);
                    ui.draw(&mut list, true);
                    p.save(
                        &list,
                        &format!("duel-summary-{language}-{}-{counts}", screen.0),
                    );
                }
                let problems = ui.layout_problems();
                assert!(problems.is_empty(), "{language} {screen:?}: {problems:#?}");
            }
        }
    }
}

fn member(id: u16, name: &str) -> MemberView {
    MemberView {
        id,
        name: name.to_owned(),
        job: Some(JobView {
            identifier: "captain".to_owned(),
            name: "Captain".to_owned(),
            color: JOB,
            icon: None,
        }),
        head: None,
        trait_name: None,
        skills: Vec::new(),
        alive: true,
        talents: None,
        wallet: None,
        renaming: None,
    }
}

fn crews(t: &Texts, language: &str) -> TabMenuModel {
    let colors = [
        Color::rgba(90, 150, 220, 255),
        Color::rgba(220, 150, 60, 255),
    ];
    let side = |k: usize, members: &[(u16, [u32; 2])]| DuelTeam {
        name: title(t, k),
        second: k == 1,
        color: colors[k],
        members: members.to_vec(),
    };
    TabMenuModel {
        mode: GameMode::Test,
        controlled: Some(3),
        crew: vec![
            member(1, WIDEST),
            member(2, "Ann"),
            member(3, "Ben"),
            member(4, "Cleo"),
        ],
        teams: vec![
            side(1, &[(3, [128, 1024]), (4, [0, 0])]),
            side(0, &[(1, [3, 0]), (2, [0, 3])]),
        ],
        language: language.to_owned(),
        ..TabMenuModel::default()
    }
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_tab_menu_lists_both_crews() {
    let game = Game::load();
    let mut painter = cpu_paint::Painter::from_env();
    for language in LANGUAGES {
        for screen in SCREENS {
            let (resources, t) = game.words(language);
            let mut menu = TabMenu::new(resources, screen).expect("menu");
            let mut model = crews(&t, language);
            let open = TabMenuInput {
                info_tab: true,
                ..TabMenuInput::default()
            };
            assert!(menu.update(&model, &open, &t).open);
            menu.update(&model, &TabMenuInput::default(), &t);
            let place = |menu: &TabMenu, words: &str| -> Option<Rect> {
                let places = menu.ui().text_places();
                let same = |p: &(String, Rect)| p.0.to_lowercase() == words.to_lowercase();
                places.into_iter().find(same).map(|p| p.1)
            };
            let [ben, ann] = ["Ben", "Ann"].map(|n| place(&menu, n).expect("listed"));
            assert!(ben.y < ann.y, "the own team is the first");
            if let Some(p) = &mut painter {
                let mut list = UiDrawList::new(screen);
                menu.draw(&mut list, &model);
                p.save(&list, &format!("duel-tab-{language}-{}", screen.0));
            }
            let heads = ["tabmenu.job", "name", "killcount", "deathcount"];
            let heads = heads.map(|k| place(&menu, &t.game(k)).expect("a head"));
            assert!(
                heads.windows(2).all(|h| h[0].right() <= h[1].x),
                "{heads:?}"
            );
            let mut problems = menu.ui().text_problems();
            problems.retain(|p| !p.contains("WWWW"));
            assert!(problems.is_empty(), "{language} {screen:?}: {problems:#?}");

            // Somebody dies: they are gone from the list; the others can be chosen.
            model.crew[1].alive = false;
            menu.update(&model, &TabMenuInput::default(), &t);
            assert!(place(&menu, "Ann").is_none());
            let at = place(&menu, "Cleo").expect("listed").center();
            menu.event(&InputEvent::PointerMoved(at.map(|v| v as f32)));
            menu.update(&model, &TabMenuInput::default(), &t);
            for pressed in [true, false] {
                let button = MouseButton::Left;
                menu.event(&InputEvent::Button { button, pressed });
                menu.update(&model, &TabMenuInput::default(), &t);
            }
            assert!(menu.panel().is_some(), "Cleo's panel");
        }
    }
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_score_stays_on_the_screen() {
    let game = Game::load();
    let mut painter = cpu_paint::Painter::from_env();
    for screen in SCREENS {
        let (mut ui, _) = game.screen("English", screen);
        let g = ui.scale().scale;
        let (w, h) = (screen.0 as i32, screen.1 as i32);
        let width = (400.0 * g) as i32;
        let area = Rect::new(w - width - (15.0 * g) as i32, h / 6, width, h / 2);
        let mut board = ScoreBoard::default();
        assert!(board.set(Some(Score {
            teams: [990, 1000],
            to_win: 1000,
        })));
        board.update(0.4);
        let lines = board.lines(&mut ui, area).expect("a score");
        for line in lines {
            let f = line.frame;
            let [x, y] = line.text;
            assert!(f.x >= area.x && f.right() <= area.right(), "{f:?}");
            assert!(x >= f.x as f32 && x + line.size[0] <= f.right() as f32);
            assert!(y >= f.y as f32 && y + line.size[1] <= f.bottom() as f32);
        }
        assert_eq!(lines[0].frame.bottom(), lines[1].frame.y);
        if let Some(p) = &mut painter {
            let mut list = UiDrawList::new(screen);
            list.rect([0.0, 0.0, w as f32, h as f32], [0.05, 0.08, 0.1, 1.0]);
            board.draw(&mut ui, &mut list, area);
            for (second, name) in [(false, "Coalition"), (true, "A very long name of a team")] {
                let heading = TeamHeading {
                    name: name.to_owned(),
                    second,
                    color: Color::rgba(90, 150, 220, 255),
                };
                let y = (20.0 * g) as i32 + i32::from(second) * 2 * TeamHeading::height(g);
                let place = Rect::new(20, y, (250.0 * g) as i32, h / 3);
                heading.draw(&mut ui, &mut list, place);
            }
            p.save(&list, &format!("duel-score-{}", screen.0));
        }
    }
}
