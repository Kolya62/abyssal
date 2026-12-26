// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What wasmtime generates from `wit/abyssal-mod.wit`, where everything is described.

#![allow(missing_docs)]

wasmtime::component::bindgen!({
    path: "wit",
    world: "module",
    imports: { "abyssal:modding/game.spread": trappable },
});
