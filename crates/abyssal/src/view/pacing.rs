// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! When the game view starts its next frame without a frame limit
//! (Abyssal's own).
//!
//! It prepares frames several times faster than they are drawn. Frames that
//! nobody takes only heat the processor, so the next one is begun when the
//! renderer has taken the last. (Beginning it even later, just in time to be
//! ready, made input a little fresher but lost 15 % of the frames: the
//! renderer often had to wait.)

use std::time::Duration;

/// The renderer may stand still (a hidden window): the game goes on.
pub const LONGEST: Duration = Duration::from_millis(50);
