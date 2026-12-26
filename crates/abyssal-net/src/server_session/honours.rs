// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Who of the clients gets which achievement.
//!
//! Rules: `docs/specs/achievements.md` §1, §3–§5.

use abyssal_sim::Simulation;
use abyssal_sim::sim::feats::{Feat, Judge, known};
use abyssal_world::campaign::feats;
use abyssal_world::round::BuiltRound;

use super::{Phase, ServerSession};
use crate::campaign::fields::write_fields;
use crate::headers::ServerPacketHeader;
use crate::honours::{DebugValues, Growth, Number};
use crate::transport::Datagram;

/// The first biome behind the one where everybody begins.
const SECOND_BIOME: &str = "europanridge";

impl<S: Datagram> ServerSession<S> {
    /// A round begins.
    pub(super) fn begin_honours(&mut self, round: &mut BuiltRound) {
        let campaign = self.campaign_round();
        let permadeath = self.permadeath();
        let cheated = { round.session.as_ref() }
            .and_then(|s| s.campaign())
            .is_some_and(|c| c.cheats_enabled);
        if cheated && !self.cheats {
            self.cheats = true;
            for k in 0..self.clients.len() {
                self.tell_debug_values(k);
            }
        }
        let judge = Judge::Server {
            campaign,
            permadeath,
        };
        feats::begin(&mut round.view(), judge);
        let ridge = { round.level.biome.as_ref() }
            .is_some_and(|b| b.replace(' ', "").eq_ignore_ascii_case(SECOND_BIOME));
        if !(campaign && permadeath && ridge) {
            return;
        }
        for k in 0..self.clients.len() {
            let who = self.who(k);
            let lost = { round.session.as_ref() }.is_some_and(|s| {
                let mut all = s.archive.session.permadeaths.iter();
                all.any(|p| p.account_id == who.account && p.count > 0)
            });
            if !lost {
                self.honour(k, "getoutalive");
            }
        }
    }

    /// Tells the clients what they have earned since the last call.
    pub(super) fn step_honours(&mut self, sim: &mut Simulation) {
        for feat in sim.take_feats() {
            for k in 0..self.clients.len() {
                let Phase::Round(running) = &self.phase else {
                    return;
                };
                let own = running.round.character(self.clients[k].id);
                match &feat {
                    Feat::Achievement { name, to } if to.includes(own) => self.honour(k, name),
                    Feat::Kill { by, human } if own == Some(*by) => {
                        let number = if *human {
                            Number::Humans
                        } else {
                            Number::Monsters
                        };
                        self.grow(k, number, 1.0);
                    }
                    _ => {}
                }
            }
        }
    }

    /// Client `k` has earned an achievement. It is told only once.
    pub(super) fn honour(&mut self, k: usize, name: &str) {
        let Some(name) = known(name).filter(|_| !self.cheats) else {
            return;
        };
        if self.clients[k].honours.contains(&name) {
            return;
        }
        self.clients[k].honours.push(name);
        self.send(k, ServerPacketHeader::Achievement, |w| {
            w.write_string(name);
        });
    }

    fn grow(&mut self, k: usize, number: Number, amount: f32) {
        if !self.cheats {
            let growth = Growth { number, amount };
            self.send(k, ServerPacketHeader::AchievementStat, |w| {
                write_fields(&growth, w);
            });
        }
    }

    /// Tells client `k` whether cheats are on.
    pub(super) fn tell_debug_values(&mut self, k: usize) {
        let values = DebugValues {
            cheats: self.cheats,
            ..DebugValues::default()
        };
        self.send(k, ServerPacketHeader::DebugValues, |w| values.write(w));
    }
}
