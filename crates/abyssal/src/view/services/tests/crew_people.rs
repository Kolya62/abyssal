// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The people of a multiplayer crew in the windows (`net-campaign.md`
//! §7.3.1, §8, §9.1): the reserve bench, a clinic that waits for its server,
//! and the ready check; with long names in three languages.

use abyssal_ui::hud::ready::{ReadyAction, ReadyButton, ReadyHud, ReadyPerson, ReadyView};
use abyssal_ui::screens::crew_hiring::List;
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_world::campaign::asks::{CampaignAsk, ClinicAsk, CrewAsk};
use abyssal_world::campaign::round_state::{CampaignRole, Rights};
use abyssal_world::services::clinic::{self, Healed};
use abyssal_world::services::hiring::told::{Told, follow};
use abyssal_world::services::hiring::{self, Pending};

use super::crew_money::{longest_name, resources, save_picture};
use super::*;
use crate::view::store::Texts;

impl Game {
    /// What a server with the same campaign would say of the crew.
    fn told(&mut self) -> Told {
        let content = Arc::clone(&self.content);
        self.round.campaign.role = CampaignRole::Server;
        let mut view = self.round.view();
        hiring::prepare(&mut view, &content);
        hiring::number(&mut view);
        let offer = hiring::offer(&view).expect("an offer").clone();
        let crew = hiring::members(&view, &content).into_iter();
        Told {
            candidates: offer.available,
            pending: offer.pending,
            crew: crew.map(|m| (m.info, m.bench)).collect(),
            renamed: None,
        }
    }

    fn asks(&mut self) -> Vec<CampaignAsk> {
        std::mem::take(&mut self.round.campaign.asks)
    }

    fn hiring_fits(&self, what: &str) {
        let problems = self.services.hiring.screen.layout_problems();
        assert!(problems.is_empty(), "{what}: {problems:#?}");
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_bench_has_its_buttons() {
    let content = load();
    let dir = Folder::new("crew-bench");
    for language in LANGUAGES {
        for size in SIZES {
            let what = format!("{language} {size:?}");
            let mut g = Game::new(&content, &dir, language, size, 1_999_999_999);
            let mut told = g.told();
            let ids: Vec<u16> = told.candidates.iter().map(|c| c.info.id).collect();
            for (n, c) in told.candidates.iter_mut().enumerate() {
                c.info.salary = 123_456_789;
                if n % 2 == 0 {
                    c.info.original_name = longest_name();
                    c.info.name = longest_name();
                }
            }
            let to = |id, bench| Pending { id, bench };
            told.pending = vec![to(ids[0], false), to(ids[1], true)];
            // Ann is the player's; Bo and Cid are bots, one of them sits.
            told.crew.remove(0);
            told.crew[1].1 = true;
            let [bo, cid] = [0, 1].map(|i| usize::from(told.crew[i].0.id));
            g.play_with_others(true, Rights::default());
            let content = Arc::clone(&g.content);
            follow(&mut g.round.view(), &content, told.clone());
            // A name of somebody who is here is the one of the round.
            let here = g.round.info.crew[1];
            assert!({ &mut g.round.sim }.rename_character(here, &longest_name()));
            g.visit(InteractionType::Crew);
            g.hiring_fits(&what);
            g.picture(&format!("bench-{language}-{}", size.0));

            // Every button asks the server for the right thing.
            g.asks();
            let button = |g: &Game, list, id| {
                let at = g.services.hiring.screen.bench_button(list, id);
                at.unwrap_or_else(|| panic!("{what}: {list:?} {id}"))
            };
            let third = usize::from(ids[2]);
            let at = button(&g, List::Candidates, third);
            g.click(at);
            let at = button(&g, List::Pending, usize::from(ids[0]));
            g.click(at);
            for id in [bo, cid] {
                let at = button(&g, List::Crew, id);
                g.click(at);
            }
            let crew = |a| CampaignAsk::Crew(a);
            let bench = |info: usize, pending| {
                crew(CrewAsk::Bench {
                    info: info as u16,
                    pending,
                })
            };
            let list = vec![to(ids[0], false), to(ids[1], true), to(ids[2], true)];
            assert_eq!(
                g.asks(),
                [
                    crew(CrewAsk::Pending(list)),
                    bench(usize::from(ids[0]), true),
                    bench(bo, false),
                    bench(cid, false),
                ],
                "{what}"
            );
            // Hiring tells of both ways, in one box.
            let hire = g.services.hiring.screen.validate_button().expect("button");
            g.click(hire);
            g.hiring_fits(&format!("{what}, hired"));
            g.picture(&format!("bench-{language}-{}-hired", size.0));
            let ok = g.services.hiring.screen.first_answer().expect("a message");
            g.click(ok);
            assert_eq!(g.asks(), [crew(CrewAsk::Hire { left: Vec::new() })]);

            // Whoever may not hire only looks.
            follow(&mut g.round.view(), &content, told);
            let nothing = Rights {
                hire: false,
                ..Rights::default()
            };
            g.play_with_others(false, nothing);
            g.frames(3);
            g.hiring_fits(&format!("{what}, looking on"));
            g.picture(&format!("bench-{language}-{}-looks", size.0));
            let at = button(&g, List::Candidates, third);
            g.click(at);
            let (_, fire) = g.services.hiring.screen.row(List::Crew, bo).expect("Bo");
            g.click(fire);
            assert!(g.asks().is_empty(), "{what}");
            assert!(g.services.hiring.screen.first_answer().is_none());
        }
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_clinic_waits_for_the_server() {
    let content = load();
    let dir = Folder::new("crew-clinic");
    let mut g = Game::new(&content, &dir, "Russian", (1280, 720), 1_999_999_999);
    let bo = g.round.info.crew[1];
    for (affliction, strength) in [("lacerations", 60.0), ("burn", 50.0)] {
        assert!({ &mut g.round.sim }.apply_affliction(bo, affliction, strength, Some(0), true));
    }
    g.play_with_others(true, Rights::default());
    g.visit(InteractionType::MedicalClinic);
    let clinic_asks = |a| CampaignAsk::Clinic(a);
    assert_eq!(g.asks(), [clinic_asks(ClinicAsk::Pending)]);
    let info = g.round.sim.character_info(bo).expect("Bo").clone();
    let (number, who) = (info.id, info.original_identity_hash());
    let entry = |g: &Game| g.services.clinic.screen.entry_of(who).expect("an entry");
    let at = entry(&g);
    g.click(at);
    assert_eq!(g.asks(), [clinic_asks(ClinicAsk::Watch(number))]);
    // The server knows of more than this client does.
    let c = Arc::clone(&g.content);
    let mut all = clinic::treatments(&g.round.view(), &c, bo);
    all.truncate(1);
    all[0].price = 4321;
    clinic::told::heard(&mut g.round.view(), i32::from(number), all.clone());
    g.frames(70);
    g.picture("clinic-told");
    let add = g.services.clinic.screen.add_button(0).expect("a row");
    assert!(g.services.clinic.screen.add_button(1).is_none(), "only one");
    g.click(add);
    assert_eq!(g.asks(), [clinic_asks(ClinicAsk::Put(number, all.clone()))]);
    assert_eq!(g.services.clinic.model.total, 0, "not yet");
    let entries = vec![(i32::from(number), all)];
    clinic::told::follow(&mut g.round.view(), entries, false);
    g.frames(3);
    assert_eq!(g.services.clinic.model.total, 4321);
    let [_, heal, _] = g.services.clinic.screen.buttons().expect("buttons");
    g.click(heal);
    assert_eq!(g.asks(), [clinic_asks(ClinicAsk::Heal)]);
    clinic::told::healed(&mut g.round.view(), Healed::Refused, true);
    g.frames(3);
    g.picture("clinic-refused");
    let problems = g.services.clinic.screen.layout_problems();
    assert!(problems.is_empty(), "{problems:#?}");
    g.services.close();
    g.frame_without_tick();
    assert_eq!(g.asks(), [clinic_asks(ClinicAsk::Unwatch)]);
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_ready_check_fits_on_the_screen() {
    let content = load();
    for language in LANGUAGES {
        let texts = Texts(content.texts.store(language));
        for size in SIZES {
            let what = format!("{language} {size:?}");
            let mut hud = ReadyHud::new(resources(&content, language), size).expect("the frame");
            let person = |ready| ReadyPerson {
                name: longest_name(),
                color: Some(Color::rgba(100, 150, 200, 255)),
                icon: None,
                ready,
            };
            let mut check = ReadyView {
                number: 1,
                question: texts
                    .game("readycheck.body")
                    .replace("[player]", &longest_name()),
                time: 0.4,
                answered: false,
                over: false,
                people: [None, Some(true), Some(false)].map(person).to_vec(),
            };
            let button = |wait| {
                Some(ReadyButton {
                    wait,
                    longest: 60.0,
                    shift: 0,
                })
            };
            for _ in 0..3 {
                hud.frame(DT, button(0.0), Some(&check), &texts);
            }
            assert_eq!(hud.text_problems(), Vec::<String>::new(), "{what}");
            let name = |part: &str| format!("ready-{language}-{}-{part}", size.0);
            save_picture(size, &name("asks"), |list| hud.draw(list));
            let click = |hud: &mut ReadyHud, at: [f32; 2], wait, check: &ReadyView| {
                hud.event(&InputEvent::PointerMoved(at));
                hud.frame(DT, button(wait), Some(check), &texts);
                let mut done = None;
                for pressed in [true, false] {
                    let left = MouseButton::Left;
                    hud.event(&InputEvent::Button {
                        button: left,
                        pressed,
                    });
                    done = done.or(hud.frame(DT, button(wait), Some(check), &texts));
                }
                hud.frame(0.5, button(wait), Some(check), &texts);
                done
            };
            let at = hud.answer_at(true).expect("a button");
            assert_eq!(
                click(&mut hud, at, 0.0, &check),
                Some(ReadyAction::Answer(true))
            );
            check.answered = true;
            for _ in 0..3 {
                hud.frame(DT, button(0.0), Some(&check), &texts);
            }
            assert!(!hud.asks());
            assert_eq!(
                hud.text_problems(),
                Vec::<String>::new(),
                "{what}, the list"
            );
            save_picture(size, &name("list"), |list| hud.draw(list));
            check.over = true;
            let at = hud.close_at().expect("the list stays");
            assert_eq!(click(&mut hud, at, 0.0, &check), None);
            assert!(hud.close_at().is_none());
            // The button: once, and then not for a minute.
            let at = hud.button_at().expect("the button");
            assert_eq!(click(&mut hud, at, 0.0, &check), Some(ReadyAction::Ask));
            assert_eq!(click(&mut hud, at, 42.0, &check), None);
            assert_eq!(hud.text_problems(), Vec::<String>::new(), "{what}, waiting");
            save_picture(size, &name("wait"), |list| hud.draw(list));
        }
    }
}
