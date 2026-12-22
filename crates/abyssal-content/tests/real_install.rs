// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tests against the user's real game install. Ignored by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test -p abyssal-content -- --ignored`.

use abyssal_platform::{CaseInsensitiveResolver, GameInstall, OriginalUserData};

fn install() -> GameInstall {
    GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR to a game install")
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn every_vanilla_and_dlc_file_loads_without_errors() {
    let install = install();
    let discovery = abyssal_content::discover(&install, OriginalUserData::locate().as_ref(), &[]);
    assert!(
        discovery.problems.is_empty(),
        "unreadable packages: {:?}",
        discovery.problems
    );
    assert_eq!(
        discovery.core_packages().count(),
        1,
        "exactly one core package"
    );

    let shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| {
            matches!(
                p.origin,
                abyssal_content::PackageOrigin::Vanilla | abyssal_content::PackageOrigin::Dlc
            )
        })
        .cloned()
        .collect();
    for pkg in &shipped {
        assert!(
            pkg.fatal_errors.is_empty(),
            "{}: {:?}",
            pkg.name,
            pkg.fatal_errors
        );
    }
    let reports = abyssal_content::load_package_files(
        &shipped,
        &discovery.packages,
        &install.root,
        &CaseInsensitiveResolver::new(),
    );
    let errors: Vec<String> = reports
        .iter()
        .flat_map(|r| &r.files)
        .filter_map(|(entry, result)| match result {
            Err(e) => Some(format!("{}: {e}", entry.path.raw())),
            Ok(file) => file
                .xml_error
                .as_ref()
                .map(|e| format!("{}: {e}", entry.path.raw())),
        })
        .collect();
    assert!(errors.is_empty(), "load errors: {errors:#?}");
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn vanilla_targets_the_supported_version() {
    let install = install();
    let discovery = abyssal_content::discover(&install, None, &[]);
    let vanilla = discovery.core_packages().next().expect("vanilla package");
    assert!(vanilla.game_version.is_some_and(|v| v.is_supported()));
}

/// Every mod in `ABYSSAL_TEST_MODS_DIR` (one mod per subfolder, e.g. a
/// steamcmd `workshop/content/602960` folder) that has an `expectedhash` must
/// hash to exactly that value. This verifies the hash algorithm end to end.
#[test]
#[ignore = "needs the game install and ABYSSAL_TEST_MODS_DIR"]
fn mods_hash_to_their_expected_hash() {
    let mods_dir = std::env::var_os("ABYSSAL_TEST_MODS_DIR")
        .map(std::path::PathBuf::from)
        .expect("set ABYSSAL_TEST_MODS_DIR to a folder of mods");
    let install = install();
    let discovery = abyssal_content::discover(&install, None, std::slice::from_ref(&mods_dir));
    let mods: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| p.manifest.starts_with(&mods_dir) && p.expected_hash.is_some())
        .cloned()
        .collect();
    assert!(
        !mods.is_empty(),
        "no mod with expectedhash in {}",
        mods_dir.display()
    );
    let reports = abyssal_content::load_package_files(
        &mods,
        &discovery.packages,
        &install.root,
        &CaseInsensitiveResolver::new(),
    );
    for (pkg, report) in mods.iter().zip(&reports) {
        assert_eq!(
            report.expected_hash_ok(pkg),
            Some(true),
            "{}: computed {}, expected {:?}",
            pkg.name,
            report.hash,
            pkg.expected_hash
        );
    }
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn map_prefabs_load_without_errors() {
    let install = install();
    let discovery = abyssal_content::discover(&install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| {
            matches!(
                p.origin,
                abyssal_content::PackageOrigin::Vanilla | abyssal_content::PackageOrigin::Dlc
            )
        })
        .cloned()
        .collect();
    // Core first (priority 0).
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
    assert!(prefabs.errors.is_empty(), "{:#?}", prefabs.errors);
    // map-entity-prefabs.md §7: 1,649 distinct base items; two of the 23
    // DLC overrides (`adminterminal`, `descendantmonitor1`) have no base and
    // add new prefabs. 1,521 structures.
    assert_eq!(prefabs.items.len(), 1_651);
    assert_eq!(prefabs.structures.len(), 1_521);
    let missing: Vec<_> = prefabs
        .structures
        .iter()
        .filter_map(|s| {
            s.sprite
                .as_ref()
                .filter(|sp| sp.texture.is_none())
                .map(|sp| (&s.identifier, &sp.texture_raw))
        })
        .chain(prefabs.items.iter().filter_map(|i| {
            i.sprite
                .as_ref()
                .filter(|sp| sp.texture.is_none())
                .map(|sp| (&i.identifier, &sp.texture_raw))
        }))
        .collect();
    assert!(missing.is_empty(), "{missing:#?}");
}

/// Loads every vanilla and DLC character with its ragdoll and animations and
/// checks values `docs/specs/character-params.md` §7 quotes.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn characters_load_without_errors() {
    use abyssal_content::characters::{AnimationDetail, AnimationType as T, CanEnterSubmarine};

    let install = install();
    let discovery = abyssal_content::discover(&install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| {
            matches!(
                p.origin,
                abyssal_content::PackageOrigin::Vanilla | abyssal_content::PackageOrigin::Dlc
            )
        })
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
    let c = abyssal_content::characters::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    assert!(c.errors.is_empty(), "{:#?}", c.errors);
    assert!(c.deferred_errors.is_empty(), "{:#?}", c.deferred_errors);
    // Vanilla 1.15.40.0 names a file it does not have; the original finds
    // out only when a crawler turns (`afflictions.md` §7.2.1).
    let unexpected: Vec<_> = c
        .warnings
        .iter()
        .filter(|(_, w)| !w.starts_with("Crawlerhusk: husk appendage"))
        .collect();
    assert!(unexpected.is_empty(), "{unexpected:#?}");
    eprintln!(
        "{} species, {} ragdoll instances, {} animation instances",
        c.species.len(),
        c.ragdolls.len(),
        c.animations.len()
    );
    // 73 vanilla + 13 Home & Harbor character files.
    assert_eq!(c.species.len(), 86);
    assert!(c.species.iter().all(|s| s.ragdoll.is_some()));
    assert!(c.animations.iter().all(|a| a.params.loaded));
    for inst in &c.ragdolls {
        assert!(
            inst.params.validate().is_empty(),
            "{}",
            inst.source.display()
        );
    }

    let near = |a: f32, b: f32, eps: f32| (a - b).abs() <= eps;
    let deg = |r: f32| r.to_degrees();
    let speed = |s: &str, t: T| c.animation(s, t).unwrap().common.movement_speed;

    // §7.1 Human.
    let human = c.get("human").unwrap();
    assert!(human.params.humanoid && human.params.can_interact && human.params.needs_air);
    assert_eq!(
        (human.params.noise, human.params.visibility),
        (150.0, 150.0)
    );
    assert_eq!(human.params.simple_physics_distance_offscreen, 500.0);
    let r = c.ragdoll("human").unwrap();
    assert_eq!((r.limb_scale, r.joint_scale), (0.5, 0.5));
    assert_eq!(r.collider_height_from_floor, 140.0);
    assert!(near(r.collider_height_from_floor_sim(), 0.70, 1e-6));
    assert_eq!(r.impact_tolerance, 7.5);
    assert_eq!(r.spritesheet_orientation, 180.0);
    assert_eq!(r.can_enter_submarine, CanEnterSubmarine::True);
    let colliders: Vec<_> = r.colliders.iter().map(|c| (c.radius, c.height)).collect();
    assert_eq!(colliders, [(30.0, 110.0), (30.0, 80.0)]);
    assert_eq!(r.limbs.len(), 15);
    assert_eq!(r.limbs[11].density, 12.0);
    assert_eq!(r.limbs[12].angular_damping, 1000.0);
    assert!(near(r.total_mass(), 10.76, 0.01), "{}", r.total_mass());
    assert_eq!(human.animations.len(), 5);
    // No vanilla file writes `iscontainable`: the mass rule decides.
    assert!(human.is_containable(r));
    assert!(
        !c.get("hammerhead")
            .unwrap()
            .is_containable(c.ragdoll("hammerhead").unwrap())
    );

    // §7.2 Crawler.
    let r = c.ragdoll("crawler").unwrap();
    assert_eq!((r.limb_scale, r.joint_scale), (0.65, 0.65));
    assert_eq!(r.collider_height_from_floor, 40.0);
    assert_eq!(r.impact_tolerance, 10.0);
    assert_eq!(r.spritesheet_orientation, 90.0);
    assert_eq!(
        (r.colliders[0].radius, r.colliders[0].height),
        (50.0, 120.0)
    );
    assert_eq!(r.limbs.len(), 18);
    assert!(near(r.total_mass(), 23.10, 0.01), "{}", r.total_mass());
    assert!(near(speed("crawler", T::Walk), 1.5456, 1e-4));
    assert!(near(speed("crawler", T::Run), 5.0244, 1e-4));
    assert!(near(speed("crawler", T::SwimSlow), 4.0, 1e-4));
    assert!(near(speed("crawler", T::SwimFast), 8.0, 1e-4));
    let walk = c.animation("crawler", T::Walk).unwrap();
    assert!(near(walk.common.cycle_speed, 3.7959, 1e-4));
    assert!(near(deg(walk.common.torso_angle), 12.0, 1e-4));
    let AnimationDetail::FishGrounded(g, f) = &walk.detail else {
        panic!("fish walk expected");
    };
    assert!(near(deg(f.collider_stand_angle), 90.0, 1e-4));
    assert_eq!((g.step_lift_amount, g.step_lift_frequency), (20.0, 1.0));
    assert_eq!((f.flip_cooldown, f.flip_delay), (3.0, 1.0));
    let slow = c.animation("crawler", T::SwimSlow).unwrap();
    let AnimationDetail::FishSwim(s, f) = &slow.detail else {
        panic!("fish swim expected");
    };
    assert_eq!(s.steer_torque, 10.0);
    assert!(near(f.wave_amplitude, 5.6943, 1e-4) && near(f.wave_length, 40.9427, 1e-4));
    assert!(!f.mirror && f.rotate_towards_movement);
    assert!(near(deg(slow.common.head_angle), 141.0, 1e-3));

    // §7.3 Mudraptor.
    let r = c.ragdoll("mudraptor").unwrap();
    assert_eq!(
        (
            r.limb_scale,
            r.collider_height_from_floor,
            r.impact_tolerance
        ),
        (0.4, 170.0, 30.0)
    );
    assert_eq!(r.limbs.len(), 31);
    assert!(near(r.total_mass(), 24.49, 0.01), "{}", r.total_mass());
    assert!(near(speed("mudraptor", T::Walk), 1.8, 1e-4));
    assert!(near(speed("mudraptor", T::Run), 7.0, 1e-4));
    assert!(near(speed("mudraptor", T::SwimSlow), 2.5, 1e-4));
    assert!(near(speed("mudraptor", T::SwimFast), 6.5, 1e-4));
    let run = c.get("mudraptor").unwrap().animations[1];
    assert_eq!(run.0, T::Run);
    assert!(
        c.animations[run.1]
            .source
            .as_ref()
            .unwrap()
            .ends_with("MudraptorRun.xml")
    );

    // §7.4 Hammerhead.
    let hammerhead = c.get("hammerhead").unwrap();
    let r = c.ragdoll("hammerhead").unwrap();
    assert_eq!(r.impact_tolerance, 75.0);
    assert_eq!(r.can_enter_submarine, CanEnterSubmarine::False);
    assert!(!r.can_walk);
    assert!(near(r.total_mass(), 197.8, 0.1), "{}", r.total_mass());
    let types: Vec<_> = hammerhead.animations.iter().map(|(t, _)| *t).collect();
    assert_eq!(types, [T::SwimSlow, T::SwimFast]);
    let slow = c.animation("hammerhead", T::SwimSlow).unwrap();
    assert_eq!(
        (
            slow.common.movement_speed,
            slow.swim().unwrap().steer_torque
        ),
        (8.0, 40.0)
    );
    assert!(near(deg(slow.common.head_angle), 90.0, 1e-3));
    let fast = c.animation("hammerhead", T::SwimFast).unwrap();
    assert_eq!(fast.common.movement_speed, 12.0);
    let AnimationDetail::FishSwim(_, f) = &fast.detail else {
        panic!("fish swim expected");
    };
    assert!(near(f.wave_amplitude, 86.0986, 1e-3) && near(f.wave_length, 124.1194, 1e-3));
    assert!(!f.flip && !f.mirror);

    // §7.5 Husk.
    let husk = c.get("husk").unwrap();
    assert!(husk.params.humanoid && husk.params.force_slow_climbing);
    assert!(near(speed("husk", T::Walk), 0.4647, 1e-4));
    assert!(near(speed("husk", T::Run), 2.3546, 1e-4));
    assert!(near(speed("husk", T::Crouch), 0.7041, 1e-4));
    assert!(near(speed("husk", T::SwimSlow), 0.6258, 1e-4));
    assert!(near(speed("husk", T::SwimFast), 2.5, 1e-4));
    let run = c.animation("husk", T::Run).unwrap();
    assert_eq!(run.grounded().unwrap().backwards_movement_multiplier, 0.0);
    assert_eq!(c.ragdoll("husk").unwrap().impact_tolerance, 7.5);

    // §7.6 Moloch.
    let r = c.ragdoll("moloch").unwrap();
    assert_eq!(r.impact_tolerance, 100.0);
    assert!(!r.can_walk && r.can_enter_submarine == CanEnterSubmarine::False);
    assert!(near(r.total_mass(), 1119.0, 1.0), "{}", r.total_mass());
    let slow = c.animation("moloch", T::SwimSlow).unwrap();
    let AnimationDetail::FishSwim(_, f) = &slow.detail else {
        panic!("fish swim expected");
    };
    assert_eq!(slow.common.movement_speed, 2.0);
    assert!(!f.rotate_towards_movement && f.use_sine_movement);
    assert!(near(speed("moloch", T::SwimFast), 6.5, 1e-4));

    // §3.3, §7.7 variants.
    let scaled = |s: &str| c.scaled_ragdoll(s).unwrap();
    let hatchling = scaled("crawler_hatchling");
    assert!(near(hatchling.limb_scale, 0.325, 1e-6) && near(hatchling.joint_scale, 0.325, 1e-6));
    assert_eq!(
        (hatchling.texture_scale, hatchling.source_rect_scale),
        (1.0, 0.5)
    );
    assert!(near(scaled("crawler_large").limb_scale, 0.845, 1e-6));
    let veteran = scaled("mudraptor_veteran");
    assert!(near(veteran.limb_scale, 0.55, 1e-6));
    assert_eq!(
        c.get("mudraptor_veteran")
            .unwrap()
            .impact_tolerance(&veteran),
        60.0
    );
    assert!(near(scaled("moloch_m").limb_scale, 1.2, 1e-6));
    assert!(near(scaled("hammerhead_mnamed").limb_scale, 1.3, 1e-6));
    let instance = |s: &str| c.get(s).unwrap().ragdoll.unwrap();
    for (variant, parent) in [
        ("hammerhead_m", "hammerhead"),
        ("hammerheadgold_m", "hammerheadgold"),
        ("crawlerbroodmother_m", "crawlerbroodmother"),
        ("fractalguardian3", "fractalguardian2"),
        ("mudraptor_passive", "mudraptor"),
    ] {
        assert_eq!(instance(variant), instance(parent), "{variant} shares");
    }
    for (variant, parent) in [
        ("crawler_large", "crawler"),
        ("crawler_hatchling", "crawler"),
        ("hammerhead_mnamed", "hammerhead"),
        ("moloch_m", "moloch"),
        ("mudraptor_veteran", "mudraptor"),
        ("doomworm", "endworm"),
    ] {
        assert_ne!(instance(variant), instance(parent), "{variant} separate");
        assert_eq!(
            c.ragdolls[instance(variant)].source,
            c.ragdolls[instance(parent)].source
        );
    }
    // §4.4, §7.7: Humanhusk has no Ragdolls folder; the husk step gives it
    // the very same instance as Human, cached under (human,
    // HumanDefaultRagdoll).
    assert_eq!(instance("humanhusk"), instance("human"));
    let shared = &c.ragdolls[instance("human")];
    assert_eq!(
        (shared.species.as_str(), shared.key.as_str()),
        ("human", "humandefaultragdoll")
    );
    assert!(shared.source.ends_with("HumanDefaultRagdoll.xml"));
    assert_eq!(
        c.get("humanhusk").unwrap().non_husked.as_deref(),
        Some("human")
    );
    // Crawlerhusk runs the affliction match but loads its own ragdoll.
    let crawlerhusk = c.get("crawlerhusk").unwrap();
    assert_eq!(crawlerhusk.non_husked.as_deref(), Some("crawler"));
    let own = &c.ragdolls[instance("crawlerhusk")];
    assert_eq!(
        (own.species.as_str(), own.key.as_str()),
        ("crawlerhusk", "crawlerhuskdefaultragdoll")
    );
    // The other husks skip the step and use their own folders.
    for husk in ["husk", "husk_chimera", "husk_exosuit", "husk_prowler"] {
        let prefab = c.get(husk).unwrap();
        assert!(prefab.non_husked.is_none(), "{husk}");
        assert!(
            c.ragdolls[instance(husk)]
                .species
                .eq_ignore_ascii_case(husk),
            "{husk}"
        );
    }
    // §4.2: Spineling_morbusine's first SwimFast file of the spineling folder.
    let fast = c
        .get("spineling_morbusine")
        .unwrap()
        .animations
        .iter()
        .find(|(t, _)| *t == T::SwimFast)
        .unwrap()
        .1;
    let source = c.animations[fast].source.as_ref().unwrap();
    assert!(
        source.to_string_lossy().contains("Spineling/Animations"),
        "{}",
        source.display()
    );
}

/// Loads every vanilla and DLC affliction file (`docs/specs/afflictions.md`
/// §13 test 12) and checks the §2.4 table and the human health config
/// (`character-health.md` §2.3).
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
#[allow(clippy::print_stderr)]
fn afflictions_load_without_errors() {
    use abyssal_content::afflictions::AfflictionClass as C;

    let install = install();
    let discovery = abyssal_content::discover(&install, None, &[]);
    let mut shipped: Vec<_> = discovery
        .packages
        .iter()
        .filter(|p| {
            matches!(
                p.origin,
                abyssal_content::PackageOrigin::Vanilla | abyssal_content::PackageOrigin::Dlc
            )
        })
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
    let a = abyssal_content::afflictions::build_from_reports(&reports);
    assert!(a.errors.is_empty(), "{:#?}", a.errors);
    for (_, w) in &a.warnings {
        eprintln!("warning: {w}");
    }
    eprintln!("{} affliction prefabs", a.prefabs.len());
    // 79 + 23 + 64 + 5 elements (`afflictions.md` §13 test 12); one of the
    // Home & Harbor elements overrides `nausea` in place.
    assert_eq!(a.prefabs.len(), 79 + 23 + 64 + 5 - 1);
    assert!(a.get("nourished").is_some());
    assert!(a.missing_required().is_empty());
    let p = |id: &str| a.get(id).unwrap_or_else(|| panic!("{id}"));
    let near = |x: f32, y: f32| (x - y).abs() < 1e-3;
    let d = |id: &str, s: f32, m: f32| {
        let pr = p(id);
        pr.vitality_decrease(pr.effect_at(s), s, m)
    };
    // §2.4 rows.
    for id in [
        "internaldamage",
        "blunttrauma",
        "lacerations",
        "bitewounds",
        "gunshotwound",
        "explosiondamage",
    ] {
        let x = p(id);
        assert!(x.limb_specific && x.is_type("damage"), "{id}");
        assert_eq!(x.max_strength, 200.0, "{id}");
        assert!(near(d(id, 30.0, 100.0), 30.0), "{id}");
    }
    assert!(!p("organdamage").limb_specific && !p("organdamage").affect_machines);
    assert_eq!(p("bleeding").class, C::Bleeding);
    assert!(near(d("bleeding", 30.0, 100.0), 3.0));
    assert!(near(d("bleeding", 80.0, 100.0), 8.0));
    assert_eq!(p("bleedingnonstop").class, C::Bleeding);
    assert!(near(d("burn", 45.0, 100.0), 45.0));
    assert!(near(d("burn", 150.0, 100.0), 150.0));
    let o = p("oxygenlow");
    assert_eq!((o.max_strength, o.activation_threshold), (200.0, 1.0));
    assert_eq!(o.treatment_threshold, 100.0);
    assert!(near(d("oxygenlow", 125.0, 100.0), 100.0));
    assert_eq!(p("bloodloss").activation_threshold, 5.0);
    assert!(near(d("bloodloss", 21.0, 100.0), 30.0));
    let stun = p("stun");
    assert_eq!(stun.max_strength, 30.0);
    assert_eq!(
        stun.indicator_limb,
        Some(abyssal_content::characters::LimbType::Head)
    );
    assert_eq!(stun.effects[0].strength_change, -1.0);
    assert!(near(d("pressure", 1.0, 100.0), 1000.0));
    let husk = p("huskinfection");
    assert_eq!(husk.class, C::Husk);
    let hp = husk.husk.as_ref().expect("husk params");
    assert_eq!(
        (
            hp.dormant_threshold,
            hp.active_threshold,
            hp.transition_threshold
        ),
        (50.0, 75.0, 100.0)
    );
    assert_eq!(hp.transform_threshold_on_death, 75.0);
    assert_eq!(husk.targets, ["human", "crawler"]);
    assert_eq!(p("husksymbiosis").class, C::Husk);
    assert_eq!(p("psychosis").class, C::Psychosis);
    assert_eq!(p("psychosis").periodic_effects.len(), 2);
    assert_eq!(p("spaceherpes").class, C::SpaceHerpes);
    let di = p("durationincrease");
    assert_eq!(di.class, C::BuffDurationIncrease);
    assert!(di.is_buff);
    assert_eq!(di.max_strength, 600.0);
    assert_eq!(
        (
            di.effects[0].min_buff_multiplier,
            di.effects[0].max_buff_multiplier
        ),
        (1.0, 2.0)
    );
    assert_eq!(p("radiationsickness").grain_burst, 3.0);
    // CPR settings (§2.4 notes).
    assert_eq!(a.cpr.revive_chance_per_skill, 0.007);
    assert_eq!(a.cpr.revive_chance_max, 0.5);
    assert_eq!(a.cpr.damage_skill_threshold, 50.0);
    assert_eq!(a.cpr.insufficient_skill_affliction, "internaldamage");
    // Some item treats bleeding.
    assert!(p("bleeding").treatments.iter().any(|(_, v)| *v > 0.0));

    // Human health (`character-health.md` §2.3).
    let c = abyssal_content::characters::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let human = c.get("human").expect("human");
    let h = human.health_config("seed");
    assert_eq!(h.params.vitality, 100.0);
    assert_eq!(h.params.min_vitality, -100.0);
    assert_eq!(h.params.crush_depth, 6000.0);
    assert_eq!(h.params.burn_reduction, 0.075);
    assert!(h.params.apply_affliction_colors);
    let names: Vec<&str> = h.limbs.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Head", "Torso", "LeftArm", "RightArm", "LeftLeg", "RightLeg"
        ]
    );
    assert_eq!(h.limbs[0].multiplier("blunttrauma", "damage"), 2.0);
    assert_eq!(h.limbs[1].multiplier("bleeding", "bleeding"), 2.0);
    assert_eq!(h.limbs[2].multiplier("burn", "burn"), 1.0);
    assert_eq!(h.limbs[5].multiplier("x", "damage"), 0.5);
    let crawler = c.get("crawler").expect("crawler").health_config("seed");
    assert_eq!(crawler.params.vitality, 80.0);
    assert_eq!(crawler.params.min_vitality, 0.0);
    let husk = c.get("husk").expect("husk").health_config("seed");
    assert_eq!(
        (husk.params.vitality, husk.params.min_vitality),
        (200.0, -100.0)
    );
    assert_eq!(
        c.get("hammerhead")
            .expect("hammerhead")
            .health_config("s")
            .params
            .vitality,
        350.0
    );
    assert!(
        c.get("watcher")
            .expect("watcher")
            .health_config("s")
            .params
            .stun_immunity
    );
    assert_eq!(c.afflictions.prefabs.len(), a.prefabs.len());
}
