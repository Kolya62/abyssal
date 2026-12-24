// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The outposts of the Home & Harbor DLC: what they have, how that changes
//! while the world goes on, and what the log tells about it.
//! Rules: `docs/specs/home-harbor/02-resources.md`.

pub mod animals;
pub mod building;
pub mod catalogs;
pub mod claims;
pub mod counting;
pub mod dwellers;
pub mod events;
mod expedition;
pub mod generators;
mod items;
pub mod log;
mod moving;
pub(crate) mod neglect;
pub mod orders;
pub mod outpost;
pub mod overview;
pub mod ownership;
pub mod people;
pub mod plan;
pub mod progress;
pub mod sending;
pub mod shop;
pub mod shortcuts;
pub mod spreading;
pub mod stock;
mod stocking;

#[cfg(test)]
mod map_tests;
#[cfg(test)]
mod tests;

pub use dwellers::{Dweller, Dwellers};
pub use generators::Generator;
pub use log::{Entry, Log, Reason};
pub use outpost::Outpost;
pub use progress::Progress;
pub use stock::{Place, Population, Stock};
