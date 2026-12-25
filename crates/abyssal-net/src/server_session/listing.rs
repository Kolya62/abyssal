// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a [`ServerSession`] tells the list of servers about itself.
//!
//! Rules: `docs/specs/net-steam.md` §9.1.

use super::*;
use crate::listing::{Listing, listed_packages};

impl<S: Datagram> ServerSession<S> {
    /// The server as the list shows it. Where it is on Steam's relay network the Steam layer adds
    /// itself.
    #[must_use]
    pub fn listing(&self) -> Listing {
        let s = &self.settings;
        let cfg = self.peer.config();
        let (packages, dlc) = listed_packages(&cfg.content_packages);
        Listing {
            name: cfg.server_name.clone(),
            max_players: i32::from(s.max_players()),
            password: cfg.password.is_some(),
            message: s.text(Setting::ServerMessageText).to_owned(),
            version: cfg.game_version.clone(),
            players: i32::try_from(self.clients.len()).unwrap_or(i32::MAX),
            package_count: packages.len(),
            packages,
            dlc,
            mode_selection: s.text(Setting::ModeSelectionMode).to_owned(),
            sub_selection: s.text(Setting::SubSelectionMode).to_owned(),
            voice: s.on(Setting::VoiceChatEnabled),
            spectating: s.on(Setting::AllowSpectating),
            respawn: s.is(Setting::RespawnMode, "MidRound")
                || s.is(Setting::RespawnMode, "BetweenRounds"),
            traitors: s.number(Setting::TraitorProbability),
            friendly_fire: s.on(Setting::AllowFriendlyFire),
            karma: s.on(Setting::KarmaEnabled),
            started: matches!(self.phase, Phase::Round(_)),
            game_mode: s.text(Setting::GameModeIdentifier).to_owned(),
            play_style: s.text(Setting::PlayStyle).to_owned(),
            language: s.text(Setting::Language).to_owned(),
            submarine: self.sub.name.clone(),
            place: String::new(),
        }
    }
}
