// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Networking errors.

/// An error produced while reading or handling network data.
///
/// Network data is untrusted: an over-short or otherwise malformed message must
/// never panic (`docs/specs/net-bitstream.md`). Readers return
/// [`NetError::Malformed`] instead, which the connection layer turns into a kick
/// or a dropped packet, the same way the original treats its `MalformedDataException`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NetError {
    /// The buffer did not contain the data a read required (a read ran past the
    /// end of the message, a string claimed more bytes than remain, …).
    #[error("malformed network data: {0}")]
    Malformed(String),
}

/// A result whose error is a [`NetError`].
pub type NetResult<T> = Result<T, NetError>;
