// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `abyssal server`: a server without a window.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use abyssal_config::Settings;
use abyssal_net::host::{HostKind, HostSetup, HostSteam, bind};
use abyssal_net::server_settings::{ServerSettings, Setting, Value};
use abyssal_platform::GameInstall;
use abyssal_steam::{Library, ServerStart, Steam, locate_steam_library};

use super::{load_server_settings, server_settings_path, sub_list};

/// What the command line changes for this run.
#[derive(Debug, Clone, Default)]
pub struct ServerOptions {
    /// The UDP port.
    pub port: Option<u16>,
    /// The server's name.
    pub name: Option<String>,
    /// The password; empty for none.
    pub password: Option<String>,
    /// How many players fit in.
    pub max_players: Option<i32>,
    /// The submarine.
    pub sub: Option<String>,
    /// Start a round as soon as everybody is ready.
    pub start_when_ready: bool,
    /// Use Steam: tickets, and an entry in its list of servers if the server is public. Others see
    /// it, so it is only done when it is asked for.
    pub steam: bool,
}

/// Starts Steam for this server.
fn steam(content: &crate::play::Content, server: &ServerSettings) -> Option<HostSteam> {
    let Some(library) = locate_steam_library(&content.install_root) else {
        tracing::warn!("no Steam library for this system in the install");
        return None;
    };
    let start = ServerStart {
        port: server.port,
        query_port: server.query_port,
        public: server.on(Setting::IsPublic),
    };
    let version = content.game_version.to_string();
    let steam = Steam::start(move || Ok(Box::new(Library::server(&library, &start, &version)?)));
    Some(HostSteam {
        steam,
        kind: HostKind::Dedicated,
        licences: content.licences.clone(),
    })
}

/// Runs a server until the program is stopped (Ctrl+C, or its input ends with `quit`).
pub fn run(
    install: &GameInstall,
    settings_path: &Path,
    options: ServerOptions,
) -> anyhow::Result<()> {
    let settings = Settings::load(settings_path).settings;
    let content = crate::play::load_content(install, &settings)?;
    let own = server_settings_path(settings_path);
    let mut server = load_server_settings(&own, &content.install_root);
    if let Some(port) = options.port {
        server.port = port;
    }
    if let Some(name) = options.name {
        server.set(Setting::ServerName, Value::Text(name));
    }
    if server.text(Setting::ServerName).is_empty() {
        server.set(Setting::ServerName, Value::Text("Abyssal".to_owned()));
    }
    if let Some(password) = options.password {
        server.password = password;
    }
    if let Some(players) = options.max_players {
        server.set(Setting::MaxPlayers, Value::Int(players));
    }
    if let Some(sub) = options.sub {
        server.set(Setting::SelectedSubmarine, Value::Text(sub));
    }
    if options.start_when_ready {
        server.set(Setting::StartWhenClientsReady, Value::Bool(true));
    }
    let steam = options.steam.then(|| steam(&content, &server)).flatten();
    let socket = bind(server.port)?;
    let setup = HostSetup {
        content: crate::play::flow::round_content(&content, &settings),
        subs: sub_list(&content),
        settings: server,
        settings_path: Some(own),
        packages: content.net_packages.clone(),
        mods: super::offer(&content),
        game_data: Some(content.install_root.join("Data")),
        owner_key: None,
        // Without Steam there is nobody to ask who a player is (ADR 0032).
        trust_everybody: true,
        steam,
        saves: super::campaign_saves(&content),
        scripts: crate::view::scripts::of_server(&content, &settings),
    };
    let stop = Arc::new(AtomicBool::new(false));
    let told = Arc::clone(&stop);
    // The one who runs it types commands (`help`) or `quit`. Without a console the input ends at
    // once, which means nothing.
    let (typed, lines) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines().map_while(Result::ok) {
            if matches!(line.trim(), "quit" | "exit" | "close" | "stop") {
                told.store(true, Ordering::Relaxed);
            } else if typed.send(line).is_err() {
                return;
            }
        }
    });
    #[allow(clippy::print_stdout)] // The program's output.
    let mut log = |line: &str| {
        println!("{} {line}", jiff::Zoned::now().strftime("%H:%M:%S"));
    };
    abyssal_net::host::run(setup, socket, &stop, Some(&lines), &mut log);
    Ok(())
}
