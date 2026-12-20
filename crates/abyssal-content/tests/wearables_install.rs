// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Vanilla item wearables from the user's install
//! (`character-rendering.md` §5.6). Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-content -- --ignored`.

use abyssal_content::characters::LimbType;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_wearable_sprites() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR to a game install");
    let discovery = abyssal_content::discover(&install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| p.origin == abyssal_content::PackageOrigin::Vanilla)
        .cloned()
        .collect();
    shipped.sort_by_key(|p| !p.is_core);
    let resolver = CaseInsensitiveResolver::new();
    let reports = abyssal_content::load_package_files(
        &shipped,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let prefabs = abyssal_content::prefabs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    // Every wearable sprite names a limb and its texture exists (bare
    // names resolve in the item file's folder).
    let sprites: Vec<_> = prefabs
        .items
        .iter()
        .flat_map(|p| {
            p.wearables
                .iter()
                .flat_map(|w| &w.sprites)
                .map(move |s| (p, s))
        })
        .collect();
    assert!(sprites.len() > 900, "{}", sprites.len());
    let bad: Vec<_> = sprites
        .iter()
        .filter(|(_, s)| s.limb.is_none() || s.texture.is_none())
        .map(|(p, s)| (p.identifier.clone(), s.texture_path.clone()))
        .collect();
    assert!(bad.is_empty(), "{bad:?}");

    // The captain's job gear (`character-info.md` §11 example).
    let get = |id: &str| &prefabs.items[prefabs.item(id).expect(id)];
    let uniform = get("captainsuniform1");
    let limbs: Vec<_> = uniform.wearables[0]
        .sprites
        .iter()
        .map(|s| (s.limb, s.sprite.hide_limb, s.sprite.inherit_source_rect))
        .collect();
    assert!(limbs.contains(&(Some(LimbType::Torso), false, true)));
    assert!(limbs.contains(&(Some(LimbType::RightHand), true, true)));
    assert!(
        uniform.wearables[0].sprites[0]
            .texture_path
            .ends_with("Captain/captain_1.png")
    );
    let headset = get("headset");
    let s = &headset.wearables[0].sprites[0];
    assert_eq!(s.limb, Some(LimbType::Head));
    assert_eq!(s.sprite.source, [26.0, 317.0, 51.0, 64.0]);
    assert!(s.sprite.inherit_limb_depth && s.sprite.ignore_limb_scale);
    // Diving suits hide the other wearables.
    let suit = get("divingsuit");
    assert!(
        suit.wearables
            .iter()
            .flat_map(|w| &w.sprites)
            .any(|s| s.hide_other_wearables)
    );
}
