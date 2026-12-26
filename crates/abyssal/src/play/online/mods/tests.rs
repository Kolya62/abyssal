// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The game's own way to a server with a mod it does not have: over UDP, with the server on its
//! thread and the content the game really loads. Needs the install (`ABYSSAL_GAME_DIR`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use abyssal_config::Settings;
use abyssal_content::{ContentPackage, PackageOrigin};
use abyssal_net::client_session::MyChoices;
use abyssal_net::host::{Host, HostSetup};
use abyssal_net::mods::Offer;
use abyssal_net::server_campaign::saves::SaveShelf;
use abyssal_net::server_settings::ServerSettings;
use abyssal_platform::{GameInstall, InstallSource};

use super::super::link::{LinkSetup, Target};
use super::*;

/// Resident memory in MB (0 where it cannot be told).
fn memory() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|l| l.strip_prefix("VmRSS:"));
    let kb = line.and_then(|l| l.trim().split(' ').next()?.parse::<u64>().ok());
    kb.unwrap_or(0) / 1024
}

fn write_mod(folder: &Path) {
    let files = [
        (
            "filelist.xml",
            r#"<contentpackage name="Sent"><Item file="%ModDir%/i.xml"/></contentpackage>"#,
        ),
        (
            "i.xml",
            r#"<Items><Item name="Sent lamp" identifier="abyssaltestlamp" tags="smallitem">
              <Sprite texture="Content/Items/Tools/tools.png" sourcerect="0,0,32,32"/>
              <Pickable slots="Any"/></Item></Items>"#,
        ),
        ("Lua/Autorun/init.lua", "error('nobody may run this')"),
    ];
    for (name, text) in files {
        let path = folder.join(name);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(path, text).expect("writes");
    }
}

/// The installed packages with one more enabled.
fn with_mod(old: &ModsState, manifest: &Path) -> ModsState {
    let mut mods = old.clone();
    mods.enabled.regular.insert(0, mods.packages.len());
    mods.packages
        .push(ContentPackage::read(manifest, PackageOrigin::Local).expect("the mod"));
    mods.fatal.push(Vec::new());
    mods.code.push(ModCode {
        lua: true,
        csharp: false,
        rust: false,
        libraries: false,
    });
    mods
}

/// The question, the download, the word about the code, the new content, and what all of it costs.
#[test]
#[ignore = "needs ABYSSAL_GAME_DIR"]
#[allow(clippy::print_stderr)] // The measurement.
fn the_game_gets_a_mod_and_builds_its_content_anew() {
    let root = PathBuf::from(std::env::var("ABYSSAL_GAME_DIR").expect("ABYSSAL_GAME_DIR"));
    let install = GameInstall {
        root,
        source: InstallSource::Explicit,
    };
    let folder = std::env::temp_dir().join(format!("abyssal-game-mod-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    write_mod(&folder.join("mod"));
    let settings = Settings::default();
    let since = Instant::now();
    let own = load_content(&install, &settings).expect("the player's content");
    eprintln!(
        "the player's content: {:.1?}, {} MB",
        since.elapsed(),
        memory()
    );
    assert!(own.prefabs.item("abyssaltestlamp").is_none());

    let mods = with_mod(&own.mods, &folder.join("mod/filelist.xml"));
    let server = load_content_of(&install, mods, None).expect("the server's content");
    assert_eq!(server.net_packages.len(), own.net_packages.len() + 1);
    assert_eq!(server.net_mods.len(), 1, "neither the game nor its DLC");
    let mut rules = ServerSettings::default();
    rules.port = 0;
    let host = Host::start(HostSetup {
        content: round_content(&server, &settings),
        subs: SubList::default(),
        settings: rules,
        settings_path: None,
        packages: server.net_packages.clone(),
        mods: Offer::new(server.net_mods.clone(), &folder.join("server")),
        game_data: None,
        owner_key: None,
        trust_everybody: true,
        steam: None,
        saves: SaveShelf::default(),
        scripts: None,
    })
    .expect("a server");
    let told = server.net_packages.clone();
    drop(server);

    let mut link = Link::new(LinkSetup {
        server: Target::Address(host.addr()),
        steam: None,
        host: None,
        owner_key: None,
        content: round_content(&own, &settings),
        subs: SubList::default(),
        me: MyChoices {
            name: "Ben".to_owned(),
            ..MyChoices::default()
        },
        language: "english".to_owned(),
        texts: Arc::new(|_| None),
    })
    .expect("a socket");
    let mut way = ServerMods::new(Shelf::new(folder.join("downloads")));
    let (mut asked, mut seen, mut warned) = (false, false, false);
    let since = Instant::now();
    let (content, subs) = loop {
        std::thread::sleep(Duration::from_millis(2));
        assert!(
            since.elapsed() < Duration::from_secs(300),
            "it does not go on"
        );
        link.frame(None);
        assert!(link.lost.is_none(), "{:?}", link.lost);
        if !link.session.waits_for_mods() {
            continue;
        }
        match way.update(&mut link, &own) {
            None => {}
            Some(ModNews::Ready(content, subs)) => break (content, subs),
            Some(ModNews::Same) => panic!("he lacks a mod"),
            Some(ModNews::Failed(Failure::Mod(name, e))) => panic!("{name}: {e}"),
            Some(ModNews::Failed(Failure::Content(e))) => panic!("{e}"),
            Some(ModNews::Failed(Failure::OtherGame)) => panic!("another game"),
        }
        let agrees = match way.view() {
            ModView::Nothing => false,
            ModView::Question(q) => {
                assert!(q.server_sends);
                let names: Vec<&str> = q.mods.iter().map(|m| m.name.as_str()).collect();
                assert_eq!(names, ["Sent"]);
                asked = true;
                true
            }
            ModView::Progress(names, _) => {
                assert_eq!(names, ["Sent"]);
                seen = true;
                false
            }
            ModView::Code(mods) => {
                assert_eq!(mods, ["Sent"]);
                warned = true;
                true
            }
        };
        if agrees {
            way.go_on(&own);
            if warned && way.loading() {
                eprintln!("downloaded after {:.1?}", since.elapsed());
            }
        }
    };
    assert!(asked && seen && warned);
    eprintln!(
        "the session's content after {:.1?}, both {} MB",
        since.elapsed(),
        memory()
    );
    assert!(content.for_session && content.prefabs.item("abyssaltestlamp").is_some());
    assert_eq!(
        content.net_packages, told,
        "exactly the server's packages, in its order"
    );
    assert!(
        content.net_mods.is_empty(),
        "what was sent is not passed on"
    );
    let words: super::super::link::TextLookup = Arc::new(|_| None);
    link.mods_settled(round_content(&content, &settings), subs, words);
    assert!(!link.session.waits_for_mods());
    let lobby = Instant::now();
    while link.session.lobby().clients.is_empty() {
        std::thread::sleep(Duration::from_millis(2));
        assert!(lobby.elapsed() < Duration::from_secs(10), "no lobby");
        link.frame(None);
    }

    // The next time the mod is there already: no question, no download.
    let mut again = Link::new(LinkSetup {
        server: Target::Address(host.addr()),
        steam: None,
        host: None,
        owner_key: None,
        content: round_content(&own, &settings),
        subs: SubList::default(),
        me: MyChoices {
            name: "Cleo".to_owned(),
            ..MyChoices::default()
        },
        language: "english".to_owned(),
        texts: Arc::new(|_| None),
    })
    .expect("a socket");
    let mut way = ServerMods::new(Shelf::new(folder.join("downloads")));
    let since = Instant::now();
    while !way.loading() {
        std::thread::sleep(Duration::from_millis(2));
        assert!(
            since.elapsed() < Duration::from_secs(60),
            "it does not go on"
        );
        link.frame(None);
        again.frame(None);
        if again.session.waits_for_mods() {
            assert!(way.update(&mut again, &own).is_none());
        }
        match way.view() {
            ModView::Question(_) | ModView::Progress(..) => panic!("it is there already"),
            ModView::Code(_) => way.go_on(&own),
            ModView::Nothing => {}
        }
    }
    drop((again, link, host, own));
    crate::memory::hand_back();
    std::thread::sleep(Duration::from_secs(2));
    eprintln!("the session's content alone: {} MB", memory());
    std::fs::remove_dir_all(&folder).expect("removes");
}
