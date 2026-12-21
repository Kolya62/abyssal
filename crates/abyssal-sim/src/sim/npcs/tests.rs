// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tests of the outpost NPC rules (`npc-interactions.md` §1.1, §1.2;
//! `outpost-generation.md` §18.8).

use super::*;

#[test]
fn interaction_types_parse_and_classify() {
    assert_eq!(InteractionType::parse("store"), InteractionType::Store);
    assert_eq!(
        InteractionType::parse(" MedicalClinic "),
        InteractionType::MedicalClinic
    );
    assert_eq!(InteractionType::parse("bogus"), InteractionType::None);
    for (i, t) in InteractionType::ALL.iter().enumerate() {
        assert_eq!(*t as usize, i, "wire values in order");
    }
    // §1.1: hostility disables everything but None, Store and Examine.
    let disabled: Vec<_> = InteractionType::ALL
        .into_iter()
        .filter(|t| t.disabled_by_hostility())
        .collect();
    assert!(!disabled.contains(&InteractionType::Store));
    assert!(!disabled.contains(&InteractionType::Examine));
    assert!(disabled.contains(&InteractionType::Crew));
    assert!(disabled.contains(&InteractionType::Talk));
    let services: Vec<_> = InteractionType::ALL
        .into_iter()
        .filter(|t| t.is_service())
        .collect();
    assert!(!services.contains(&InteractionType::Talk));
    assert!(services.contains(&InteractionType::PurchaseSub));
    assert_eq!(
        InteractionType::Upgrade.hint_key(),
        "CampaignInteraction.Upgrade"
    );
}

#[test]
fn normalized_reputation_and_the_hostile_line() {
    let r = |v: f32| FactionReputation {
        identifier: "f".to_owned(),
        value: v,
        min: -100.0,
        max: 100.0,
    };
    assert!((r(0.0).normalized() - 0.5).abs() < 1e-6);
    assert!(r(-61.0).normalized() < HOSTILE_REPUTATION);
    assert!(r(-60.0).normalized() >= HOSTILE_REPUTATION - 1e-6);
}

#[test]
fn spawn_positions_stay_inside_the_hull() {
    let hull = [0.0, 0.0, 400.0, 200.0];
    assert_eq!(clamp_in_hull([-20.0, 10.0], &hull), [50.0, -50.0]);
    assert_eq!(clamp_in_hull([500.0, -300.0], &hull), [350.0, -150.0]);
    // A hull narrower than two margins keeps its centre on that axis.
    assert_eq!(
        clamp_in_hull([5.0, -90.0], &[0.0, 0.0, 80.0, 200.0]),
        [40.0, -90.0]
    );
    assert!(contains(&hull, [10.0, -10.0]));
    assert!(!contains(&hull, [10.0, 10.0]));
}
