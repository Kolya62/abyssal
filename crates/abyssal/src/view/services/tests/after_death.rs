// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a player of a multiplayer campaign sees whose character has died (`net-campaign.md` §7.4, §14.4,
//! §14.5): the question with its panels, the controls at the top left, hiring somebody to go on as,
//! the character in the lobby and the new name; with long names in three languages.

use abyssal_ui::UiEvent;
use abyssal_ui::hud::character::HudLayout;
use abyssal_ui::hud::crew::layout;
use abyssal_ui::hud::death::{
    ChoiceView, DeathAction, DeathHud, DeathQuestion, DeathView, SkillLoss,
};
use abyssal_ui::hud::tab_menu::model::{GameMode, MemberView, TabMenuModel};
use abyssal_ui::hud::tab_menu::{Tab, TabMenu, TabMenuInput, TalentAction};
use abyssal_ui::screens::crew_hiring::{List, Person};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::net_lobby::{KeptCharacter, LobbyAction, LobbyContent, MyCharacter};
use abyssal_world::campaign::asks::{CampaignAsk, CrewAsk};
use abyssal_world::campaign::round_state::{Replacing, Rights};
use abyssal_world::services::hiring;

use super::crew_money::{longest_name, resources, save_picture};
use super::*;
use crate::play::online::lobby_content;
use crate::view::store::Texts;

/// The question with everything a test needs around it.
struct Asked {
    hud: DeathHud,
    texts: Texts,
    size: (u32, u32),
    lobby: Arc<LobbyContent>,
    view: DeathView,
}

impl Asked {
    fn new(content: &crate::play::Content, language: &str, size: (u32, u32)) -> Self {
        let res = resources(content, language);
        let art = content.new_game.art.clone();
        let texts = Texts(content.texts.store(language));
        Self {
            hud: DeathHud::new(res, size, art).expect("the HUD"),
            lobby: Arc::new(lobby_content(content, &texts.0)),
            texts,
            size,
            view: DeathView::default(),
        }
    }

    fn frame(&mut self, dt: f32) -> Vec<DeathAction> {
        let lobby = Arc::clone(&self.lobby);
        let me = MyCharacter {
            name: longest_name(),
            ..MyCharacter::default()
        };
        let mut lobby = || (Arc::clone(&lobby), me.clone());
        self.hud.frame(dt, &self.view, &mut lobby, &self.texts)
    }

    /// Asks and waits until everything is there.
    fn ask(&mut self, question: DeathQuestion) {
        self.hud.ask(question, &self.texts);
        for _ in 0..8 {
            self.frame(1.0);
        }
    }

    fn click(&mut self, [x, y]: [f32; 2]) -> Vec<DeathAction> {
        self.hud
            .event(&InputEvent::PointerMoved([x, y]), &self.texts);
        let mut out = self.frame(DT);
        for pressed in [true, false] {
            let button = MouseButton::Left;
            let press = InputEvent::Button { button, pressed };
            self.hud.event(&press, &self.texts);
            out.extend(self.frame(DT));
        }
        // No double clicks.
        out.extend(self.frame(0.6));
        out
    }

    fn click_on(&mut self, what: &str) -> Vec<DeathAction> {
        let at = self.hud.place_of(what);
        let at = at.unwrap_or_else(|| panic!("there is no {what}"));
        self.click(at)
    }

    fn whole(&mut self, what: &str, picture: &str) {
        self.frame(DT);
        let (hud, size) = (&mut self.hud, self.size);
        save_picture(size, picture, |list| {
            list.rect(
                [0.0, 0.0, size.0 as f32, size.1 as f32],
                [0.1, 0.15, 0.2, 1.0],
            );
            hud.draw(list);
        });
        let problems = self.hud.text_problems();
        assert!(problems.is_empty(), "{what}: {problems:#?}");
    }
}

fn skills(t: &Texts) -> Vec<SkillLoss> {
    ["electrical", "mechanical", "weapons", "helm", "medical"]
        .map(|id| SkillLoss {
            name: t.game(&format!("SkillName.{id}")),
            tip: t.game_opt(&format!("SkillDescription.{id}")),
            left: [(100, -100), (100, -100)],
        })
        .to_vec()
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_question_after_death_fits() {
    let content = load();
    for language in LANGUAGES {
        for size in SIZES {
            let what = format!("{language} {size:?}");
            let name = |part: &str| format!("death-{language}-{}-{part}", size.0);
            let mut a = Asked::new(&content, language, size);
            let ends = a.texts.game("endinground").replace("[time]", "1:59");
            a.view.ends = Some(ends);
            let mortal = DeathQuestion {
                cause: Some(a.texts.game("Self_CauseOfDeathDescription.Pressure")),
                lost: 100,
                may_return: true,
                skills: skills(&a.texts),
                ..DeathQuestion::default()
            };
            a.ask(mortal.clone());
            a.whole(&what, &name("ask"));
            // Its panels: one at a time, and closed by the same button.
            assert!(a.click_on("skills").is_empty());
            a.whole(&format!("{what}, skills"), &name("skills"));
            assert!(a.click_on("new").is_empty());
            a.whole(&format!("{what}, new"), &name("new"));
            a.click_on("cancel");
            assert!(a.hud.place_of("cancel").is_none(), "{what}: still open");
            // Its answers.
            assert_eq!(a.click_on("second"), [DeathAction::Return], "{what}");
            assert!(!a.hud.is_open());
            a.ask(DeathQuestion {
                may_return: false,
                ..mortal.clone()
            });
            assert!(a.click_on("second").is_empty(), "{what}: between rounds");
            assert_eq!(a.click_on("wait"), [DeathAction::Wait], "{what}");

            // Dead for good, with somebody to go on as.
            let forever = DeathQuestion {
                permanent: true,
                may_be_bot: true,
                hiring: true,
                ..mortal
            };
            a.ask(forever.clone());
            assert!(a.click_on("second").is_empty(), "{what}: nobody is left");
            assert!(a.hud.place_of("select").is_none(), "{what}: nobody is left");
            let bot = |id: usize| Person {
                id,
                name: longest_name(),
                job: a.texts.game("JobName.securityofficer"),
                skill: Some(100.0),
                trusted: true,
                ..Person::default()
            };
            a.view.bots = Arc::new((1..=9).map(bot).collect());
            assert!(a.click_on("second").is_empty());
            a.whole(&format!("{what}, bots"), &name("bots"));
            assert!(a.click_on("select").is_empty(), "{what}: nobody is chosen");
            let second = a.hud.bot_at(2).expect("the second");
            a.click(second);
            assert_eq!(a.click_on("select"), [DeathAction::GoOnAs(2)], "{what}");
            a.ask(forever.clone());
            assert_eq!(a.click_on("hire"), [DeathAction::Hire], "{what}");
            a.ask(DeathQuestion {
                ironman: true,
                ..forever
            });
            a.whole(&format!("{what}, ironman"), &name("ironman"));
            assert!(a.hud.place_of("second").is_none(), "{what}");
            assert_eq!(a.click_on("wait"), [DeathAction::Wait], "{what}");
        }
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_controls_beside_the_respawns_fit() {
    let content = load();
    for language in LANGUAGES {
        for size in SIZES {
            let what = format!("{language} {size:?}");
            let name = |part: &str| format!("choice-{language}-{}-{part}", size.0);
            let mut a = Asked::new(&content, language, size);
            // As wide as the room beside the line (`net-respawn.md` §7).
            let hud = HudLayout::new(size.0, size.1, 1.0, 1.0, size.1 as i32 - 30, 46);
            let buttons = layout::top_buttons(&hud, [111, 66]);
            let line = layout::notice(&hud, buttons[2]);
            let place = Rect::new(line.right(), line.y, line.w, line.h);
            let choice = ChoiceView {
                place,
                back: Some((false, 100)),
                bots: false,
                hire: false,
            };
            a.view.choice = Some(choice);
            a.frame(DT);
            a.whole(&what, &name("back"));
            assert_eq!(a.click_on("return"), [DeathAction::Return], "{what}");
            a.view.choice = Some(ChoiceView {
                back: Some((true, 100)),
                ..choice
            });
            assert_eq!(a.click_on("return"), [DeathAction::Wait], "{what}");
            a.view.choice = Some(ChoiceView {
                back: None,
                bots: true,
                hire: true,
                ..choice
            });
            a.frame(DT);
            a.whole(&format!("{what}, for good"), &name("bots"));
            assert_eq!(a.click_on("corner-hire"), [DeathAction::Hire], "{what}");
            assert!(a.click_on("bots").is_empty());
            a.whole(&format!("{what}, nobody"), &name("nobody"));
            assert!(a.hud.captures());
            a.click_on("cancel");
            assert!(!a.hud.captures(), "{what}: the list is closed");
        }
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn somebody_to_go_on_as_can_be_hired() {
    let content = load();
    let dir = Folder::new("after-death");
    for language in LANGUAGES {
        for size in SIZES {
            let what = format!("{language} {size:?}");
            let mut g = Game::new(&content, &dir, language, size, 1_999_999_999);
            let nothing = Rights {
                hire: false,
                ..Rights::default()
            };
            // What a server would tell: the candidates of the place.
            let content = Arc::clone(&g.content);
            hiring::prepare(&mut g.round.view(), &content);
            g.play_with_others(true, nothing);
            g.round.campaign.replacing = Some(Replacing {
                percent: 50.0,
                allowed: true,
            });
            g.services.find_character(&mut g.round.view());
            g.frames(3);
            assert!(g.services.desk().is_none(), "distance does not matter");
            let screen = &g.services.hiring.screen;
            assert!(screen.layout_problems().is_empty(), "{what}");
            g.picture(&format!("takeover-{language}-{}", size.0));
            let offer = hiring::offer(&g.round.view()).expect("an offer").clone();
            let first = &offer.available[0].info;
            let whole = hiring::price(&g.round.view(), first);
            let half = hiring::replace::price(&g.round.view(), first, 50.0);
            assert!((f64::from(whole) / 2.0 - f64::from(half)).abs() <= 0.5);
            let id = usize::from(first.id);
            let screen = &g.services.hiring.screen;
            let (_, button) = screen.row(List::Candidates, id).expect("a row");
            g.click(button);
            let wish = CampaignAsk::Crew(CrewAsk::GoOnAs(first.id));
            assert_eq!(g.round.campaign.asks, [wish], "{what}");
            assert!(!g.services.is_open(), "{what}: the window closes");
        }
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_character_of_the_campaign_fits_into_the_lobby() {
    use abyssal_ui::screens::net_lobby::{LobbyData, LobbyScreen};
    let content = load();
    for language in LANGUAGES {
        for size in SIZES {
            let texts = Texts(content.texts.store(language));
            let lobby = Arc::new(lobby_content(&content, &texts.0));
            let ids = ["electrical", "mechanical", "weapons", "helm", "medical"];
            let kept = KeptCharacter {
                name: longest_name(),
                job: texts.game("JobName.securityofficer"),
                skills: ids
                    .map(|id| (texts.game(&format!("SkillName.{id}")), 100.0))
                    .to_vec(),
                replaceable: true,
                ..KeptCharacter::default()
            };
            let dead = |ironman| KeptCharacter {
                dead: Some(ironman),
                replaceable: false,
                ..kept.clone()
            };
            let cases = [
                ("alive", kept.clone()),
                ("dead", dead(false)),
                ("ironman", dead(true)),
            ];
            for (case, kept) in cases {
                let what = format!("{language} {size:?} {case}");
                let mut ui =
                    abyssal_ui::Ui::new(resources(&content, language), size).expect("fonts");
                let replaceable = kept.replaceable;
                let data = LobbyData {
                    me: MyCharacter {
                        name: longest_name(),
                        kept: Some(Box::new(kept)),
                        ..MyCharacter::default()
                    },
                    ..LobbyData::default()
                };
                let mut screen = LobbyScreen::build(&mut ui, &texts, Arc::clone(&lobby), &data);
                ui.update(0.0);
                screen.update(&mut ui, &[], DT, &texts);
                ui.update(0.0);
                save_picture(
                    size,
                    &format!("kept-{language}-{}-{case}", size.0),
                    |list| {
                        ui.draw_with(list, &mut |ui, id, list| screen.draw_custom(ui, id, list));
                    },
                );
                let problems = screen.layout_problems(&ui);
                assert!(problems.is_empty(), "{what}: {problems:#?}");
                let button = screen.give_up_button();
                assert_eq!(button.is_some(), replaceable, "{what}");
                let Some(button) = button else { continue };
                // It asks first.
                let clicked = [UiEvent::Clicked(button)];
                assert!(screen.update(&mut ui, &clicked, DT, &texts).is_empty());
                ui.update(0.0);
                let problems = screen.layout_problems(&ui);
                assert!(problems.is_empty(), "{what}, asked: {problems:#?}");
                let yes = screen.give_up_answer().expect("a question");
                let out = screen.update(&mut ui, &[UiEvent::Clicked(yes)], DT, &texts);
                assert_eq!(out, [LobbyAction::GiveUpCharacter], "{what}");
            }
        }
    }
}

/// The tab menu of a player who goes on as a bot.
struct Renamed<'a> {
    menu: TabMenu,
    model: TabMenuModel,
    texts: &'a Texts,
}

impl Renamed<'_> {
    fn frame(&mut self) -> Vec<TalentAction> {
        let input = TabMenuInput {
            dt: DT,
            ..TabMenuInput::default()
        };
        self.menu.update(&self.model, &input, self.texts).talents
    }

    fn click(&mut self, at: Rect) -> Vec<TalentAction> {
        let middle = [at.x + at.w / 2, at.y + at.h / 2].map(|v| v as f32);
        self.menu.event(&InputEvent::PointerMoved(middle));
        let mut out = self.frame();
        for pressed in [true, false] {
            let button = MouseButton::Left;
            self.menu.event(&InputEvent::Button { button, pressed });
            out.extend(self.frame());
        }
        out
    }

    fn whole(&mut self, what: &str, size: (u32, u32), picture: &str) {
        let problems = self.menu.ui().text_problems();
        assert!(problems.is_empty(), "{what}: {problems:#?}");
        let (menu, model) = (&mut self.menu, &self.model);
        save_picture(size, picture, |list| menu.draw(list, model));
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn a_new_name_can_be_chosen_once() {
    let content = load();
    for language in LANGUAGES {
        for size in SIZES {
            let what = format!("{language} {size:?}");
            let texts = Texts(content.texts.store(language));
            let me = MemberView {
                renaming: Some(true),
                ..crew_money::member(1, &longest_name(), None)
            };
            let mut m = Renamed {
                menu: TabMenu::new(resources(&content, language), size).expect("menu"),
                model: TabMenuModel {
                    mode: GameMode::Campaign,
                    controlled: Some(1),
                    crew: vec![me],
                    language: language.to_owned(),
                    ..TabMenuModel::default()
                },
                texts: &texts,
            };
            let open = TabMenuInput {
                info_tab: true,
                ..TabMenuInput::default()
            };
            assert!(m.menu.update(&m.model, &open, &texts).open);
            m.menu.select(Tab::Talents, &m.model, &texts);
            m.frame();
            m.whole(&what, size, &format!("rename-{language}-{}", size.0));
            let button = m.menu.rename_at().expect("the button");
            assert!(m.click(button).is_empty());
            m.frame();
            m.whole(
                &format!("{what}, asked"),
                size,
                &format!("rename-{language}-{}-asks", size.0),
            );
            assert!(m.menu.has_text_focus(), "{what}");
            m.menu.event(&InputEvent::Text("Fresh Name".to_owned()));
            m.frame();
            let [name, confirm] = m.menu.rename_parts().expect("the box");
            assert!(name.bottom() <= confirm.y, "{what}: {name:?} {confirm:?}");
            let wish = TalentAction::Rename {
                character: 1,
                name: "Fresh Name".to_owned(),
            };
            assert_eq!(m.click(confirm), [wish], "{what}");
            assert!(m.menu.rename_parts().is_none(), "{what}");
        }
    }
}
