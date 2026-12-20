// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The loading screen readout's fixed strings, read at run time from the
//! player's installed `Barotrauma.dll` user-string heap and selected by
//! SHA-256 of their UTF-16LE bytes. The repository stores only the hashes
//! (ADR 0018, `docs/specs/loading-screen.md` §5.4 decision D1).

use std::path::Path;

use abyssal_core::sha256::{parse_hex, sha256};
use abyssal_formats::dotnet_strings::{decode_utf16le, user_string_heap, user_strings};
use abyssal_platform::CaseInsensitiveResolver;

/// SHA-256 (hex) of the UTF-16LE bytes of each readout string of game
/// version 1.15.40.0, in display-pick order. Computed from notes kept
/// outside the repository (ADR 0018). Empty until those hashes are
/// supplied: the readout then shows random characters.
pub const HASHES: &[&str] = &[
    "7c7841fddeb4b784a9179e419c74762b56db8972cbbb28df7438fa003b18f5cb",
    "896756a6673d81eea77ea4adfb2317fb738a66f6d86e1a361c82442d76c50c48",
    "aca3774f4ddf84860c9ab3e131e1c6f6c2d87dbb0e81fae0974dcd20dba611f6",
    "75d97e6f404928175eeb68d8117b1f28454c230c2ecb957d627cb4ecfeec1111",
    "aad5e19c2798c3b197058693385a0e76ad858939102f2b02295940441e273d78",
];

/// The assembly file, relative to the install root.
pub const ASSEMBLY: &str = "Barotrauma.dll";

/// The matching entries of a `#US` heap, in the order of `hashes`
/// (each hash at most once).
pub fn select(heap: &[u8], hashes: &[[u8; 32]]) -> Vec<String> {
    let mut found: Vec<Option<String>> = vec![None; hashes.len()];
    for bytes in user_strings(heap) {
        let digest = sha256(bytes);
        if let Some(i) = hashes.iter().position(|h| *h == digest)
            && found[i].is_none()
        {
            found[i] = Some(decode_utf16le(bytes));
        }
    }
    found.into_iter().flatten().collect()
}

/// Reads the strings from the install (read-only). Any problem gives an
/// empty list and one log line; never an error dialog.
pub fn read(install_root: &Path) -> Vec<String> {
    let hashes: Vec<[u8; 32]> = HASHES.iter().filter_map(|h| parse_hex(h)).collect();
    if hashes.is_empty() {
        tracing::info!("loading screen readout: no string hashes, using random characters");
        return Vec::new();
    }
    let Some(path) = CaseInsensitiveResolver::new()
        .resolve(&install_root.join(ASSEMBLY))
        .map(|r| r.path)
    else {
        tracing::info!("loading screen readout: {ASSEMBLY} not found, using random characters");
        return Vec::new();
    };
    let strings = match std::fs::read(&path) {
        Ok(bytes) => match user_string_heap(&bytes) {
            Ok(heap) => select(heap, &hashes),
            Err(e) => {
                tracing::info!("loading screen readout: {}: {e}", path.display());
                Vec::new()
            }
        },
        Err(e) => {
            tracing::info!("loading screen readout: {}: {e}", path.display());
            Vec::new()
        }
    };
    if strings.is_empty() {
        tracing::info!("loading screen readout: no matching strings, using random characters");
    }
    strings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heap(strings: &[&str]) -> Vec<u8> {
        let mut h = vec![0u8];
        for s in strings {
            let bytes: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
            h.push((bytes.len() + 1) as u8);
            h.extend(bytes);
            h.push(0);
        }
        h
    }

    fn hash(s: &str) -> [u8; 32] {
        let bytes: Vec<u8> = s.encode_utf16().flat_map(u16::to_le_bytes).collect();
        sha256(&bytes)
    }

    #[test]
    fn selects_by_hash_in_hash_order() {
        let h = heap(&["alpha", "beta", "gamma", "beta"]);
        let wanted = [hash("gamma"), hash("missing"), hash("beta")];
        assert_eq!(select(&h, &wanted), ["gamma", "beta"]);
        assert!(select(&h, &[]).is_empty());
    }

    #[test]
    fn missing_install_falls_back_quietly() {
        assert!(read(Path::new("/nonexistent")).is_empty());
    }

    #[test]
    fn stored_hashes_are_valid_hex() {
        assert_eq!(HASHES.len(), 5);
        assert!(HASHES.iter().all(|h| parse_hex(h).is_some()));
    }

    /// ADR 0018: every stored hash is found in the installed assembly.
    #[test]
    #[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
    fn all_five_readout_strings_are_found_in_the_install() {
        let install = abyssal_platform::GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
        assert_eq!(read(&install.root).len(), HASHES.len());
    }
}
