// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The player's account and the tickets of others.
//!
//! Rules: `docs/specs/net-steam.md` §6. The player who hosts checks tickets through their own
//! account, a dedicated server through the server's: the same functions under two names.

#![allow(unsafe_code)]

use super::layout::{IDENTITY, identity};
use super::symbols::{Loaded, This, functions};
use crate::types::{Licence, SteamId, Ticket, TicketFor};
use crate::{SteamError, SteamResult};

/// The largest ticket.
const TICKET: usize = 1024;

functions! {
    struct Own {
        id = "SteamAPI_ISteamUser_GetSteamID": fn(This) -> u64;
        logged_on = "SteamAPI_ISteamUser_BLoggedOn": fn(This) -> u8;
        ticket = "SteamAPI_ISteamUser_GetAuthSessionTicket":
            fn(This, *mut u8, i32, *mut u32, *const Identity) -> u32;
        cancel = "SteamAPI_ISteamUser_CancelAuthTicket": fn(This, u32);
    }
}

functions! {
    struct PlayerChecks {
        begin = "SteamAPI_ISteamUser_BeginAuthSession": fn(This, *const u8, i32, u64) -> i32;
        end = "SteamAPI_ISteamUser_EndAuthSession": fn(This, u64);
        licence = "SteamAPI_ISteamUser_UserHasLicenseForApp": fn(This, u64, u32) -> i32;
    }
}

functions! {
    struct ServerChecks {
        begin = "SteamAPI_ISteamGameServer_BeginAuthSession": fn(This, *const u8, i32, u64) -> i32;
        end = "SteamAPI_ISteamGameServer_EndAuthSession": fn(This, u64);
        licence = "SteamAPI_ISteamGameServer_UserHasLicenseForApp": fn(This, u64, u32) -> i32;
    }
}

/// A network identity, aligned for whatever the library does with it.
#[repr(C, align(8))]
#[derive(Debug)]
pub(super) struct Identity(pub [u8; IDENTITY]);

/// What both checks have in common.
#[derive(Debug)]
struct Checks {
    begin: unsafe extern "C" fn(This, *const u8, i32, u64) -> i32,
    end: unsafe extern "C" fn(This, u64),
    licence: unsafe extern "C" fn(This, u64, u32) -> i32,
}

#[derive(Debug)]
pub(super) struct User {
    this: This,
    own: Option<Own>,
    checks: Checks,
}

pub(super) fn missing(library: Loaded) -> Option<SteamError> {
    let own = Own::find(library).err();
    own.or_else(|| PlayerChecks::find(library).err())
        .or_else(|| ServerChecks::find(library).err())
}

impl User {
    pub fn player(library: Loaded) -> SteamResult<Self> {
        let checks = PlayerChecks::find(library)?;
        Ok(Self {
            own: Some(Own::find(library)?),
            checks: Checks {
                begin: checks.begin,
                end: checks.end,
                licence: checks.licence,
            },
            this: library.interface("SteamAPI_SteamUser_v023")?,
        })
    }

    pub fn server(library: Loaded) -> SteamResult<Self> {
        let checks = ServerChecks::find(library)?;
        Ok(Self {
            own: None,
            checks: Checks {
                begin: checks.begin,
                end: checks.end,
                licence: checks.licence,
            },
            this: library.interface("SteamAPI_SteamGameServer_v015")?,
        })
    }

    pub fn id(&self) -> SteamId {
        // SAFETY: the interface belongs to these functions and lives as long as the library runs.
        SteamId(self.own.map_or(0, |own| unsafe { (own.id)(self.this) }))
    }

    pub fn logged_on(&self) -> bool {
        // SAFETY: as in `id`.
        (self.own).is_some_and(|own| unsafe { (own.logged_on)(self.this) } != 0)
    }

    pub fn ticket(&self, server: TicketFor) -> SteamResult<Ticket> {
        let own = (self.own)
            .ok_or_else(|| SteamError::Unsupported("a server has no tickets".to_owned()))?;
        let mut bytes = vec![0u8; TICKET];
        let mut size = 0u32;
        let identity = Identity(identity(server));
        // SAFETY: as in `id`; the buffer has the size that is passed, and the library copies the
        // identity.
        let handle = unsafe {
            (own.ticket)(
                self.this,
                bytes.as_mut_ptr(),
                TICKET as i32,
                &raw mut size,
                &raw const identity,
            )
        };
        let size = usize::try_from(size).unwrap_or(0);
        if handle == 0 || size == 0 || size > TICKET {
            return Err(SteamError::Refused("a ticket".to_owned()));
        }
        bytes.truncate(size);
        Ok(Ticket { handle, bytes })
    }

    pub fn cancel_ticket(&self, handle: u32) {
        if let Some(own) = self.own {
            // SAFETY: as in `id`; an unknown handle is ignored.
            unsafe { (own.cancel)(self.this, handle) };
        }
    }

    pub fn begin_check(&self, player: SteamId, ticket: &[u8]) -> SteamResult<()> {
        let size = i32::try_from(ticket.len())
            .map_err(|_| SteamError::Refused("so large a ticket".to_owned()))?;
        // SAFETY: as in `id`; the ticket has the size that is passed and is only read.
        let code = unsafe { (self.checks.begin)(self.this, ticket.as_ptr(), size, player.0) };
        match code {
            0 => Ok(()),
            code => Err(SteamError::Refused(format!("the ticket, number {code}"))),
        }
    }

    pub fn end_check(&self, player: SteamId) {
        // SAFETY: as in `id`; an unknown player is ignored.
        unsafe { (self.checks.end)(self.this, player.0) };
    }

    pub fn licence(&self, player: SteamId, app: u32) -> Licence {
        // SAFETY: as in `id`.
        match unsafe { (self.checks.licence)(self.this, player.0, app) } {
            0 => Licence::Owned,
            1 => Licence::NotOwned,
            _ => Licence::Unknown,
        }
    }
}
