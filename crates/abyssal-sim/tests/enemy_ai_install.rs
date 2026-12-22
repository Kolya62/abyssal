// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Enemy AI on the install with Humpback (`docs/specs/ai-enemy.md` §21):
//! a crawler outside finds and attacks the sub, a crawler inside attacks a
//! human, a mudraptor flees at low health, an active sonar ping draws a
//! crawler that cannot see the sub, a powered searchlight does too. Ignored
//! by default; run with
//! `ABYSSAL_GAME_DIR=<install> cargo test --release -p abyssal-sim --test enemy_ai_install -- --ignored --nocapture`.

#![allow(clippy::print_stderr)]

use abyssal_content::characters::CharacterPrefabs;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_platform::{CaseInsensitiveResolver, GameInstall};
use abyssal_sim::sim::ai::enemy::EnemyState;
use abyssal_sim::{EntityId, SimOptions, Simulation, World};

fn content(install: &GameInstall) -> (MapPrefabs, CharacterPrefabs) {
    let discovery = abyssal_content::discover(install, None, &[]);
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
    let prefabs = abyssal_content::prefabs::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    let characters = abyssal_content::characters::build_from_reports(
        &shipped,
        &reports,
        &discovery.packages,
        &install.root,
        &resolver,
    );
    (prefabs, characters)
}

fn humpback() -> (Simulation, CharacterPrefabs) {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters) = content(&install);
    let doc = abyssal_formats::sub_file::read_submarine_file(
        &install.root.join("Content/Submarines/Humpback.sub"),
    )
    .expect("readable");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, &prefabs, [0.0; 2])
        .expect("loads");
    let mut sim = Simulation::new(&world, &prefabs, SimOptions::default());
    sim.neutralize_ballast(0);
    (sim, characters)
}

fn position(sim: &Simulation, id: EntityId) -> [f32; 2] {
    sim.snapshot()
        .characters
        .iter()
        .find(|c| c.id == id)
        .map_or([f32::NAN; 2], |c| c.collider.position)
}

fn run(sim: &mut Simulation, seconds: f32, mut each: impl FnMut(&mut Simulation, f32)) {
    let ticks = (seconds * 60.0) as u32;
    for t in 0..ticks {
        sim.tick();
        if t % 60 == 0 {
            each(sim, t as f32 / 60.0);
        }
    }
}

fn sonar_id(sim: &Simulation) -> EntityId {
    let world = sim.world();
    let order = world.resource::<abyssal_sim::sim::EntityOrder>();
    order
        .items
        .iter()
        .find_map(|&e| {
            world.get::<abyssal_sim::sim::SonarState>(e)?;
            world.get::<abyssal_sim::sim::GameId>(e).map(|g| g.0)
        })
        .expect("Humpback has a sonar")
}

fn vitality(sim: &Simulation, id: EntityId) -> f32 {
    sim.character_health(id).map_or(f32::NAN, |h| h.vitality)
}

#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn crawler_outside_finds_and_attacks_humpback() {
    let (mut sim, characters) = humpback();
    let crawler = sim
        .spawn_character(&characters, "crawler", [200.0, -1300.0])
        .expect("spawns");
    let mut targeted = None;
    let mut wall_damage = 0.0f32;
    let mut latched_drag = false;
    run(&mut sim, 60.0, |sim, t| {
        let p = position(sim, crawler);
        let state = sim.enemy_state(crawler);
        let target = sim.enemy_target(crawler);
        let damage: f32 = sim
            .snapshot()
            .walls
            .iter()
            .flat_map(|w| w.sections.iter().map(|s| s.1))
            .sum();
        let en = sim.enemy_ai(crawler).expect("enemy ai");
        let limb = en
            .attack_limb
            .map(|i| (i, en.limbs[i].cooldown, en.limbs[i].running));
        eprintln!(
            "t={t:>4.0} pos=({:.0},{:.0}) state={state:?} target={target:?} wall damage={damage:.2} latched={} wt={:?} limb={limb:?} sub={:?}",
            p[0],
            p[1],
            en.latch.attached,
            en.wall_target.map(|w| (w.section, w.point)),
            sim.physics().submarine_world_position(0),
        );
        if targeted.is_none() && state == Some(EnemyState::Attack) {
            targeted = target;
        }
        // ai-enemy.md §15.8: a latched crawler (one limb weld) adds its
        // mass ÷ 5000 (23.1 kg → 0.00462) to the sub's drag.
        let latched = sim.enemy_ai(crawler).is_some_and(|e| e.latch.attached);
        let drag = sim.physics().submarine_drag(0);
        if latched {
            let mass = sim.character(crawler).map_or(0.0, |(_, rd)| rd.mass);
            assert!((mass - 23.1).abs() < 0.5, "crawler mass {mass}");
            assert!((drag.0 - (0.01 + mass / 5000.0)).abs() < 1e-5, "{drag:?}");
            latched_drag = true;
        } else {
            assert_eq!(drag, (0.01, 0.05));
        }
        wall_damage = damage;
    });
    assert!(targeted.is_some(), "the crawler picks a target on the sub");
    assert!(wall_damage > 0.0, "the crawler damages the hull");
    assert!(latched_drag, "the crawler latched at least once");
}

/// §21.1 "Inside": a crawler in the bilge picks the crew member in
/// engineering and bites.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn crawler_inside_attacks_a_human() {
    let (mut sim, characters) = humpback();
    let human = sim
        .spawn_character(&characters, "human", [-100.0, -270.0])
        .expect("human");
    // Let the human's sight range build up (ai-core.md §4.7.1).
    run(&mut sim, 3.0, |_, _| {});
    let crawler = sim
        .spawn_character(&characters, "crawler", [80.0, -420.0])
        .expect("crawler");
    let before = vitality(&sim, human);
    let mut targeted = false;
    run(&mut sim, 40.0, |sim, t| {
        let p = position(sim, crawler);
        let target = sim.enemy_target(crawler);
        eprintln!(
            "t={t:>4.0} pos=({:.0},{:.0}) state={:?} target={target:?} human vitality={:.1}",
            p[0],
            p[1],
            sim.enemy_state(crawler),
            vitality(sim, human)
        );
        targeted |= target == Some(human);
    });
    assert!(targeted, "the crawler selects the human");
    let after = vitality(&sim, human);
    assert!(after < before, "the human was bitten: {before} → {after}");
}

/// Flee thresholds (§12.4, §21.1, §21.2): a crawler below 10 % health
/// flees from the human that hurt it; a mudraptor (threshold 0) never
/// flees and keeps attacking.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn crawler_flees_at_low_health_mudraptor_fights_on() {
    for species in ["crawler", "mudraptor"] {
        let (mut sim, characters) = humpback();
        let human = sim
            .spawn_character(&characters, "human", [-100.0, -270.0])
            .expect("human");
        run(&mut sim, 3.0, |_, _| {});
        let monster = sim
            .spawn_character(&characters, species, [60.0, -270.0])
            .expect("monster");
        run(&mut sim, 2.0, |_, _| {});
        let max = sim.character_health(monster).expect("health").max_vitality;
        let prefab = sim
            .affliction_prefabs()
            .and_then(|r| r.index("internaldamage"))
            .expect("internaldamage");
        // Hurt it to below 9 % health (but alive) in small steps.
        let mut dealt = 0.0;
        while vitality(&sim, monster) / max > 0.09 && dealt < max * 2.0 {
            sim.damage_character(
                monster,
                abyssal_sim::sim::characters::health::DamageTarget::Limb(0),
                &[abyssal_sim::sim::characters::health::AttackAffliction::new(
                    prefab,
                    max * 0.02,
                )],
                0.0,
                1.0,
                Some(human),
            );
            dealt += max * 0.02;
        }
        assert!(vitality(&sim, monster) > 0.0, "still alive");
        sim.report_ai_attack(monster, Some(human), dealt);
        let mut fled = false;
        run(&mut sim, 3.0, |sim, t| {
            let state = sim.enemy_state(monster);
            eprintln!(
                "{species} t={t:>4.0} state={state:?} target={:?} vitality={:?} threshold={:?}",
                sim.enemy_target(monster),
                sim.character_health(monster)
                    .map(|h| (h.vitality, h.max_vitality)),
                sim.enemy_ai(monster)
                    .map(|e| e.params.flee_health_threshold)
            );
            fled |= state == Some(EnemyState::Flee);
        });
        match species {
            "crawler" => assert!(fled, "the crawler flees below 10 %"),
            _ => assert!(!fled, "the mudraptor's threshold is 0: it never flees"),
        }
    }
}

/// An active sonar ping raises the nav terminal's sound range (8000 px);
/// a crawler 7000 px below Humpback — idling for 8 s it does not drift into
/// any sight range — hears it and goes for the sub. With the sonar passive it does not.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn active_ping_draws_a_crawler_to_humpback() {
    for active in [false, true] {
        let (mut sim, characters) = humpback();
        sim.power_up_reactors();
        let sonar = sonar_id(&sim);
        sim.sonar_mut(sonar).expect("sonar").active = active;
        run(&mut sim, 2.0, |_, _| {});
        let crawler = sim
            .spawn_character(&characters, "crawler", [200.0, -7000.0])
            .expect("crawler");
        let start = position(&sim, crawler);
        let mut heard = false;
        run(&mut sim, 8.0, |sim, t| {
            let target = sim.enemy_target(crawler);
            let sound = sim.ai_target(sonar).map_or(0.0, |a| a.sound);
            eprintln!(
                "active={active} t={t:>4.0} state={:?} target={target:?} sonar sound={sound:.0} at {:?}",
                sim.enemy_state(crawler),
                position(sim, crawler)
            );
            heard |= target.is_some();
        });
        let end = position(&sim, crawler);
        if active {
            assert!(heard, "the crawler heard the ping");
            assert!(
                end[1] > start[1] + 500.0,
                "it swims up to the sub: {start:?} → {end:?}"
            );
        } else {
            assert!(!heard, "nothing to perceive without a ping");
        }
    }
}

/// Two flooded rooms of a ruin with a wide opening, way points and a
/// guardian's pod in the left one.
fn ruin(prefabs: &MapPrefabs) -> Simulation {
    let points: String = (0..15)
        .map(|k| {
            let id = 20 + k;
            let mut links = String::new();
            for (n, l) in [k > 0, k < 14]
                .into_iter()
                .zip([id - 1, id + 1])
                .enumerate()
            {
                if l.0 {
                    links.push_str(&format!(r#" linkedto{n}="{}""#, l.1));
                }
            }
            let gap = if k == 7 { r#" gap="3""# } else { "" };
            format!(
                r#"<WayPoint ID="{id}" x="{}" y="0" spawn="Path"{gap}{links}/>"#,
                -1400 + k * 200
            )
        })
        .collect();
    let xml = format!(
        r#"<Submarine name="Vault" type="Ruin" gameversion="1.15.40.0">
      <Hull ID="1" rect="-1600,800,1600,1600" water="10000000"/>
      <Hull ID="2" rect="0,800,1600,1600" water="10000000"/>
      <Gap ID="3" rect="-10,800,20,1600" horizontal="true" linkedto0="1" linkedto1="2"/>
      <Item ID="4" name="" identifier="guardianpod" rect="-300,160,169,329"/>
      <Structure ID="5" name="" identifier="ff_x_wall" rect="-1700,896,3400,96"/>
      <Structure ID="6" name="" identifier="ff_x_wall" rect="-1700,-800,3400,96"/>
      <Structure ID="7" name="" identifier="ff_y_wall" rect="-1696,800,96,1600"/>
      <Structure ID="8" name="" identifier="ff_y_wall" rect="1600,800,96,1600"/>
      {points}</Submarine>"#
    );
    let doc = abyssal_xml::Document::parse(&xml).expect("sub");
    let mut world = World::new();
    world
        .load_submarine(&doc.root, prefabs, [0.0; 2])
        .expect("loads");
    Simulation::new(&world, prefabs, SimOptions::default())
}

/// §13.2, §13.3, §8.10 (audits A14, A15): a guardian patrols its flooded
/// ruin, burns a diver with its steam cannon, and shelters in its pod when
/// it is hurt.
#[test]
#[ignore = "needs the game install (ABYSSAL_GAME_DIR)"]
fn guardians_patrol_shoot_and_shelter() {
    let install = GameInstall::discover(None).expect("set ABYSSAL_GAME_DIR");
    let (prefabs, characters) = content(&install);
    let mut sim = ruin(&prefabs);
    let guardian = sim
        .spawn_creature(&characters, "Fractalguardian2", [-1200.0, 0.0], "1")
        .expect("guardian");
    let mut seen = [f32::MAX, f32::MIN];
    let mut patrolled = false;
    run(&mut sim, 60.0, |sim, _| {
        let x = position(sim, guardian)[0];
        seen = [seen[0].min(x), seen[1].max(x)];
        patrolled |= sim.enemy_ai(guardian).expect("ai").patrol.target.is_some();
    });
    eprintln!(
        "patrol between {seen:?}, state {:?}",
        sim.enemy_state(guardian)
    );
    assert!(patrolled, "it picks rooms");
    assert!(seen[1] - seen[0] > 600.0, "it moves between them: {seen:?}");

    let p = position(&sim, guardian);
    let human = sim
        .spawn_character(&characters, "human", [p[0] + 350.0 * -p[0].signum(), p[1]])
        .expect("human");
    let prefabs = &characters.afflictions;
    let mut burn = 0.0f32;
    run(&mut sim, 20.0, |sim, _| {
        let h = sim.character_health(human).expect("human");
        let burns = h
            .afflictions()
            .filter(|(a, _)| prefabs.prefabs[a.prefab].identifier == "burn")
            .map(|(a, _)| a.strength);
        burn = burn.max(burns.sum());
    });
    eprintln!(
        "burn {burn}, state {:?}, {:?}",
        sim.enemy_state(guardian),
        position(&sim, guardian)
    );
    assert!(burn > 1.0, "the steam burns: {burn}");

    // Below 30 % it looks for shelter.
    while vitality(&sim, guardian) > 110.0 {
        assert!(sim.apply_affliction(guardian, "gunshotwound", 10.0, Some(0), true));
        sim.tick();
    }
    let mut hid = false;
    run(&mut sim, 60.0, |sim, _| {
        let (_, rd) = sim.character(guardian).expect("guardian");
        hid |= rd
            .limbs
            .iter()
            .any(|l| l.hidden && l.limb_type == abyssal_content::characters::LimbType::Tail);
    });
    eprintln!(
        "state {:?} at {:?}, tail hidden {hid}",
        sim.enemy_state(guardian),
        position(&sim, guardian)
    );
    assert!(hid, "it folds up in its pod");
}
