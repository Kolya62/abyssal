// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The warning before a round whose perks do not fit its submarines: everybody has some seconds to
//! stop it.
//!
//! Rules: `docs/specs/net-pvp.md` §5.2.

use abyssal_formats::sub_file::read_submarine_file;
use abyssal_world::round::exchange::has_targets;

use super::{ServerSession, SubRef};
use crate::duel::StartWarning;
use crate::headers::ServerPacketHeader;
use crate::netstruct::to_bytes;
use crate::round_messages::{QueryStartGame, RoundSource, StartGame};
use crate::server_settings::Setting;
use crate::transport::Datagram;

/// Seconds everybody has.
const WARNING_TIME: f32 = 15.0;
/// The least seconds until a server starts by itself after a round was stopped.
const LEAST_PAUSE: f64 = 5.0;

/// A round that begins unless somebody stops it.
#[derive(Debug)]
pub(super) struct Warned {
    until: f64,
    query: QueryStartGame,
    start: Box<StartGame>,
}

impl<S: Datagram> ServerSession<S> {
    /// Those of these perks which the submarine has nothing for.
    fn useless_perks(&self, sub: &SubRef, perks: &[u32]) -> Vec<u32> {
        let Some(content) = &self.content else {
            return Vec::new();
        };
        let mut perks = content.crew.perks.of_numbers(perks);
        // Most need nothing, and the file has to be read for the others.
        perks.retain(|p| !has_targets(&abyssal_xml::Element::default(), &p.effects));
        let Some(file) = self.subs.find(sub).filter(|_| !perks.is_empty()) else {
            return Vec::new();
        };
        match read_submarine_file(&file.info.path) {
            Ok(doc) => {
                perks.retain(|p| !has_targets(&doc.root, &p.effects));
                perks.iter().map(|p| p.numeric_id).collect()
            }
            Err(e) => {
                tracing::warn!("{e}");
                Vec::new()
            }
        }
    }

    /// Warns everybody of the round, if there is something to warn of. Then it has to wait.
    pub(super) fn warn_of_the_round(
        &mut self,
        query: QueryStartGame,
        start: Box<StartGame>,
    ) -> Option<(QueryStartGame, Box<StartGame>)> {
        let RoundSource::Single(single) = &start.source else {
            return Some((query, start));
        };
        let [ours, theirs] = &single.rules.perks;
        let enemy = single.enemy_sub.as_ref().unwrap_or(&single.sub);
        let warning = StartWarning {
            seconds: WARNING_TIME,
            first: (
                single.sub.name.clone(),
                self.useless_perks(&single.sub, ours),
            ),
            second: (enemy.name.clone(), self.useless_perks(enemy, theirs)),
        };
        if warning.first.1.is_empty() && warning.second.1.is_empty() {
            return Some((query, start));
        }
        self.log("The round begins in 15 seconds: some perks do not fit the submarine.");
        for k in 0..self.clients.len() {
            self.send(k, ServerPacketHeader::WarnStartgame, |w| {
                w.write_bytes(&to_bytes(&warning));
            });
        }
        self.warned = Some(Warned {
            until: self.now + f64::from(WARNING_TIME),
            query,
            start,
        });
        None
    }

    /// Whether a round waits after a warning. When the time is up it begins.
    pub(super) fn waits_after_warning(&mut self) -> bool {
        let now = self.now;
        if self.clients.is_empty() {
            self.warned = None;
        }
        if let Some(warned) = self.warned.take_if(|w| now >= w.until) {
            self.teams_of_the_round();
            self.ask(&warned.query, warned.start);
            return true;
        }
        self.warned.is_some()
    }

    /// Somebody stops the round.
    pub(super) fn stop_warned_round(&mut self, k: usize) {
        if self.warned.take().is_none() {
            return;
        }
        let text = format!(
            "{} has stopped the start of the round.",
            self.clients[k].name
        );
        self.log(&text);
        for k in 0..self.clients.len() {
            self.clients[k].votes.start_round = false;
            self.send(k, ServerPacketHeader::CancelStartgame, |_| {});
        }
        if self.settings.on(Setting::AutoRestart) {
            let interval = f64::from(self.settings.number(Setting::AutoRestartInterval));
            self.restart_at = Some(self.now + interval.max(LEAST_PAUSE));
        }
        self.lobby_changed();
    }
}
