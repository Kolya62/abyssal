// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Cheats, the campaign that remembers them, and the achievements they end.
//!
//! Rules: `docs/specs/debug-console.md` §8, `docs/specs/achievements.md` §1.

use abyssal_formats::save::session::Campaign;
use abyssal_ui::console::ConsoleCore;

use crate::play::steam::Seat;

/// Keeps the three in step in a round of the player's own. True if the campaign has just brought
/// cheats with it: the player has to be told.
pub fn follow(seat: &mut Seat, core: &mut ConsoleCore, campaign: Option<&mut Campaign>) -> bool {
    let brought = campaign.as_ref().is_some_and(|c| c.cheats_enabled);
    let news = brought && !core.achievements_disabled();
    if news {
        core.go_on_cheating();
    }
    if core.achievements_disabled() {
        seat.cheated();
        if let Some(campaign) = campaign {
            campaign.cheats_enabled = true;
        }
    }
    news
}

#[cfg(test)]
mod tests {
    use abyssal_ui::console::{ConsoleConfig, Stamp};

    use super::*;

    fn console() -> ConsoleCore {
        ConsoleCore::new(ConsoleConfig::default(), Box::new(Stamp::default))
    }

    #[test]
    fn whoever_cheats_marks_the_campaign_and_earns_nothing() {
        let (mut seat, mut core) = (Seat::default(), console());
        let mut campaign = Campaign::default();
        assert!(!follow(&mut seat, &mut core, Some(&mut campaign)));
        assert!(!campaign.cheats_enabled);
        core.execute("enablecheats");
        assert!(!follow(&mut seat, &mut core, Some(&mut campaign)));
        assert!(campaign.cheats_enabled);
        assert!(!seat.cheated(), "it is known already");
    }

    #[test]
    fn a_campaign_brings_its_cheats_back() {
        let (mut seat, mut core) = (Seat::default(), console());
        let mut campaign = Campaign {
            cheats_enabled: true,
            ..Campaign::default()
        };
        assert!(follow(&mut seat, &mut core, Some(&mut campaign)));
        assert!(core.cheats_enabled() && core.achievements_disabled());
        assert!(!seat.cheated());
        // The player is told once.
        assert!(!follow(&mut seat, &mut core, Some(&mut campaign)));
    }
}
