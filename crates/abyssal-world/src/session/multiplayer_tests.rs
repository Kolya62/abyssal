// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tests of multiplayer sessions with the small hand-written map.

use std::sync::Arc;

use abyssal_formats::save::session::PlayerRecord;
use abyssal_formats::save::write::backup_path;
use abyssal_l10n::TextStore;

use super::*;
use crate::map::fixtures;
use crate::round::RoundTexts;

const SUB: &str = r#"<Submarine name="Room" gameversion="1.15.40.0" price="3000">
  <Hull ID="1" rect="-1000,200,2000,400"/>
</Submarine>"#;

fn write_sub(path: &Path, text: &str) {
    let bytes = abyssal_formats::save::write::gzip(text.as_bytes());
    std::fs::write(path, bytes).expect("writes");
}

fn content() -> RoundContent {
    RoundContent {
        prefabs: Arc::default(),
        characters: Arc::default(),
        crew: Arc::default(),
        outposts: Arc::default(),
        map: Arc::new(fixtures::content()),
        item_sets: Arc::default(),
        presets: Arc::default(),
        texts: Arc::new(RoundTexts {
            english: TextStore::default(),
            current: TextStore::default(),
        }),
        content_packages: vec!["Vanilla".to_owned()],
        game_version: abyssal_core::TARGET_GAME_VERSION,
        level_objects: None,
        events: None,
    }
}

/// A folder of a test's own, gone afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(tag: &str) -> Self {
        let name = format!("abyssal-mp-session-{tag}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        Self(dir)
    }

    fn setup(&self) -> MultiplayerSetup {
        let sub = self.0.join("Room.sub");
        write_sub(&sub, SUB);
        MultiplayerSetup {
            sub,
            save_path: self.0.join("Multiplayer").join("Trip.save"),
            seed: "seed1".to_owned(),
            settings: CampaignSettings {
                preset_name: "Hard".to_owned(),
                tutorial_enabled: true,
                ..CampaignSettings::default()
            },
            salary: 20,
        }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn of_ann(money: i32) -> PlayerRecord {
    let mut wallet = Wallet::default();
    wallet.set_balance(money);
    PlayerRecord {
        name: "Ann".into(),
        address: "192.0.2.1".into(),
        account: "UNAUTHENTICATED_Ann".into(),
        wallet: Some(wallet),
        ..PlayerRecord::default()
    }
}

fn money_of_ann(s: &GameSession) -> Option<i32> {
    let players = s.players.as_deref()?;
    let ann = players.of("UNAUTHENTICATED_Ann", "")?;
    ann.wallet.as_ref().map(|w| w.balance)
}

#[test]
fn a_server_begins_a_campaign() {
    let folder = Folder::new("new");
    let content = content();
    let s = GameSession::new_multiplayer(folder.setup(), &content, 1).expect("begins");
    assert!(s.is_multiplayer() && s.first_round && s.pending_crew.is_empty());
    assert!(s.players.as_ref().is_some_and(|p| p.records.is_empty()));
    let settings = s.settings();
    assert_eq!(settings.preset_name, "");
    assert!(!settings.tutorial_enabled);
    let bank = &s.campaign().expect("a campaign").wallet;
    let money = content.presets.initial_money(&settings);
    assert_eq!((bank.balance, bank.reward_distribution), (money - 3000, 20));

    // Too expensive: single player would give it for nothing.
    let setup = folder.setup();
    write_sub(&setup.sub, &SUB.replace("3000", "900000"));
    let s = GameSession::new_multiplayer(setup, &content, 1).expect("begins");
    assert_eq!(s.campaign().expect("a campaign").wallet.balance, 0);
}

#[test]
fn a_campaign_is_saved_and_loaded_with_its_players() {
    let folder = Folder::new("save");
    let content = content();
    let mut s = GameSession::new_multiplayer(folder.setup(), &content, 1).expect("begins");
    let path = s.save_path.clone();
    for (n, money) in [10, 20].into_iter().enumerate() {
        s.players.as_mut().expect("players").set(of_ann(money));
        let now = 1000 + i64::try_from(n).expect("small");
        let bytes = s.pack(&content, now).expect("packs");
        s.write_packed(&bytes).expect("writes");
        assert_eq!(std::fs::read(&path).expect("reads"), bytes);
    }

    let loaded = GameSession::load_multiplayer(&path, &path, &content, 2).expect("loads");
    assert_eq!(money_of_ann(&loaded), Some(20));
    assert_eq!(loaded.map.locations.len(), s.map.locations.len());
    assert_eq!(loaded.map.current_location, s.map.current_location);
    assert!(!loaded.first_round);

    // The backup has the characters of its own time.
    let backup = backup_path(&path, 0);
    let mut older = GameSession::load_multiplayer(&backup, &path, &content, 2).expect("loads");
    assert_eq!(money_of_ann(&older), Some(10));
    assert_eq!(older.archive.session.save_time, 1000);
    // Going on from it backs up the save it replaces.
    let bytes = older.pack(&content, 1002).expect("packs");
    older.write_packed(&bytes).expect("writes");
    assert_eq!(older.load_path, path);
    let replaced = backup_path(&path, 1);
    let replaced = GameSession::load_multiplayer(&replaced, &path, &content, 2).expect("loads");
    assert_eq!(money_of_ann(&replaced), Some(20));

    // Neither kind of game takes the other's save.
    assert!(GameSession::load(&path, &path, &content, 2).is_err());

    std::fs::remove_file(character_data_path(&path)).expect("removes");
    let alone = GameSession::load_multiplayer(&path, &path, &content, 2).expect("loads");
    assert_eq!(money_of_ann(&alone), None);
    assert!(alone.players.is_some());
}

#[test]
fn a_client_gets_the_campaign_from_the_bytes_of_the_save() {
    let folder = Folder::new("client");
    let content = content();
    let mut server = GameSession::new_multiplayer(folder.setup(), &content, 1).expect("begins");
    server.archive.session.campaign_id = Some(7);
    server.players.as_mut().expect("players").set(of_ann(10));
    let bytes = server.pack(&content, 1000).expect("packs");
    let client = GameSession::from_server(&bytes, &content, 2).expect("reads");
    assert_eq!(client.archive.session.campaign_id, Some(7));
    assert!(client.players.is_none(), "nobody else's business");
    assert_eq!(client.map.seed, server.map.seed);
    let names = |s: &GameSession| -> Vec<String> {
        let all = s.map.locations.iter();
        all.map(|l| l.name_identifier.clone()).collect()
    };
    assert_eq!(names(&client), names(&server));
    assert!(GameSession::from_server(&bytes[..bytes.len() / 2], &content, 2).is_err());
    assert!(GameSession::from_server(b"", &content, 2).is_err());
}
