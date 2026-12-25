// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Peer-layer packet structures shared by every transport.
//!
//! Rules: `docs/specs/net-serialize.md`. Source:
//! `.../Networking/Primitives/NetworkPeerStructs.cs`.

use crate::error::NetResult;
use crate::headers::{ConnectionInitialization, DeliveryMethod, PacketHeader};
use crate::netstruct::{NetRead, NetSerialize, NetWrite};

/// The header every peer packet begins with (`PeerPacketHeaders`): the delivery method, the
/// packet flags, and — during the handshake — the current initialization step. A
/// `[NetworkSerialize]` struct, so the whole thing is bit-field bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeerPacketHeaders {
    /// How this packet is delivered.
    pub delivery_method: DeliveryMethod,
    /// Packet flags.
    pub packet_header: PacketHeader,
    /// The handshake step, if this packet is one.
    pub initialization: Option<ConnectionInitialization>,
}

impl NetSerialize for PeerPacketHeaders {
    fn net_write(&self, w: &mut NetWrite) {
        w.write_enum(self.delivery_method);
        w.write_enum(self.packet_header);
        w.write_option(self.initialization, |w, v| w.write_enum(v));
    }

    fn net_read(r: &mut NetRead) -> NetResult<Self> {
        Ok(Self {
            delivery_method: r.read_enum()?,
            packet_header: r.read_enum()?,
            initialization: r.read_option(|r| r.read_enum())?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::netstruct::{from_bytes, to_bytes};

    #[test]
    fn all_zero_header_is_two_bytes_with_the_end_marker() {
        let h = PeerPacketHeaders {
            delivery_method: DeliveryMethod::Unreliable,
            packet_header: PacketHeader::NONE,
            initialization: None,
        };
        // 1 (delivery) + 7 (packet header) + 1 (option-absent) = 9 bits = 2 payload bytes, all
        // zero; the end marker goes on the last byte.
        assert_eq!(to_bytes(&h), vec![0x00, 0x80]);
    }

    #[test]
    fn headers_round_trip_over_combinations() {
        let deliveries = [DeliveryMethod::Unreliable, DeliveryMethod::Reliable];
        let headers = [
            PacketHeader::NONE,
            PacketHeader::IS_COMPRESSED,
            PacketHeader::IS_CONNECTION_INITIALIZATION_STEP
                | PacketHeader::IS_SERVER_MESSAGE
                | PacketHeader::IS_DATA_FRAGMENT,
            PacketHeader::IS_DOS_PROTECTION_MESSAGE,
        ];
        let inits = [
            None,
            Some(ConnectionInitialization::Success),
            Some(ConnectionInitialization::AuthInfoAndVersion),
            Some(ConnectionInitialization::ContentPackageOrder),
            Some(ConnectionInitialization::Password),
            Some(ConnectionInitialization::ConnectionStarted),
        ];
        for &delivery_method in &deliveries {
            for &packet_header in &headers {
                for &initialization in &inits {
                    let h = PeerPacketHeaders {
                        delivery_method,
                        packet_header,
                        initialization,
                    };
                    let bytes = to_bytes(&h);
                    let got: PeerPacketHeaders = from_bytes(&bytes).unwrap();
                    assert_eq!(got, h, "round trip of {h:?}");
                }
            }
        }
    }

    #[test]
    fn a_bad_initialization_value_is_malformed() {
        // Build a header whose Option is present with the raw value 7 (no such step).
        // Bit field order: delivery (1 bit), packet header (7 bits), option-present (1 bit),
        // then the ConnectionInitialization (3 bits) = 7.
        let mut bits = crate::netstruct::BitFieldWriter::new();
        bits.write_integer(0, 0, 1); // Unreliable
        bits.write_integer(0, 0, 0x40); // header None
        bits.write_bool(true); // option present
        bits.write_integer(7, 0, 4); // invalid step
        let mut out = crate::bitstream::BitWriter::new();
        bits.flush_to(&mut out);
        let bytes = out.finish();
        assert!(from_bytes::<PeerPacketHeaders>(&bytes).is_err());
    }
}
