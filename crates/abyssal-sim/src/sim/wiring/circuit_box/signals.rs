// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Signals through a box: box links after a connection's wire walk and
//! delivery into the box's outer input connections.
//! Rules: `docs/specs/circuit-box.md` §4.2, `docs/specs/signals.md` §6
//! step 3, §10.

use bevy_ecs::prelude::World;

use super::{BoxLink, BoxLinks, Feed};
use crate::sim::items;
use crate::sim::power::ConnId;
use crate::sim::signals::{self, Signal};

fn run_feeds(world: &mut World, input: ConnId, signal: &Signal) {
    let feeds = world
        .get_resource::<BoxLinks>()
        .and_then(|l| l.feeds.get(&input).cloned())
        .unwrap_or_default();
    for f in feeds {
        match f {
            Feed::Send { item, outer } => signals::send(world, item, outer, signal.clone()),
            // Direct delivery: no step increment, no recipient trail.
            Feed::Deliver { item, conn } => items::deliver(world, item, conn, signal, false),
        }
    }
}

/// The box links of connection `conn`, after its wires (`signals.md` §6
/// step 3).
pub(crate) fn walk_links(world: &mut World, conn: ConnId, signal: &Signal) {
    let links = world
        .get_resource::<BoxLinks>()
        .and_then(|l| l.links.get(&conn).cloned())
        .unwrap_or_default();
    for link in links {
        match link {
            BoxLink::Send { item, outer } => signals::send(world, item, outer, signal.clone()),
            BoxLink::Pin { input } => run_feeds(world, input, signal),
        }
    }
}

/// A signal delivered into a box's outer input connection reaches the
/// pin of that connection (§4.2). Returns whether `conn` is a fed pin.
pub(crate) fn deliver_into_box(world: &mut World, conn: ConnId, signal: &Signal) -> bool {
    let fed = world
        .get_resource::<BoxLinks>()
        .is_some_and(|l| l.feeds.contains_key(&conn));
    if fed {
        run_feeds(world, conn, signal);
    }
    fed
}
