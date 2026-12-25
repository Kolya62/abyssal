// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The windows for running a server with the install's styles, fonts and
//! texts: nothing leaves its place (`docs/specs/net-admin.md`). Needs
//! `ABYSSAL_GAME_DIR`; `ABYSSAL_SHOTS=<folder>` writes pictures.

/// Draws a list into a picture; the client's tests share it.
#[path = "../../abyssal/src/view/cpu_paint.rs"]
#[allow(dead_code, missing_docs)]
mod cpu_paint;
mod game_ui;

use std::sync::Arc;

use abyssal_ui::hud::corner::{CornerAction, CornerView, RoundCorner};
use abyssal_ui::screens::main_menu::MenuTexts;
use abyssal_ui::screens::net_lobby::*;
use abyssal_ui::screens::server_settings::*;
use abyssal_ui::{InputEvent, MouseButton, Ui, UiDrawList};
use game_ui::{Game, LANGUAGES, SCREENS, Texts};

/// The flags in the order of their bits.
const FLAGS: [&str; 19] = [
    "ManageRound",
    "Kick",
    "Ban",
    "Unban",
    "SelectSub",
    "SelectMode",
    "ManageCampaign",
    "ConsoleCommands",
    "ServerLog",
    "ManageSettings",
    "ManagePermissions",
    "KarmaImmunity",
    "ManageMoney",
    "SellInventoryItems",
    "SellSubItems",
    "ManageMap",
    "ManageHires",
    "ManageBotTalents",
    "SpamImmunity",
];
const ALL: u32 = 0x7_FFFF;

fn commands() -> Vec<String> {
    let mut names: Vec<String> = [
        "autorestartinterval",
        "ban",
        "clientlist",
        "givecommandperm",
        "kick",
        "togglecampaignteleport",
        "togglekarmatestmode",
    ]
    .map(str::to_owned)
    .into();
    names.extend((0..12).map(|i| format!("zcommand{i}")));
    names
}

fn rights() -> Arc<RightsView> {
    let rank = |name: &str, flags: u32, commands: Vec<String>| RankView {
        name: name.into(),
        description: "A rank of somebody's own, with a rather long description of it.".into(),
        flags,
        commands,
    };
    Arc::new(RightsView {
        flags: (0..).zip(FLAGS).map(|(i, n)| (1 << i, n.into())).collect(),
        ranks: vec![
            rank("None", 0, Vec::new()),
            rank("Moderator", 0x2_1382, commands()),
            rank("Admin", ALL, commands()),
            rank("Oberste Kapitänin der ganzen Flotte", 0x1, Vec::new()),
        ],
        commands: { commands().into_iter() }
            .map(|c| (c, Some("what it does".into())))
            .collect(),
    })
}

fn lobby() -> LobbyData {
    let client = |id: u8, name: &str| LobbyClient {
        id,
        name: name.into(),
        volume: 1.0,
        can_be_kicked: id != 1,
        owner: id == 1,
        me: id == 2,
        ..LobbyClient::default()
    };
    LobbyData {
        modes: vec![LobbyMode::new("sandbox")],
        clients: vec![
            client(1, "Captain Longbeard the Unforgiving"),
            client(2, "Nikita"),
            LobbyClient {
                flags: 0x1382,
                commands: commands(),
                ..client(3, "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW")
            },
        ],
        may: LobbyPermissions {
            kick: true,
            ban: true,
            manage_permissions: true,
            ..LobbyPermissions::default()
        },
        rights: rights(),
        ..LobbyData::default()
    }
}

struct Shown {
    ui: Ui,
    texts: Texts,
    lobby: LobbyScreen,
}

impl Shown {
    fn new(game: &Game, language: &str, screen: (u32, u32)) -> Self {
        let (mut ui, texts) = game.screen(language, screen);
        let content = Arc::new(LobbyContent::default());
        let lobby = LobbyScreen::build(&mut ui, &texts, content, &lobby());
        let mut it = Self { ui, texts, lobby };
        it.frames(3);
        it
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            let events = self.ui.update(0.016);
            self.lobby.update(&mut self.ui, &events, 0.016, &self.texts);
        }
    }

    fn click(&mut self, at: [i32; 2], button: MouseButton) {
        self.ui
            .input(&InputEvent::PointerMoved(at.map(|v| v as f32)));
        self.frames(1);
        for pressed in [true, false] {
            self.ui.input(&InputEvent::Button { button, pressed });
            self.frames(1);
        }
        self.frames(2);
    }

    /// The row of the player whose name begins with these letters.
    fn row(&self, name: &str) -> [i32; 2] {
        let places = self.ui.text_places();
        let found = places.iter().find(|p| p.0.starts_with(name));
        let r = found.unwrap_or_else(|| panic!("{name} is not shown")).1;
        [r.x + 8, r.center()[1]]
    }
}

struct Album {
    painter: Option<cpu_paint::Painter>,
    problems: Vec<String>,
}

impl Album {
    fn look(&mut self, ui: &mut Ui, name: &str) {
        // The widest possible name has no place to break it, and a box to type in scrolls.
        let widest = |p: &String| p.contains("WWWW") || name.starts_with("admin-question");
        let fine = |p: &String| widest(p) && p.contains("a word is torn");
        let typed = |p: &String| p.contains("The longest name that a server");
        let mut problems = ui.text_problems();
        problems.retain(|p| !fine(p) && !typed(p));
        let problems = problems.into_iter();
        self.problems
            .extend(problems.map(|p| format!("{name}: {p}")));
        if let Some(p) = &mut self.painter {
            let mut list = UiDrawList::new(ui.screen());
            ui.draw(&mut list);
            p.save(&list, name);
        }
    }
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn giving_and_getting_rights_fits_in_every_language() {
    let game = Game::load();
    let mut album = Album {
        painter: cpu_paint::Painter::from_env(),
        problems: Vec::new(),
    };
    for language in LANGUAGES {
        for screen in SCREENS {
            let name = |what: &str| format!("admin-{what}-{language}-{}", screen.0);
            let mut s = Shown::new(&game, language, screen);
            let guest = s.row("WWW");
            s.click(guest, MouseButton::Left);
            album.look(&mut s.ui, &name("window"));
            s.lobby.escape(&mut s.ui);
            let me = s.row("Nik");
            s.click(me, MouseButton::Left);
            album.look(&mut s.ui, &name("own"));
            s.lobby.escape(&mut s.ui);

            s.click(guest, MouseButton::Right);
            let rank = s.ui.context_menu_option(1).expect("Rank").center();
            s.ui.input(&InputEvent::PointerMoved(rank.map(|v| v as f32)));
            s.frames(3);
            assert!(s.ui.context_sub_menu_option(3).is_some());
            album.look(&mut s.ui, &name("menu"));
            let last = s.ui.context_sub_menu_option(3).expect("a rank").center();
            s.click(last, MouseButton::Left);
            assert!(s.lobby.has_dialog());
            album.look(&mut s.ui, &name("question"));

            for (what, flags) in [("all", ALL), ("few", 0x3), ("none", 0)] {
                let (mut ui, t) = game.screen(language, screen);
                let names = commands();
                rights_box(&mut ui, &t, &rights(), flags, &names);
                for _ in 0..3 {
                    ui.update(0.016);
                }
                let header = t.game("PermissionsChanged");
                assert!(ui.text_places().iter().any(|p| p.0 == header));
                album.look(&mut ui, &name(&format!("news-{what}")));
            }
        }
    }
    let problems = album.problems;
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn a_menu_beside_the_menu_opens_and_closes_with_the_mouse() {
    let game = Game::load();
    let mut s = Shown::new(&game, "English", SCREENS[0]);
    let guest = s.row("WWW");
    s.click(guest, MouseButton::Right);
    let point = |s: &mut Shown, at: [i32; 2]| {
        s.ui.input(&InputEvent::PointerMoved(at.map(|v| v as f32)));
        s.frames(2);
    };
    let row = s.ui.context_menu_option(1).expect("Rank");
    point(&mut s, row.center());
    let rank = s.ui.context_sub_menu_option(1).expect("the ranks");
    assert!(rank.x > row.right() || rank.right() < row.x, "beside it");
    // On the way over nothing closes.
    point(&mut s, [row.right() + 2, row.center()[1]]);
    point(&mut s, rank.center());
    assert!(s.ui.context_menu_open() && s.ui.context_sub_menu_option(1).is_some());
    // Back to another option, far enough from the ranks.
    let first = s.ui.context_menu_option(0).expect("the first");
    point(&mut s, [first.x + 4, first.center()[1]]);
    assert!(s.ui.context_menu_open() && s.ui.context_sub_menu_option(0).is_none());
    // An option with a menu beside it is not chosen by a click.
    s.click(row.center(), MouseButton::Left);
    assert!(s.ui.context_menu_open() && !s.lobby.has_dialog());
    point(&mut s, [row.x - 500, row.y]);
    assert!(!s.ui.context_menu_open());
    // Without the right the ranks do not open.
    let mut data = lobby();
    data.may.manage_permissions = false;
    s.lobby.set_data(&mut s.ui, &s.texts, &data);
    s.click(guest, MouseButton::Right);
    let row = s.ui.context_menu_option(1).expect("Rank");
    point(&mut s, row.center());
    assert!(s.ui.context_menu_open() && s.ui.context_sub_menu_option(0).is_none());
}

/// Settings by kind: on, whole numbers and numbers in the middle of what is possible.
const TICKS: [&str; 26] = [
    "AllowEndVoting",
    "AutoRestart",
    "StartWhenClientsReady",
    "RandomizeSeed",
    "VoiceChatEnabled",
    "AllowSpectating",
    "AllowAFK",
    "DisableBotConversations",
    "AllowFileTransfers",
    "SaveServerLogs",
    "AllowFriendlyFire",
    "AllowDragAndDropGive",
    "KillableNPCs",
    "DestructibleOutposts",
    "LockAllDefaultWires",
    "AllowRewiring",
    "AllowLinkingWifiToChat",
    "AllowDisguises",
    "AllowImmediateItemDelivery",
    "AllowVoteKick",
    "EnableDoSProtection",
    "KarmaEnabled",
    "ResetKarmaBetweenRounds",
    "DangerousItemStealBots",
    "IsDangerousItemContainKarmaDecreaseIncremental",
    "BanAfterWrongPassword",
];
const NUMBERS: [(&str, i32); 8] = [
    ("PvpAutoBalanceThreshold", 0),
    ("DisembarkPointAllowance", 100),
    ("MaximumMoneyTransferRequest", 1_073_741_823),
    ("MaxPacketAmount", 1200),
    ("MaxPasswordRetriesBeforeBan", 10),
    ("MaxPlayers", 16),
    ("KicksBeforeBan", 10),
    ("AllowedWireDisconnectionsPerMinute", 20),
];
const PARTS: [(&str, f32); 24] = [
    ("EndVoteRequiredRatio", 0.6),
    ("AutoRestartInterval", 290.0),
    ("StartWhenClientsReadyRatio", 1.0),
    ("NewCampaignDefaultSalary", 100.0),
    ("KickVoteRequiredRatio", 1.0),
    ("AutoBanTime", 85_500.0),
    ("KickBanThreshold", 20.0),
    ("HerpesThreshold", 40.0),
    ("KarmaDecay", 0.25),
    ("KarmaDecayThreshold", 75.0),
    ("KarmaIncrease", 0.15),
    ("KarmaIncreaseThreshold", 50.0),
    ("StructureRepairKarmaIncrease", 0.05),
    ("HealFriendlyKarmaIncrease", 0.33),
    ("ExtinguishFireKarmaIncrease", 5.55),
    ("StructureDamageKarmaDecrease", 0.77),
    ("DamageFriendlyKarmaDecrease", 0.25),
    ("ReactorMeltdownKarmaDecrease", 30.0),
    ("ReactorOverheatKarmaDecrease", 0.5),
    ("WireDisconnectionKarmaDecrease", 6.5),
    ("SpamFilterKarmaDecrease", 15.0),
    ("DangerousItemStealKarmaDecrease", 15.0),
    ("DangerousItemContainKarmaDecrease", 5.5),
    ("MaxDangerousItemContainKarmaDecrease", 30.0),
];

fn settings() -> ServerSettingsData {
    let ticks = TICKS.map(|n| (n, SettingValue::Bool(true)));
    let numbers = NUMBERS.map(|(n, v)| (n, SettingValue::Int(v)));
    let parts = PARTS.map(|(n, v)| (n, SettingValue::Float(v)));
    let texts = [
        (
            "ServerName",
            "The longest name that a server can have is sixty characters.",
        ),
        ("PlayStyle", "SomethingDifferent"),
        ("Language", "German"),
        ("SubSelectionMode", "Random"),
        ("ModeSelectionMode", "Vote"),
        ("PvpTeamSelectionMode", "PlayerPreference"),
        ("LosMode", "Transparent"),
        ("ShowEnemyHealthBars", "BossHealthBarsOnly"),
        ("LootedMoneyDestination", "Wallet"),
        ("KarmaPreset", "custom"),
        (
            "ServerMessageText",
            "Welcome aboard!\n\nNo griefing, please. Anybody who fills the reactor with \
             explosives will be asked to leave, and will have to swim.\n1\n2\n3\n4\n5\n6\n7",
        ),
    ];
    let texts = texts.map(|(n, v)| (n, SettingValue::Text(v.into())));
    let ban = |id: u32, name: &str, ends: Option<&str>, reason: &str| BanView {
        id,
        name: name.into(),
        who: Some("2001:0db8:85a3:0000:0000:8a2e:0370:7334".into()),
        ends: ends.map(str::to_owned),
        reason: reason.into(),
    };
    let long = "filled the reactor with explosives, then opened every door and said that it had \
                been the cat, which was not on board at that time";
    ServerSettingsData {
        values: { ticks.into_iter() }
            .chain(numbers)
            .chain(parts)
            .chain(texts)
            .collect(),
        monsters: (0..40).map(|i| i % 3 != 0).collect(),
        cargo: vec![("item3".into(), 10)],
        bans: vec![
            ban(1, "Ann", None, ""),
            ban(
                2,
                "WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW",
                Some("2026-12-25 23:59"),
                long,
            ),
        ],
        may_edit: true,
        may_see_bans: true,
        may_unban: true,
        round_running: false,
        without_effect: Arc::new(vec![
            "KarmaEnabled",
            "AllowFriendlyFire",
            "LootedMoneyDestination",
        ]),
    }
}

fn settings_content() -> ServerSettingsContent {
    let item = |i: usize| CargoItem {
        identifier: format!("item{i}"),
        name: format!("{i} Fulgurium Fuel Rod with a rather long name"),
        icon: None,
    };
    ServerSettingsContent {
        languages: vec![("German".into(), "Deutsch".into())],
        karma: ["custom", "default", "strict"]
            .map(|n| (n.to_owned(), SettingValues::new()))
            .into(),
        cargo: (0..60).map(item).collect(),
        monsters: (0..40)
            .map(|i| format!("Crawler Broodmother {i}"))
            .collect(),
    }
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_settings_window_fits_in_every_language() {
    let game = Game::load();
    let mut album = Album {
        painter: cpu_paint::Painter::from_env(),
        problems: Vec::new(),
    };
    for language in LANGUAGES {
        for screen in SCREENS {
            let name = |what: &str| format!("settings-{what}-{language}-{}", screen.0);
            let (mut ui, t) = game.screen(language, screen);
            let content = Arc::new(settings_content());
            let mut window = ServerSettingsWindow::build(&mut ui, &t, content, &settings());
            let step = |ui: &mut Ui, window: &mut ServerSettingsWindow| {
                for _ in 0..3 {
                    let events = ui.update(0.016);
                    window.update(ui, &t, &events);
                }
            };
            step(&mut ui, &mut window);
            let click = |ui: &mut Ui, window: &mut ServerSettingsWindow, id| {
                let at = ui.rect(id).center().map(|v| v as f32);
                ui.input(&InputEvent::PointerMoved(at));
                step(ui, window);
                for pressed in [true, false] {
                    let button = MouseButton::Left;
                    ui.input(&InputEvent::Button { button, pressed });
                    step(ui, window);
                }
                ui.input(&InputEvent::PointerMoved([1.0, 1.0]));
                step(ui, window);
            };
            for (i, what) in ["server", "general", "griefing", "bans"].iter().enumerate() {
                let tab = window.tabs()[i];
                click(&mut ui, &mut window, tab);
                album.look(&mut ui, &name(what));
                let lists = window.scrolled_lists();
                for id in lists {
                    ui.set_list_scroll(id, 1.0);
                }
                step(&mut ui, &mut window);
                album.look(&mut ui, &name(&format!("{what}-end")));
                for id in window.scrolled_lists() {
                    ui.set_list_scroll(id, 0.0);
                }
                if *what == "general" {
                    ui.set_list_scroll(window.scrolled_lists()[1], 1.0);
                    step(&mut ui, &mut window);
                    for id in window.side_buttons() {
                        click(&mut ui, &mut window, id);
                    }
                    album.look(&mut ui, &name("panels"));
                }
            }
        }
    }
    let problems = album.problems;
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_log_fits_in_every_language() {
    let game = Game::load();
    let mut album = Album {
        painter: cpu_paint::Painter::from_env(),
        problems: Vec::new(),
    };
    for language in LANGUAGES {
        for screen in SCREENS {
            let mut s = Shown::new(&game, language, screen);
            let mut data = lobby();
            data.may.server_log = true;
            let line = |i: usize| LogLine {
                id: i as u64,
                time: "12:34:56".into(),
                kind: i % 14,
                text: format!("Line {i}: WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW has joined the server."),
            };
            data.log = Arc::new((0..40).map(line).collect());
            s.lobby.set_data(&mut s.ui, &s.texts, &data);
            s.frames(3);
            album.look(&mut s.ui, &format!("log-tabs-{language}-{}", screen.0));
            let word = s.texts.game("ServerLog");
            let places = s.ui.text_places();
            let tab = places.iter().find(|p| p.0 == word).expect("the tab").1;
            s.click(tab.center(), MouseButton::Left);
            s.frames(3);
            album.look(&mut s.ui, &format!("log-{language}-{}", screen.0));
        }
    }
    let problems = album.problems;
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_corner_of_a_round_fits_in_every_language() {
    let game = Game::load();
    let mut album = Album {
        painter: cpu_paint::Painter::from_env(),
        problems: Vec::new(),
    };
    let line = |i: usize| LogLine {
        id: i as u64,
        time: "12:34:56".into(),
        kind: i % 14,
        text: format!("Line {i}: WWWWWWWWWWWWWWWWWWWWWWWWWWWWWWWW has joined the server."),
    };
    let log: Arc<Vec<LogLine>> = Arc::new((0..40).map(line).collect());
    for language in LANGUAGES {
        for screen in SCREENS {
            let (resources, texts) = game.words(language);
            let mut corner = RoundCorner::new(resources, screen).unwrap();
            let mut view = CornerView {
                may_vote: true,
                votes: (12, 16),
                log: Some(Arc::clone(&log)),
                follows_sub: Some(true),
                ..CornerView::default()
            };
            corner.frame(0.02, &view, &texts);
            corner.frame(0.02, &view, &texts);
            let name = |what: &str| format!("corner-{what}-{language}-{}", screen.0);
            album.look(corner.ui(), &name("buttons"));
            let [vote, button, ..] = corner.places().unwrap();
            assert!(vote.x > button.x, "the vote is at the right");
            assert!(vote.right() <= screen.0 as i32);
            let click = |corner: &mut RoundCorner, at: [i32; 2], view: &CornerView| {
                corner.event(&InputEvent::PointerMoved(at.map(|v| v as f32)));
                let mut done = corner.frame(0.02, view, &texts);
                for pressed in [true, false] {
                    let button = MouseButton::Left;
                    corner.event(&InputEvent::Button { button, pressed });
                    done.extend(corner.frame(0.02, view, &texts));
                }
                done
            };
            let done = click(&mut corner, vote.center(), &view);
            assert_eq!(done, [CornerAction::EndRound(true)]);
            assert!(click(&mut corner, button.center(), &view).is_empty());
            assert!(corner.is_open() && corner.has_text_focus());
            corner.frame(0.02, &view, &texts);
            album.look(corner.ui(), &name("log"));
            // Beside the window and on its button: closed.
            let [_, _, window, _] = corner.places().unwrap();
            let beside = [window.x - 20, window.center()[1]];
            click(&mut corner, beside, &view);
            assert!(!corner.is_open());
            click(&mut corner, button.center(), &view);
            let [.., close] = corner.places().unwrap();
            click(&mut corner, close.center(), &view);
            assert!(!corner.is_open());
            // Without the right the window goes.
            click(&mut corner, button.center(), &view);
            assert!(corner.is_open());
            (view.log, view.may_vote) = (None, false);
            corner.frame(0.02, &view, &texts);
            assert!(!corner.is_open());
            album.look(corner.ui(), &name("votes"));
        }
    }
    let problems = album.problems;
    assert!(problems.is_empty(), "{problems:#?}");
}
