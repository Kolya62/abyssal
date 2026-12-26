// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Multiplayer on the screen: the list of servers, joining, the lobby, rounds and the way back to
//! the main menu.
//!
//! Rules: ADR 0033 §5, `docs/specs/net-lobby-screen.md`, `docs/specs/net-lobby.md`.

mod admin;
mod dedicated;
mod desk;
pub mod link;
mod lobby;
mod mods;
pub mod voice;
pub mod voice_mix;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use abyssal_net::host::{Host, HostKind, HostSetup, HostSteam};
use abyssal_net::mods::Offer;
use abyssal_net::server_campaign::saves::SaveShelf;
use abyssal_net::server_settings::{ServerSettings, Setting, Value};
use abyssal_net::sub_list::SubList;
use abyssal_ui::screens::host_server::{HostDefaults, LaunchSettings};
use abyssal_ui::screens::loading::LoadingScreen;
use abyssal_ui::screens::server_list::ServerAddress;

use super::flow::{Screens, ViewAction};
use super::summary::SummaryExit;
use crate::view::viewer::{ViewOutcome, run_online_round};

pub use dedicated::{ServerOptions, run as run_server};
pub use desk::lobby_content;
use desk::{Desk, Left};
pub use lobby::{my_character, take_character};

/// How the player goes online.
#[derive(Debug, Clone)]
pub enum Start {
    /// Look at the servers.
    List,
    /// Join this one.
    Join(ServerAddress),
    /// Run a server and join it.
    Host(Box<LaunchSettings>),
}

/// Why it is over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Exit {
    /// Back to the main menu, with an error to show.
    Menu(Option<String>),
    /// The window closed or the player quit the game; `true` if the main thread knows already.
    Closed(bool),
}

/// Tells the owner of the round flow that the content is another one now, so that the old one is not
/// kept for it.
pub type NewContent<'a> = &'a mut dyn FnMut(Arc<abyssal_world::round::RoundContent>);

/// Runs everything online until the player comes back to the main menu or leaves the game. The
/// player's own content is back then, whatever a server has asked for.
pub fn run(
    screens: Screens,
    start: Start,
    loading: &mut LoadingScreen,
    closing: &AtomicBool,
    new_content: NewContent<'_>,
) -> (Option<Screens>, Exit) {
    let (back, exit) = go_online(screens, start, loading, closing, new_content);
    let Some(mut screens) = back.filter(|_| matches!(exit, Exit::Menu(_))) else {
        return (None, exit);
    };
    if !screens.content.for_session {
        return (Some(screens), exit);
    }
    match mods::back_to_own(&mut screens, loading, closing, new_content) {
        Ok(true) => (Some(screens), exit),
        Ok(false) => (None, Exit::Closed(false)),
        Err(e) => (None, Exit::Menu(Some(format!("{e:#}")))),
    }
}

fn go_online(
    mut screens: Screens,
    start: Start,
    loading: &mut LoadingScreen,
    closing: &AtomicBool,
    new_content: NewContent<'_>,
) -> (Option<Screens>, Exit) {
    screens.steam.go_online(
        screens.settings.online.use_steam,
        &screens.content.install_root,
    );
    let mut desk = match Desk::new(&screens, start) {
        Ok(desk) => desk,
        Err(why) => return (Some(screens), Exit::Menu(Some(why))),
    };
    loop {
        match desk.run(&mut screens, loading, closing, new_content) {
            Ok(Left::Menu) => return (Some(screens), Exit::Menu(None)),
            Ok(Left::Closed) => return (Some(screens), Exit::Closed(false)),
            Err(e) => return (Some(screens), Exit::Menu(Some(format!("{e:#}")))),
            Ok(Left::Round) => {}
        }
        let Some(link) = desk.link.as_mut() else {
            continue;
        };
        let Some(round) = link.round.take() else {
            continue;
        };
        match run_online_round(screens, round, link) {
            ViewOutcome::Exit => return (None, Exit::Closed(true)),
            ViewOutcome::Leave {
                screens: back,
                action,
                ..
            } => {
                screens = *back;
                link.voice_off(screens.sound.as_mut());
                if action == ViewAction::MainMenu {
                    link.leave();
                    return (Some(screens), Exit::Menu(None));
                }
                if std::mem::take(&mut link.campaign_over) {
                    match super::ending::run_online(&mut screens, link, closing) {
                        SummaryExit::Closed => return (Some(screens), Exit::Closed(false)),
                        SummaryExit::Left if link.left() => {
                            return (Some(screens), Exit::Menu(None));
                        }
                        SummaryExit::Left => {}
                    }
                }
            }
        }
    }
}

/// Where Abyssal keeps the settings of its server, beside its own.
fn server_settings_path(settings_path: &Path) -> PathBuf {
    settings_path.with_file_name("serversettings.xml")
}

/// What the player has chosen for their server the last time, if ever.
#[must_use]
pub fn host_defaults(settings_path: &Path) -> Option<HostDefaults> {
    let bytes = std::fs::read(server_settings_path(settings_path)).ok()?;
    let document = abyssal_xml::Document::parse_bytes(&bytes).ok()?;
    Some(HostDefaults::parse(Some(&document.root)))
}

/// The settings a server starts with: Abyssal's own file, else the original's.
fn load_server_settings(own: &Path, install_root: &Path) -> ServerSettings {
    ServerSettings::load(own, Some(&install_root.join("serversettings.xml")))
}

/// This machine's submarines.
fn sub_list(content: &super::Content) -> SubList {
    let mut files: Vec<PathBuf> = content
        .new_game
        .subs
        .iter()
        .map(|s| s.info.path.clone())
        .collect();
    let own = files.len();
    if let Ok(folder) = std::fs::read_dir(download_folder()) {
        files.extend(folder.filter_map(|e| Some(e.ok()?.path())));
        files[own..].sort();
    }
    SubList::read(&files)
}

/// Where a server keeps its campaigns: the original's folder for them, so that both games can go on
/// with each other's. The saves in the game's own folder are offered too.
fn campaign_saves(content: &crate::play::Content) -> SaveShelf {
    let folders = content.save_folders.iter();
    let (installed, own): (Vec<PathBuf>, Vec<PathBuf>) = folders
        .map(|f| f.join(abyssal_formats::save::MULTIPLAYER_FOLDER))
        .partition(|f| f.starts_with(&content.install_root));
    // The install is never written to.
    SaveShelf {
        folder: own.into_iter().next(),
        read_only: installed,
    }
}

/// A folder of Abyssal's own data.
fn data_folder(name: &str) -> PathBuf {
    crate::play::console::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join(name)
}

/// Where submarines that servers have sent are kept.
fn download_folder() -> PathBuf {
    data_folder("downloads/submarines")
}

/// The mods this machine's server sends to those who lack them.
fn offer(content: &super::Content) -> Offer {
    Offer::new(content.net_mods.clone(), &data_folder("server"))
}

/// Starts the server the player has asked for.
fn start_host(
    screens: &Screens,
    launch: &LaunchSettings,
    content: Arc<abyssal_world::round::RoundContent>,
    subs: SubList,
) -> Result<Host, String> {
    let path = server_settings_path(&screens.settings_path);
    let mut settings = load_server_settings(&path, &screens.content.install_root);
    settings.set(Setting::ServerName, Value::Text(launch.name.clone()));
    settings.set(Setting::IsPublic, Value::Bool(launch.public));
    settings.set(
        Setting::PlayStyle,
        Value::Text(launch.play_style.name().to_owned()),
    );
    settings.set(
        Setting::BanAfterWrongPassword,
        Value::Bool(launch.ban_after_wrong_password),
    );
    settings.set(Setting::KarmaEnabled, Value::Bool(launch.karma));
    if let Ok(players) = launch.max_players.trim().parse() {
        settings.set(Setting::MaxPlayers, Value::Int(players));
    }
    settings.set(Setting::Language, Value::Text(launch.language.clone()));
    settings.password.clone_from(&launch.password);
    let setup = HostSetup {
        content,
        subs,
        settings,
        settings_path: Some(path),
        packages: screens.content.net_packages.clone(),
        mods: offer(&screens.content),
        game_data: Some(screens.content.install_root.join("Data")),
        owner_key: Some(launch.owner_key),
        // While Steam runs the settings decide who has to prove who they are.
        trust_everybody: true,
        steam: screens.steam.for_host().map(|steam| HostSteam {
            steam,
            kind: HostKind::Player,
            licences: screens.content.licences.clone(),
        }),
        saves: campaign_saves(&screens.content),
        scripts: crate::view::scripts::of_server(&screens.content, &screens.settings),
    };
    Host::start(setup).map_err(|e| e.to_string())
}
