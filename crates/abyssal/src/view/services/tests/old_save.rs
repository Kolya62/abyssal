// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! A campaign saved by an old game version: its crew keeps the recipes it
//! had before recipes were learned, and its cabinets take storage boxes
//! (`submarine-format.md` §8.3 item 1).

use super::*;

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn an_old_campaign_keeps_what_it_could_do() {
    let content = load();
    let dir = Folder::new("old-save");
    let mut g = Game::new(&content, &dir, "English", (1280, 720), 1000);
    let rc = Arc::clone(&g.content);
    // Recipes the crew knows; cabinets whose every slot follows one list.
    let facts = |g: &Game| {
        let campaign = g.round.session.as_ref().and_then(|s| s.campaign());
        let known = campaign.expect("a campaign").unlocked_recipes.clone();
        let store = g.round.sim.inventories().expect("inventories");
        let cabinets = g.round.records.submarines[g.round.info.main_sub]
            .entities
            .iter()
            .filter(|e| match &e.kind {
                abyssal_sim::EntityKind::Item(i) => rc.prefabs.items[i.prefab]
                    .identifier
                    .eq_ignore_ascii_case("mediumsteelcabinet"),
                _ => false,
            })
            .filter_map(|e| store.owned_by(e.id).first().copied())
            .filter_map(|i| store.get(i)?.container())
            .map(|c| c.rules.iter().all(|r| r.list.is_none()) && c.plain_from.is_some())
            .collect::<Vec<bool>>();
        (known.iter().any(|r| r.identifier == "ic4block"), cabinets)
    };
    let (recipe, cabinets) = facts(&g);
    assert!(!recipe && !cabinets.is_empty() && !cabinets.contains(&true));
    let mut session = g.round.session.take().expect("session");
    session.archive.session.version = abyssal_formats::save::session::GameVersion([1, 0, 0, 0]);
    let old = Game::start(&content, Arc::clone(&rc), session, "English", (1280, 720));
    let (recipe, cabinets) = facts(&old);
    assert!(recipe, "the recipes are lost");
    assert!(!cabinets.is_empty() && !cabinets.contains(&false));
}
