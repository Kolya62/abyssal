// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Jumping about the campaign map, a debugging aid (console command
//! `togglecampaignteleport`).
//!
//! Rules: `docs/specs/campaign-ui/01-campaign-map.md` §3.5.

use super::transition;
use crate::round::{RoundContent, RoundView};

/// Takes the party to a location. With `load`, and when it has an outpost,
/// nothing changes yet: the round has to end with the kind *teleport*
/// (answer `true`). Else the party is there at once, in the level that runs.
pub fn teleport(round: &mut RoundView<'_>, content: &RoundContent, to: usize, load: bool) -> bool {
    let Some(session) = round.session.as_deref_mut() else {
        return false;
    };
    let map = &mut session.map;
    let Some(place) = map.locations.get(to) else {
        return false;
    };
    let outpost = place.has_outpost(&content.map, map.radiation.as_ref());
    if let Some(c) = map
        .current_location
        .and_then(|from| map.connection_between(from, to))
        && let Some(c) = map.connections.get_mut(c)
    {
        c.passed = true;
    }
    if load && outpost {
        round.campaign.teleport_to = Some(to);
        super::round_state::refresh_transition(round, content);
        // Without a submarine that could leave nothing is available.
        let ready = round.campaign.available.next.is_some();
        if !ready {
            round.campaign.teleport_to = None;
        }
        return ready;
    }
    if load {
        tracing::warn!("location {to} has no outpost to load");
    }
    transition::set_location(map, Some(to));
    map.visit(to, true, true, false);
    transition::clear_selection(map);
    if let Some(c) = session.archive.session.campaign.as_mut() {
        c.stats.total_passed_levels = c.stats.total_passed_levels.saturating_add(1);
    }
    round.campaign.level.start = Some(to);
    round.campaign.level.end = None;
    super::round_end::progress_world(content, round, Some(to), 1);
    super::round_state::refresh_transition(round, content);
    false
}
