// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The services an outpost offers besides its stores: what each may do to
//! the campaign and the running round. The windows are the client's.
//!
//! Rules: `docs/specs/campaign-ui/02-crew-hiring.md` (hiring),
//! `04-medical-clinic.md` (clinic), `03-upgrades-shipyard.md` (upgrades,
//! repairs, submarines).

pub mod clinic;
pub mod hiring;
pub mod refit;
pub mod shipyard;

use crate::campaign::reputation;
use crate::home_harbor::outpost::money_spent;
use crate::map::Location;
use crate::round::{RoundContent, RoundView};

/// What the services remember while the session lives (not saved).
#[derive(Debug, Clone, Default)]
pub struct Services {
    /// Candidates for hire per location.
    pub hiring: hiring::Hiring,
    /// Pending heals.
    pub clinic: clinic::Clinic,
    /// Exchanged items of the submarine.
    pub refit: refit::Refit,
    /// The submarine the crew changes to.
    pub shipyard: shipyard::Shipyard,
}

/// The campaign's money.
pub fn balance(view: &RoundView<'_>) -> i32 {
    view.session
        .as_deref()
        .and_then(|s| s.campaign())
        .map_or(0, |c| c.wallet.balance)
}

/// The current location.
pub fn location<'a>(view: &'a RoundView<'_>) -> Option<&'a Location> {
    let map = &view.session.as_deref()?.map;
    map.locations.get(map.current_location?)
}

/// What part of a price the current location's faction lets off, at most
/// `most` at the best reputation; negative at a bad one.
fn discount(view: &RoundView<'_>, content: &RoundContent, most: f32) -> f32 {
    let campaign = view.session.as_deref().and_then(|s| s.campaign());
    location(view)
        .and_then(|l| l.faction.as_deref())
        .and_then(|f| content.map.faction(f))
        .zip(campaign)
        .filter(|(f, _)| f.max_reputation.trunc() != 0.0)
        .map_or(0.0, |(f, c)| {
            reputation::value(c, f) / f.max_reputation.trunc() * most
        })
}

/// Takes `price` from the campaign's money; false (and nothing taken) when
/// there is not enough (`campaign-ui/README.md` S4).
pub fn pay(view: &mut RoundView<'_>, content: &RoundContent, price: i32) -> bool {
    let Some(s) = view.session.as_deref_mut() else {
        return false;
    };
    let Some(c) = s.campaign_mut() else {
        return false;
    };
    if c.wallet.balance < price {
        return false;
    }
    if price != 0 {
        c.wallet.set_balance(c.wallet.balance.saturating_sub(price));
    }
    money_spent(&mut s.map, &content.map, price);
    true
}
