// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The servers in the list: those the player knows, and those Steam finds.
//!
//! Rules: `docs/specs/net-steam.md` §9.2, `docs/specs/net-lobby-screen.md` §12.

use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use abyssal_config::Settings;
use abyssal_net::listing::Listing;
use abyssal_net::structs::ServerContentPackage;
use abyssal_steam::Found;
use abyssal_ui::screens::host_server::PlayStyle;
use abyssal_ui::screens::net_lobby::ServerTags;
use abyssal_ui::screens::server_list::{
    SelectionMode, ServerAddress, ServerEntry, ServerListData, ServerPackage,
};

use super::choices;
use crate::play::steam::Seat;

/// How often the list on the screen takes in what has been found.
const SHOW_EVERY: Duration = Duration::from_secs(1);

/// The search for servers through Steam.
#[derive(Debug, Default)]
pub(super) struct Search {
    news: Option<Receiver<Found>>,
    /// Kinds of servers that are still being looked for.
    open: u8,
    found: Vec<ServerEntry>,
    /// The search has begun since the list was opened.
    begun: bool,
    changed: bool,
    shown: Option<Instant>,
    /// How Steam was when the list was last renewed: the notice, and whether it starts.
    seat: (Option<&'static str>, bool),
}

impl Search {
    /// Looks anew.
    pub fn start(&mut self, seat: &Seat) {
        self.stop();
        if let Some(steam) = seat.ready() {
            self.begun = true;
            self.open = 2;
            self.news = Some(steam.find());
        }
        self.changed = true;
    }

    /// Nobody looks at the list any more: Steam stops when it notices.
    pub fn stop(&mut self) {
        *self = Self::default();
    }

    /// Takes what has come. True if the list on the screen is to be renewed.
    pub fn follow(&mut self, seat: &Seat, own: &[ServerContentPackage]) -> bool {
        if !self.begun && seat.ready().is_some() {
            self.start(seat);
        }
        for news in { self.news.iter() }.flat_map(|n| n.try_iter()) {
            let entry = match news {
                Found::LobbiesDone | Found::ServersDone => {
                    self.open = self.open.saturating_sub(1);
                    self.changed = true;
                    continue;
                }
                Found::Lobby { values, ping, .. } => {
                    let Some(owner) = values.get("lobbyowner").cloned() else {
                        continue;
                    };
                    let mut entry = shown(&Listing::read(&values), own);
                    entry.address = ServerAddress::of_account(&owner);
                    entry.player_hosted = true;
                    entry.ping = ping;
                    entry
                }
                Found::Server { server, values } => {
                    let mut entry = shown(&Listing::read(&values), own);
                    entry.address = ServerAddress {
                        host: server.address.ip().to_string(),
                        port: server.address.port(),
                    };
                    // Steam's own fields.
                    entry.name = server.name;
                    entry.has_password |= server.password;
                    entry.max_players = server.max_players;
                    entry
                }
            };
            if !self.found.iter().any(|e| e.address == entry.address) {
                self.found.push(entry);
                self.changed = true;
            }
        }
        let seat = (seat.notice(), seat.starting());
        if seat != self.seat {
            self.seat = seat;
            self.changed = true;
        }
        let due = self.shown.is_none_or(|at| at.elapsed() >= SHOW_EVERY);
        if !self.changed || !due {
            return false;
        }
        self.changed = false;
        self.shown = Some(Instant::now());
        true
    }
}

/// A server of the list on the screen. Its address is still to be filled in.
fn shown(listing: &Listing, own: &[ServerContentPackage]) -> ServerEntry {
    let selection = |name: &str| match name {
        "Random" => SelectionMode::Random,
        "Vote" => SelectionMode::Vote,
        _ => SelectionMode::Manual,
    };
    let vanilla = { own.iter() }
        .find(|p| p.is_vanilla)
        .map(|p| p.name.as_str());
    let (here, _) = abyssal_net::listing::listed_packages(own);
    let installed = |hash: &str| here.iter().any(|p| p.hash.eq_ignore_ascii_case(hash));
    let mut version = [0; 4];
    for (to, part) in version.iter_mut().zip(listing.version.split('.')) {
        *to = part.trim().parse().unwrap_or(0);
    }
    let style = |s: &&PlayStyle| s.name().eq_ignore_ascii_case(&listing.play_style);
    ServerEntry {
        message: listing.message.clone(),
        version,
        players: listing.players,
        max_players: listing.max_players,
        has_password: listing.password,
        game_started: listing.started,
        play_style: { PlayStyle::ALL.iter() }
            .find(style)
            .copied()
            .unwrap_or(PlayStyle::Casual),
        tags: ServerTags {
            karma: listing.karma,
            traitors: listing.traitors > 0.0,
            voip: listing.voice,
            friendly_fire: listing.friendly_fire,
            modded: listing.is_modded(vanilla.unwrap_or("Vanilla")),
        },
        dlc: !listing.dlc.is_empty(),
        game_mode: listing.game_mode.clone(),
        language: listing.language.clone(),
        submarine: listing.submarine.clone(),
        sub_selection: selection(&listing.sub_selection),
        mode_selection: selection(&listing.mode_selection),
        allow_spectating: listing.spectating,
        allow_respawn: listing.respawn,
        packages: { listing.packages.iter() }
            .map(|p| ServerPackage {
                name: p.name.clone(),
                installed: installed(&p.hash),
            })
            .collect(),
        answered: true,
        ..ServerEntry::new(ServerAddress::of_account(""), &listing.name)
    }
}

/// Everything the list shows. `own` puts Abyssal's own texts into words.
pub(super) fn server_data(
    settings: &Settings,
    search: &Search,
    seat: &Seat,
    own: &dyn Fn(&str) -> String,
) -> ServerListData {
    let online = &settings.online;
    let mut servers = search.found.clone();
    for (list, favorite) in [(&online.favorites, true), (&online.recent, false)] {
        for (address, name) in list {
            let Some(address) = ServerAddress::parse(address) else {
                continue;
            };
            let known = servers.iter_mut().find(|s| s.address == address);
            if let Some(known) = known {
                known.favorite |= favorite;
                known.recent |= !favorite;
                continue;
            }
            let mut entry = ServerEntry::new(address, name);
            entry.favorite = favorite;
            entry.recent = !favorite;
            servers.push(entry);
        }
    }
    ServerListData {
        player_name: choices(online).name,
        servers,
        refreshing: search.open > 0 || seat.starting(),
        notice: seat.notice().map(own).unwrap_or_default(),
        steam: seat.ready().is_some(),
        ..ServerListData::default()
    }
}

#[cfg(test)]
mod tests {
    use abyssal_net::listing::ListedPackage;

    use super::*;

    fn package(name: &str, byte: u8) -> ServerContentPackage {
        ServerContentPackage {
            name: name.to_owned(),
            hash_bytes: vec![byte; 2],
            is_mandatory: true,
            is_vanilla: name == "Vanilla",
            ..ServerContentPackage::default()
        }
    }

    #[test]
    fn a_found_server_is_shown_with_what_it_says() {
        let listing = Listing {
            name: "Tief".to_owned(),
            version: "1.15.39.2".to_owned(),
            players: 3,
            max_players: 9,
            traitors: 0.2,
            play_style: "Rampage".to_owned(),
            mode_selection: "Vote".to_owned(),
            packages: vec![
                ListedPackage {
                    name: "Vanilla".to_owned(),
                    hash: "0101".to_owned(),
                    id: String::new(),
                },
                ListedPackage {
                    name: "Other".to_owned(),
                    hash: "FFFF".to_owned(),
                    id: String::new(),
                },
            ],
            package_count: 2,
            ..Listing::default()
        };
        let own = [package("Vanilla", 1), package("Mine", 2)];
        let entry = shown(&listing, &own);
        assert_eq!(
            (entry.name.as_str(), entry.version),
            ("Tief", [1, 15, 39, 2])
        );
        assert_eq!((entry.players, entry.max_players), (3, 9));
        assert_eq!(entry.play_style.name(), "Rampage");
        assert_eq!(entry.mode_selection, SelectionMode::Vote);
        assert!(entry.tags.traitors && entry.tags.modded && !entry.dlc && entry.answered);
        let installed: Vec<bool> = entry.packages.iter().map(|p| p.installed).collect();
        assert_eq!(installed, [true, false]);
    }

    #[test]
    fn without_steam_the_known_servers_and_the_reason_are_shown() {
        let mut settings = Settings::default();
        settings.online.favorites = vec![("10.0.0.7:27015".to_owned(), "Home".to_owned())];
        settings.online.recent = vec![
            ("10.0.0.7:27015".to_owned(), "Home".to_owned()),
            ("STEAM_1:1:135".to_owned(), "Friend".to_owned()),
        ];
        let mut seat = Seat::default();
        seat.go_online(false, std::path::Path::new("."));
        let mut search = Search::default();
        search.start(&seat);
        assert!(search.follow(&seat, &[]));
        let data = server_data(&settings, &search, &seat, &str::to_owned);
        assert_eq!(data.notice, "steam-off-by-setting");
        assert!(!data.steam && !data.refreshing);
        assert_eq!(data.servers.len(), 2);
        assert!(data.servers[0].favorite && data.servers[0].recent);
        assert!(data.servers[1].address.is_account());
    }
}
