// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The debugging aid that jumps about the campaign map
//! (`campaign-ui/01-campaign-map.md` §3.5), with its round change.

use abyssal_world::campaign::TransitionKind;
use abyssal_world::campaign::teleport::teleport;

use super::*;

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn a_far_outpost_is_loaded_at_once() {
    let content = load();
    let dir = Folder::new("teleport");
    let mut g = Game::new(&content, &dir, "English", (1280, 720), 1000);
    let rc = Arc::clone(&g.content);
    let (from, far) = {
        let map = &g.round.session.as_ref().expect("session").map;
        let here = map.current_location.expect("here");
        let far = (0..map.locations.len()).rev().find(|&l| {
            let outpost = map.locations[l].has_outpost(&rc.map, map.radiation.as_ref());
            outpost && map.connection_between(here, l).is_none() && !map.end_locations.contains(&l)
        });
        (here, far.expect("another outpost"))
    };
    let seed = |g: &Game| {
        let data = g.round.campaign.level.data.as_ref();
        data.expect("a level").seed.clone()
    };
    let before = seed(&g);
    assert!(teleport(&mut g.round.view(), &rc, far, true));
    assert_eq!(g.round.campaign.available.kind, TransitionKind::Teleport);
    let builder = RoundBuilderImpl::new(Arc::clone(&rc));
    let end = builder.end_round(&mut g.round, TransitionKind::Teleport, false);
    let end = end.expect("the round ends");
    let session = g.round.session.take().expect("session");
    assert_eq!(session.map.current_location, Some(far));
    eprintln!("{from} -> {far}, {:?}", end.summary.header);
    assert_eq!(
        end.summary.header.location,
        session.map.locations[far].display_name
    );
    let next = Game::start(&content, rc, session, "English", (1280, 720));
    assert_ne!(seed(&next), before);
    assert_eq!(next.round.campaign.level.start, Some(far));
    assert!(next.round.campaign.teleport_to.is_none());
}
