// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The warning of a round whose perks do not fit its submarines.
//!
//! Rules: `docs/specs/net-pvp.md` §5.2.

use abyssal_net::duel::StartWarning;
use abyssal_ui::screens::net_warning::{StartWarningBox, UselessPerk};

use super::*;

/// The perks a warning names.
fn useless(content: &LobbyContent, warning: &StartWarning) -> Vec<UselessPerk> {
    { [&warning.first, &warning.second].into_iter() }
        .flat_map(|(sub, perks)| perks.iter().map(move |number| (sub, number)))
        .filter_map(|(sub, number)| {
            let perk = content.perks.iter().find(|p| p.number == *number)?;
            Some(UselessPerk {
                name: perk.name.clone(),
                category: perk.category_name.clone(),
                submarine: sub.clone(),
            })
        })
        .collect()
}

impl Stage {
    /// Shows the warning as long as there is one, and stops the round if the player wants that.
    pub(super) fn follow_warning(&mut self, desk: &mut Desk, events: &[UiEvent]) {
        let t = desk.texts();
        let Some(link) = &mut desk.link else {
            return self.close_warning();
        };
        if std::mem::take(&mut link.start_stopped) {
            desk.model.reset_ready();
        }
        let now = link.now();
        let left = |until: f64| (until - now) as f32;
        let Some((warning, until)) = &link.warned else {
            return self.close_warning();
        };
        if *link.session.phase() != Phase::Lobby || left(*until) < -5.0 {
            link.warned = None;
            return self.close_warning();
        }
        let until = *until;
        let shown = match &mut self.warning {
            Some(shown) => shown,
            None => {
                let perks = useless(&desk.content, warning);
                let new = StartWarningBox::build(&mut self.ui, &t, &perks, left(until));
                self.warning.insert(new)
            }
        };
        shown.show(&mut self.ui, &t, left(until));
        if shown.stops(events) {
            link.session.stop_start();
            link.warned = None;
            desk.model.reset_ready();
            self.close_warning();
        }
    }

    pub(super) fn close_warning(&mut self) {
        if let Some(shown) = self.warning.take() {
            shown.close(&mut self.ui);
        }
    }
}
