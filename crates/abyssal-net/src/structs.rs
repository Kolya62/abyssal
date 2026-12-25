// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The connection-handshake `[NetworkSerialize]` structs exchanged between a client and a server
//! during initialization.
//!
//! Rules: `docs/specs/net-connection.md`. Source:
//! `.../Networking/Primitives/NetworkPeerStructs.cs`, `.../Primitives/Auth/AuthenticationTicket.cs`.
//!
//! Field order equals the original's declaration order; the `[NetworkSerialize]` layout
//! (`[bit-field][main]`, nested structs sharing one bit field, arrays length-prefixed in the bit
//! field) is in [`crate::netstruct`]. `AccountId` and `Identifier` serialize as their string
//! representation, so they are plain `String`s here.

use crate::bitstream::BitReader;
use crate::error::NetResult;
use crate::headers::DisconnectReason;
use crate::netstruct::{NetEnum, NetRead, NetSerialize, NetWrite};

/// `ArrayMaxSize = ushort.MaxValue`, used by byte and package arrays in the handshake.
pub const ARRAY_MAX_U16: i32 = u16::MAX as i32;
/// `ArrayMaxSize = byte.MaxValue`, used by the password array.
pub const ARRAY_MAX_U8: i32 = u8::MAX as i32;

/// Serializes a `PeerPacketMessage`: a byte buffer length-prefixed in the bit field
/// (`ArrayMaxSize = ushort.MaxValue`), then the bytes in the main message.
#[must_use]
pub fn write_peer_message(buffer: &[u8]) -> Vec<u8> {
    let mut w = NetWrite::new();
    w.write_array_len(buffer.len(), ARRAY_MAX_U16);
    w.write_bytes(buffer);
    w.finish()
}

/// Reads a `PeerPacketMessage` body (the length-prefixed byte buffer) from `r`.
pub fn read_peer_message(r: &mut BitReader) -> NetResult<Vec<u8>> {
    let mut nr = NetRead::begin(r)?;
    let len = nr.read_array_len(ARRAY_MAX_U16)?;
    nr.read_bytes(len)
}

/// Which authenticator produced an [`AuthenticationTicket`]. A ranged enum over its single value,
/// so it occupies zero bits in the bit field (its range is empty), matching the original.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(i32)]
#[allow(missing_docs)] // The names are the protocol's.
pub enum AuthenticationTicketKind {
    SteamAuthTicketForSteamHost = 0,
}

impl NetEnum for AuthenticationTicketKind {
    const MIN: i32 = 0;
    const MAX: i32 = 0;
    fn to_i32(self) -> i32 {
        self as i32
    }
    fn from_i32(value: i32) -> Option<Self> {
        match value {
            0 => Some(Self::SteamAuthTicketForSteamHost),
            _ => None,
        }
    }
}

/// An authentication ticket: the authenticator kind and its opaque bytes (whatever the Steam
/// library produced, prefixed with the caller's Steam id). A nested `[NetworkSerialize]` struct.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthenticationTicket {
    /// The authenticator that produced `data`.
    pub kind: AuthenticationTicketKind,
    /// The opaque ticket bytes (`ArrayMaxSize = ushort.MaxValue`).
    pub data: Vec<u8>,
}

impl NetSerialize for AuthenticationTicket {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_enum(self.kind);
        w.write_array_len(self.data.len(), ARRAY_MAX_U16);
        w.write_bytes(&self.data);
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        let kind = r.read_enum()?;
        let len = r.read_array_len(ARRAY_MAX_U16)?;
        let data = r.read_bytes(len)?;
        Ok(Self { kind, data })
    }
}

/// `ClientAuthTicketAndVersionPacket`: the first thing a client sends, carrying its name, optional
/// Steam owner key / account id / auth ticket, game version and language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientAuthTicketAndVersion {
    /// The player's chosen name.
    pub name: String,
    /// The owner key when this client is the host's own child process.
    pub owner_key: Option<i32>,
    /// The client's account id as a string (`AccountId.StringRepresentation`), if any.
    pub account_id: Option<String>,
    /// The Steam auth ticket, absent when connecting without authentication.
    pub auth_ticket: Option<AuthenticationTicket>,
    /// The client's game version, e.g. `"1.15.41.0"`.
    pub game_version: String,
    /// The client's language identifier (`Identifier`, a lowercased string).
    pub language: String,
}

impl NetSerialize for ClientAuthTicketAndVersion {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_string(&self.name);
        w.write_option(self.owner_key, |w, v| w.write_i32(v));
        w.write_option(self.account_id.as_deref(), |w, v| w.write_string(v));
        w.write_option(self.auth_ticket.as_ref(), |w, v| v.net_write(w));
        w.write_string(&self.game_version);
        w.write_string(&self.language);
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            name: r.read_string()?,
            owner_key: r.read_option(|r| r.read_i32())?,
            account_id: r.read_option(|r| r.read_string())?,
            auth_ticket: r.read_option(AuthenticationTicket::net_read)?,
            game_version: r.read_string()?,
            language: r.read_string()?,
        })
    }
}

/// One content package the server has enabled (`ServerContentPackage`). The client checks these
/// against its own installed packages.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServerContentPackage {
    /// Package name.
    pub name: String,
    /// Package mod version.
    pub version: String,
    /// The package hash (`ArrayMaxSize = ushort.MaxValue`).
    pub hash_bytes: Vec<u8>,
    /// Workshop/UGC id, empty when local.
    pub ugc_id: String,
    /// Install time minus a reference time, in seconds.
    pub install_time_diff_secs: u32,
    /// Whether the package is required (not just submarines).
    pub is_mandatory: bool,
    /// Whether the client may download it from the server.
    pub can_be_downloaded: bool,
    /// The Steam DLC app id, empty when none.
    pub steam_app_id: String,
    /// Whether this is the vanilla core package.
    pub is_vanilla: bool,
}

impl NetSerialize for ServerContentPackage {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_string(&self.name);
        w.write_string(&self.version);
        w.write_array_len(self.hash_bytes.len(), ARRAY_MAX_U16);
        w.write_bytes(&self.hash_bytes);
        w.write_string(&self.ugc_id);
        w.write_u32(self.install_time_diff_secs);
        w.write_bool(self.is_mandatory);
        w.write_bool(self.can_be_downloaded);
        w.write_string(&self.steam_app_id);
        w.write_bool(self.is_vanilla);
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        let name = r.read_string()?;
        let version = r.read_string()?;
        let hash_len = r.read_array_len(ARRAY_MAX_U16)?;
        let hash_bytes = r.read_bytes(hash_len)?;
        let ugc_id = r.read_string()?;
        let install_time_diff_secs = r.read_u32()?;
        let is_mandatory = r.read_bool()?;
        let can_be_downloaded = r.read_bool()?;
        let steam_app_id = r.read_string()?;
        let is_vanilla = r.read_bool()?;
        Ok(Self {
            name,
            version,
            hash_bytes,
            ugc_id,
            install_time_diff_secs,
            is_mandatory,
            can_be_downloaded,
            steam_app_id,
            is_vanilla,
        })
    }
}

/// `ServerPeerContentPackageOrderPacket`: the server's name and the ordered list of enabled
/// content packages, sent during the `ContentPackageOrder` handshake step.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServerPeerContentPackageOrder {
    /// The server's display name.
    pub server_name: String,
    /// The server's enabled content packages, in load order.
    pub content_packages: Vec<ServerContentPackage>,
    /// Whether clients may download missing mods from the server.
    pub allow_mod_downloads: bool,
}

impl NetSerialize for ServerPeerContentPackageOrder {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_string(&self.server_name);
        w.write_array_len(self.content_packages.len(), ARRAY_MAX_U16);
        for cp in &self.content_packages {
            cp.net_write(w);
        }
        w.write_bool(self.allow_mod_downloads);
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        let server_name = r.read_string()?;
        let count = r.read_array_len(ARRAY_MAX_U16)?;
        let mut content_packages = Vec::with_capacity(count.min(1024));
        for _ in 0..count {
            content_packages.push(ServerContentPackage::net_read(r)?);
        }
        let allow_mod_downloads = r.read_bool()?;
        Ok(Self {
            server_name,
            content_packages,
            allow_mod_downloads,
        })
    }
}

/// `ClientPeerPasswordPacket`: the salted password the client sends in the `Password` step.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClientPeerPassword {
    /// The salted password bytes (`ArrayMaxSize = byte.MaxValue`).
    pub password: Vec<u8>,
}

impl NetSerialize for ClientPeerPassword {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_array_len(self.password.len(), ARRAY_MAX_U8);
        w.write_bytes(&self.password);
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        let len = r.read_array_len(ARRAY_MAX_U8)?;
        let password = r.read_bytes(len)?;
        Ok(Self { password })
    }
}

/// `ServerPeerPasswordPacket`: the salt (and retries left) the server sends in the `Password` step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ServerPeerPassword {
    /// The salt to hash the password with.
    pub salt: Option<i32>,
    /// How many wrong attempts the client has already made.
    pub retries_left: Option<i32>,
}

impl NetSerialize for ServerPeerPassword {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_option(self.salt, |w, v| w.write_i32(v));
        w.write_option(self.retries_left, |w, v| w.write_i32(v));
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            salt: r.read_option(|r| r.read_i32())?,
            retries_left: r.read_option(|r| r.read_i32())?,
        })
    }
}

/// `PeerDisconnectPacket`: why a connection ended, plus free-form extra text (a ban reason, an
/// invalid version string, …).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeerDisconnect {
    /// The machine-readable reason.
    pub reason: DisconnectReason,
    /// Human-readable detail, empty when there is none.
    pub additional_information: String,
}

/// The separator in the Lidgren disconnect string (`NetworkMagicStrings.LidgrenDisconnectSeparator`).
const LIDGREN_DISCONNECT_SEPARATOR: &str = "}Separator[";

impl PeerDisconnect {
    /// A disconnect with a reason and no extra information.
    #[must_use]
    pub fn with_reason(reason: DisconnectReason) -> Self {
        Self {
            reason,
            additional_information: String::new(),
        }
    }

    /// Encodes this packet as the string Lidgren carries in its disconnect message
    /// (`ToLidgrenStringRepresentation`): `<ReasonName>}Separator[<base64(additionalInfo)>`.
    #[must_use]
    pub fn to_lidgren_string(&self) -> String {
        use base64::Engine as _;
        let info = base64::engine::general_purpose::STANDARD
            .encode(self.additional_information.as_bytes());
        format!(
            "{}{}{}",
            self.reason.name(),
            LIDGREN_DISCONNECT_SEPARATOR,
            info
        )
    }

    /// Decodes a Lidgren disconnect string (`FromLidgrenStringRepresentation`). Lidgren's own
    /// hardcoded failure strings map to [`DisconnectReason::Timeout`]; anything unrecognised
    /// becomes [`DisconnectReason::Unknown`].
    #[must_use]
    pub fn from_lidgren_string(s: &str) -> Self {
        use base64::Engine as _;

        match s {
            "Failed to establish connection - no response from remote host"
            | "Connection timed out"
            | "Reconnecting" => return Self::with_reason(DisconnectReason::Timeout),
            _ => {}
        }

        let parts: Vec<&str> = s.split(LIDGREN_DISCONNECT_SEPARATOR).collect();
        if parts.len() == 2
            && let Some(reason) = DisconnectReason::from_name(parts[0])
        {
            let info = base64::engine::general_purpose::STANDARD
                .decode(parts[1])
                .ok()
                .and_then(|b| String::from_utf8(b).ok())
                .unwrap_or_default();
            return Self {
                reason,
                additional_information: info,
            };
        }
        Self::with_reason(DisconnectReason::Unknown)
    }
}

/// Salts and hashes a password as the original does (`ServerSettings.SaltPassword`): interleave
/// each password byte with one byte of the salt (little-endian, cycling every four bytes), then
/// SHA-256 the result. Used to compare a client's `ClientPeerPassword` against the server's.
#[must_use]
pub fn salt_password(password: &[u8], salt: i32) -> Vec<u8> {
    use sha2::{Digest, Sha256};
    let salt = salt as u32;
    let mut salted = Vec::with_capacity(password.len() * 2);
    for (i, &b) in password.iter().enumerate() {
        salted.push(b);
        salted.push(((salt >> (8 * (i % 4))) & 0xff) as u8);
    }
    Sha256::digest(&salted).to_vec()
}

impl NetSerialize for PeerDisconnect {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_enum(self.reason);
        w.write_string(&self.additional_information);
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            reason: r.read_enum()?,
            additional_information: r.read_string()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::netstruct::{from_bytes, to_bytes};

    #[test]
    fn auth_packet_without_steam_round_trips() {
        let packet = ClientAuthTicketAndVersion {
            name: "Diver".to_owned(),
            owner_key: None,
            account_id: None,
            auth_ticket: None,
            game_version: "1.15.41.0".to_owned(),
            language: "english".to_owned(),
        };
        let bytes = to_bytes(&packet);
        let back: ClientAuthTicketAndVersion = from_bytes(&bytes).unwrap();
        assert_eq!(back, packet);
    }

    #[test]
    fn auth_packet_with_steam_ticket_round_trips() {
        let packet = ClientAuthTicketAndVersion {
            name: "Diver".to_owned(),
            owner_key: Some(42),
            account_id: Some("STEAM_0:1:12345".to_owned()),
            auth_ticket: Some(AuthenticationTicket {
                kind: AuthenticationTicketKind::SteamAuthTicketForSteamHost,
                data: vec![0xDE, 0xAD, 0xBE, 0xEF, 0x00, 0x7F],
            }),
            game_version: "1.15.41.0".to_owned(),
            language: "russian".to_owned(),
        };
        let bytes = to_bytes(&packet);
        let back: ClientAuthTicketAndVersion = from_bytes(&bytes).unwrap();
        assert_eq!(back, packet);
    }

    #[test]
    fn content_package_order_round_trips() {
        let order = ServerPeerContentPackageOrder {
            server_name: "Test Server".to_owned(),
            content_packages: vec![
                ServerContentPackage {
                    name: "Vanilla".to_owned(),
                    version: "1.15.41.0".to_owned(),
                    hash_bytes: vec![1, 2, 3, 4, 5, 6, 7, 8],
                    ugc_id: String::new(),
                    install_time_diff_secs: 0,
                    is_mandatory: true,
                    can_be_downloaded: false,
                    steam_app_id: String::new(),
                    is_vanilla: true,
                },
                ServerContentPackage {
                    name: "A Mod".to_owned(),
                    version: "2.1".to_owned(),
                    hash_bytes: vec![9, 8, 7],
                    ugc_id: "2532991202".to_owned(),
                    install_time_diff_secs: 1234,
                    is_mandatory: true,
                    can_be_downloaded: true,
                    steam_app_id: "602960".to_owned(),
                    is_vanilla: false,
                },
            ],
            allow_mod_downloads: true,
        };
        let bytes = to_bytes(&order);
        let back: ServerPeerContentPackageOrder = from_bytes(&bytes).unwrap();
        assert_eq!(back, order);
    }

    #[test]
    fn empty_content_package_order_round_trips() {
        let order = ServerPeerContentPackageOrder::default();
        let back: ServerPeerContentPackageOrder = from_bytes(&to_bytes(&order)).unwrap();
        assert_eq!(back, order);
    }

    #[test]
    fn password_packets_round_trip() {
        let client = ClientPeerPassword {
            password: vec![0xAA; 20],
        };
        assert_eq!(
            from_bytes::<ClientPeerPassword>(&to_bytes(&client)).unwrap(),
            client
        );

        let server = ServerPeerPassword {
            salt: Some(0x1234_5678),
            retries_left: Some(2),
        };
        assert_eq!(
            from_bytes::<ServerPeerPassword>(&to_bytes(&server)).unwrap(),
            server
        );

        let none = ServerPeerPassword::default();
        assert_eq!(
            from_bytes::<ServerPeerPassword>(&to_bytes(&none)).unwrap(),
            none
        );
    }

    #[test]
    fn disconnect_packet_round_trips() {
        let packet = PeerDisconnect {
            reason: DisconnectReason::Banned,
            additional_information: "cheating".to_owned(),
        };
        assert_eq!(
            from_bytes::<PeerDisconnect>(&to_bytes(&packet)).unwrap(),
            packet
        );
    }

    #[test]
    fn lidgren_disconnect_string_round_trips() {
        let packet = PeerDisconnect {
            reason: DisconnectReason::Kicked,
            additional_information: "spamming the chat".to_owned(),
        };
        let s = packet.to_lidgren_string();
        assert!(s.starts_with("Kicked}Separator["));
        let back = PeerDisconnect::from_lidgren_string(&s);
        assert_eq!(back, packet);
    }

    #[test]
    fn lidgren_timeout_strings_are_recognised() {
        assert_eq!(
            PeerDisconnect::from_lidgren_string("Connection timed out").reason,
            DisconnectReason::Timeout
        );
        assert_eq!(
            PeerDisconnect::from_lidgren_string("garbage").reason,
            DisconnectReason::Unknown
        );
    }

    #[test]
    fn dlc_reason_keeps_its_original_capitalisation() {
        assert_eq!(
            DisconnectReason::DlcAuthenticationFailed.name(),
            "DLCAuthenticationFailed"
        );
        assert_eq!(
            DisconnectReason::from_name("DLCAuthenticationFailed"),
            Some(DisconnectReason::DlcAuthenticationFailed)
        );
    }

    #[test]
    fn salt_password_is_deterministic_and_sized() {
        let a = salt_password(b"hunter2", 0x1234_5678);
        let b = salt_password(b"hunter2", 0x1234_5678);
        let c = salt_password(b"hunter2", 0x1234_5679);
        assert_eq!(a, b);
        assert_ne!(a, c);
        assert_eq!(a.len(), 32); // SHA-256
    }
}
