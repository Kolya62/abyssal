// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Against players who send too much over the relay.
//!
//! Rules: `docs/specs/net-steam.md` §7.

use std::collections::HashMap;

use abyssal_steam::SteamId;

/// Seconds between two looks at the counts.
const EVERY: f64 = 10.0;
/// So often somebody is only thrown out; after that they are banned.
const PATIENCE: u32 = 3;

/// How much a player may send.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limit {
    /// Whether anybody counts (`EnableDoSProtection`).
    pub on: bool,
    /// Messages in a minute (`MaxPacketAmount`).
    pub per_minute: i32,
    /// The server's updates in a second (`TickRate`).
    pub tick_rate: i32,
}

impl Default for Limit {
    fn default() -> Self {
        Self {
            on: true,
            per_minute: 4000,
            tick_rate: 20,
        }
    }
}

impl Limit {
    /// The most messages between two looks. `None`: there is no limit.
    #[must_use]
    pub fn most(&self) -> Option<u32> {
        // At the least limit of the settings nobody is judged here.
        if !self.on || self.per_minute <= 1200 {
            return None;
        }
        // Matches original behaviour: ten seconds of a minute, and a fifth more. In single
        // precision that is a hair above 0.2, so 4000 a minute come to 801.
        let share = (EVERY as f32 / 60.0) * 1.2;
        let faster = (self.tick_rate as f32 / 20.0).max(1.0);
        Some((self.per_minute as f32 * faster * share).ceil() as u32)
    }
}

/// The counts.
#[derive(Debug, Clone, Default)]
pub struct Flood {
    counts: HashMap<SteamId, u32>,
    kicks: HashMap<SteamId, u32>,
    next: Option<f64>,
}

impl Flood {
    /// A message of somebody.
    pub fn count(&mut self, player: SteamId) {
        *self.counts.entry(player).or_default() += 1;
    }

    /// They are gone; how often they had to be thrown out is remembered.
    pub fn forget(&mut self, player: SteamId) {
        self.counts.remove(&player);
    }

    /// Who has sent too much, and whether so often that they are to be banned.
    pub fn judge(&mut self, limit: &Limit, now: f64) -> Vec<(SteamId, bool)> {
        if now <= *self.next.get_or_insert(now + EVERY) {
            return Vec::new();
        }
        self.next = Some(now + EVERY);
        let counts = std::mem::take(&mut self.counts);
        let Some(most) = limit.most() else {
            return Vec::new();
        };
        let mut found: Vec<_> = { counts.into_iter() }
            .filter(|(_, count)| *count > most)
            .map(|(player, _)| {
                let kicks = self.kicks.entry(player).or_default();
                *kicks += 1;
                (player, *kicks > PATIENCE)
            })
            .collect();
        found.sort_unstable();
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONE: SteamId = SteamId(1);

    #[test]
    fn the_limit_follows_the_settings() {
        let limit = Limit::default();
        assert_eq!(limit.most(), Some(801));
        let fast = Limit {
            tick_rate: 60,
            ..limit
        };
        assert_eq!(fast.most(), Some(2401));
        let slow = Limit {
            tick_rate: 10,
            ..limit
        };
        assert_eq!(slow.most(), Some(801));
        assert_eq!(Limit { on: false, ..limit }.most(), None);
        let least = Limit {
            per_minute: 1200,
            ..limit
        };
        assert_eq!(least.most(), None);
    }

    #[test]
    fn the_fourth_flood_is_one_too_many() {
        let limit = Limit::default();
        let mut flood = Flood::default();
        assert!(flood.judge(&limit, 1.0).is_empty());
        let mut now = 1.0;
        for k in 0..5 {
            for _ in 0..802 {
                flood.count(ONE);
            }
            for _ in 0..801 {
                flood.count(SteamId(2));
            }
            assert!(flood.judge(&limit, now + 9.9).is_empty());
            now += 10.1;
            assert_eq!(flood.judge(&limit, now), [(ONE, k >= 3)]);
        }
        // Quiet again.
        assert!(flood.judge(&limit, now + 11.0).is_empty());
    }
}
