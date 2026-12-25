// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What a dedicated server tells Steam's list of servers.
//!
//! Rules: `docs/specs/net-steam.md` §9.1.

#![allow(unsafe_code)]

use std::collections::HashMap;
use std::ffi::c_char;

use super::layout::c_text;
use super::symbols::{Loaded, This, functions};
use crate::types::{APP_ID, ServerFields};
use crate::{SteamError, SteamResult};

/// The game's name, as Steam knows the servers of the original.
const GAME: &str = "Barotrauma";

type SetText = unsafe extern "C" fn(This, *const c_char);

functions! {
    struct GameServerFunctions {
        product = "SteamAPI_ISteamGameServer_SetProduct": fn(This, *const c_char);
        description = "SteamAPI_ISteamGameServer_SetGameDescription": fn(This, *const c_char);
        folder = "SteamAPI_ISteamGameServer_SetModDir": fn(This, *const c_char);
        dedicated = "SteamAPI_ISteamGameServer_SetDedicatedServer": fn(This, u8);
        log_on = "SteamAPI_ISteamGameServer_LogOnAnonymous": fn(This);
        log_off = "SteamAPI_ISteamGameServer_LogOff": fn(This);
        max_players = "SteamAPI_ISteamGameServer_SetMaxPlayerCount": fn(This, i32);
        name = "SteamAPI_ISteamGameServer_SetServerName": fn(This, *const c_char);
        map = "SteamAPI_ISteamGameServer_SetMapName": fn(This, *const c_char);
        password = "SteamAPI_ISteamGameServer_SetPasswordProtected": fn(This, u8);
        value = "SteamAPI_ISteamGameServer_SetKeyValue": fn(This, *const c_char, *const c_char);
        advertise = "SteamAPI_ISteamGameServer_SetAdvertiseServerActive": fn(This, u8);
    }
}

#[derive(Debug)]
pub(super) struct GameServer {
    this: This,
    functions: GameServerFunctions,
    /// What Steam has been told; nothing before the server has logged on.
    fields: Option<ServerFields>,
    values: HashMap<String, String>,
}

pub(super) fn missing(library: Loaded) -> Option<SteamError> {
    GameServerFunctions::find(library).err()
}

impl GameServer {
    pub fn open(library: Loaded) -> SteamResult<Self> {
        let server = Self {
            functions: GameServerFunctions::find(library)?,
            this: library.interface("SteamAPI_SteamGameServer_v015")?,
            fields: None,
            values: HashMap::new(),
        };
        let f = &server.functions;
        // Steam wants these before the server logs on. The product is the app's number, as with the
        // original's servers.
        server.set(f.product, &APP_ID.to_string());
        server.set(f.folder, GAME);
        server.set(f.description, GAME);
        // SAFETY: the interface belongs to these functions and lives as long as the library runs.
        unsafe { (f.dedicated)(server.this, 1) };
        Ok(server)
    }

    fn set(&self, function: SetText, text: &str) {
        let text = c_text(text);
        // SAFETY: as in `open`; the text ends with a zero and is copied by the library.
        unsafe { function(self.this, text.as_ptr()) };
    }

    /// Tells what is new. `public`: the server appears in the list. The first time it logs on.
    pub fn publish(&mut self, public: bool, fields: &ServerFields, values: &[(String, String)]) {
        let first = self.fields.is_none();
        if self.fields.as_ref() != Some(fields) {
            self.set(self.functions.name, &fields.name);
            self.set(self.functions.map, &fields.map);
            // SAFETY: as in `open`.
            unsafe {
                (self.functions.max_players)(self.this, fields.max_players);
                (self.functions.password)(self.this, u8::from(fields.password));
            }
            self.fields = Some(fields.clone());
        }
        for (key, value) in values {
            if self.values.get(key) == Some(value) {
                continue;
            }
            let (name, text) = (c_text(key), c_text(value));
            // SAFETY: as in `open`; the texts end with zeros and are copied.
            unsafe { (self.functions.value)(self.this, name.as_ptr(), text.as_ptr()) };
            self.values.insert(key.clone(), value.clone());
        }
        if first {
            // SAFETY: as in `open`.
            unsafe {
                (self.functions.advertise)(self.this, u8::from(public));
                (self.functions.log_on)(self.this);
            }
        }
    }

    /// Takes the server off the list, before the library is shut down.
    pub fn close(&mut self) {
        if self.fields.take().is_some() {
            // SAFETY: as in `open`.
            unsafe {
                (self.functions.advertise)(self.this, 0);
                (self.functions.log_off)(self.this);
            }
        }
    }
}
