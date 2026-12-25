// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Message payload compression.
//!
//! Rules: `docs/specs/net-serialize.md` ("Compression"). The original compresses a message
//! payload with **raw DEFLATE** (no zlib or gzip header, `CompressionLevel.Fastest`) when it is
//! larger than [`consts::COMPRESSION_THRESHOLD`] bytes and the caller allows it; if the
//! compressed form is not smaller, it is sent uncompressed instead. The compressed flag travels
//! in the peer packet header ([`crate::headers::PacketHeader::IS_COMPRESSED`]), not in the
//! payload. Decompression is bounded to [`consts::MAX_DECOMPRESSED_SIZE`] so a hostile peer
//! cannot send a "decompression bomb".
//!
//! Source: `.../Networking/Primitives/Message/Message.cs` (`PrepareForSending`, the
//! `ReadOnlyMessage` decompression path).

use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;

use crate::bitstream::consts;
use crate::error::{NetError, NetResult};

/// The result of preparing a payload for sending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    /// The bytes to put on the wire.
    pub data: Vec<u8>,
    /// Whether `data` is DEFLATE-compressed (sets the packet's compressed flag).
    pub compressed: bool,
}

/// Prepares a payload for sending, matching the original's `PrepareForSending`.
///
/// When `compress_past_threshold` is true and `data` is longer than
/// [`consts::COMPRESSION_THRESHOLD`], the payload is DEFLATE-compressed; the compressed form is
/// used only if it is strictly smaller than the original (a sub/save file already compressed
/// with a better ratio stays uncompressed).
#[must_use]
pub fn prepare_for_sending(data: &[u8], compress_past_threshold: bool) -> Prepared {
    if !compress_past_threshold || data.len() <= consts::COMPRESSION_THRESHOLD {
        return Prepared {
            data: data.to_vec(),
            compressed: false,
        };
    }

    match deflate(data) {
        Ok(compressed) if compressed.len() < data.len() => Prepared {
            data: compressed,
            compressed: true,
        },
        // Compression failed or did not help: send the original bytes.
        _ => Prepared {
            data: data.to_vec(),
            compressed: false,
        },
    }
}

/// Returns the payload bytes for a received message, decompressing if `compressed`.
///
/// Decompression stops once the output would exceed [`consts::MAX_DECOMPRESSED_SIZE`], reporting
/// [`NetError::Malformed`] instead of expanding without bound.
pub fn read_incoming(data: &[u8], compressed: bool) -> NetResult<Vec<u8>> {
    if compressed {
        inflate(data)
    } else {
        Ok(data.to_vec())
    }
}

/// Raw-DEFLATE compresses `data` at the fastest level (matches `CompressionLevel.Fastest`).
fn deflate(data: &[u8]) -> NetResult<Vec<u8>> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
    encoder
        .write_all(data)
        .and_then(|()| encoder.finish())
        .map_err(|e| NetError::Malformed(format!("deflate failed: {e}")))
}

/// Raw-DEFLATE decompresses `data`, bounded to [`consts::MAX_DECOMPRESSED_SIZE`].
fn inflate(data: &[u8]) -> NetResult<Vec<u8>> {
    let mut decoder = DeflateDecoder::new(data);
    let mut out = Vec::new();
    let mut chunk = [0u8; consts::DECOMPRESSION_CHUNK_SIZE];
    loop {
        let n = decoder.read(&mut chunk).map_err(|e| {
            NetError::Malformed(format!("failed to decompress incoming message: {e}"))
        })?;
        if n == 0 {
            break;
        }
        if out.len() + n > consts::MAX_DECOMPRESSED_SIZE {
            return Err(NetError::Malformed(
                "decompressed message exceeds the maximum allowed size".to_owned(),
            ));
        }
        out.extend_from_slice(&chunk[..n]);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_payloads_are_never_compressed() {
        let data = vec![0xABu8; consts::COMPRESSION_THRESHOLD];
        let p = prepare_for_sending(&data, true);
        assert!(!p.compressed);
        assert_eq!(p.data, data);
    }

    #[test]
    fn compressible_payloads_round_trip() {
        // Highly compressible: a long run of one byte, past the threshold.
        let data = vec![0x5Au8; consts::COMPRESSION_THRESHOLD * 4];
        let p = prepare_for_sending(&data, true);
        assert!(p.compressed, "a long run should compress");
        assert!(p.data.len() < data.len());
        let back = read_incoming(&p.data, p.compressed).unwrap();
        assert_eq!(back, data);
    }

    #[test]
    fn incompressible_payloads_stay_raw() {
        // Pseudo-random bytes do not shrink; the original keeps them uncompressed.
        let mut data = vec![0u8; consts::COMPRESSION_THRESHOLD * 2];
        let mut x = 0x12345678u32;
        for b in &mut data {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            *b = (x >> 24) as u8;
        }
        let p = prepare_for_sending(&data, true);
        assert!(!p.compressed);
        assert_eq!(p.data, data);
    }

    #[test]
    fn disabling_compression_keeps_the_payload_raw() {
        let data = vec![0u8; consts::COMPRESSION_THRESHOLD * 4];
        let p = prepare_for_sending(&data, false);
        assert!(!p.compressed);
        assert_eq!(p.data.len(), data.len());
    }

    #[test]
    fn a_decompression_bomb_is_rejected() {
        // Compress far more than the bound, then try to read it back.
        let huge = vec![0u8; consts::MAX_DECOMPRESSED_SIZE + consts::DECOMPRESSION_CHUNK_SIZE];
        let bomb = deflate(&huge).unwrap();
        assert!(read_incoming(&bomb, true).is_err());
    }

    #[test]
    fn garbage_compressed_data_is_malformed_not_a_panic() {
        assert!(read_incoming(&[0xFF, 0x00, 0x13, 0x37], true).is_err());
    }
}
