// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The settings window with hand-written data: what is sent when, and what
//! stays when the server's state changes (`docs/specs/net-admin.md` §6). The
//! layout with real texts is checked in `tests/net_admin_install.rs`.

use super::model::KARMA;
use super::*;
use crate::input::{InputEvent, Key, MouseButton};
use crate::screens::net_lobby::tests::plain_ui;

/// Every key has a text: itself.
struct Keys;

impl MenuTexts for Keys {
    fn game(&self, key: &str) -> String {
        key.to_owned()
    }
    fn own(&self, key: &str, _: &[(&str, &str)]) -> String {
        key.to_owned()
    }
    fn game_opt(&self, key: &str) -> Option<String> {
        Some(key.to_owned())
    }
}

fn values(rules: &[RowSpec]) -> impl Iterator<Item = (&'static str, SettingValue)> {
    rules.iter().filter_map(|r| {
        let value = match r.control {
            model::Control::Header => return None,
            model::Control::Tick => SettingValue::Bool(false),
            model::Control::Slider([from, ..], model::Shown::Packets) => {
                SettingValue::Int(from as i32)
            }
            model::Control::Slider([from, ..], _) => SettingValue::Float(from),
            model::Control::Options(o) => SettingValue::Text(o[0].0.into()),
            model::Control::Numbers(o) => SettingValue::Int(o[0].0),
            model::Control::Number(_) => SettingValue::Int(3),
            model::Control::Drop(o) => SettingValue::Text(o[0].0.into()),
        };
        Some((r.setting, value))
    })
}

fn data() -> ServerSettingsData {
    let tables = [IDENTITY, GENERAL, GRIEFING_TICKS, GRIEFING, KARMA];
    let mut all: SettingValues = tables.into_iter().flat_map(values).collect();
    let text = |s: &str| SettingValue::Text(s.into());
    all.insert("ServerName", text("Ours"));
    all.insert("ServerMessageText", text(""));
    all.insert("PlayStyle", text("Casual"));
    all.insert("Language", text("Polish"));
    all.insert("KarmaPreset", text("default"));
    // Not a whole number of steps from the lower end.
    all.insert("MaxPacketAmount", SettingValue::Int(4000));
    let ban = |id: u32, name: &str| BanView {
        id,
        name: name.into(),
        ..BanView::default()
    };
    ServerSettingsData {
        values: all,
        monsters: vec![true, true, false],
        cargo: vec![("harpoon".into(), 2)],
        bans: vec![ban(4, "Ann"), ban(7, "Ben")],
        may_edit: true,
        may_see_bans: true,
        may_unban: true,
        round_running: false,
        without_effect: Arc::default(),
    }
}

fn content() -> ServerSettingsContent {
    let item = |id: &str| CargoItem {
        identifier: id.into(),
        name: id.to_uppercase(),
        icon: None,
    };
    let set = |name: &str, decay: f32| {
        let decay = ("KarmaDecay", SettingValue::Float(decay));
        (name.to_owned(), [decay].into_iter().collect())
    };
    ServerSettingsContent {
        languages: vec![
            ("English".into(), "English".into()),
            ("Polish".into(), "Polski".into()),
        ],
        karma: vec![set("custom", 0.1), set("default", 0.2)],
        cargo: vec![item("harpoon"), item("oxygentank")],
        monsters: vec!["Zed".into(), "Moloch".into(), "Crawler".into()],
    }
}

struct Fixture {
    ui: Ui,
    window: ServerSettingsWindow,
    data: ServerSettingsData,
}

impl Fixture {
    fn new(change: impl FnOnce(&mut ServerSettingsData)) -> Self {
        let mut data = data();
        change(&mut data);
        let mut ui = plain_ui((1920, 1080));
        let window = ServerSettingsWindow::build(&mut ui, &Keys, Arc::new(content()), &data);
        let mut f = Self { ui, window, data };
        assert_eq!(f.run(3), []);
        f
    }

    fn run(&mut self, frames: usize) -> Vec<ServerSettingsAction> {
        let step = |_| {
            let events = self.ui.update(0.016);
            self.window.update(&mut self.ui, &Keys, &events)
        };
        (0..frames).flat_map(step).collect()
    }

    fn click(&mut self, id: NodeId) -> Vec<ServerSettingsAction> {
        self.ui.update(0.5);
        let r = self.ui.rect(id);
        assert!(r.w > 0 && r.h > 0, "{r:?}");
        let at = [(r.x + r.h.min(r.w) / 2) as f32, r.center()[1] as f32];
        self.ui.input(&InputEvent::PointerMoved(at));
        let mut out = self.run(1);
        for pressed in [true, false] {
            let button = MouseButton::Left;
            self.ui.input(&InputEvent::Button { button, pressed });
            out.extend(self.run(1));
        }
        out.extend(self.run(2));
        out
    }

    fn row(&self, setting: &str) -> NodeId {
        let all = self.window.rows.iter().chain(&self.window.karma.rows);
        let row = { all }.find(|r| r.setting() == setting);
        row.expect("the setting has a row").root
    }

    fn change(&mut self, change: impl FnOnce(&mut ServerSettingsData)) {
        change(&mut self.data);
        self.window.set_data(&mut self.ui, &Keys, &self.data);
    }

    /// What closing the window would send.
    fn wanted(&self) -> WantedSettings {
        self.window.wanted(&self.ui)
    }
}

#[test]
fn only_what_was_changed_is_sent_when_the_window_closes() {
    let mut f = Fixture::new(|_| {});
    assert_eq!(f.wanted(), WantedSettings::default(), "nothing by itself");
    let close = f.window.close;
    assert_eq!(f.click(close), [ServerSettingsAction::Close]);

    let mut f = Fixture::new(|_| {});
    f.click(f.window.tabs[1]);
    let voting = f.row("AllowEndVoting");
    assert_eq!(f.click(voting), [], "not before the window closes");
    let wanted = WantedSettings {
        values: vec![("AllowEndVoting", SettingValue::Bool(true))],
        ..WantedSettings::default()
    };
    let close = f.window.close;
    let out = [
        ServerSettingsAction::Change(wanted),
        ServerSettingsAction::Close,
    ];
    assert_eq!(f.click(close), out);
}

#[test]
fn news_from_the_server_leave_the_players_changes_alone() {
    let mut f = Fixture::new(|_| {});
    f.click(f.window.tabs[1]);
    let voting = f.row("AllowEndVoting");
    f.click(voting);
    f.change(|d| {
        d.values.insert("AllowSpectating", SettingValue::Bool(true));
        d.values.insert("AllowEndVoting", SettingValue::Bool(false));
        d.values
            .insert("AutoRestartInterval", SettingValue::Float(60.0));
    });
    let spectating = f.row("AllowSpectating");
    assert!(f.ui.ticked(spectating) && f.ui.ticked(voting));
    let value = [("AllowEndVoting", SettingValue::Bool(true))];
    assert_eq!(f.wanted().values, value);
    // The server has taken it over: nothing is left to send.
    f.change(|d| {
        d.values.insert("AllowEndVoting", SettingValue::Bool(true));
    });
    assert_eq!(f.wanted(), WantedSettings::default());
}

#[test]
fn names_and_messages_are_sent_after_typing() {
    let mut f = Fixture::new(|_| {});
    let (name, message) = (f.window.name, f.window.message.field);
    f.click(message);
    f.ui.input(&InputEvent::Text("Hi".into()));
    f.run(1);
    f.ui.input(&InputEvent::Key {
        key: Key::Enter,
        pressed: true,
        repeat: false,
        code: None,
    });
    f.run(1);
    f.ui.input(&InputEvent::Text("all".into()));
    f.run(1);
    let text = SettingValue::Text("Hi\nall".into());
    let wanted = WantedSettings {
        values: vec![("ServerMessageText", text.clone())],
        ..WantedSettings::default()
    };
    assert_eq!(f.click(name), [ServerSettingsAction::Change(wanted)]);
    f.change(|d| {
        d.values.insert("ServerMessageText", text);
    });
    // No server without a name.
    f.ui.set_text_box_text(name, " ");
    f.ui.release_focus();
    assert_eq!(f.run(2), []);
    assert_eq!(f.ui.text_box_text(name), "Ours");
}

#[test]
fn karma_has_sets_of_rules_and_only_ones_own_can_be_changed() {
    let mut f = Fixture::new(|_| {});
    f.click(f.window.tabs[2]);
    let (drop, list) = (f.window.karma.drop, f.window.karma.list);
    assert!(!f.ui.is_visible(drop) && !f.ui.is_visible(list));
    f.change(|d| {
        d.values.insert("KarmaEnabled", SettingValue::Bool(true));
    });
    assert!(f.ui.is_visible(drop) && f.ui.is_visible(list));
    let tick = f.row("ResetKarmaBetweenRounds");
    assert!(!f.ui.is_enabled(tick), "not the player's own set");
    f.ui.select_drop_down(drop, 0);
    f.window
        .update(&mut f.ui, &Keys, &[UiEvent::Chosen(drop, 0)]);
    assert!(f.ui.is_enabled(tick));
    let decay = { f.window.karma.rows.iter() }.find(|r| r.setting() == "KarmaDecay");
    let shown = decay.and_then(|r| r.value(&f.ui)).expect("a value");
    assert!(shown.same(&SettingValue::Float(0.1)), "{shown:?}");
    let set = ("KarmaPreset", SettingValue::Text("custom".into()));
    assert_eq!(f.wanted().values, std::slice::from_ref(&set));
    f.ui.set_ticked(tick, true);
    let reset = ("ResetKarmaBetweenRounds", SettingValue::Bool(true));
    assert_eq!(f.wanted().values, [set, reset]);
}

#[test]
fn monsters_and_cargo_have_panels_beside_the_window() {
    let mut f = Fixture::new(|_| {});
    f.click(f.window.tabs[1]);
    for id in f.window.side_buttons() {
        f.window.update(&mut f.ui, &Keys, &[UiEvent::Clicked(id)]);
    }
    f.run(2);
    assert_eq!(f.wanted(), WantedSettings::default());
    // Shown by name, sent in the server's order: Zed is the last here and the first there.
    let ticks = f.window.monsters.as_ref().expect("open").ticks();
    assert!(!f.ui.ticked(ticks[0]) && f.ui.ticked(ticks[2]));
    f.click(ticks[2]);
    assert_eq!(f.wanted().monsters, Some(vec![false, true, false]));
    let (search, rows) = f.window.cargo.as_ref().expect("open").parts();
    let [_, plus] = rows[1].1.buttons();
    f.click(plus);
    let all = vec![("harpoon".to_owned(), 2), ("oxygentank".to_owned(), 1)];
    assert_eq!(f.wanted().cargo, Some(all));
    f.click(search);
    f.ui.input(&InputEvent::Text("oxy".into()));
    f.run(2);
    assert!(!f.ui.is_visible(rows[0].0) && f.ui.is_visible(rows[1].0));
    // Not in a round.
    f.change(|d| d.round_running = true);
    let root = f.window.cargo.as_ref().expect("built").root();
    assert!(!f.ui.is_visible(root));
    assert!(!f.ui.is_enabled(f.window.side_buttons()[0]));
}

#[test]
fn a_lifted_ban_leaves_the_list_at_once() {
    let mut f = Fixture::new(|_| {});
    f.click(f.window.tabs[3]);
    let buttons = f.window.bans.buttons();
    assert_eq!(f.click(buttons[0]), [ServerSettingsAction::LiftBan(4)]);
    assert_eq!(f.window.bans.buttons().len(), 1);
    // The server does not know yet, then it does, and there is a new one.
    f.change(|d| d.round_running = true);
    assert_eq!(f.window.bans.buttons().len(), 1);
    f.change(|d| {
        d.bans.remove(0);
        d.bans.push(BanView::default());
    });
    assert_eq!(f.window.bans.buttons().len(), 2);
    f.change(|d| d.may_unban = false);
    assert!(!f.ui.is_enabled(f.window.bans.buttons()[0]));
    let f = Fixture::new(|d| d.may_see_bans = false);
    assert!(!f.ui.is_enabled(f.window.tabs[3]));
}

#[test]
fn without_the_right_everything_can_only_be_read() {
    let mut f = Fixture::new(|d| d.may_edit = false);
    f.click(f.window.tabs[1]);
    let voting = f.row("AllowEndVoting");
    f.click(voting);
    assert!(!f.ui.ticked(voting));
    let close = f.window.close;
    assert_eq!(f.click(close), [ServerSettingsAction::Close]);
}

#[test]
fn the_password_is_asked_for_in_a_box() {
    let mut f = Fixture::new(|_| {});
    let password = f.window.password;
    f.click(password);
    let ok = f.window.asking.as_ref().expect("a box").frame.buttons()[0];
    f.ui.input(&InputEvent::Text("se same".into()));
    f.run(1);
    assert_eq!(
        f.click(ok),
        [ServerSettingsAction::Password("se same".into())]
    );
    f.click(password);
    assert_eq!(f.window.escape(&mut f.ui), []);
    assert!(f.window.asking.is_none());
    assert_eq!(f.window.escape(&mut f.ui), [ServerSettingsAction::Close]);
}
