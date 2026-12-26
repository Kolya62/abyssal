// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Editing submarines: the document, what can be done to it, and how it is
//! written (ADR 0038). Nothing here knows the interface, drawing or a running
//! round.
//! Rules: `docs/specs/sub-editor/`.

pub mod assembly;
pub mod catalogue;
pub mod character;
pub mod check;
pub mod document;
pub mod grid;
pub mod header;
pub mod history;
pub mod layers;
pub mod package;
pub mod panel;
pub mod parts;
pub mod references;
pub mod selection;
pub mod session;
pub mod shapes;
pub mod tool;
pub mod transform;
pub mod waypoints;
pub mod wiring;
