// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The player's achievements and the numbers Steam keeps of them.
//!
//! Rules: `docs/specs/achievements.md` §6. Steam's own client fetches them before the game starts,
//! so nothing has to be asked for first. Nothing is ever taken away here.

#![allow(unsafe_code)]

use std::ffi::c_char;

use super::layout::c_text;
use super::symbols::{Loaded, This, functions};
use crate::types::{Achievements, NumberKind};
use crate::{SteamError, SteamResult};

functions! {
    struct StatFunctions {
        achieved = "SteamAPI_ISteamUserStats_GetAchievement":
            fn(This, *const c_char, *mut u8) -> u8;
        achieve = "SteamAPI_ISteamUserStats_SetAchievement": fn(This, *const c_char) -> u8;
        count = "SteamAPI_ISteamUserStats_GetNumAchievements": fn(This) -> u32;
        name = "SteamAPI_ISteamUserStats_GetAchievementName": fn(This, u32) -> *const c_char;
        whole = "SteamAPI_ISteamUserStats_GetStatInt32": fn(This, *const c_char, *mut i32) -> u8;
        fraction = "SteamAPI_ISteamUserStats_GetStatFloat":
            fn(This, *const c_char, *mut f32) -> u8;
        set_whole = "SteamAPI_ISteamUserStats_SetStatInt32": fn(This, *const c_char, i32) -> u8;
        set_fraction = "SteamAPI_ISteamUserStats_SetStatFloat":
            fn(This, *const c_char, f32) -> u8;
        store = "SteamAPI_ISteamUserStats_StoreStats": fn(This) -> u8;
    }
}

#[derive(Debug)]
pub(super) struct Stats {
    this: This,
    functions: StatFunctions,
}

pub(super) fn missing(library: Loaded) -> Option<SteamError> {
    StatFunctions::find(library).err()
}

/// A number as Steam has it.
#[derive(Debug, Clone, Copy)]
enum Kept {
    Whole(i32),
    Fraction(f32),
}

impl Stats {
    pub fn open(library: Loaded) -> SteamResult<Self> {
        Ok(Self {
            functions: StatFunctions::find(library)?,
            this: library.interface("SteamAPI_SteamUserStats_v013")?,
        })
    }

    /// Whether the player has an achievement; nothing if there is none of this name.
    fn achieved(&self, name: &str) -> Option<bool> {
        let name = c_text(name);
        let mut has = 0u8;
        // SAFETY: the interface belongs to these functions and lives as long as the library runs;
        // the name ends with a zero, and the library writes one byte.
        let known = unsafe { (self.functions.achieved)(self.this, name.as_ptr(), &raw mut has) };
        (known != 0).then_some(has != 0)
    }

    /// Gives the player an achievement. False if they have it already.
    pub fn achieve(&self, name: &str) -> SteamResult<bool> {
        match self.achieved(name) {
            None => Err(SteamError::Refused(format!("the achievement {name}"))),
            Some(true) => Ok(false),
            Some(false) => {
                let text = c_text(name);
                // SAFETY: as in `achieved`; the name is only read.
                let done = unsafe { (self.functions.achieve)(self.this, text.as_ptr()) };
                if done == 0 {
                    return Err(SteamError::Refused(format!("the achievement {name}")));
                }
                Ok(true)
            }
        }
    }

    /// How many achievements there are, and which of them the player has. Changes nothing.
    pub fn achievements(&self) -> Achievements {
        // SAFETY: as in `achieved`.
        let count = unsafe { (self.functions.count)(self.this) };
        let names = (0..count).map(|i| {
            // SAFETY: as in `achieved`; the text is copied at once.
            unsafe { super::symbols::copied((self.functions.name)(self.this, i)) }
        });
        let (held, open) = names.partition(|name| self.achieved(name) == Some(true));
        Achievements { held, open }
    }

    fn number(&self, name: &str) -> Option<Kept> {
        let name = c_text(name);
        let (mut whole, mut fraction) = (0i32, 0f32);
        let f = &self.functions;
        // SAFETY: as in `achieved`; the library writes one number of the type it is given a place
        // for, and nothing if its own is of the other type.
        unsafe {
            if (f.fraction)(self.this, name.as_ptr(), &raw mut fraction) != 0 {
                return Some(Kept::Fraction(fraction));
            }
            ((f.whole)(self.this, name.as_ptr(), &raw mut whole) != 0).then_some(Kept::Whole(whole))
        }
    }

    /// How Steam keeps a number; nothing if it does not know it.
    pub fn kind(&self, name: &str) -> Option<NumberKind> {
        Some(match self.number(name)? {
            Kept::Whole(_) => NumberKind::Whole,
            Kept::Fraction(_) => NumberKind::Fraction,
        })
    }

    /// Adds to a number.
    pub fn add(&self, name: &str, amount: f32) -> SteamResult<()> {
        let f = &self.functions;
        let text = c_text(name);
        let done = match self.number(name) {
            // SAFETY: as in `achieved`; the name is only read.
            Some(Kept::Fraction(now)) => unsafe {
                (f.set_fraction)(self.this, text.as_ptr(), now + amount)
            },
            // SAFETY: as in `achieved`; the name is only read.
            Some(Kept::Whole(now)) => unsafe {
                let sum = now.saturating_add(amount as i32);
                (f.set_whole)(self.this, text.as_ptr(), sum)
            },
            None => 0,
        };
        if done == 0 {
            return Err(SteamError::Refused(format!("the number {name}")));
        }
        Ok(())
    }

    /// Sends what has changed to Steam's servers; an achievement shows its notice then.
    pub fn store(&self) -> bool {
        // SAFETY: as in `achieved`.
        unsafe { (self.functions.store)(self.this) != 0 }
    }
}
