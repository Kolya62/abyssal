// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the lobby's settings say about a round, above all one between two teams.
//!
//! Rules: `docs/specs/net-pvp.md` §2, §5.

use abyssal_content::jobs::Team;
use abyssal_content::prefabs::recipes::identifier_hash;
use abyssal_world::round::duel::PVP;

use crate::error::NetResult;
use crate::netstruct::{DEFAULT_ARRAY_MAX_SIZE, NetRead, NetSerialize, NetWrite};
use crate::server_settings::{ServerSettings, Setting};

/// The settings a lobby round is built with. They are no part of the start message: every side
/// knows them from the lobby.
#[derive(Debug, Clone, PartialEq)]
pub struct LobbyRules {
    /// `PvPSpawnMonsters`.
    pub monsters: bool,
    /// `PvPSpawnWrecks`.
    pub wrecks: bool,
    /// `PvPStunResist`.
    pub stun_resist: f32,
    /// `WinScorePvP`.
    pub win_score: i32,
    /// `TrackOpponentInPvP`.
    pub track: bool,
    /// `SelectedOutpostName`.
    pub outpost: String,
    /// The disembark perks of both teams, by their numbers.
    pub perks: [Vec<u32>; 2],
}

impl Default for LobbyRules {
    fn default() -> Self {
        Self::of(&ServerSettings::default())
    }
}

impl LobbyRules {
    /// The rules these settings make.
    #[must_use]
    pub fn of(s: &ServerSettings) -> Self {
        Self {
            monsters: s.on(Setting::PvPSpawnMonsters),
            wrecks: s.on(Setting::PvPSpawnWrecks),
            stun_resist: s.number(Setting::PvPStunResist),
            win_score: s.int(Setting::WinScorePvP),
            track: s.on(Setting::TrackOpponentInPvP),
            outpost: s.text(Setting::SelectedOutpostName).to_owned(),
            perks: numbers(&s.perks),
        }
    }
}

/// The round is about to begin although some perks have nothing to work on (`WarnStartgame`, server
/// to client).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StartWarning {
    /// Seconds until it begins, if nobody stops it.
    pub seconds: f32,
    /// The submarine of the first team, and its perks that do nothing.
    pub first: (String, Vec<u32>),
    /// The submarine of the second team, or the same one, and its perks that do nothing.
    pub second: (String, Vec<u32>),
}

impl NetSerialize for StartWarning {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_f32(self.seconds);
        for (sub, perks) in [&self.first, &self.second] {
            w.write_string(sub);
            w.write_array_len(perks.len(), DEFAULT_ARRAY_MAX_SIZE);
            perks.iter().for_each(|&p| w.write_u32(p));
        }
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        let seconds = r.read_f32()?;
        let mut team = || {
            let sub = r.read_string()?;
            let count = r.read_array_len(DEFAULT_ARRAY_MAX_SIZE)?;
            let perks = (0..count).map(|_| r.read_u32()).collect::<NetResult<_>>()?;
            Ok((sub, perks))
        };
        Ok(Self {
            seconds,
            first: team()?,
            second: team()?,
        })
    }
}

/// The numbers perks have in messages.
#[must_use]
pub fn numbers(perks: &[Vec<String>; 2]) -> [Vec<u32>; 2] {
    { perks.each_ref() }.map(|list| list.iter().map(|id| identifier_hash(id)).collect())
}

/// The number of the mode with two teams.
pub const MODE: usize = 2;

/// Two teams play in this mode.
#[must_use]
pub fn is_duel(mode: &str) -> bool {
    mode.eq_ignore_ascii_case(PVP)
}

/// The two teams, in the order of their numbers.
pub const TEAMS: [Team; 2] = [Team::Team1, Team::Team2];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::netstruct::{from_bytes, to_bytes};

    #[test]
    fn a_warning_names_both_submarines_and_their_perks() {
        let warning = StartWarning {
            seconds: 15.0,
            first: ("Dugong".to_owned(), Vec::new()),
            second: ("Selkie".to_owned(), vec![0x0102_0304]),
        };
        let bytes = to_bytes(&warning);
        // The lengths of both lists (16 bits each, seven to a byte), then everything in its order.
        let mut expected = 15.0f32.to_le_bytes().to_vec();
        for name in ["Dugong", "Selkie"] {
            expected.push(6);
            expected.extend(name.as_bytes());
        }
        expected.extend([4, 3, 2, 1]);
        assert_eq!((bytes.len(), &bytes[5..]), (27, &expected[..]));
        assert_eq!(from_bytes::<StartWarning>(&bytes).unwrap(), warning);
    }
}
