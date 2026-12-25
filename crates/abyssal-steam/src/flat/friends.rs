// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Friends: what they do, what they see of the player, and invitations.
//!
//! Rules: `docs/specs/net-steam.md` §10.

#![allow(unsafe_code)]

use std::ffi::{c_char, c_void};

use super::layout::{FRIEND_GAME, c_text, friend_app, text};
use super::symbols::{Loaded, This, copied, functions};
use crate::types::{APP_ID, Friend, Playing, SteamId};
use crate::{SteamError, SteamResult};

/// `k_EFriendFlagImmediate`: real friends, not those of a group or a server.
const FRIENDS: i32 = 4;
/// `k_EChatEntryTypeInviteGame`
const INVITATION: i32 = 3;
/// The longest message that is read.
const MESSAGE: usize = 4096;

functions! {
    struct FriendFunctions {
        own_name = "SteamAPI_ISteamFriends_GetPersonaName": fn(This) -> *const c_char;
        count = "SteamAPI_ISteamFriends_GetFriendCount": fn(This, i32) -> i32;
        by_number = "SteamAPI_ISteamFriends_GetFriendByIndex": fn(This, i32, i32) -> u64;
        name = "SteamAPI_ISteamFriends_GetFriendPersonaName": fn(This, u64) -> *const c_char;
        state = "SteamAPI_ISteamFriends_GetFriendPersonaState": fn(This, u64) -> i32;
        plays = "SteamAPI_ISteamFriends_GetFriendGamePlayed": fn(This, u64, *mut Game) -> u8;
        set_presence = "SteamAPI_ISteamFriends_SetRichPresence":
            fn(This, *const c_char, *const c_char) -> u8;
        clear_presence = "SteamAPI_ISteamFriends_ClearRichPresence": fn(This);
        presence = "SteamAPI_ISteamFriends_GetFriendRichPresence":
            fn(This, u64, *const c_char) -> *const c_char;
        invite = "SteamAPI_ISteamFriends_InviteUserToGame": fn(This, u64, *const c_char) -> u8;
        listen = "SteamAPI_ISteamFriends_SetListenForFriendsMessages": fn(This, u8) -> u8;
        message = "SteamAPI_ISteamFriends_GetFriendMessage":
            fn(This, u64, i32, *mut c_void, i32, *mut i32) -> i32;
    }
}

/// What a friend plays, as bytes.
#[repr(C, align(8))]
struct Game([u8; FRIEND_GAME]);

#[derive(Debug)]
pub(super) struct Friends {
    this: This,
    functions: FriendFunctions,
}

pub(super) fn missing(library: Loaded) -> Option<SteamError> {
    FriendFunctions::find(library).err()
}

impl Friends {
    pub fn open(library: Loaded) -> SteamResult<Self> {
        Ok(Self {
            functions: FriendFunctions::find(library)?,
            this: library.interface("SteamAPI_SteamFriends_v017")?,
        })
    }

    pub fn own_name(&self) -> String {
        // SAFETY: the interface belongs to these functions and lives as long as the library runs;
        // the text that comes back is copied before the next call.
        unsafe { copied((self.functions.own_name)(self.this)) }
    }

    /// Asks Steam to pass on what friends write: invitations come that way.
    pub fn hear_invitations(&self) {
        // SAFETY: as in `own_name`.
        unsafe { (self.functions.listen)(self.this, 1) };
    }

    pub fn all(&self) -> Vec<Friend> {
        let f = &self.functions;
        // SAFETY: as in `own_name`.
        let ids: Vec<u64> = unsafe {
            let count = (f.count)(self.this, FRIENDS);
            { 0..count }
                .map(|k| (f.by_number)(self.this, k, FRIENDS))
                .collect()
        };
        ids.into_iter().map(|id| self.friend(id)).collect()
    }

    fn friend(&self, id: u64) -> Friend {
        let f = &self.functions;
        let presence = |key: &str| {
            let key = c_text(key);
            // SAFETY: as in `own_name`; the key ends with a zero.
            unsafe { copied((f.presence)(self.this, id, key.as_ptr())) }
        };
        let mut game = Game([0; FRIEND_GAME]);
        // SAFETY: as in `own_name`; the library fills in the 24 bytes of its struct.
        let (name, state, plays) = unsafe {
            (
                copied((f.name)(self.this, id)),
                (f.state)(self.this, id),
                (f.plays)(self.this, id, &raw mut game) != 0,
            )
        };
        let playing = match friend_app(&game.0).filter(|_| plays) {
            None => Playing::Nothing,
            Some(APP_ID) => Playing::ThisGame,
            Some(_) => Playing::SomethingElse,
        };
        let here = playing == Playing::ThisGame;
        let said = |key| if here { presence(key) } else { String::new() };
        Friend {
            id: SteamId(id),
            name,
            online: state != 0,
            playing,
            status: said("status"),
            server: said("servername"),
            connect: said("connect"),
        }
    }

    pub fn set_presence(&self, values: &[(String, String)]) {
        // SAFETY: as in `own_name`; the texts end with zeros and are copied.
        unsafe {
            (self.functions.clear_presence)(self.this);
            for (key, value) in values {
                let (key, value) = (c_text(key), c_text(value));
                (self.functions.set_presence)(self.this, key.as_ptr(), value.as_ptr());
            }
        }
    }

    pub fn invite(&self, friend: SteamId, line: &str) -> bool {
        let line = c_text(line);
        // SAFETY: as in `own_name`; the text ends with a zero.
        unsafe { (self.functions.invite)(self.this, friend.0, line.as_ptr()) != 0 }
    }

    /// The line of an invitation, if a friend's message is one. Other messages are not kept.
    pub fn invitation(&self, friend: SteamId, message: i32) -> Option<String> {
        let mut bytes = vec![0u8; MESSAGE];
        let mut kind = 0i32;
        // SAFETY: as in `own_name`; the buffer has the size that is passed.
        let size = unsafe {
            (self.functions.message)(
                self.this,
                friend.0,
                message,
                bytes.as_mut_ptr().cast(),
                MESSAGE as i32,
                &raw mut kind,
            )
        };
        let size = usize::try_from(size).unwrap_or(0).min(MESSAGE);
        (kind == INVITATION && size > 0).then(|| text(&bytes[..size]))
    }
}
