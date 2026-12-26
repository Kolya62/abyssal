// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Mods with code (ADR 0035; `docs/ARCHITECTURE.md` §7.4, §7.5): who listens to what, the files
//! mods may touch, and Lua.

pub mod csharp;
mod facts;
pub mod files;
pub mod hosts;
pub mod lua;
pub mod network;
pub mod pace;
pub mod registry;
pub mod wasm;
pub mod windows;

/// The folder all mods share, for what LuaCs' mods keep beside the game's saves.
pub(crate) const SHARED: &str = "shared";
