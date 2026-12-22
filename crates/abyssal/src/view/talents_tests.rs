// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The talent tree of the tab menu on the install: choosing, applying and
//! resetting through the menu, with every text inside its place at 1920 ×
//! 1080 and 1280 × 720 in English, Russian and German (`talents/06-ui.md`).
//! `ABYSSAL_SHOTS=<folder>` keeps pictures. Run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal --bin
//! abyssal talents_tests -- --ignored --nocapture`.

use std::path::Path;

use abyssal_config::Settings;
use abyssal_platform::GameInstall;
use abyssal_sim::EntityId;
use abyssal_ui::hud::tab_menu::Tab;
use abyssal_ui::{InputEvent, MouseButton, Rect, UiDrawList};
use abyssal_world::flow::JobContext;
use abyssal_world::round::{BuiltRound, start_campaign_round};
use abyssal_world::session::{GameSession, NewCampaignSetup};

use super::cpu_paint::Painter;
use super::tab_menu::TabMenuView;

const JOBS: [&str; 6] = [
    "captain",
    "engineer",
    "mechanic",
    "securityofficer",
    "medicaldoctor",
    "assistant",
];

fn settings(language: &str) -> Settings {
    Settings {
        language: Some(language.to_owned()),
        ..Settings::default()
    }
}

fn round(content: &crate::play::Content, language: &str, dir: &Path) -> BuiltRound {
    let sub = crate::view::viewer::find_sub(&content.install_root, Path::new("Humpback"));
    let setup = NewCampaignSetup {
        sub: sub.expect("Humpback"),
        save_path: dir.join("Talents.save"),
        seed: "abyssal".to_owned(),
        settings: abyssal_config::CampaignSettings::default(),
        appearance: Vec::new(),
        crew: JOBS
            .map(|j| (j.to_owned(), "Bartholomew Featherstonehaugh".to_owned()))
            .to_vec(),
    };
    let rc = crate::play::flow::round_content(content, &settings(language));
    let session = GameSession::new_campaign(setup, &rc, 1).expect("session");
    let mut round = start_campaign_round(&rc, session, &JobContext::detached()).expect("round");
    round.campaign.content = Some(rc);
    round
}

struct Screen {
    tab: TabMenuView,
    size: (u32, u32),
    problems: Vec<String>,
}

impl Screen {
    fn frame(&mut self, round: &mut BuiltRound, button: bool) {
        self.tab.update_campaign(&round.view(), button);
        let none = &|_: EntityId| None;
        self.tab.update(
            &mut round.sim,
            none,
            false,
            false,
            false,
            button,
            1.0 / 60.0,
        );
    }

    fn at(&self, id: &str) -> Rect {
        let all = self.tab.menu().talent_buttons();
        let found = all.iter().find(|(n, _)| n.eq_ignore_ascii_case(id));
        found.unwrap_or_else(|| panic!("{id}")).1
    }

    fn point(&mut self, round: &mut BuiltRound, r: Rect) {
        let at = [r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0];
        self.tab.event(&InputEvent::PointerMoved(at));
        self.frame(round, false);
    }

    fn click(&mut self, round: &mut BuiltRound, id: &str) {
        let r = self.at(id);
        self.point(round, r);
        for pressed in [true, false] {
            self.tab.event(&InputEvent::Button {
                button: MouseButton::Left,
                pressed,
            });
            self.frame(round, false);
        }
        self.frame(round, false);
    }

    fn check(&mut self, painter: &mut Option<Painter>, name: &str) {
        let found = self.tab.menu().ui().text_problems();
        self.problems
            .extend(found.into_iter().map(|p| format!("{name}: {p}")));
        let mut list = UiDrawList::new(self.size);
        self.tab.draw(&mut list);
        if let Some(p) = painter {
            p.save(&list, name);
        }
    }
}

/// The Mission tab (`tab-menu.md` §6.2): the place's picture is there, and
/// no line of the place lies on the one below it (reported from play).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_mission_tab_shows_the_place() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let dir = std::env::temp_dir().join(format!("abyssal-mission-tab-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("scratch");
    let mut painter = Painter::from_env();
    for language in ["English", "Russian", "German"] {
        for size in [(1920, 1080), (1280, 720)] {
            let mut round = round(&content, language, &dir);
            let mut screen = Screen {
                tab: TabMenuView::new(&content, &settings(language), size, Path::new("Humpback"))
                    .expect("tab menu"),
                size,
                problems: Vec::new(),
            };
            screen.frame(&mut round, true);
            screen.tab.select(Tab::Mission);
            screen.frame(&mut round, false);
            screen.frame(&mut round, false);
            let place = screen.tab.campaign_model().mission.clone();
            let place = place.expect("mission tab").location;
            assert!(place.portrait.is_some(), "a picture");
            screen.check(&mut painter, &format!("mission-tab-{language}-{}", size.0));
            assert_eq!(screen.problems, Vec::<String>::new());
            let lines = screen.tab.menu().ui().text_rects();
            let line = |t: &str| {
                let found = lines.iter().find(|(s, _)| s.eq_ignore_ascii_case(t));
                found.unwrap_or_else(|| panic!("{t}: {lines:?}")).1
            };
            let (name, kind) = (line(&place.name), line(&place.type_name));
            assert!(
                name[1] + name[3] <= kind[1] + 1.0,
                "{language} {size:?}: {name:?} on {kind:?}"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn talents_are_chosen_applied_and_given_back() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let dir = std::env::temp_dir().join(format!("abyssal-talents-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("scratch");
    let mut painter = Painter::from_env();
    let mut problems = Vec::new();
    for language in ["English", "Russian", "German"] {
        for size in [(1920, 1080), (1280, 720)] {
            let mut round = round(&content, language, &dir);
            let mut screen = Screen {
                tab: TabMenuView::new(&content, &settings(language), size, Path::new("Humpback"))
                    .expect("tab menu"),
                size,
                problems: Vec::new(),
            };
            let crew = round.info.crew.clone();
            for (k, job) in JOBS.iter().enumerate() {
                let c = crew[k];
                let name = |step: &str| format!("talents_{language}_{}_{job}_{step}", size.0);
                round.sim.set_controlled(Some(c));
                round.sim.give_experience(c, 7250);
                // A talent of another tree shows in the panel.
                let other = if k == 0 { "gunrunner" } else { "steadytune" };
                round.sim.give_talent(c, other);
                screen.frame(&mut round, k == 0);
                screen.tab.select(Tab::Talents);
                screen.frame(&mut round, false);
                let tree = std::sync::Arc::clone(content.talents.tree(job).expect("tree"));
                let first = &tree.subtrees[0].stages[0].talents;
                let chosen: Vec<String> = first.iter().take(2).cloned().collect();
                for t in &chosen {
                    screen.click(&mut round, t);
                }
                screen.check(&mut painter, &name("chosen"));
                screen.click(&mut round, "apply");
                let known = round.sim.active_talents(c);
                for t in &chosen {
                    assert!(known.iter().any(|x| x.eq_ignore_ascii_case(t)), "{t}");
                }
                let r = screen.at(&chosen[0]);
                screen.point(&mut round, r);
                screen.check(&mut painter, &name("applied"));
                let showcase = tree
                    .subtrees
                    .iter()
                    .flat_map(|s| &s.stages)
                    .flat_map(|s| &s.showcases)
                    .next();
                if let Some(s) = showcase {
                    screen.click(&mut round, &s.identifier);
                    screen.check(&mut painter, &name("showcase"));
                    screen.tab.event(&InputEvent::Wheel(1.0));
                    screen.frame(&mut round, false);
                    screen.frame(&mut round, false);
                }
                round.sim.edit_character_info(c, |i| {
                    i.talents.refund_points = 1;
                    i.talents.reset_count = 2;
                });
                screen.click(&mut round, "reset");
                screen.check(&mut painter, &name("reset"));
            }
            problems.append(&mut screen.problems);
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    assert!(problems.is_empty(), "{problems:#?}");
}
