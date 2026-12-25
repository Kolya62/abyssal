// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Beginning a campaign on a server: the saves it has, their backups, and what a client chooses.
//!
//! Rules: `docs/specs/net-campaign.md` §11.

use super::fields::{NetCodec, NetFields, net_struct, read_fields, write_fields};
use super::{PaddedFlag, number_enum};
use crate::bitstream::{BitReader, BitWriter};
use crate::codec::{read_wire, wire_struct, write_wire};
use crate::error::{NetError, NetResult};

/// Ticks (100 ns) from the year 1 to 1970.
const EPOCH: i64 = 621_355_968_000_000_000;
/// Ticks in a second.
const SECOND: i64 = 10_000_000;
/// The last tick of the year 9999.
const LAST_TICK: i64 = 3_155_378_975_999_999_999;
/// Time zones in minutes from UTC.
const ZONES: std::ops::RangeInclusive<i16> = -12 * 60..=14 * 60;

/// A date with its time zone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Date {
    /// Units of 100 ns since the year 1, in the time of the zone.
    pub ticks: i64,
    /// Minutes the zone is ahead of UTC.
    pub zone: i16,
}

impl Date {
    /// A time given in seconds since 1970, in UTC.
    #[must_use]
    pub fn from_unix(seconds: i64) -> Self {
        let ticks = seconds.saturating_mul(SECOND).saturating_add(EPOCH);
        Self {
            ticks: ticks.clamp(0, LAST_TICK),
            zone: 0,
        }
    }

    /// Seconds since 1970.
    #[must_use]
    pub fn unix(self) -> i64 {
        (self.ticks - EPOCH).div_euclid(SECOND) - i64::from(self.zone) * 60
    }
}

impl NetFields for Date {
    fn fields<C: NetCodec>(&mut self, c: &mut C) -> NetResult<()> {
        // 64 bits, the low half first.
        let mut low = self.ticks as u32;
        let mut high = (self.ticks >> 32) as u32;
        let mut zone = self.zone as u16;
        c.word(&mut low)?;
        c.word(&mut high)?;
        c.short(&mut zone)?;
        let date = Self {
            ticks: (i64::from(high as i32) << 32) | i64::from(low),
            zone: zone as i16,
        };
        if C::READING && !((0..=LAST_TICK).contains(&date.ticks) && ZONES.contains(&date.zone)) {
            return Err(NetError::Malformed(format!("no date: {date:?}")));
        }
        *self = date;
        Ok(())
    }
}

number_enum! {
    /// How dead players came back when the save was made.
    pub enum RespawnKind {
        /// Not at all.
        Never = 0,
        /// During the round.
        MidRound = 1,
        /// In the next round.
        BetweenRounds = 2,
        /// Never as the same character.
        Permadeath = 3,
    }
}

net_struct! {
    /// A save on the server.
    pub struct SaveEntry {
        /// Its path on the server, which names it in [`CampaignSetup::Load`].
        pub path: String,
        /// When it was made.
        pub date: Option<Date>,
        /// The submarine.
        pub submarine: String,
        /// How dead players came back.
        pub respawn: RespawnKind,
        /// The content packages it was made with.
        pub packages: Vec<String>,
        /// The colour the player has given it.
        pub color: Option<[u8; 3]>,
    }
}

/// The saves of the server (`CampaignSetupInfo`, server to client): choose one, or begin anew.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SaveList(pub Vec<SaveEntry>);

impl SaveList {
    /// Writes the list; only 255 saves fit in.
    pub fn write(&self, w: &mut BitWriter) {
        let count = u8::try_from(self.0.len()).unwrap_or(u8::MAX);
        w.write_byte(count);
        // Each is a struct with a bit field of its own.
        for save in self.0.iter().take(usize::from(count)) {
            write_fields(save, w);
        }
    }

    /// Reads the list.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        let count = r.read_byte()?;
        (0..count)
            .map(|_| read_fields(r))
            .collect::<NetResult<_>>()
            .map(Self)
    }
}

number_enum! {
    /// Three degrees.
    pub enum Degree {
        /// Low.
        Low = 0,
        /// Medium.
        Medium = 1,
        /// High.
        High = 2,
    }
}

number_enum! {
    /// How hostile the world is.
    pub enum Hostility {
        /// Low.
        Low = 0,
        /// Medium.
        Medium = 1,
        /// High.
        High = 2,
        /// Beyond high.
        Hellish = 3,
    }
}

number_enum! {
    /// How often guards search people.
    pub enum Patdowns {
        /// Never.
        Off = 0,
        /// Seldom.
        Low = 1,
        /// Sometimes.
        Medium = 2,
        /// Often.
        High = 3,
    }
}

/// How many missions can be chosen at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MissionLimit(pub i32);

impl Default for MissionLimit {
    fn default() -> Self {
        Self(2)
    }
}

impl NetFields for MissionLimit {
    fn fields<C: NetCodec>(&mut self, c: &mut C) -> NetResult<()> {
        c.ranged(&mut self.0, 1, 10)
    }
}

net_struct! {
    /// The settings of a new campaign. The preset's name and whether there is a tutorial are not
    /// sent: the server's campaign has no name for them and no tutorial.
    pub struct CampaignRules {
        /// Radiation spreads over the map.
        pub radiation: bool,
        /// Missions at once.
        pub missions: MissionLimit,
        /// Hostility.
        pub hostility: Hostility,
        /// What the submarine is supplied with at the start.
        pub start_items: String,
        /// The money at the start.
        pub start_money: Degree,
        /// Vitality of the crew.
        pub crew_vitality: f32,
        /// Vitality of everybody else.
        pub other_vitality: f32,
        /// How long oxygen lasts.
        pub oxygen: f32,
        /// How long fuel lasts.
        pub fuel: f32,
        /// Rewards of missions.
        pub mission_rewards: f32,
        /// Experience.
        pub experience: f32,
        /// Prices in stores.
        pub shop_prices: f32,
        /// Prices of upgrades and submarines.
        pub shipyard_prices: f32,
        /// How bad failed repairs are.
        pub repair_failures: f32,
        /// Warn of husk infections.
        pub husk_warning: bool,
        /// How often guards search people.
        pub patdowns: Patdowns,
    }
}

wire_struct! {
    /// What a new campaign is called and begins with.
    pub struct NewCampaignNames {
        /// The name of the save.
        pub save: String,
        /// The seed of the map.
        pub seed: String,
        /// The submarine's name.
        pub submarine: String,
        /// The submarine's hash.
        pub hash: String,
    }
}

/// A new campaign.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NewCampaign {
    /// Names.
    pub names: NewCampaignNames,
    /// Settings.
    pub rules: CampaignRules,
}

/// The campaign a client begins (`CampaignSetupInfo`, client to server).
#[derive(Debug, Clone, PartialEq)]
pub enum CampaignSetup {
    /// A new one.
    New(Box<NewCampaign>),
    /// A saved one.
    Load {
        /// The save's path as the server has told it.
        path: String,
        /// The number of the backup to go back to.
        backup: Option<u32>,
    },
}

impl CampaignSetup {
    /// Writes the message.
    pub fn write(&self, w: &mut BitWriter) {
        write_wire(&PaddedFlag(matches!(self, Self::New(_))), w);
        match self {
            Self::New(new) => {
                write_wire(&new.names, w);
                write_fields(&new.rules, w);
            }
            Self::Load { path, backup } => {
                w.write_string(path);
                write_wire(&PaddedFlag(backup.is_some()), w);
                if let Some(index) = backup {
                    w.write_u32(*index);
                }
            }
        }
    }

    /// Reads a message.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        if read_wire::<PaddedFlag>(r)?.0 {
            return Ok(Self::New(Box::new(NewCampaign {
                names: read_wire(r)?,
                rules: read_fields(r)?,
            })));
        }
        let path = r.read_string()?;
        let backup = if read_wire::<PaddedFlag>(r)?.0 {
            Some(r.read_u32()?)
        } else {
            None
        };
        Ok(Self::Load { path, backup })
    }
}

wire_struct! {
    /// A client asks for the backups of a save (`RequestBackupIndices`).
    pub struct BackupRequest {
        /// The save's path as the server has told it.
        pub path: String,
    }
}

number_enum! {
    /// Where the crew was when a backup was made.
    pub enum LevelKind {
        /// On the way.
        Connection = 1,
        /// At a location.
        Outpost = 2,
    }
}

net_struct! {
    /// An older state of a save.
    pub struct BackupEntry {
        /// Its number.
        pub index: u32,
        /// The text key of the location's name.
        pub location: String,
        /// Which of the location type's name formats goes with it (-1: none).
        pub name_format: i32,
        /// The location's type.
        pub location_type: String,
        /// Where the next round begins.
        pub level: LevelKind,
        /// When it was made.
        pub date: Date,
    }
}

/// The backups of a save (`SendBackupIndices`).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BackupList {
    /// The save's path.
    pub path: String,
    /// Its backups.
    pub backups: Vec<BackupEntry>,
}

impl BackupList {
    /// Writes the message.
    pub fn write(&self, w: &mut BitWriter) {
        w.write_string(&self.path);
        write_fields(&self.backups, w);
    }

    /// Reads a message.
    pub fn read(r: &mut BitReader) -> NetResult<Self> {
        Ok(Self {
            path: r.read_string()?,
            backups: read_fields(r)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::campaign::fields::testing::{bytes_of, round_trip};

    fn written(write: impl FnOnce(&mut BitWriter)) -> Vec<u8> {
        let mut w = BitWriter::new();
        write(&mut w);
        w.finish()
    }

    #[test]
    fn dates_are_ticks_with_a_zone() {
        let date = Date::from_unix(1_700_000_000);
        assert_eq!(date.unix(), 1_700_000_000);
        assert_eq!(date.ticks, 638_355_968_000_000_000);
        // Two hours ahead of UTC the same clock shows an earlier moment.
        let ahead = Date { zone: 120, ..date };
        assert_eq!(ahead.unix(), 1_700_000_000 - 7200);
        round_trip(&ahead);
        round_trip(&Date { zone: -720, ..date });
        let one = Date {
            ticks: 0x0102_0304_0506_0708,
            zone: -1,
        };
        assert_eq!(bytes_of(&one), [0x80, 8, 7, 6, 5, 4, 3, 2, 1, 0xFF, 0xFF]);
        for wrong in [
            Date { ticks: -1, zone: 0 },
            Date {
                ticks: LAST_TICK + 1,
                zone: 0,
            },
            Date { zone: 841, ..date },
        ] {
            let bytes = bytes_of(&wrong);
            assert!(read_fields::<Date>(&mut BitReader::new(&bytes)).is_err());
        }
    }

    #[test]
    fn the_list_of_saves() {
        let list = SaveList(vec![
            SaveEntry {
                path: "p".to_owned(),
                date: None,
                submarine: "s".to_owned(),
                respawn: RespawnKind::BetweenRounds,
                packages: vec!["V".to_owned()],
                color: Some([1, 2, 3]),
            },
            SaveEntry {
                date: Some(Date::from_unix(0)),
                ..SaveEntry::default()
            },
        ]);
        let bytes = written(|w| list.write(w));
        assert_eq!(
            bytes[..13],
            [
                2,
                // No date 0, respawn 2 as 01, one package in 16 bits as 1000…, a colour 1.
                0b0000_1100,
                0,
                0b1010_0000,
                1,
                b'p',
                1,
                b's',
                1,
                b'V',
                1,
                2,
                3
            ]
        );
        let mut r = BitReader::new(&bytes);
        assert_eq!(SaveList::read(&mut r).as_ref(), Ok(&list));
        assert_eq!(r.bits_remaining(), 0);
        // Three saves announced, none there.
        assert!(SaveList::read(&mut BitReader::new(&[3])).is_err());
    }

    #[test]
    fn a_new_campaign() {
        let rules = CampaignRules {
            radiation: true,
            missions: MissionLimit(3),
            hostility: Hostility::Hellish,
            start_items: "easy".to_owned(),
            start_money: Degree::High,
            crew_vitality: 1.0,
            husk_warning: true,
            patdowns: Patdowns::Low,
            ..CampaignRules::default()
        };
        let bytes = bytes_of(&rules);
        // 1; 3 missions as 2 in four bits: 0100; hostility 11; then 01, 1, 10.
        assert_eq!(bytes[..2], [0b0110_0101, 0b1000_1110]);
        assert_eq!(bytes[2..7], [4, b'e', b'a', b's', b'y']);
        assert_eq!(bytes.len(), 7 + 9 * 4);
        round_trip(&rules);
        let setup = CampaignSetup::New(Box::new(NewCampaign {
            names: NewCampaignNames {
                save: "a".to_owned(),
                seed: "b".to_owned(),
                submarine: "c".to_owned(),
                hash: "d".to_owned(),
            },
            rules,
        }));
        let bytes = written(|w| setup.write(w));
        assert_eq!(bytes[..9], [1, 1, b'a', 1, b'b', 1, b'c', 1, b'd']);
        assert_eq!(CampaignSetup::read(&mut BitReader::new(&bytes)), Ok(setup));
        // Eleven missions: 10 in four bits.
        let bytes = [0b0001_0100, 0x80, 0];
        assert!(read_fields::<CampaignRules>(&mut BitReader::new(&bytes)).is_err());
    }

    #[test]
    fn a_saved_campaign() {
        for (backup, expected) in [
            (None, vec![0, 1, b'x', 0]),
            (Some(0x0102), vec![0, 1, b'x', 1, 2, 1, 0, 0]),
        ] {
            let setup = CampaignSetup::Load {
                path: "x".to_owned(),
                backup,
            };
            let bytes = written(|w| setup.write(w));
            assert_eq!(bytes, expected);
            assert_eq!(CampaignSetup::read(&mut BitReader::new(&bytes)), Ok(setup));
        }
        assert!(CampaignSetup::read(&mut BitReader::new(&[0, 1, b'x', 1, 2])).is_err());
    }

    #[test]
    fn the_list_of_backups() {
        let list = BackupList {
            path: "x".to_owned(),
            backups: vec![BackupEntry {
                index: 2,
                location: "l".to_owned(),
                name_format: -1,
                location_type: "t".to_owned(),
                level: LevelKind::Outpost,
                date: Date { ticks: 1, zone: 0 },
            }],
        };
        let bytes = written(|w| list.write(w));
        let mut expected = vec![1, b'x'];
        // One backup in 16 bits, the kind of level in the 17th.
        expected.extend([1, 0, 0b1000_0100]);
        expected.extend([2, 0, 0, 0, 1, b'l', 0xFF, 0xFF, 0xFF, 0xFF, 1, b't']);
        expected.extend([1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(bytes, expected);
        let mut r = BitReader::new(&bytes);
        assert_eq!(BackupList::read(&mut r), Ok(list));
        assert_eq!(r.bits_remaining(), 0);
        let request = BackupRequest {
            path: "x".to_owned(),
        };
        assert_eq!(crate::campaign::testing::bytes_of(&request), [1, b'x']);
        crate::campaign::testing::round_trip(&request);
    }
}
