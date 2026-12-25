// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a multiplayer crew sees of its money (`net-campaign.md` §6.5, §6.6,
//! §12): wallet, bank and total in the windows of the services, wallets and
//! transfers in the tab menu, and the question of a vote; with the largest
//! amounts and long names in three languages.

use abyssal_sim::sim::purse::{MAX_MONEY, Purse};
use abyssal_ui::hud::tab_menu::{
    CampaignView, GameMode, JobView, MemberView, MoneyAction, MoneyView, TabMenu, TabMenuInput,
    TabMenuModel, WalletView,
};
use abyssal_ui::hud::vote::{VotePrompt, VoteView};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::{Color, UiResources};
use abyssal_world::campaign::money::Actor;
use abyssal_world::campaign::round_state::{CampaignRole, Rights};

use super::*;
use crate::view::store::{StoreView, Texts};

pub(super) fn resources(content: &crate::play::Content, language: &str) -> UiResources {
    let g = settings(language).graphics;
    UiResources {
        styles: Arc::clone(&content.styles),
        fonts: Arc::clone(&content.fonts),
        install_root: Arc::from(content.install_root.as_path()),
        language: language.to_owned(),
        hud_scale: g.hud_scale,
        inventory_scale: g.inventory_scale,
        text_scale: g.text_scale,
    }
}

/// The longest name a player can have (32 letters), as one word.
pub(super) fn longest_name() -> String {
    LONG.chars().take(32).collect()
}

pub(super) fn save_picture(size: (u32, u32), name: &str, draw: impl FnOnce(&mut UiDrawList)) {
    if let Some(mut p) = crate::view::cpu_paint::Painter::from_env() {
        let mut list = UiDrawList::new(size);
        draw(&mut list);
        p.save(&list, name);
    }
}

impl Game {
    /// The player becomes one of several on a server.
    pub(super) fn play_with_others(&mut self, bank: bool, rights: Rights) {
        let me = self.me();
        let purse = Purse {
            money: MAX_MONEY,
            salary: 20,
        };
        self.round.sim.set_purse(me, purse);
        let campaign = &mut self.round.campaign;
        campaign.role = CampaignRole::Client;
        campaign.rights = rights;
        campaign.actor = Some(Actor {
            character: Some(me),
            number: 1,
            bank,
        });
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn wallet_and_bank_fit_into_the_windows() {
    let content = load();
    let dir = Folder::new("crew-money");
    for language in LANGUAGES {
        for size in SIZES {
            for bank in [true, false] {
                let mut g = Game::new(&content, &dir, language, size, MAX_MONEY);
                let nothing = Rights {
                    sell_own: false,
                    sell_sub: false,
                    deliver_now: false,
                    refit: false,
                    hire: false,
                    from_afar: false,
                };
                g.play_with_others(bank, if bank { Rights::default() } else { nothing });
                let whose = if bank { "all" } else { "own" };
                let what = format!("{language} {size:?} {whose}");
                let name = |window: &str| format!("money-{window}-{language}-{}-{whose}", size.0);

                g.visit(InteractionType::Upgrade);
                let problems = g.services.upgrades.screen.layout_problems();
                assert!(problems.is_empty(), "upgrades {what}: {problems:#?}");
                g.picture(&name("upgrades"));
                g.visit(InteractionType::PurchaseSub);
                let problems = g.services.shipyard.screen.layout_problems();
                assert!(problems.is_empty(), "shipyard {what}: {problems:#?}");
                g.picture(&name("shipyard"));

                let goods = abyssal_world::store::campaign::content_of(&g.content);
                let mut rng = abyssal_core::random::MtRandom::from_u32(1);
                if let Some(s) = g.round.session.as_mut() {
                    abyssal_world::store::campaign::ensure_current(&mut s.map, &goods, &mut rng);
                }
                let round = &mut g.round;
                let mut store = StoreView::new(
                    &content,
                    &settings(language),
                    size,
                    &round.records,
                    &round.sim,
                )
                .expect("the store");
                let prefabs = &content.prefabs;
                let key = Some("merchantcity");
                store.open(key, &round.view(), prefabs).expect("opens");
                for _ in 0..3 {
                    store.update(DT, &mut round.view(), prefabs);
                }
                let problems = store.layout_problems();
                assert!(problems.is_empty(), "store {what}: {problems:#?}");
                save_picture(size, &name("store"), |list| store.draw(list));
            }
        }
    }
}

pub(super) fn member(id: u16, name: &str, wallet: Option<WalletView>) -> MemberView {
    MemberView {
        id,
        name: name.to_owned(),
        job: Some(JobView {
            identifier: "captain".to_owned(),
            name: "Captain".to_owned(),
            color: Color::rgba(100, 150, 200, 255),
            icon: None,
        }),
        head: None,
        trait_name: None,
        skills: Vec::new(),
        alive: true,
        talents: None,
        wallet,
        renaming: None,
    }
}

struct Menu<'a> {
    menu: TabMenu,
    model: TabMenuModel,
    texts: &'a Texts,
}

impl Menu<'_> {
    fn frame(&mut self) -> Vec<MoneyAction> {
        let input = TabMenuInput {
            dt: DT,
            ..TabMenuInput::default()
        };
        self.menu.update(&self.model, &input, self.texts).money
    }

    fn click(&mut self, [x, y]: [f32; 2]) -> Vec<MoneyAction> {
        self.menu.event(&InputEvent::PointerMoved([x, y]));
        let mut out = self.frame();
        for pressed in [true, false] {
            let button = MouseButton::Left;
            self.menu.event(&InputEvent::Button { button, pressed });
            out.extend(self.frame());
        }
        out
    }

    fn whole(&self, what: &str) {
        let problems = self.menu.ui().text_problems();
        assert!(problems.is_empty(), "{what}: {problems:#?}");
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn wallets_and_transfers_fit_into_the_tab_menu() {
    let content = load();
    for language in LANGUAGES {
        for size in SIZES {
            for manages in [true, false] {
                let texts = Texts(content.texts.store(language));
                let much = |money, salary| Some(WalletView { money, salary });
                let mut m = Menu {
                    menu: TabMenu::new(resources(&content, language), size).expect("menu"),
                    model: TabMenuModel {
                        mode: GameMode::Campaign,
                        controlled: Some(1),
                        crew: vec![
                            member(1, "Ann", much(999_999, 60)),
                            member(2, &longest_name(), much(MAX_MONEY, 70)),
                            member(3, "Robot", None),
                        ],
                        campaign: Some(CampaignView {
                            factions: Vec::new(),
                            bank: i64::from(MAX_MONEY),
                            money: Some(MoneyView {
                                default_salary: 100,
                                manages,
                                most_to_ask_for: 500,
                            }),
                        }),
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
                let what = format!("{language} {size:?} {manages}");
                let name = |page: &str| format!("wallets-{page}-{language}-{}-{manages}", size.0);
                m.whole(&what);
                // The other player's page with the drawer.
                for (page, id) in [("own", 1u16), ("other", 2)] {
                    let row = m.menu.row_at(id).expect("a row");
                    m.click(row);
                    if m.menu.transfer_at().is_none() {
                        let at = m.menu.drawer_at().expect("the drawer's button");
                        m.click(at);
                    }
                    m.frame();
                    m.whole(&format!("{what} {page}"));
                    let (menu, model) = (&mut m.menu, &m.model);
                    save_picture(size, &name(page), |list| menu.draw(list, model));
                }
                // Money for the other one: from the bank for those who may, else one's own.
                let [input, confirm] = m.menu.transfer_at().expect("open");
                m.click(input);
                m.menu.event(&InputEvent::Text("250".to_owned()));
                m.frame();
                let done = m.click(confirm);
                let from = (!manages).then_some(1);
                let expected = MoneyAction::Transfer {
                    from,
                    to: Some(2),
                    amount: 250,
                };
                assert_eq!(done, [expected], "{what}");
            }
        }
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn the_question_of_a_vote_fits() {
    let content = load();
    for language in LANGUAGES {
        for size in SIZES {
            let texts = Texts(content.texts.store(language));
            let question = texts
                .game("submarinepurchaseandswitchwithitemsvote")
                .replace(
                    "[playername]",
                    &format!("‖color:255,100,50‖{}‖color:end‖", longest_name()),
                )
                .replace(
                    "[submarinename]",
                    "‖color:gui.orange‖Winterhalter‖color:end‖",
                )
                .replace("[amount]", "1000000")
                .replace("[currencyname]", &texts.game("credit").to_lowercase());
            let mut view = VoteView {
                question,
                answered: 3,
                voters: 15,
                time: 0.4,
                mine: None,
            };
            let mut prompt = VotePrompt::new(resources(&content, language), size).expect("prompt");
            assert_eq!(prompt.frame(DT, Some(&view), &texts), None);
            let whole = |prompt: &mut VotePrompt| {
                let problems = prompt.text_problems();
                assert!(problems.is_empty(), "{language} {size:?}: {problems:#?}");
            };
            whole(&mut prompt);
            save_picture(size, &format!("vote-{language}-{}", size.0), |list| {
                prompt.draw(list);
            });
            let at = prompt.answer_at(true).expect("asked");
            prompt.event(&InputEvent::PointerMoved(at));
            let mut said = None;
            for pressed in [true, false] {
                prompt.frame(DT, Some(&view), &texts);
                let button = MouseButton::Left;
                prompt.event(&InputEvent::Button { button, pressed });
                said = said.or(prompt.frame(DT, Some(&view), &texts));
            }
            assert_eq!(said, Some(true));
            view.mine = Some(true);
            prompt.frame(DT, Some(&view), &texts);
            assert!(prompt.answer_at(true).is_none(), "asked once");
            whole(&mut prompt);
            prompt.frame(DT, None, &texts);
            assert!(!prompt.mouse_on());
        }
    }
}
