// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The protocol's fixed header, segment and transport enums.
//!
//! Rules: `docs/specs/net-serialize.md` ("Header / segment enums"). `ClientPacketHeader` and
//! `ServerPacketHeader` are written as a plain byte at the start of a message. `ClientNetSegment`,
//! `ServerNetSegment`, `DeliveryMethod`, `ConnectionInitialization`, `PacketHeader` and
//! `DisconnectReason` go into the bit field of a `[NetworkSerialize]` struct as ranged integers
//! over their value range (the net segments as the identifier of a `Segment<T>`).

use crate::error::{NetError, NetResult};
use crate::netstruct::NetEnum;

const fn arr_min(a: &[i32]) -> i32 {
    let mut m = a[0];
    let mut i = 1;
    while i < a.len() {
        if a[i] < m {
            m = a[i];
        }
        i += 1;
    }
    m
}

const fn arr_max(a: &[i32]) -> i32 {
    let mut m = a[0];
    let mut i = 1;
    while i < a.len() {
        if a[i] > m {
            m = a[i];
        }
        i += 1;
    }
    m
}

/// Defines a protocol enum whose wire form is a single byte.
macro_rules! u8_enum {
    ($(#[$m:meta])* $vis:vis enum $name:ident { $($variant:ident = $val:expr),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[repr(u8)]
        $vis enum $name { $($variant = $val),+ }

        impl $name {
            /// The protocol byte for this value.
            #[must_use]
            pub fn to_u8(self) -> u8 { self as u8 }

            /// The value for a protocol byte, or `Malformed` if unknown.
            pub fn from_u8(value: u8) -> NetResult<Self> {
                match value {
                    $($val => Ok(Self::$variant),)+
                    _ => Err(NetError::Malformed(
                        format!(concat!(stringify!($name), " byte {} out of range"), value))),
                }
            }
        }
    };
}

/// Defines a protocol enum carried in the bit field as a ranged integer over its value range.
macro_rules! ranged_enum {
    ($(#[$m:meta])* $vis:vis enum $name:ident { $($variant:ident = $val:expr),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[repr(i32)]
        $vis enum $name { $($variant = $val),+ }

        impl NetEnum for $name {
            const MIN: i32 = arr_min(&[$($val),+]);
            const MAX: i32 = arr_max(&[$($val),+]);
            fn to_i32(self) -> i32 { self as i32 }
            fn from_i32(value: i32) -> Option<Self> {
                match value {
                    $($val => Some(Self::$variant),)+
                    _ => None,
                }
            }
        }
    };
}

u8_enum! {
    /// First byte of a client→server game message (`ClientPacketHeader`).
    #[allow(missing_docs)] // The names are the protocol's.
    pub enum ClientPacketHeader {
        UpdateLobby = 0,
        UpdateIngame = 1,
        ServerSettings = 2,
        ServerSettingsPerks = 3,
        CampaignSetupInfo = 4,
        FileRequest = 5,
        Voice = 6,
        PingResponse = 7,
        ResponseCancelStartgame = 8,
        ResponseStartgame = 9,
        ServerCommand = 10,
        EndroundSelf = 11,
        EventmanagerResponse = 12,
        RequestStartgamefinalize = 13,
        UpdateCharacterinfo = 14,
        Error = 15,
        Crew = 16,
        Medical = 17,
        TransferMoney = 18,
        RewardDistribution = 19,
        ResetRewardDistribution = 20,
        Circuitbox = 21,
        ReadyCheck = 22,
        ReadyToSpawn = 23,
        Takeoverbot = 24,
        ToggleReserveBench = 25,
        RequestBackupIndices = 26,
        PluginSettings = 27,
        PluginCustom = 28,
    }
}

u8_enum! {
    /// First byte of a server→client game message (`ServerPacketHeader`).
    #[allow(missing_docs)] // The names are the protocol's.
    pub enum ServerPacketHeader {
        AuthResponse = 0,
        AuthFailure = 1,
        UpdateLobby = 2,
        UpdateIngame = 3,
        Permissions = 4,
        Achievement = 5,
        AchievementStat = 6,
        DebugValues = 7,
        CampaignSetupInfo = 8,
        FileTransfer = 9,
        Voice = 10,
        VoiceAmplitudeDebug = 11,
        PingRequest = 12,
        ClientPings = 13,
        QueryStartgame = 14,
        WarnStartgame = 15,
        CancelStartgame = 16,
        Startgame = 17,
        Startgamefinalize = 18,
        Endgame = 19,
        Mission = 20,
        Eventaction = 21,
        TraitorMessage = 22,
        Crew = 23,
        Medical = 24,
        Circuitbox = 25,
        Money = 26,
        ReadyCheck = 27,
        Unlockrecipe = 28,
        Stores = 29,
        StoreChangesRejected = 30,
        SendBackupIndices = 31,
        PluginSettings = 32,
        PluginCustom = 33,
    }
}

ranged_enum! {
    /// A segment within a client→server in-game update (`ClientNetSegment`). It appears as the
    /// identifier of a `Segment<ClientNetSegment>` in a segment table, so it is a ranged enum in
    /// the bit field, not a plain byte.
    #[allow(missing_docs)] // The names are the protocol's.
    pub enum ClientNetSegment {
        SyncIds = 0,
        ChatMessage = 1,
        Vote = 2,
        CharacterInput = 3,
        EntityState = 4,
        SpectatingPos = 5,
    }
}

ranged_enum! {
    /// A segment within a server→client in-game update (`ServerNetSegment`). A ranged enum in the
    /// bit field (the identifier of a `Segment<ServerNetSegment>`), not a plain byte.
    #[allow(missing_docs)] // The names are the protocol's.
    pub enum ServerNetSegment {
        SyncIds = 0,
        ChatMessage = 1,
        Vote = 2,
        ClientList = 3,
        EntityPosition = 4,
        EntityEvent = 5,
        EntityEventInitial = 6,
    }
}

ranged_enum! {
    /// Lidgren delivery method carried in a peer packet header.
    #[allow(missing_docs)] // The names are the protocol's.
    pub enum DeliveryMethod {
        Unreliable = 0,
        Reliable = 1,
    }
}

ranged_enum! {
    /// Step of the connection-initialization handshake.
    #[allow(missing_docs)] // The names are the protocol's.
    pub enum ConnectionInitialization {
        Success = 0,
        AuthInfoAndVersion = 1,
        ContentPackageOrder = 2,
        Password = 3,
        ConnectionStarted = 4,
    }
}

ranged_enum! {
    /// Why a connection ended (`DisconnectReason`).
    #[allow(missing_docs)] // The names are the protocol's.
    pub enum DisconnectReason {
        Unknown = 0,
        Disconnected = 1,
        Banned = 2,
        Kicked = 3,
        ServerShutdown = 4,
        ServerCrashed = 5,
        ServerFull = 6,
        AuthenticationRequired = 7,
        AuthenticationFailed = 8,
        DlcAuthenticationFailed = 9,
        SessionTaken = 10,
        TooManyFailedLogins = 11,
        InvalidName = 12,
        NameTaken = 13,
        InvalidVersion = 14,
        SteamP2PError = 15,
        MalformedData = 16,
        Timeout = 17,
        ExcessiveDesyncOldEvent = 18,
        ExcessiveDesyncRemovedEvent = 19,
        SyncTimeout = 20,
        SteamP2PTimeOut = 21,
    }
}

impl DisconnectReason {
    /// The reason's name exactly as the original's `DisconnectReason.ToString()` produces it (used
    /// in the Lidgren disconnect string). Note `DLCAuthenticationFailed` keeps the original's
    /// capitalisation.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Unknown => "Unknown",
            Self::Disconnected => "Disconnected",
            Self::Banned => "Banned",
            Self::Kicked => "Kicked",
            Self::ServerShutdown => "ServerShutdown",
            Self::ServerCrashed => "ServerCrashed",
            Self::ServerFull => "ServerFull",
            Self::AuthenticationRequired => "AuthenticationRequired",
            Self::AuthenticationFailed => "AuthenticationFailed",
            Self::DlcAuthenticationFailed => "DLCAuthenticationFailed",
            Self::SessionTaken => "SessionTaken",
            Self::TooManyFailedLogins => "TooManyFailedLogins",
            Self::InvalidName => "InvalidName",
            Self::NameTaken => "NameTaken",
            Self::InvalidVersion => "InvalidVersion",
            Self::SteamP2PError => "SteamP2PError",
            Self::MalformedData => "MalformedData",
            Self::Timeout => "Timeout",
            Self::ExcessiveDesyncOldEvent => "ExcessiveDesyncOldEvent",
            Self::ExcessiveDesyncRemovedEvent => "ExcessiveDesyncRemovedEvent",
            Self::SyncTimeout => "SyncTimeout",
            Self::SteamP2PTimeOut => "SteamP2PTimeOut",
        }
    }

    /// The reason for a name as produced by [`DisconnectReason::name`], or `None` if unknown.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        (0..=21)
            .filter_map(<Self as NetEnum>::from_i32)
            .find(|r| r.name() == name)
    }
}

/// Flags in a peer packet header (`PacketHeader`, `[Flags]`). Carried in the bit field as a
/// ranged integer over 0..=64 (the greatest single flag), so the raw value round-trips.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct PacketHeader(pub u32);

impl PacketHeader {
    /// No flags.
    pub const NONE: Self = Self(0x0);
    /// The payload is DEFLATE-compressed.
    pub const IS_COMPRESSED: Self = Self(0x1);
    /// The message is a connection-initialization step.
    pub const IS_CONNECTION_INITIALIZATION_STEP: Self = Self(0x2);
    /// The message is a disconnect notice (P2P).
    pub const IS_DISCONNECT_MESSAGE: Self = Self(0x4);
    /// The message comes from the server (P2P).
    pub const IS_SERVER_MESSAGE: Self = Self(0x8);
    /// A heartbeat (P2P).
    pub const IS_HEARTBEAT_MESSAGE: Self = Self(0x10);
    /// One fragment of a fragmented message (P2P).
    pub const IS_DATA_FRAGMENT: Self = Self(0x20);
    /// A denial-of-service protection message (P2P).
    pub const IS_DOS_PROTECTION_MESSAGE: Self = Self(0x40);

    /// The greatest single flag value (used for the bit-field range).
    const MAX_FLAG: i32 = 0x40;

    /// True if every bit of `flag` is set.
    #[must_use]
    pub fn contains(self, flag: Self) -> bool {
        self.0 & flag.0 == flag.0
    }

    /// This header with `flag` added.
    #[must_use]
    pub fn with(self, flag: Self) -> Self {
        Self(self.0 | flag.0)
    }

    /// The payload is compressed.
    #[must_use]
    pub fn is_compressed(self) -> bool {
        self.contains(Self::IS_COMPRESSED)
    }

    /// This is a connection-initialization step.
    #[must_use]
    pub fn is_connection_initialization_step(self) -> bool {
        self.contains(Self::IS_CONNECTION_INITIALIZATION_STEP)
    }
}

impl std::ops::BitOr for PacketHeader {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Self(self.0 | rhs.0)
    }
}

impl NetEnum for PacketHeader {
    const MIN: i32 = 0;
    const MAX: i32 = Self::MAX_FLAG;
    fn to_i32(self) -> i32 {
        self.0 as i32
    }
    fn from_i32(value: i32) -> Option<Self> {
        Some(Self(value as u32))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packet_header_bytes_round_trip() {
        for b in 0u8..=28 {
            assert_eq!(ClientPacketHeader::from_u8(b).unwrap().to_u8(), b);
        }
        for b in 0u8..=33 {
            assert_eq!(ServerPacketHeader::from_u8(b).unwrap().to_u8(), b);
        }
        assert!(ClientPacketHeader::from_u8(29).is_err());
        assert!(ServerPacketHeader::from_u8(34).is_err());
    }

    #[test]
    fn ranged_enum_ranges() {
        assert_eq!((DeliveryMethod::MIN, DeliveryMethod::MAX), (0, 1));
        assert_eq!(
            (ConnectionInitialization::MIN, ConnectionInitialization::MAX),
            (0, 4)
        );
        assert_eq!((DisconnectReason::MIN, DisconnectReason::MAX), (0, 21));
        assert_eq!((PacketHeader::MIN, PacketHeader::MAX), (0, 0x40));
    }

    #[test]
    fn ranged_enum_values_map_back() {
        assert_eq!(DeliveryMethod::from_i32(1), Some(DeliveryMethod::Reliable));
        assert_eq!(DeliveryMethod::from_i32(2), None);
        assert_eq!(
            ConnectionInitialization::from_i32(0),
            Some(ConnectionInitialization::Success)
        );
        assert_eq!(ConnectionInitialization::from_i32(7), None);
        assert_eq!(
            DisconnectReason::from_i32(21),
            Some(DisconnectReason::SteamP2PTimeOut)
        );
    }

    #[test]
    fn packet_header_flags() {
        let h = PacketHeader::IS_COMPRESSED | PacketHeader::IS_SERVER_MESSAGE;
        assert!(h.is_compressed());
        assert!(h.contains(PacketHeader::IS_SERVER_MESSAGE));
        assert!(!h.contains(PacketHeader::IS_HEARTBEAT_MESSAGE));
        assert_eq!(PacketHeader::from_i32(h.to_i32()), Some(h));
    }
}
