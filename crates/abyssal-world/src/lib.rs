// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The campaign world: level generation, the campaign map, outposts,
//! missions, events, economy and the round flow (`docs/ARCHITECTURE.md` §4,
//! ADR 0021). Never depends on rendering, audio or UI crates.

pub mod campaign;
pub mod flow;
pub mod home_harbor;
pub mod level;
pub mod map;
pub mod missions;
pub mod round;
pub mod services;
pub mod session;
pub mod store;
