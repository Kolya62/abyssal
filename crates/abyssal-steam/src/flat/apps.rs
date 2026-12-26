// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Which expansions the player has.
//!
//! Rules: `docs/specs/settings-menu.md` §10. Only asked: what the library says is shown as it is.

#![allow(unsafe_code)]

use super::symbols::{Loaded, This, functions};
use crate::{SteamError, SteamResult};

functions! {
    struct AppFunctions {
        owns = "SteamAPI_ISteamApps_BIsSubscribedApp": fn(This, u32) -> u8;
    }
}

#[derive(Debug)]
pub(super) struct Apps {
    this: This,
    functions: AppFunctions,
}

pub(super) fn missing(library: Loaded) -> Option<SteamError> {
    AppFunctions::find(library).err()
}

impl Apps {
    pub fn open(library: Loaded) -> SteamResult<Self> {
        Ok(Self {
            functions: AppFunctions::find(library)?,
            this: library.interface("SteamAPI_SteamApps_v008")?,
        })
    }

    /// Whether the player has an app.
    pub fn owns(&self, app: u32) -> bool {
        // SAFETY: the interface belongs to this function and lives as long as the library runs.
        unsafe { (self.functions.owns)(self.this, app) != 0 }
    }
}
