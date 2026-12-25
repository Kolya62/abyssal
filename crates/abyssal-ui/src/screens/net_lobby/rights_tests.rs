// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Giving and taking rights in the lobby (`docs/specs/net-admin.md` §4). The
//! layout with real texts is checked in `tests/net_admin_install.rs`.

use std::sync::Arc;

use super::dialogs::Dialog;
use super::tests::{Fixture, Keys};
use super::*;
use crate::input::MouseButton;

const KICK: u32 = 0x2;
const COMMANDS: u32 = 0x80;

fn view() -> RightsView {
    let rank = |name: &str, flags: u32, commands: &[&str]| RankView {
        name: name.into(),
        description: String::new(),
        flags,
        commands: commands.iter().map(|c| (*c).into()).collect(),
    };
    RightsView {
        flags: vec![
            (0x1, "ManageRound".into()),
            (KICK, "Kick".into()),
            (COMMANDS, "ConsoleCommands".into()),
        ],
        ranks: vec![
            rank("None", 0, &[]),
            rank("Helper", KICK | COMMANDS, &["kick", "mute"]),
        ],
        commands: vec![
            ("kick".into(), Some("kick [name]".into())),
            ("mute".into(), None),
            ("say".into(), None),
        ],
    }
}

fn fixture() -> Fixture {
    Fixture::with(|d| {
        d.rights = Arc::new(view());
        d.may.manage_permissions = true;
    })
}

fn give(flags: u32, commands: &[&str]) -> LobbyAction {
    LobbyAction::SetRights {
        client: 3,
        flags,
        commands: commands.iter().map(|c| (*c).into()).collect(),
    }
}

/// The drop-down, both "all", the flags and the commands of the open window.
fn parts(f: &Fixture) -> (NodeId, [NodeId; 2], Vec<NodeId>, Vec<NodeId>) {
    let rights = f.lobby.dialog.as_ref().and_then(Dialog::rights);
    rights.expect("the window with the rights").parts()
}

#[test]
fn every_tick_changes_the_rights_at_once() {
    let mut f = fixture();
    let guest = f.player(3);
    f.click(guest);
    let (rank, [all_flags, all_commands], flags, commands) = parts(&f);
    assert_eq!(f.ui.drop_down_selected(rank), Some(0), "none");
    assert_eq!(f.click(flags[1]), [give(KICK, &[])]);
    assert_eq!(
        f.ui.drop_down_selected(rank),
        Some(2),
        "a rank of their own"
    );
    assert_eq!(f.click(commands[0]), [give(KICK, &["kick"])]);
    assert_eq!(f.click(flags[2]), [give(KICK | COMMANDS, &["kick"])]);
    let helper = give(KICK | COMMANDS, &["kick", "mute"]);
    assert_eq!(f.click(commands[1]), [helper]);
    assert_eq!(f.ui.drop_down_selected(rank), Some(1), "that is a rank");
    assert_eq!(
        f.click(all_commands),
        [give(KICK | COMMANDS, &["kick", "mute", "say"])]
    );
    let everything = give(0x1 | KICK | COMMANDS, &["kick", "mute", "say"]);
    assert_eq!(f.click(all_flags), [everything]);
    assert_eq!(f.click(all_flags), [give(0, &["kick", "mute", "say"])]);

    // What the server says counts, but not while its answers may be old.
    f.change(|d| d.clients[2].flags = 0x1);
    f.run(2);
    assert!(!f.ui.ticked(flags[0]));
    f.step(1.5);
    f.run(1);
    assert!(f.ui.ticked(flags[0]) && !f.ui.ticked(commands[0]));
    f.change(|d| {
        d.clients[2].flags = KICK | COMMANDS;
        d.clients[2].commands = vec!["kick".into(), "mute".into()];
    });
    f.run(1);
    assert_eq!(f.ui.drop_down_selected(rank), Some(1));
}

#[test]
fn nobody_changes_their_own_rights_or_the_owners() {
    let mut f = fixture();
    let me = f.player(2);
    f.click(me);
    let (rank, _, flags, commands) = parts(&f);
    for id in [rank, flags[0], commands[0]] {
        assert!(!f.ui.is_enabled(id));
    }
    assert_eq!(f.click(flags[0]), []);
    f.lobby.escape(&mut f.ui);
    f.change(|d| d.clients[0].owner = true);
    let host = f.player(1);
    f.click(host);
    let shown = |f: &Fixture| f.lobby.dialog.as_ref().map(|d| d.rights().is_some());
    assert_eq!(shown(&f), Some(false));
    f.lobby.escape(&mut f.ui);
    f.change(|d| d.may.manage_permissions = false);
    let guest = f.player(3);
    f.click(guest);
    assert_eq!(shown(&f), Some(false));
}

/// The menus themselves need fonts: `tests/net_admin_install.rs`.
#[test]
fn a_rank_is_given_after_a_question() {
    let mut f = fixture();
    let guest = f.player(3);
    f.click_with(guest, MouseButton::Right);
    let (menu, _, entries) = f.lobby.menu.clone().expect("a menu");
    assert_eq!(entries[1], MenuEntry::Rank);
    let chosen = |f: &mut Fixture, event: UiEvent| {
        let events = [event];
        f.lobby.update(&mut f.ui, &events, 0.0, &Keys)
    };
    assert_eq!(chosen(&mut f, UiEvent::SubMenuChosen(menu, 1, 1)), []);
    assert!(f.lobby.has_dialog());
    assert_eq!(f.answer(0), [give(KICK | COMMANDS, &["kick", "mute"])]);
    f.click_with(guest, MouseButton::Right);
    let (menu, ..) = f.lobby.menu.clone().expect("a menu");
    chosen(&mut f, UiEvent::SubMenuChosen(menu, 1, 1));
    assert_eq!(f.answer(1), [], "thought better of it");
}
