// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What the header of a saved submarine says about the state it is in.
//!
//! Rules: `docs/specs/submarine-format.md` §4.9 step 5.

use abyssal_sim::{Simulation, Submarine};

use super::capture::{Doc, ItemIndex};
use super::leave::LOW_FUEL;

/// Writes the values that a round changes: whether fuel is low, and how
/// many crates fit in.
pub fn write(doc: &mut Doc<'_>, sim: &Simulation, subs: &[Submarine], items: &ItemIndex) {
    let player = |s: &usize| {
        subs.get(*s)
            .is_some_and(|s| s.sub_type.trim().eq_ignore_ascii_case("player"))
    };
    let mut connected = sim.connected_submarines(doc.sub);
    connected.retain(player);
    let fuel: f32 = items
        .iter()
        .filter(|i| connected.contains(&i.sub))
        .filter(|i| i.tags.iter().any(|t| t.eq_ignore_ascii_case("reactorfuel")))
        .map(|i| i.condition.0)
        .sum();
    let low = abyssal_xml::format::bool_s(fuel < LOW_FUEL);
    let old = doc.root.attr("lowfuel");
    if !old.unwrap_or("False").trim().eq_ignore_ascii_case(low) {
        doc.root.set_attr("lowfuel", low);
    }
    let own: usize = sim
        .cargo_containers(doc.sub)
        .iter()
        .map(|c| c.capacity)
        .sum();
    // As they were loaded: they count what is docked to them, too.
    let linked: i64 = doc
        .root
        .elements()
        .filter(|(_, e)| e.is("LinkedSubmarine"))
        .filter_map(|(_, e)| e.attr("cargocapacity")?.trim().parse::<i64>().ok())
        .sum();
    let capacity = (own as i64 + linked).to_string();
    if doc.root.attr("cargocapacity").map(str::trim) != Some(capacity.as_str()) {
        doc.root.set_attr("cargocapacity", capacity);
    }
}
