// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The server list and the joining boxes with hand-written servers
//! (`docs/specs/net-lobby-screen.md`, parts B and C).

use super::*;
use crate::input::{InputEvent, Key, MouseButton};
use crate::screens::net_lobby::tests::{Keys, plain_ui};

const OURS: [u32; 4] = [1, 15, 40, 0];

fn at(host: &str) -> ServerAddress {
    ServerAddress {
        host: host.into(),
        port: DEFAULT_PORT,
    }
}

fn server(name: &str, ping: u32) -> ServerEntry {
    ServerEntry {
        version: OURS,
        answered: true,
        ping: Some(ping),
        ..ServerEntry::new(at(&name.to_lowercase()), name)
    }
}

fn data() -> ServerListData {
    ServerListData {
        player_name: "Me".into(),
        version: OURS,
        servers: vec![
            server("Beta", 20),
            ServerEntry {
                favorite: true,
                ..server("Alpha", 90)
            },
            ServerEntry {
                recent: true,
                has_password: true,
                ..server("Gamma", 5)
            },
            ServerEntry {
                max_players: 0,
                ..server("Broken", 1)
            },
        ],
        filters: ServerFilters::default(),
        refreshing: false,
        ..ServerListData::default()
    }
}

struct Fixture {
    ui: Ui,
    list: ServerListScreen,
    data: ServerListData,
}

impl Fixture {
    fn new(data: ServerListData) -> Self {
        let mut ui = plain_ui((1920, 1080));
        let list = ServerListScreen::build(&mut ui, &Keys, &data);
        let mut f = Self { ui, list, data };
        assert_eq!(f.run(3), []);
        f.ui.take_sounds();
        f
    }

    fn step(&mut self, dt: f32) -> Vec<ServerListAction> {
        let events = self.ui.update(dt);
        self.list.update(&mut self.ui, &events, dt, &Keys)
    }

    fn run(&mut self, frames: usize) -> Vec<ServerListAction> {
        (0..frames).flat_map(|_| self.step(0.016)).collect()
    }

    fn change(&mut self, change: impl FnOnce(&mut ServerListData)) {
        change(&mut self.data);
        self.list.set_data(&mut self.ui, &Keys, &self.data);
    }

    fn tap(&mut self, id: NodeId, button: MouseButton) -> Vec<ServerListAction> {
        let r = self.ui.rect(id);
        let p = [(r.x + r.h.min(r.w) / 2) as f32, r.center()[1] as f32];
        self.ui.input(&InputEvent::PointerMoved(p));
        let mut out = self.run(1);
        for pressed in [true, false] {
            self.ui.input(&InputEvent::Button { button, pressed });
            out.extend(self.run(1));
        }
        out.extend(self.run(1));
        out
    }

    fn click(&mut self, id: NodeId) -> Vec<ServerListAction> {
        let mut out = self.step(0.5);
        out.extend(self.tap(id, MouseButton::Left));
        out
    }

    fn key(&mut self, key: Key) -> Vec<ServerListAction> {
        self.ui.input(&InputEvent::Key {
            key,
            pressed: true,
            repeat: false,
            code: None,
        });
        self.run(2)
    }

    fn type_text(&mut self, text: &str) -> Vec<ServerListAction> {
        self.ui.input(&InputEvent::Text(text.into()));
        self.run(1)
    }

    fn shown(&self) -> Vec<String> {
        self.list
            .rows
            .iter()
            .filter(|r| self.ui.is_visible(r.frame))
            .filter_map(|r| self.list.entry(&r.address).map(|s| s.name.clone()))
            .collect()
    }

    fn row(&self, host: &str) -> NodeId {
        let found = self.list.rows.iter().find(|r| r.address.host == host);
        found.expect("listed").frame
    }
}

#[test]
fn servers_are_listed_sorted_and_filtered() {
    let mut f = Fixture::new(data());
    assert_eq!(f.shown(), ["Alpha", "Beta", "Gamma"], "not the broken one");
    let name = f.list.headers[2].1;
    f.click(name);
    assert_eq!(f.shown(), ["Gamma", "Beta", "Alpha"]);
    let ping = f.list.headers[5].1;
    f.click(ping);
    assert_eq!(f.shown(), ["Alpha", "Beta", "Gamma"], "the slowest first");
    let (_, no_password) = f.list.ticks[1];
    let filters = ServerFilters {
        no_password: true,
        ..ServerFilters::default()
    };
    assert_eq!(f.click(no_password), [ServerListAction::Filters(filters)]);
    assert_eq!(f.shown(), ["Alpha", "Beta"]);
    f.click(f.list.search.field);
    f.type_text("ALP");
    assert_eq!(f.shown(), ["Alpha"]);
    f.type_text("x");
    assert!(f.shown().is_empty());
    assert_eq!(
        f.ui.words(f.list.note).as_deref(),
        Some("NoMatchingServers")
    );
}

#[test]
fn tabs_and_the_empty_list() {
    let mut f = Fixture::new(data());
    let [all, favorites, recent] = f.list.tabs;
    f.click(favorites);
    assert_eq!(f.shown(), ["Alpha"]);
    f.click(recent);
    assert_eq!(f.shown(), ["Gamma"]);
    f.click(all);
    assert_eq!(f.shown().len(), 3);
    f.change(|d| d.servers.clear());
    assert_eq!(f.ui.words(f.list.note).as_deref(), Some("NoServers"));
    f.change(|d| d.refreshing = true);
    assert_eq!(
        f.ui.words(f.list.note).as_deref(),
        Some("RefreshingServerList")
    );
}

#[test]
fn a_selected_server_is_shown_and_joined() {
    let mut f = Fixture::new(data());
    let [back, refresh, _, join] = f.list.buttons;
    assert!(!f.ui.is_enabled(join));
    let row = f.row("beta");
    assert_eq!(f.click(row), []);
    assert_eq!(f.ui.take_sounds(), [UiSound::Select]);
    assert!(f.ui.is_visible(f.list.columns[4]));
    let beta = ServerListAction::Join {
        address: at("beta"),
        name: "Beta".into(),
    };
    assert_eq!(f.click(join), std::slice::from_ref(&beta));
    // A double click joins too.
    let row = f.row("beta");
    f.click(row);
    assert_eq!(f.tap(row, MouseButton::Left), [beta]);
    let star = f.list.favorite.expect("panel");
    let favorite = |on: bool| ServerListAction::Favorite {
        address: at("beta"),
        name: "Beta".into(),
        on,
    };
    assert_eq!(f.click(star), [favorite(true)]);
    // The panel folds away.
    let fold = f.list.columns[3];
    f.click(fold);
    assert!(!f.ui.is_visible(f.list.columns[4]));
    f.click(fold);
    assert!(f.ui.is_visible(f.list.columns[4]));

    assert_eq!(f.click(refresh), [ServerListAction::Refresh]);
    assert_eq!(f.click(refresh), [], "not so soon");
    f.step(3.0);
    f.run(1);
    assert_eq!(f.click(refresh), [ServerListAction::Refresh]);
    assert_eq!(f.click(back), [ServerListAction::Back]);

    // Changes keep the selection; a server that is gone takes it along.
    f.change(|d| d.servers[0].players = 3);
    assert_eq!(f.list.selected, Some(at("beta")));
    f.change(|d| {
        d.servers.remove(0);
    });
    assert_eq!(f.list.selected, None);
    assert!(!f.ui.is_enabled(join) && !f.ui.is_visible(f.list.columns[4]));
}

#[test]
fn a_changed_server_leaves_the_other_rows_alone() {
    let mut f = Fixture::new(data());
    let (alpha, beta) = (f.row("alpha"), f.row("beta"));
    f.change(|d| d.servers[0].ping = Some(77));
    assert_eq!(f.row("alpha"), alpha);
    assert_ne!(f.row("beta"), beta);
    assert_eq!(f.shown(), ["Alpha", "Beta", "Gamma"]);
}

#[test]
fn nobody_joins_without_a_name() {
    let mut f = Fixture::new(ServerListData {
        player_name: String::new(),
        ..data()
    });
    let [_, _, direct, join] = f.list.buttons;
    let row = f.row("beta");
    f.click(row);
    f.ui.take_sounds();
    assert_eq!(f.click(join), []);
    assert!(f.ui.take_sounds().contains(&UiSound::PickItemFail));
    assert_eq!(f.ui.keyboard_focus(), Some(f.list.name));
    f.click(direct);
    assert!(f.list.direct.is_none());
    f.click(f.list.name);
    let typed = f.type_text("Al");
    assert_eq!(typed, [ServerListAction::PlayerName("Al".into())]);
    f.click(direct);
    assert!(f.list.direct.is_some());
}

#[test]
fn joining_by_address() {
    let mut f = Fixture::new(data());
    let direct = f.list.buttons[2];
    f.click(direct);
    let parts = |f: &Fixture| {
        let (field, buttons) = f.list.direct.as_ref().expect("open").parts();
        (field, buttons.to_vec())
    };
    let (field, buttons) = parts(&f);
    assert_eq!(f.ui.keyboard_focus(), Some(field));
    assert!(!f.ui.is_enabled(buttons[0]) && !f.ui.is_enabled(buttons[1]));
    f.type_text("no good:1");
    assert!(f.ui.is_enabled(buttons[0]));
    // Refused: a box says so, the prompt stays.
    assert_eq!(f.click(buttons[0]), []);
    let ok = f.list.error.as_ref().expect("error").buttons()[0];
    f.click(ok);
    assert!(f.list.error.is_none());
    assert_eq!(f.ui.keyboard_focus(), Some(field));
    f.ui.set_text_box_text(field, "");
    f.type_text("10.0.0.7:27020");
    let address = ServerAddress {
        host: "10.0.0.7".into(),
        port: 27020,
    };
    let join = ServerListAction::Join {
        address: address.clone(),
        name: String::new(),
    };
    assert_eq!(f.key(Key::Enter), [join]);
    assert!(f.list.direct.is_none());

    f.click(direct);
    f.type_text("10.0.0.7:27020");
    let (_, buttons) = parts(&f);
    let kept = ServerListAction::Favorite {
        address,
        name: "Server".into(),
        on: true,
    };
    assert_eq!(f.click(buttons[1]), [kept]);
    assert_eq!(f.list.tab, Tab::Favorites);
    f.click(direct);
    let (_, buttons) = parts(&f);
    assert_eq!(f.click(buttons[2]), []);
    assert!(f.list.direct.is_none());
    // The caller could not find a host.
    f.list.address_failed(&mut f.ui, &Keys, "nowhere:1");
    assert!(f.list.escape(&mut f.ui) && !f.list.escape(&mut f.ui));
}

#[test]
fn the_menu_of_a_server() {
    let mut f = Fixture::new(data());
    let row = f.row("alpha");
    f.tap(row, MouseButton::Right);
    let (menu, _) = f.list.menu.clone().expect("menu");
    let events = [UiEvent::MenuChosen(menu, 0)];
    let out = f.list.update(&mut f.ui, &events, 0.0, &Keys);
    let gone = ServerListAction::Favorite {
        address: at("alpha"),
        name: "Alpha".into(),
        on: false,
    };
    assert_eq!(out, [gone]);
}

#[test]
fn the_boxes_while_joining() {
    let mut ui = plain_ui((1280, 720));
    let run = |ui: &mut Ui, b: &mut JoinBox, dt: f32| {
        let events = ui.update(dt);
        b.update(ui, &events, dt, &Keys)
    };
    let click = |ui: &mut Ui, b: &mut JoinBox, n: usize| {
        run(ui, b, 0.5);
        let at = ui.rect(b.parts().0[n]).center().map(|v| v as f32);
        ui.input(&InputEvent::PointerMoved(at));
        run(ui, b, 0.1);
        let button = MouseButton::Left;
        for pressed in [true, false] {
            ui.input(&InputEvent::Button { button, pressed });
            if let Some(answer) = run(ui, b, 0.1) {
                return Some(answer);
            }
        }
        None
    };
    let mut b = JoinBox::connecting(&mut ui, &Keys, "");
    assert_eq!(run(&mut ui, &mut b, 0.1), None);
    assert_eq!(click(&mut ui, &mut b, 0), Some(JoinAnswer::Cancel));
    b.close(&mut ui);

    let mut b = JoinBox::password(&mut ui, &Keys, 1);
    let field = b.parts().1.expect("box");
    assert_eq!(ui.keyboard_focus(), Some(field));
    run(&mut ui, &mut b, 0.1);
    ui.input(&InputEvent::Text("pw".into()));
    run(&mut ui, &mut b, 0.1);
    ui.input(&InputEvent::Key {
        key: Key::Enter,
        pressed: true,
        repeat: false,
        code: None,
    });
    let entered = Some(JoinAnswer::Password("pw".into()));
    assert_eq!(run(&mut ui, &mut b, 0.1), entered);
    assert_eq!(click(&mut ui, &mut b, 0), entered);
    assert_eq!(click(&mut ui, &mut b, 1), Some(JoinAnswer::Cancel));
    b.close(&mut ui);
    assert_eq!(ui.keyboard_focus(), None);

    let mut b = JoinBox::lost(&mut ui, &Keys, true, "Kicked");
    assert_eq!(b.escape(), JoinAnswer::Read);
    assert_eq!(click(&mut ui, &mut b, 0), Some(JoinAnswer::Read));
    b.close(&mut ui);
}

#[test]
fn a_notice_takes_its_place_below_the_list() {
    let mut f = Fixture::new(data());
    let before = f.ui.rect(f.list.list);
    assert!(!f.ui.is_visible(f.list.notice));
    f.change(|d| d.notice = "There is no Steam.".to_owned());
    f.run(1);
    let (list, notice) = (f.ui.rect(f.list.list), f.ui.rect(f.list.notice));
    assert!(f.ui.is_visible(f.list.notice));
    assert_eq!(notice.bottom(), before.bottom());
    assert!(list.bottom() <= notice.y && list.y == before.y);
    f.change(|d| d.notice.clear());
    f.run(1);
    assert_eq!(f.ui.rect(f.list.list), before);
}
