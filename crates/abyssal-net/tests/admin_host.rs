// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A server's own console and the files it keeps (`docs/specs/net-admin.md` §1.2, §3.2, §6.6, §8):
//! the whole loop of a server without players, and the game's own files.

use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use abyssal_l10n::TextStore;
use abyssal_net::bans::BanList;
use abyssal_net::client_session::permission;
use abyssal_net::host::{self, HostSetup};
use abyssal_net::karma::CUSTOM;
use abyssal_net::mods::Offer;
use abyssal_net::rights::RightsBook;
use abyssal_net::server_campaign::saves::SaveShelf;
use abyssal_net::server_settings::{ServerSettings, Setting};
use abyssal_net::sub_list::SubList;
use abyssal_net::transport::UdpTransport;
use abyssal_world::round::{RoundContent, RoundTexts};

fn content() -> Arc<RoundContent> {
    Arc::new(RoundContent {
        game_version: abyssal_core::TARGET_GAME_VERSION,
        prefabs: Arc::default(),
        characters: Arc::default(),
        crew: Arc::default(),
        outposts: Arc::default(),
        map: Arc::default(),
        item_sets: Arc::default(),
        presets: Arc::default(),
        texts: Arc::new(RoundTexts {
            english: TextStore::default(),
            current: TextStore::default(),
        }),
        content_packages: Vec::new(),
        level_objects: None,
        events: None,
    })
}

/// Runs a server in a folder, types these lines and stops it. Returns what it has said.
fn typed(folder: &std::path::Path, lines: &[&str]) -> Vec<String> {
    let path = folder.join("serversettings.xml");
    let setup = HostSetup {
        content: content(),
        subs: SubList::default(),
        settings: ServerSettings::load(&path, None),
        settings_path: Some(path),
        packages: Vec::new(),
        mods: Offer::default(),
        game_data: None,
        owner_key: None,
        trust_everybody: true,
        steam: None,
        saves: SaveShelf::default(),
        scripts: None,
    };
    let socket = UdpTransport::bind((Ipv4Addr::LOCALHOST, 0).into()).expect("a socket");
    let stop = AtomicBool::new(false);
    let (send, receive) = mpsc::channel();
    for line in lines {
        send.send((*line).to_owned()).expect("it listens");
    }
    let mut said = Vec::new();
    std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(Duration::from_millis(300));
            stop.store(true, Ordering::Relaxed);
        });
        host::run(setup, socket, &stop, Some(&receive), &mut |l| {
            said.push(l.to_owned());
        });
    });
    said
}

#[test]
fn what_is_typed_at_the_server_is_kept() {
    let name = format!("abyssal-admin-host-{}", std::process::id());
    let folder = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&folder);
    let said = typed(
        &folder,
        &[
            "servername Deep Six",
            "setpassword \"open sesame\"",
            "setmaxplayers 6",
            "banip 10.9.9.9 being rude",
            "nonsense",
        ],
    );
    let has = |said: &[String], part: &str| said.iter().any(|l| l.contains(part));
    assert!(has(&said, "10.9.9.9 is banned."), "{said:?}");
    assert!(has(&said, "Command \"nonsense\" not found."));
    assert!(!has(&said, "sesame"));
    let settings = ServerSettings::load(&folder.join("serversettings.xml"), None);
    assert_eq!(settings.text(Setting::ServerName), "Deep Six");
    assert_eq!(settings.password, "open sesame");
    assert_eq!(settings.max_players(), 6);

    // The next start knows it all.
    let said = typed(&folder, &["unbanip 10.9.9.9", "unbanip 10.9.9.9"]);
    assert!(has(&said, "The ban of 10.9.9.9 is lifted."), "{said:?}");
    assert!(has(&said, "\"10.9.9.9\" is not banned."));
    let bans = BanList::load(&folder.join("bannedplayers.xml"));
    assert!(bans.records(true, 0).is_empty());
    let logs = std::fs::read_dir(folder.join("ServerLogs")).expect("the log's folder");
    let logs: Vec<PathBuf> = logs.map(|e| e.expect("an entry").path()).collect();
    let text = |p: &PathBuf| std::fs::read_to_string(p).expect("text");
    let all: String = logs.iter().map(text).collect();
    let named = |p: &PathBuf| {
        p.file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("Deep Six_"))
    };
    assert!(logs.iter().any(named), "{logs:?}");
    assert!(all.contains("The ban of Unnamed is lifted.") && !all.contains("sesame"));
    std::fs::remove_dir_all(&folder).expect("removes");
}

#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
fn the_games_own_files_are_understood() {
    let game = PathBuf::from(std::env::var_os("ABYSSAL_GAME_DIR").expect("ABYSSAL_GAME_DIR"));
    let data = game.join("Data");
    let presets = host::presets(None, Some(&data));
    let names: Vec<&str> = presets.iter().map(|p| p.name.as_str()).collect();
    for name in ["None", "Moderator", "Admin"] {
        assert!(names.contains(&name), "{names:?}");
    }
    assert_eq!(presets.usual().flags, 0);
    let moderator = presets.find("Moderator").expect("there");
    assert!(
        moderator
            .rights
            .may(permission::KICK | permission::CONSOLE_COMMANDS)
    );
    assert!(!moderator.rights.commands.is_empty());
    let karma = host::karma_sets(None, Some(&data));
    assert!(karma.iter().any(|k| k.name == CUSTOM) && karma.iter().count() > 1);
    // Whatever somebody has in these, reading them does no harm.
    let _ = RightsBook::load(&data.join("clientpermissions.xml"), &presets);
    let _ = BanList::load(&data.join("bannedplayers.xml"));
}
