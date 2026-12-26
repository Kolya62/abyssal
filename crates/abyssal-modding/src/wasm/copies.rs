// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `game.spread`: work on several cores (ADR 0036). Every part of the things gets a fresh copy of the
//! module, so that nothing depends on which core did what before.

use std::sync::Arc;

use abyssal_net::round_scripts::ScriptClient;
use bevy_ecs::prelude::World;
use rayon::prelude::*;

use super::Shared;
use super::game::Asked;
use super::interface::abyssal::modding::types::Thing;

/// How many things one part has. It is the same on every machine, whatever number of cores it has:
/// a mod may notice where one part ends and the next begins.
const PART: usize = 64;

/// Calls `chunk` for all parts; what they have asked for, in the order of the things.
pub fn spread(
    shared: &Arc<Shared>,
    world: &Arc<World>,
    clients: &Arc<Vec<ScriptClient>>,
    job: &str,
    things: &[Thing],
) -> wasmtime::Result<Vec<Asked>> {
    things
        .par_chunks(PART)
        .map(|part| {
            let (mut store, module) = shared.fresh(true)?;
            let state = store.data_mut();
            state.world = Some(Arc::clone(world));
            state.clients = Arc::clone(clients);
            let events = module.abyssal_modding_events();
            events.call_chunk(&mut store, job, part)?;
            Ok(std::mem::take(&mut store.data_mut().asked))
        })
        .collect()
}
