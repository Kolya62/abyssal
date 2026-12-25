// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The reserve bench of a multiplayer campaign: bots who belong to the crew and are not in the round.
//!
//! Rules: `docs/specs/net-campaign.md` §7.3.

use super::*;

/// Moves somebody between active service and the reserve bench; a pending hire will go there. Returns
/// false if nobody has this info id, or active service is full. A client asks for it.
///
/// Whoever is in the round stays until it ends.
pub fn toggle(view: &mut RoundView<'_>, id: u16) -> bool {
    let pending = offer(view).and_then(|o| o.pending(id));
    if is_client(view) {
        let known = pending.is_some() || told::list(view).iter().any(|m| m.info.id == id);
        if known {
            let pending = pending.is_some();
            ask(view, CrewAsk::Bench { info: id, pending });
        }
        return known;
    }
    if let Some(now) = pending {
        if now.bench && full(view) {
            return false;
        }
        let list = offer_mut(view).map(|o| &mut o.pending);
        if let Some(p) = list.and_then(|l| l.iter_mut().find(|p| p.id == id)) {
            p.bench = !now.bench;
        }
        return true;
    }
    let Some(record) = record_of(view, id) else {
        return false;
    };
    let room = crew_size(view) < MAX_CREW;
    let character = live(view, record);
    let campaign = view.session.as_deref_mut().and_then(|s| s.campaign_mut());
    let Some(r) = campaign.and_then(|c| c.crew.characters.get_mut(record)) else {
        return false;
    };
    if r.is_on_reserve_bench && !room {
        return false;
    }
    r.is_on_reserve_bench = !r.is_on_reserve_bench;
    // The round's end finds the character by it.
    r.info_id = id;
    tracing::info!(
        "{} goes to {}",
        r.name,
        if r.is_on_reserve_bench {
            "the reserve bench"
        } else {
            "active service"
        }
    );
    if let Some(character) = character {
        if r.is_on_reserve_bench {
            view.sim.forget_crew_info(character);
        } else {
            view.sim.remember_crew_info(character);
        }
    }
    true
}

/// The bots of a round that are on the bench by now still are who they were: this tells whether
/// `character` is the one of the record.
pub(crate) fn is_still(
    sim: &abyssal_sim::Simulation,
    record: &saved::CharacterInfo,
    character: EntityId,
) -> bool {
    { sim.character_info(character) }.is_some_and(|i| i.id == record.info_id)
}
