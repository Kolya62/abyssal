// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The round summary with the install's texts, styles
//! and icons (`missions.md` §9.4): nothing sticks out of its entry. Run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal --bin abyssal
//! play::summary -- --ignored`; `ABYSSAL_SHOTS=<folder>` writes pictures.

use abyssal_config::Settings;
use abyssal_platform::GameInstall;
use abyssal_world::campaign::RoundSummary;
use abyssal_world::campaign::TransitionKind;
use abyssal_world::campaign::path_notice::PathNotice;
use abyssal_world::campaign::summary::{
    CrewRow, CrewStatus, Header, ReputationRow, SummaryMission,
};

use super::*;

const LONG: &str = "Obergerichtsverwaltungsaußenstelle Neunkirchen-Seelscheid";

/// Every vanilla mission with its longest texts, completed, failed or not
/// played, for one language.
fn summary(content: &crate::play::Content, t: &TextStore) -> RoundSummary {
    let lookup = |k: &str| t.get(k).map(|s| s.to_string());
    let text = |k: &str| lookup(k).unwrap_or_else(|| k.to_owned());
    let missions = &content.map.missions;
    RoundSummary {
        events: Vec::new(),
        traitor: None,
        missions: missions
            .prefabs
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let fill = |s: &str| {
                    ["[location1]", "[location2]", "[destination]", "[monster]"]
                        .iter()
                        .fold(s.to_owned(), |s, k| {
                            s.replace(k, &format!("‖color:gui.orange‖{LONG}‖end‖"))
                        })
                        .replace("[reward]", "‖color:gui.orange‖1,234,567,890‖end‖")
                };
                SummaryMission {
                    identifier: p.identifier.clone(),
                    header: p.name_with_package(&lookup),
                    difficulty: 4,
                    reputation: Some((text("reputation"), format!("{LONG} (+12), {LONG} (-12)"))),
                    texts: vec![
                        text("missionrewardcargopercrate")
                            .replace("[rewardpercrate]", "1,234,567 mk")
                            .replace("[itemcount]", "1234")
                            .replace("[maxitemcount]", "1234")
                            .replace("[totalreward]", "‖color:gui.orange‖1,234,567,890 mk‖end‖"),
                        fill(&p.description_text(&lookup)),
                        fill(&p.success_text(&lookup)),
                        fill(&p.failure_text(&lookup)),
                    ],
                    state: [Some(true), Some(false), None][i % 3],
                }
            })
            .collect(),
        world_steps: 12,
        kind: TransitionKind::Next,
        game_over: false,
        header: Header {
            key: "RoundSummaryProgress",
            sub: "Humpback".to_owned(),
            location: LONG.to_owned(),
        },
        crew: content
            .crew
            .jobs
            .jobs
            .iter()
            .zip([
                CrewStatus::Ok,
                CrewStatus::Injured,
                CrewStatus::Unconscious,
                CrewStatus::NewHire,
                CrewStatus::Unknown,
                CrewStatus::Dead("CauseOfDeathDescription.Suffocation".to_owned()),
            ])
            .enumerate()
            .map(|(i, (job, status))| CrewRow {
                name: [LONG, "Ann"][i % 2].to_owned(),
                job: Some(job.identifier.clone()),
                status,
                controlled: i == 0,
            })
            .collect(),
        reputation: content
            .factions
            .factions
            .iter()
            .enumerate()
            .map(|(i, f)| ReputationRow {
                faction: f.identifier.clone(),
                start: 10.0,
                value: [-100.0, 100.0, 35.0][i % 3],
                range: (f.min_reputation, f.max_reputation),
                menu_order: f.menu_order,
                notice: (i < 2).then(|| PathNotice {
                    faction: f.identifier.clone(),
                    required: 60.0,
                    biome: "hydrothermalwastes".to_owned(),
                }),
            })
            .collect(),
        duel: None,
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_summary_fits_in_every_language() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let content = crate::play::load_content(&install, &Settings::default()).expect("content");
    let mut painter = crate::view::cpu_paint::Painter::from_env();
    for language in ["English", "Russian", "German"] {
        let store = content.texts.store(language);
        let summary = summary(&content, &store);
        let texts = Texts(store);
        assert!(summary.missions.len() > 50);
        let model = model(&summary, &texts, &content, language);
        assert!(model.missions.iter().any(|m| m.icon.is_some()));
        assert_eq!(model.crew.len(), 6);
        assert!(model.crew.iter().all(|c| c.icon.is_some()), "job icons");
        assert!(model.factions.iter().any(|f| f.icon.is_some()));
        for size in [(1920, 1080), (1280, 720)] {
            let settings = Settings {
                language: Some(language.to_owned()),
                ..Settings::default()
            };
            let (mut ui, _) = show(None, &content, &settings, size).expect("ui");
            ui.open(&model, &texts);
            ui.update(0.016, false);
            if let Some(p) = &mut painter {
                let mut list = UiDrawList::new(size);
                ui.skip_animation();
                ui.draw(&mut list, true);
                p.save(&list, &format!("summary-{language}-{}", size.0));
            }
            let problems = ui.layout_problems();
            assert!(problems.is_empty(), "{language} {size:?}: {problems:#?}");
        }
    }
}
