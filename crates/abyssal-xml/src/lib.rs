// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! XML reading for original game content.
//!
//! Content files are parsed into an owned [`Element`] tree. Element and
//! attribute names are matched case-insensitively, because the original's
//! content (and mods written for it) does not use consistent case.

pub mod color;
pub mod format;
pub mod lossless;
mod tree;
pub mod values;
pub mod variant;

pub use lossless::{RawDocument, RawElement};
pub use tree::{Document, Element, XmlError};
