// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The crew's bots and the candidates on a client: what the server says.
//!
//! Rules: `docs/specs/net-campaign.md` §7.2.

use super::*;

/// What the server says of the crew's bots.
#[derive(Debug, Clone, Default)]
pub struct Told {
    /// Who can be hired at the current location; their prefabs give them their titles.
    pub candidates: Vec<Candidate>,
    /// Who is to be hired.
    pub pending: Vec<Pending>,
    /// The bots, and whether they sit on the reserve bench.
    pub crew: Vec<(CharacterInfo, bool)>,
    /// Somebody has just got this name.
    pub renamed: Option<(u16, String)>,
}

pub(super) fn list<'a>(view: &'a RoundView<'_>) -> &'a [Member] {
    let session = view.session.as_deref();
    session.map_or(&[][..], |s| &s.services.hiring.told)
}

pub(super) fn members(view: &RoundView<'_>) -> Vec<Member> {
    let mut all = list(view).to_vec();
    for m in &mut all {
        m.character = who(view, m.info.id);
        if let Some(info) = m.character.and_then(|c| view.sim.character_info(c)) {
            m.info.clone_from(info);
        }
    }
    all
}

/// The character with an info id.
pub fn who(view: &RoundView<'_>, id: u16) -> Option<EntityId> {
    let briefs = view.sim.character_briefs().into_iter();
    { briefs.filter(|b| !b.removed).map(|b| b.id) }
        .find(|c| view.sim.character_info(*c).is_some_and(|i| i.id == id))
}

pub(super) fn forget(view: &mut RoundView<'_>, id: u16) {
    if let Some(s) = view.session.as_deref_mut() {
        s.services.hiring.told.retain(|m| m.info.id != id);
    }
}

/// Takes over what the server has said.
pub fn follow(view: &mut RoundView<'_>, content: &RoundContent, told: Told) {
    let Told {
        mut candidates,
        mut pending,
        crew,
        renamed,
    } = told;
    let sets = &content.outposts.npc_sets;
    for c in &mut candidates {
        let prefab = c.npc.as_ref().and_then(|(set, npc)| sets.find(set, npc));
        c.title = prefab.and_then(|p| npc_title(content, p));
    }
    // The original's server still names those it has just hired.
    pending.retain(|p| candidates.iter().any(|c| c.info.id == p.id));
    if let Some((id, name)) = renamed
        && let Some(character) = who(view, id)
    {
        view.sim.rename_character(character, &name);
    }
    dismiss(view, &crew);
    let Some(session) = view.session.as_deref_mut() else {
        return;
    };
    let hiring = &mut session.services.hiring;
    hiring.revision += 1;
    let members = crew.into_iter().enumerate();
    hiring.told = members
        .map(|(record, (info, bench))| Member {
            record,
            character: None,
            info,
            bench,
        })
        .collect();
    if let Some(here) = session.map.current_location {
        let place = session.map.locations.get(here);
        let offer = Offer {
            location_type: place.map_or_else(String::new, |l| l.location_type.clone()),
            factions: place.map_or_else(Default::default, |l| {
                [l.faction.clone(), l.secondary_faction.clone()]
            }),
            available: candidates,
            pending,
        };
        hiring.offers.clear();
        hiring.offers.insert(here, offer);
    }
}

/// Bots who are not in active service any more leave the crew list of the round.
fn dismiss(view: &mut RoundView<'_>, crew: &[(CharacterInfo, bool)]) {
    let players = &view.campaign.player_characters;
    let gone: Vec<EntityId> = { view.sim.crew_members().into_iter() }
        .filter(|c| !players.contains(c) && Some(*c) != view.sim.controlled())
        .filter(|c| {
            let id = view.sim.character_info(*c).map(|i| i.id);
            id.is_some_and(|id| !crew.iter().any(|(i, bench)| i.id == id && !bench))
        })
        .collect();
    for character in gone {
        view.sim.remove_from_crew(character, true, true);
    }
}
