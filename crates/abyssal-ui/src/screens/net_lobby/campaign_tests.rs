// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign's panel in the lobby (`docs/specs/net-lobby-screen.md`
//! §5.1).

use std::path::PathBuf;
use std::sync::Arc;

use super::model::{LobbyAction, LobbyData, RespawnMode};
use super::tests::Fixture;
use crate::ui::NodeId;
use abyssal_formats::save::{Backup, SaveRecord};

fn save(name: &str, respawn: &str) -> SaveRecord {
    SaveRecord {
        path: PathBuf::from(format!("/server/{name}.save")),
        name: name.into(),
        time: Some(1000),
        submarine: "Orca".into(),
        packages: Vec::new(),
        accent: None,
        compatible: true,
        multiplayer: true,
        respawn_mode: respawn.into(),
        map_seed: String::new(),
        location: String::new(),
        name_format: -1,
        location_type: String::new(),
        next_level: String::new(),
    }
}

fn campaign(d: &mut LobbyData) {
    d.selected_mode = 3;
    d.may_set_up = true;
    d.saves = Some(Arc::new(vec![
        save("Same", "MidRound"),
        save("Other", "Permadeath"),
    ]));
    d.settings.respawn_mode = RespawnMode::MidRound;
}

fn start(f: &Fixture) -> NodeId {
    f.lobby.bottom.buttons()[3]
}

/// Opens the page with the saves and chooses one.
fn choose(f: &mut Fixture, row: usize) {
    let ([_, load], ..) = f.lobby.campaign.parts();
    f.click(load);
    let list = f.lobby.campaign.list().expect("a list");
    let rows = f.ui.children(f.ui.list_content(list));
    f.click(rows[row]);
}

fn load(name: &str, backup: Option<u32>) -> LobbyAction {
    LobbyAction::LoadCampaign {
        path: format!("/server/{name}.save"),
        backup,
    }
}

#[test]
fn a_campaign_is_begun_with_a_name_and_a_submarine() {
    let mut f = Fixture::with(campaign);
    let (_, [name, seed], _) = f.lobby.campaign.parts();
    let start = start(&f);
    assert!(f.ui.is_visible(start));
    assert_eq!(f.ui.text_box_text(seed).len(), 8);
    assert_eq!(f.click(start), [], "without a name");
    f.click(name);
    f.type_text("Tr/ip:");
    assert_eq!(f.ui.text_box_text(name), "Trip");
    let [LobbyAction::NewCampaign { name, settings, .. }] = &f.click(start)[..] else {
        panic!("a campaign");
    };
    assert_eq!(name, "Trip");
    assert!(settings.preset_name.is_empty() && !settings.tutorial_enabled);
    assert!(f.lobby.has_dialog(), "it waits");
    // The campaign is there: the start button goes on with it.
    f.change(|d| d.campaign_running = true);
    assert!(!f.lobby.has_dialog());
    assert_eq!(f.click(start), [LobbyAction::StartRound]);
}

#[test]
fn a_shuttle_is_asked_about() {
    let mut f = Fixture::with(|d| {
        campaign(d);
        d.selected_sub = Some(2);
    });
    let (_, [name, _], _) = f.lobby.campaign.parts();
    f.click(name);
    f.type_text("Trip");
    let start = start(&f);
    assert_eq!(f.click(start), []);
    assert_eq!(f.answer(1), [], "no");
    f.click(start);
    assert!(matches!(f.answer(0)[..], [LobbyAction::NewCampaign { .. }]));
}

#[test]
fn a_save_is_loaded_after_the_questions() {
    let mut f = Fixture::with(campaign);
    let ([new, _], _, [button, rollback, _]) = f.lobby.campaign.parts();
    choose(&mut f, 0);
    assert!(!f.ui.is_visible(start(&f)), "only for a new one");
    assert_eq!(f.click(button), [load("Same", None)]);
    assert_eq!(f.answer(0), [], "cancelled");
    assert!(!f.lobby.has_dialog());

    // Another respawn mode: go back is the first button.
    choose(&mut f, 1);
    assert_eq!(f.click(button), []);
    assert_eq!(f.answer(0), []);
    f.click(button);
    assert_eq!(f.answer(1), [load("Other", None)]);
    f.answer(0);

    let path = "/server/Other.save".to_owned();
    assert_eq!(f.click(rollback), [LobbyAction::RequestBackups(path)]);
    let backup = |index| Backup {
        path: PathBuf::new(),
        index,
        time: 0,
        location: String::new(),
        name_format: -1,
        location_type: String::new(),
        next_level: "Outpost".into(),
    };
    let keys = super::tests::Keys;
    let list = [backup(4), backup(2)];
    f.lobby
        .show_backups(&mut f.ui, &keys, "/server/Other.save", &list);
    f.run(2);
    let rows = f.lobby.dialog.as_ref().expect("a box").rows(&f.ui);
    f.click(rows[1]);
    assert_eq!(f.answer(0), [load("Other", Some(2))]);
    f.answer(0);

    f.click(new);
    assert!(f.ui.is_visible(start(&f)));
}

#[test]
fn who_may_not_waits_and_who_may_can_leave() {
    let mut f = Fixture::with(|d| {
        campaign(d);
        d.may_set_up = false;
        d.may.manage_round = false;
    });
    let (_, _, [_, _, quit]) = f.lobby.campaign.parts();
    let face = |f: &Fixture| f.lobby.campaign.face(&f.ui);
    assert_eq!(face(&f), [true, false, false]);
    assert!(!f.ui.is_visible(start(&f)));
    f.change(|d| {
        d.may_set_up = true;
        d.campaign_running = true;
    });
    f.run(1);
    assert_eq!(face(&f), [false, true, false]);
    assert_eq!(f.click(quit), [LobbyAction::QuitCampaign]);
    f.change(|d| d.campaign_running = false);
    assert_eq!(face(&f), [false, false, true]);
    // Without the server's list there is nothing to choose from yet.
    f.change(|d| d.saves = None);
    assert_eq!(face(&f), [true, false, false]);
    f.change(|d| d.selected_mode = 0);
    assert_eq!(face(&f), [false; 3]);
}
