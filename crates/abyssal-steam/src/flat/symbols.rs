// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Loading the library and finding its functions.
//!
//! Rules: `docs/specs/net-steam.md` §11, ADR 0019. The library is chosen by its name only. It is
//! never unloaded: its own threads may still run when Abyssal is done with it.

#![allow(unsafe_code)]

use std::ffi::{CStr, c_char, c_void};
use std::path::Path;

use libloading::Library;

use crate::{SteamError, SteamResult};

/// An interface of the library, as its functions take it first.
pub(super) type This = *mut c_void;

/// A library that stays loaded until the program ends.
#[derive(Debug, Clone, Copy)]
pub(super) struct Loaded(&'static Library);

impl Loaded {
    pub fn open(path: &Path) -> SteamResult<Self> {
        // SAFETY: opening a library runs its initializers, which nobody can check beforehand. It is
        // the one the player's own install provides (ADR 0019).
        let library = unsafe { Library::new(path) }.map_err(|e| {
            SteamError::Unavailable(format!("{} cannot be loaded: {e}", path.display()))
        })?;
        Ok(Self(Box::leak(Box::new(library))))
    }

    /// Finds a function.
    ///
    /// # Safety
    ///
    /// `F` has to be the type of a function pointer that matches the exported function.
    pub unsafe fn function<F: Copy>(self, name: &str) -> SteamResult<F> {
        // SAFETY: the caller promises that the type fits. The pointer stays good because the
        // library is never unloaded.
        let found = unsafe { self.0.get::<F>(name.as_bytes()) };
        found
            .map(|f| *f)
            .map_err(|_| SteamError::MissingSymbol(name.to_owned()))
    }

    /// Asks for an interface by the function that is named after its version.
    pub fn interface(self, accessor: &str) -> SteamResult<This> {
        // SAFETY: all accessors of the flat interface take nothing and return a pointer.
        let interface = unsafe {
            let get: unsafe extern "C" fn() -> This = self.function(accessor)?;
            get()
        };
        if interface.is_null() {
            return Err(SteamError::Unsupported(format!("{accessor} gives nothing")));
        }
        Ok(interface)
    }
}

/// Copies a text the library has returned.
///
/// # Safety
///
/// `text` is null or points to a text that ends with a zero and lives until this returns.
pub(super) unsafe fn copied(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: as the caller promises.
    super::layout::own_text(unsafe { CStr::from_ptr(text) })
}

/// Declares the functions of one part of the flat interface: a struct of function pointers and
/// `find`, which looks all of them up and fails if one is missing.
macro_rules! functions {
    ($(#[$meta:meta])* struct $name:ident {
        $($field:ident = $symbol:literal: fn($($arg:ty),* $(,)?) $(-> $ret:ty)?;)*
    }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy)]
        struct $name {
            $($field: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)*
        }

        impl $name {
            fn find(library: crate::flat::symbols::Loaded) -> crate::SteamResult<Self> {
                // SAFETY: the types are those of Steam's flat C interface for the version of the
                // interface this part asks for. Truth values are taken as bytes, so that no value
                // of a library can break one of Rust's rules.
                unsafe { Ok(Self { $($field: library.function($symbol)?,)* }) }
            }
        }
    };
}
pub(super) use functions;
