// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! How much of a tick the mods take, for measurements (`RUST_LOG=abyssal::pace=debug`): every 300
//! ticks what was called, how often, and how long it took.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use bevy_ecs::prelude::{Resource, World};

/// The ticks of one report.
const TICKS: u32 = 300;

#[derive(Default)]
struct Counts {
    ticks: u32,
    by: HashMap<String, (u32, Duration)>,
}

/// The counts. The lock is only taken while somebody measures, and by one thread: whether a mod hears of
/// something is asked with a world that cannot be changed.
#[derive(Resource, Default)]
struct Spent(Mutex<Counts>);

/// Whether anybody wants to know.
pub fn wanted() -> bool {
    tracing::enabled!(target: "abyssal::pace", tracing::Level::DEBUG)
}

/// Mods begin in this world.
pub(crate) fn prepare(world: &mut World) {
    if wanted() {
        world.init_resource::<Spent>();
    }
}

/// When something began, if it is measured.
pub fn begin() -> Option<Instant> {
    wanted().then(Instant::now)
}

/// Something that began then is over. Its time includes what was called meanwhile.
pub fn end(world: &World, since: Option<Instant>, what: impl FnOnce() -> String) {
    let Some(since) = since else { return };
    let took = since.elapsed();
    if let Some(mut counts) = { world.get_resource::<Spent>() }.and_then(|s| s.0.lock().ok()) {
        let (count, time) = counts.by.entry(what()).or_default();
        *count += 1;
        *time += took;
    }
}

/// A tick is over.
pub fn tick(world: &World) {
    let spent = world.get_resource::<Spent>();
    let Some(mut counts) = spent.and_then(|s| s.0.lock().ok()) else {
        return;
    };
    counts.ticks += 1;
    if counts.ticks < TICKS {
        return;
    }
    let mut all: Vec<_> = std::mem::take(&mut *counts).by.into_iter().collect();
    all.sort_by_key(|(_, (_, time))| std::cmp::Reverse(*time));
    for (what, (count, time)) in all.iter().take(30) {
        let each = |v: f32| v / TICKS as f32;
        tracing::debug!(
            target: "abyssal::pace",
            "mods: {:.3} ms a tick, {:.2} times: {what}",
            each(time.as_secs_f32() * 1000.0),
            each(*count as f32),
        );
    }
}
