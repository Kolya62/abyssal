// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The bridge between the wire and the live simulation: what the events say, read from and applied
//! to the world.
//!
//! Rules: ADR 0033, `docs/specs/net-client-simulation.md`.
//!
//! The simulation does not announce changes to the network. The server compares, at its own rate,
//! what it told the clients last with what is true now, and queues an event where they differ; a
//! client compares what its player sees and works with what the server said last, and asks the
//! server for the difference. So neither the simulation nor the interface knows about multiplayer.

pub mod campaign;
pub mod characters;
pub mod circuit_box;
pub mod components;
pub mod crew;
pub mod events;
pub mod map;
pub mod missions;
pub mod people;
pub mod properties;
pub mod spawns;
pub mod status;
