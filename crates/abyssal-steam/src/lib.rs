// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Steam, through whatever library the install provides.
//!
//! Rules: `docs/specs/net-steam.md`, ADR 0019, ADR 0032. The library is loaded by its file name,
//! through its flat C interface and `libloading`; nothing of Valve's is linked or shipped, and
//! nobody asks whether the file is genuine. The two libraries of a client and a server decide
//! between themselves whether a ticket is valid. Without a library everything here says so
//! ([`SteamError::Unavailable`]), and the rest of the game goes on over addresses.
//!
//! - [`Steam`] is what others hold: requests go to the one thread that touches the library.
//! - [`Backend`] is what that thread needs of a library.
//! - [`Library`] is the real one, and the only code with `unsafe`.
//! - [`fake`], with the feature of the same name, stands in for Steam in tests.

pub mod backend;
mod discovery;
#[cfg(feature = "fake")]
pub mod fake;
mod flat;
mod steam;
mod types;
mod worker;

pub use backend::Backend;
pub use discovery::{SteamLibrary, locate_steam_library, steam_library_file_names};
pub use flat::{Library, announce_game, missing_functions};
pub use steam::{
    Answer, Found, News, OwnLobby, OwnTicket, Relay, RelayEvent, State, Steam, TicketRequest,
};
pub use types::{
    APP_ID, Achievements, CloseReason, Friend, ItemPage, ItemState, Licence, ListedServer, LobbyId,
    Me, NumberKind, Playing, Proof, Refusal, ServerFields, ServerStart, SteamId, Ticket, TicketFor,
    WorkshopItem,
};
pub use worker::{Worker, account_from_text, account_text};

/// An error from the Steam layer.
#[derive(Debug, thiserror::Error)]
pub enum SteamError {
    /// There is no library, or Steam is not running.
    #[error("{0}")]
    Unavailable(String),

    /// The library does not have a function.
    #[error("the Steam library does not export {0}")]
    MissingSymbol(String),

    /// The library cannot do this.
    #[error("not supported by this Steam library: {0}")]
    Unsupported(String),

    /// The library has not started: Steam is not running, or does not know the game.
    #[error("the Steam library has not started: {0}")]
    InitFailed(String),

    /// The library says no.
    #[error("Steam has refused {0}")]
    Refused(String),
}

/// A result of the Steam layer.
pub type SteamResult<T> = Result<T, SteamError>;
