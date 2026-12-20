// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Vanilla particle prefabs from the user's install (`particles.md` §2.7).
//! Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-content -- --ignored`.

use abyssal_content::prefabs::particles::{DrawOrder, DrawTarget, ParticleBlend};
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_particle_prefabs() {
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
    let p = abyssal_content::prefabs::particles::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    assert!(p.errors.is_empty(), "{:#?}", p.errors);
    assert_eq!(p.prefabs.len(), 152);
    let count = |f: &dyn Fn(&abyssal_content::prefabs::particles::ParticlePrefab) -> bool| {
        p.prefabs.iter().filter(|x| f(x)).count()
    };
    assert_eq!(count(&|x| x.draw_target == DrawTarget::BOTH), 81);
    assert_eq!(count(&|x| x.draw_target == DrawTarget::WATER), 39);
    assert_eq!(count(&|x| x.blend == ParticleBlend::Additive), 64);
    assert_eq!(count(&|x| x.draw_always), 2);
    assert_eq!(count(&|x| x.use_collision), 60);
    let sheets: usize = p
        .prefabs
        .iter()
        .map(|x| x.sprites.iter().filter(|s| s.sheet.is_some()).count())
        .sum();
    assert_eq!(sheets, 80);
    let subs: usize = p.prefabs.iter().map(|x| x.sub_emitters.len()).sum();
    assert_eq!(subs, 3);
    let missing: Vec<_> = p
        .prefabs
        .iter()
        .flat_map(|x| x.sprites.iter().map(move |s| (&x.identifier, s)))
        .filter(|(_, s)| s.sprite.texture.is_none())
        .map(|(id, s)| (id.clone(), s.sprite.texture_raw.clone()))
        .collect();
    assert!(missing.is_empty(), "{missing:?}");

    let splash = p.get("watersplash").expect("watersplash");
    assert_eq!(splash.lifetime, 1.25);
    assert_eq!(splash.velocity_change, [0.0, -980.0]);
    assert_eq!(splash.collision_radius, 30.0);
    assert_eq!(splash.draw_order, DrawOrder::Default);
    let spatter = p.get("waterspatter").expect("waterspatter");
    assert_eq!(spatter.draw_order, DrawOrder::Foreground);
    assert_eq!(spatter.sprites.len(), 3);
    assert_eq!(spatter.sprites[0].sheet.map(|s| s.frame_count()), Some(32));
    let bubbles = p.get("bubbles").expect("bubbles");
    assert_eq!(bubbles.priority, -1);
    assert_eq!(bubbles.draw_target, DrawTarget::WATER);
    let drop = p.get("waterdrop").expect("waterdrop");
    assert_eq!(drop.velocity_change_water, [0.0, -500.0]);
    assert_eq!(drop.water_drag, 0.3);
}
