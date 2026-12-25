// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Hiring somebody to go on as, for a player whose character is dead for good.
//!
//! Rules: `docs/specs/net-campaign.md` §7.4.

use super::*;

/// What a candidate costs who takes the place of a dead character. `percent`: the server setting
/// `ReplaceCostPercentage`.
#[must_use]
pub fn price(view: &RoundView<'_>, info: &CharacterInfo, percent: f32) -> i32 {
    // Matches original behaviour: rounded to the even number in the middle.
    (super::price(view, info) as f32 * (percent / 100.0)).round_ties_even() as i32
}

/// Whether the acting player could have this candidate.
#[must_use]
pub fn affordable(
    view: &RoundView<'_>,
    content: &RoundContent,
    candidate: &Candidate,
    percent: f32,
) -> bool {
    enough_reputation(view, content, candidate)
        && crate::services::balance(view) >= price(view, &candidate.info, percent)
}

/// A client's player wants to go on as this candidate. The server hires them, takes the money and
/// gives control of them.
pub fn wish(view: &mut RoundView<'_>, id: u16) {
    ask(view, CrewAsk::GoOnAs(id));
}

/// Hires a candidate for the acting player. They are in the crew list then, without a body. Returns
/// false if there is no such candidate, or not enough money or reputation.
pub fn hire(view: &mut RoundView<'_>, content: &RoundContent, id: u16, percent: f32) -> bool {
    let Some(candidate) = offer(view).and_then(|o| o.candidate(id)).cloned() else {
        return false;
    };
    let cost = price(view, &candidate.info, percent);
    if !affordable(view, content, &candidate, percent) || !crate::services::pay(view, content, cost)
    {
        return false;
    }
    let bench = { offer(view).and_then(|o| o.pending(id)) }.is_some_and(|p| p.bench);
    if let Some(o) = offer_mut(view) {
        o.available.retain(|a| a.info.id != id);
        o.pending.retain(|p| p.id != id);
    }
    if let Some(campaign) = view.session.as_deref_mut().and_then(|s| s.campaign_mut()) {
        let mut r = record(content, &candidate);
        r.is_on_reserve_bench = bench;
        campaign.crew.characters.push(r);
    }
    tracing::info!("hired {} for {cost} to go on as", candidate.info.name);
    true
}
