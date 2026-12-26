// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

use super::*;

fn names(kind: &'static Kind) -> Vec<&'static str> {
    kind.properties().map(|(_, p)| p.name).collect()
}

#[test]
fn every_property_is_told_once_the_most_special_first() {
    let turret = names(&TURRET);
    assert_eq!(
        &turret[..3],
        ["RecoilDistance", "SpinningBarrelDistance", "Reload"]
    );
    let powered = turret.iter().position(|n| *n == "MinVoltage").unwrap();
    assert_eq!(turret[powered - 1], "Spread");
    assert_eq!(*turret.last().unwrap(), "Msg");
    // `Scale` belongs to every map entity, and items have it at a place of their own.
    let item = names(&ITEM);
    assert_eq!(item.iter().filter(|n| **n == "Scale").count(), 1);
    let place = |n: &str| item.iter().position(|i| *i == n).unwrap();
    assert!(place("Scale") < place("SpriteColor") && place("Tags") < place("SpriteDepth"));
}

#[test]
fn components_are_known_by_their_elements() {
    assert_eq!(component("adder").name, "ArithmeticComponent");
    assert_eq!(component("LightComponent").name, "LightComponent");
    assert_eq!(component("greater").name, "EqualsComponent");
    assert_eq!(component("Throwable").name, "Holdable");
    assert_eq!(component("SonarTransducer").name, "Powered");
    assert_eq!(component("ladder").name, "ItemComponent");
    // A mod's own component is one all the same.
    assert_eq!(component("nobodyknowsit").name, "ItemComponent");
}

#[test]
fn values_are_written_like_the_original_does() {
    let text =
        |kind: &'static Kind, name: &str, value: &str| kind.property(name).unwrap().text(value);
    assert_eq!(text(&ITEM, "scale", "0.50").as_deref(), Some("0.5"));
    assert_eq!(
        text(&ITEM, "NonInteractable", "true").as_deref(),
        Some("True")
    );
    assert_eq!(
        text(&TURRET, "RotationLimits", " 0, 360.0").as_deref(),
        Some("0,360")
    );
    assert_eq!(
        text(&ITEM, "SpriteColor", "1,2,3").as_deref(),
        Some("1,2,3,255")
    );
    assert_eq!(
        text(&TURRET, "FriendlyTeamType", "ownsub").as_deref(),
        Some("OwnSub")
    );
    assert_eq!(text(&TURRET, "FriendlyTeamType", "nobody"), None);
    assert_eq!(text(&TURRET, "ShotsPerBurst", "much"), None);
    let scale = ITEM.property("Scale").unwrap();
    assert!(scale.same("1", "1.0") && !scale.same("1", "1.1"));
}

#[test]
fn defaults_are_values_of_their_types() {
    let kinds = COMPONENTS
        .iter()
        .map(|(_, k)| *k)
        .chain([&ITEM, &STRUCTURE]);
    for kind in kinds {
        for (_, p) in kind.properties() {
            if let Some(default) = p.default {
                assert_eq!(
                    p.text(default).as_deref(),
                    Some(default),
                    "{} {}",
                    kind.name,
                    p.name
                );
            }
            if let Some((least, most)) = p.range {
                assert!(least < most, "{} {}", kind.name, p.name);
            }
        }
    }
}
