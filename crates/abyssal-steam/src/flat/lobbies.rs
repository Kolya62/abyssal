// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Lobbies: one for the player's own server, and those of others.
//!
//! Rules: `docs/specs/net-steam.md` §9. The calls that take time return a number under which their
//! result comes later.

#![allow(unsafe_code)]

use std::ffi::c_char;

use super::layout::c_text;
use super::symbols::{Loaded, This, copied, functions};
use crate::types::{LobbyId, SteamId};
use crate::{SteamError, SteamResult};

/// The most lobbies Steam returns at once.
const MOST: i32 = 50;
/// Kinds of lobbies.
const FRIENDS_ONLY: i32 = 1;
const PUBLIC: i32 = 2;
/// `k_ELobbyComparisonNotEqual`
const NOT_EQUAL: i32 = 3;
/// `k_ELobbyDistanceFilterWorldwide`
const WORLDWIDE: i32 = 3;

functions! {
    struct LobbyFunctions {
        find = "SteamAPI_ISteamMatchmaking_RequestLobbyList": fn(This) -> u64;
        text_filter = "SteamAPI_ISteamMatchmaking_AddRequestLobbyListStringFilter":
            fn(This, *const c_char, *const c_char, i32);
        near_filter = "SteamAPI_ISteamMatchmaking_AddRequestLobbyListNearValueFilter":
            fn(This, *const c_char, i32);
        distance_filter = "SteamAPI_ISteamMatchmaking_AddRequestLobbyListDistanceFilter":
            fn(This, i32);
        count_filter = "SteamAPI_ISteamMatchmaking_AddRequestLobbyListResultCountFilter":
            fn(This, i32);
        by_number = "SteamAPI_ISteamMatchmaking_GetLobbyByIndex": fn(This, i32) -> u64;
        create = "SteamAPI_ISteamMatchmaking_CreateLobby": fn(This, i32, i32) -> u64;
        join = "SteamAPI_ISteamMatchmaking_JoinLobby": fn(This, u64) -> u64;
        leave = "SteamAPI_ISteamMatchmaking_LeaveLobby": fn(This, u64);
        value = "SteamAPI_ISteamMatchmaking_GetLobbyData":
            fn(This, u64, *const c_char) -> *const c_char;
        set_value = "SteamAPI_ISteamMatchmaking_SetLobbyData":
            fn(This, u64, *const c_char, *const c_char) -> u8;
        set_kind = "SteamAPI_ISteamMatchmaking_SetLobbyType": fn(This, u64, i32) -> u8;
        set_joinable = "SteamAPI_ISteamMatchmaking_SetLobbyJoinable": fn(This, u64, u8) -> u8;
        owner = "SteamAPI_ISteamMatchmaking_GetLobbyOwner": fn(This, u64) -> u64;
    }
}

#[derive(Debug)]
pub(super) struct Lobbies {
    this: This,
    functions: LobbyFunctions,
}

pub(super) fn missing(library: Loaded) -> Option<SteamError> {
    LobbyFunctions::find(library).err()
}

impl Lobbies {
    pub fn open(library: Loaded) -> SteamResult<Self> {
        Ok(Self {
            functions: LobbyFunctions::find(library)?,
            this: library.interface("SteamAPI_SteamMatchmaking_v009")?,
        })
    }

    /// Looks for lobbies whose owner is none of `seen`.
    pub fn find(&self, seen: &[String]) -> u64 {
        let (owner, players) = (c_text("lobbyowner"), c_text("playercount"));
        let f = &self.functions;
        // SAFETY: the interface belongs to these functions and lives as long as the library runs;
        // the texts end with zeros and are copied by the library.
        unsafe {
            (f.distance_filter)(self.this, WORLDWIDE);
            (f.near_filter)(self.this, players.as_ptr(), 1000);
            (f.count_filter)(self.this, MOST);
            for name in std::iter::once("").chain(seen.iter().map(String::as_str)) {
                let name = c_text(name);
                (f.text_filter)(self.this, owner.as_ptr(), name.as_ptr(), NOT_EQUAL);
            }
            (f.find)(self.this)
        }
    }

    /// The lobbies of the last search.
    pub fn listed(&self, count: u32) -> Vec<LobbyId> {
        let count = i32::try_from(count).unwrap_or(0).min(MOST);
        // SAFETY: as in `find`.
        let lobby = |k| LobbyId(unsafe { (self.functions.by_number)(self.this, k) });
        (0..count).map(lobby).filter(|l| l.0 != 0).collect()
    }

    /// Makes a lobby that nobody but friends can see until it is shown.
    pub fn create(&self, members: i32) -> u64 {
        // SAFETY: as in `find`.
        unsafe { (self.functions.create)(self.this, FRIENDS_ONLY, members) }
    }

    pub fn show(&self, lobby: LobbyId, public: bool) {
        let kind = if public { PUBLIC } else { FRIENDS_ONLY };
        // SAFETY: as in `find`.
        unsafe {
            (self.functions.set_kind)(self.this, lobby.0, kind);
            (self.functions.set_joinable)(self.this, lobby.0, 1);
        }
    }

    pub fn join(&self, lobby: LobbyId) -> u64 {
        // SAFETY: as in `find`.
        unsafe { (self.functions.join)(self.this, lobby.0) }
    }

    pub fn leave(&self, lobby: LobbyId) {
        // SAFETY: as in `find`.
        unsafe { (self.functions.leave)(self.this, lobby.0) };
    }

    pub fn value(&self, lobby: LobbyId, key: &str) -> String {
        let key = c_text(key);
        // SAFETY: as in `find`; the text that comes back is copied before the next call.
        unsafe { copied((self.functions.value)(self.this, lobby.0, key.as_ptr())) }
    }

    pub fn set_value(&self, lobby: LobbyId, key: &str, value: &str) {
        let (key, value) = (c_text(key), c_text(value));
        // SAFETY: as in `find`.
        unsafe { (self.functions.set_value)(self.this, lobby.0, key.as_ptr(), value.as_ptr()) };
    }

    pub fn owner(&self, lobby: LobbyId) -> Option<SteamId> {
        // SAFETY: as in `find`.
        let owner = unsafe { (self.functions.owner)(self.this, lobby.0) };
        (owner != 0).then_some(SteamId(owner))
    }
}
