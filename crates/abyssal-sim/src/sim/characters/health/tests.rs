// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Worked examples of `docs/specs/character-health.md` §21 and
//! `docs/specs/afflictions.md` §13 on the container alone, with
//! hand-written affliction and health fixtures.

use abyssal_content::afflictions::{AfflictionFile, AfflictionPrefabs};
use abyssal_content::characters::{HealthConfig, LimbType};
use abyssal_core::random::MtRandom;
use abyssal_xml::Document;

use super::container::{
    AttackAffliction, BodyView, CauseOfDeathType, CharacterHealth, HealthEffect, HealthOut,
    LimbView,
};
use super::instance::HuskStage;
use super::tick::HullAir;

const DT: f32 = 1.0 / 60.0;

/// Values follow the table of `afflictions.md` §2.4 (written for the tests,
/// not copied from the game files).
const AFFLICTIONS: &str = r#"<Afflictions>
  <Affliction identifier="internaldamage" type="damage" limbspecific="true" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" multiplybymaxvitality="true" maxvitalitydecrease="2"/>
  </Affliction>
  <Affliction identifier="blunttrauma" type="damage" limbspecific="true" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" multiplybymaxvitality="true" maxvitalitydecrease="2"/>
  </Affliction>
  <Affliction identifier="bitewounds" type="damage" limbspecific="true" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" multiplybymaxvitality="true" maxvitalitydecrease="2"/>
  </Affliction>
  <Affliction identifier="gunshotwound" type="damage" limbspecific="true" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" multiplybymaxvitality="true" maxvitalitydecrease="2"/>
  </Affliction>
  <Affliction identifier="organdamage" type="damage" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" multiplybymaxvitality="true" maxvitalitydecrease="2"/>
  </Affliction>
  <Bleeding identifier="bleeding" type="bleeding" limbspecific="true" maxstrength="100">
    <Effect minstrength="0" maxstrength="20" maxvitalitydecrease="2" strengthchange="-0.1"/>
    <Effect minstrength="20" maxstrength="40" minvitalitydecrease="2" maxvitalitydecrease="4" strengthchange="-0.1"/>
    <Effect minstrength="40" maxstrength="60" minvitalitydecrease="4" maxvitalitydecrease="6" strengthchange="-0.1"/>
    <Effect minstrength="60" maxstrength="100" minvitalitydecrease="6" maxvitalitydecrease="10" strengthchange="-0.1"/>
  </Bleeding>
  <Affliction identifier="burn" type="burn" limbspecific="true" maxstrength="200">
    <Effect minstrength="0" maxstrength="200" multiplybymaxvitality="true" maxvitalitydecrease="2"/>
  </Affliction>
  <Affliction identifier="oxygenlow" type="oxygenlow" maxstrength="200" activationthreshold="1">
    <Effect minstrength="1" maxstrength="50"/>
    <Effect minstrength="50" maxstrength="200" multiplybymaxvitality="true" maxvitalitydecrease="2"/>
  </Affliction>
  <Affliction identifier="bloodloss" type="bloodloss" maxstrength="100" activationthreshold="5">
    <Effect minstrength="0" maxstrength="5" strengthchange="-0.1"/>
    <Effect minstrength="5" maxstrength="45" multiplybymaxvitality="true" maxvitalitydecrease="0.75" strengthchange="-0.1"/>
    <Effect minstrength="45" maxstrength="100" multiplybymaxvitality="true" minvitalitydecrease="0.75" maxvitalitydecrease="2" strengthchange="-0.1"/>
  </Affliction>
  <Affliction identifier="stun" type="stun" maxstrength="30" indicatorlimb="Head">
    <Effect minstrength="0" maxstrength="100" strengthchange="-1"/>
  </Affliction>
  <Affliction identifier="pressure" type="pressure" maxstrength="1">
    <Effect minstrength="0" maxstrength="1" multiplybymaxvitality="true" minvitalitydecrease="10" maxvitalitydecrease="10"/>
  </Affliction>
  <Affliction identifier="paralysis" type="paralysis" maxstrength="100"/>
  <Affliction identifier="paralysisresistance" isbuff="true" maxstrength="800">
    <Effect minstrength="0" maxstrength="800" resistancefor="paralysis" minresistance="1" maxresistance="3"/>
  </Affliction>
  <Husk identifier="huskinfection" type="alieninfection" targets="human,crawler" huskedspeciesname="husk">
    <Effect minstrength="0" maxstrength="75" strengthchange="0.3"/>
    <Effect minstrength="75" maxstrength="100" strengthchange="0.3"/>
  </Husk>
  <BuffDurationIncrease identifier="durationincrease" isbuff="true" maxstrength="600">
    <Effect minstrength="0" maxstrength="600" strengthchange="-1" minbuffmultiplier="1" maxbuffmultiplier="2"/>
  </BuffDurationIncrease>
  <Affliction identifier="buff" isbuff="true" maxstrength="1000">
    <Effect minstrength="0" maxstrength="1000" strengthchange="-1"/>
  </Affliction>
  <Affliction identifier="crawleronly" targets="crawler">
    <Effect minstrength="0" maxstrength="100"/>
  </Affliction>
  <Affliction identifier="timed" duration="1">
    <Effect minstrength="0" maxstrength="100"/>
  </Affliction>
</Afflictions>"#;

const HUMAN_HEALTH: &str = r#"<health vitality="100" burnreduction="0.075">
  <Limb name="Head"><VitalityMultiplier type="damage" multiplier="2"/></Limb>
  <Limb name="Torso"><VitalityMultiplier type="bleeding" multiplier="2"/></Limb>
  <Limb name="LeftArm"><VitalityMultiplier type="damage" multiplier="0.5"/></Limb>
  <Limb name="RightArm"><VitalityMultiplier type="damage" multiplier="0.5"/></Limb>
  <Limb name="LeftLeg"><VitalityMultiplier type="damage" multiplier="0.5"/></Limb>
  <Limb name="RightLeg"><VitalityMultiplier type="damage" multiplier="0.5"/></Limb>
</health>"#;

fn registry() -> AfflictionPrefabs {
    let doc = Document::parse(AFFLICTIONS).expect("fixture");
    let r = AfflictionPrefabs::build(&[AfflictionFile {
        root: &doc.root,
        priority: 0,
        file: "test.xml".to_owned(),
    }]);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    r
}

fn config(xml: &str, human: bool) -> HealthConfig {
    let doc = Document::parse(xml).expect("health");
    let mut errors = Vec::new();
    let mut warnings = Vec::new();
    let c = HealthConfig::read(&doc.root, human, &mut errors, &mut warnings);
    assert!(errors.is_empty(), "{errors:?}");
    c
}

/// Head, torso, left forearm, right arm, left leg, right leg: one limb per
/// limb health (forearm on the left arm's).
fn human_body() -> BodyView {
    let limb = |t: LimbType, h: usize, x: f32| LimbView {
        limb_type: t,
        health_index: Some(h),
        severed: false,
        hidden: false,
        ignore_collisions: false,
        mass: 5.0,
        position: [x, 0.0],
    };
    BodyView {
        limbs: vec![
            limb(LimbType::Head, 0, 0.0),
            limb(LimbType::Torso, 1, 10.0),
            limb(LimbType::LeftForearm, 2, 20.0),
            limb(LimbType::RightArm, 3, 30.0),
            limb(LimbType::LeftLeg, 4, 40.0),
            limb(LimbType::RightLeg, 5, 50.0),
        ],
        main_limb: Some(1),
        ..BodyView::default()
    }
}

struct Fixture {
    reg: AfflictionPrefabs,
    rng: MtRandom,
    body: BodyView,
    out: HealthOut,
}

impl Fixture {
    fn new() -> Self {
        Self {
            reg: registry(),
            rng: MtRandom::from_u32(7),
            body: human_body(),
            out: HealthOut::default(),
        }
    }

    fn human(&mut self) -> CharacterHealth {
        let c = config(HUMAN_HEALTH, true);
        CharacterHealth::new(&self.reg, &c, "human", true, false, false, &mut self.rng)
            .expect("health")
    }

    fn species(&mut self, species: &str, vitality: f32) -> CharacterHealth {
        let c = config(&format!(r#"<health vitality="{vitality}"/>"#), false);
        CharacterHealth::new(&self.reg, &c, species, false, false, false, &mut self.rng)
            .expect("health")
    }

    fn t(&self, id: &str, strength: f32) -> AttackAffliction {
        AttackAffliction::new(self.reg.index(id).expect(id), strength)
    }

    fn apply(&mut self, h: &mut CharacterHealth, id: &str, strength: f32, limb: Option<usize>) {
        let t = self.t(id, strength);
        h.apply_affliction(
            &self.reg,
            &mut self.rng,
            &self.body,
            &mut self.out,
            limb,
            &t,
            true,
        );
    }

    fn tick(&mut self, h: &mut CharacterHealth) {
        h.update(&self.reg, &mut self.rng, &self.body, DT, &mut self.out);
    }

    fn strength(&self, h: &CharacterHealth, id: &str, limb: Option<usize>) -> f32 {
        let i = self.reg.index(id).expect(id);
        h.afflictions()
            .filter(|(a, l)| a.prefab == i && *l == limb)
            .map(|(a, _)| a.strength)
            .sum()
    }
}

fn near(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

#[test]
fn irremovable_afflictions_come_first() {
    let mut f = Fixture::new();
    let h = f.human();
    let ids: Vec<&str> = h
        .afflictions()
        .map(|(a, _)| f.reg.prefabs[a.prefab].identifier.as_str())
        .collect();
    assert_eq!(ids, ["bloodloss", "stun", "pressure", "oxygenlow"]);
    assert_eq!(h.vitality, 100.0);
    assert_eq!(h.min_vitality(), -100.0);
}

#[test]
fn max_vitality_formula() {
    let mut f = Fixture::new();
    let mut h = f.human();
    h.job_vitality_modifier = Some(10.0);
    h.prefab_health_multiplier = 1.1;
    h.campaign_multiplier = 0.5;
    h.stats.push(("maximumhealthmultiplier".to_owned(), 0.2));
    h.stack_health_multiplier(1.5);
    h.stack_health_multiplier(0.8);
    h.apply_stacked_health_multiplier();
    let m = h.compute_max_vitality(&f.reg);
    assert!(near(m, 94.38, 1e-3), "{m}");
    h.max_vitality = m;
    assert_eq!(h.min_vitality(), -m);
}

#[test]
fn example_a_bite_on_a_human_arm() {
    let mut f = Fixture::new();
    let mut h = f.human();
    let templates = [f.t("bitewounds", 20.0), f.t("bleeding", 10.0)];
    let result = h.damage_limb(
        &f.reg, &mut f.rng, &f.body, &mut f.out, 2, &templates, 0.0, 1.0, None, true,
    );
    assert!(near(result.damage, 21.0, 1e-4), "{}", result.damage);
    assert!(near(h.vitality, 89.0, 1e-4), "{}", h.vitality);
    assert_eq!(f.strength(&h, "bitewounds", Some(2)), 20.0);
}

#[test]
fn attack_results_are_kept_for_the_client() {
    let mut f = Fixture::new();
    let mut h = f.human();
    let attacker = Some(crate::EntityId(7));
    let templates = [f.t("bitewounds", 20.0), f.t("bleeding", 10.0)];
    h.damage_limb(
        &f.reg, &mut f.rng, &f.body, &mut f.out, 2, &templates, 0.0, 1.0, attacker, true,
    );
    let attacks = h.take_recent_attacks();
    assert_eq!(attacks.len(), 1);
    assert!(near(attacks[0].damage, 21.0, 1e-4));
    assert_eq!(attacks[0].attacker, attacker);
    assert!(h.take_recent_attacks().is_empty(), "drained");
    for _ in 0..(super::RECENT_ATTACKS + 4) {
        h.damage_limb(
            &f.reg, &mut f.rng, &f.body, &mut f.out, 2, &templates, 0.0, 1.0, None, true,
        );
    }
    assert_eq!(
        h.take_recent_attacks().len(),
        super::RECENT_ATTACKS,
        "capped"
    );
}

#[test]
fn example_b_bite_on_a_mudraptor() {
    let mut f = Fixture::new();
    let mut h = f.species("mudraptor", 150.0);
    f.body
        .limbs
        .iter_mut()
        .for_each(|l| l.health_index = Some(0));
    let templates = [f.t("bitewounds", 20.0), f.t("bleeding", 10.0)];
    h.damage_limb(
        &f.reg, &mut f.rng, &f.body, &mut f.out, 2, &templates, 0.0, 1.0, None, true,
    );
    assert!(near(h.vitality, 129.333, 1e-3), "{}", h.vitality);
}

#[test]
fn example_c_resistance_reverses() {
    let mut f = Fixture::new();
    let mut h = f.human();
    f.apply(&mut h, "paralysis", 30.0, None);
    f.apply(&mut h, "paralysisresistance", 400.0, None);
    f.apply(&mut h, "paralysis", 10.0, None);
    assert!(near(f.strength(&h, "paralysis", None), 20.0, 1e-4));
}

#[test]
fn stacking_filters_and_stun() {
    let mut f = Fixture::new();
    let mut h = f.human();
    f.apply(&mut h, "organdamage", 10.0, None);
    let t = f.t("organdamage", 4.0);
    h.apply_affliction(&f.reg, &mut f.rng, &f.body, &mut f.out, None, &t, false);
    assert_eq!(
        f.strength(&h, "organdamage", None),
        4.0,
        "no stacking replaces"
    );
    f.apply(&mut h, "crawleronly", 10.0, None);
    assert_eq!(f.strength(&h, "crawleronly", None), 0.0, "targets filter");
    h.params.immunities.push("organdamage".to_owned());
    f.apply(&mut h, "organdamage", 10.0, None);
    assert_eq!(f.strength(&h, "organdamage", None), 4.0, "immunity filter");
    // A limb-specific affliction without a limb goes on every limb health.
    f.apply(&mut h, "burn", 1.0, None);
    assert_eq!(f.strength(&h, "burn", Some(5)), 1.0);
    // Stun: below one step is dropped only when not stunned (§10.4).
    f.apply(&mut h, "stun", 0.01, None);
    assert_eq!(h.stun(), 0.0);
    f.apply(&mut h, "stun", 3.0, None);
    assert_eq!(h.stun(), 3.0);
    f.apply(&mut h, "stun", 0.01, None);
    assert!(near(h.stun(), 3.01, 1e-5));
    let mut watcher = f.species("watcher", 500.0);
    watcher.params.stun_immunity = true;
    f.apply(&mut watcher, "stun", 3.0, None);
    assert_eq!(watcher.stun(), 0.0);
    let mut mudraptor = f.species("mudraptor", 150.0);
    f.apply(&mut mudraptor, "stun", 3.0, None);
    assert!(near(mudraptor.stun(), 2.0, 1e-5));
    for _ in 0..20 {
        f.apply(&mut h, "stun", 3.0, None);
    }
    assert_eq!(h.stun(), 30.0, "stacks up to 30 s");
}

#[test]
fn vitality_example_three_hits() {
    let mut f = Fixture::new();
    let mut h = f.human();
    f.apply(&mut h, "blunttrauma", 15.0, Some(0));
    f.apply(&mut h, "bleeding", 25.0, Some(1));
    f.apply(&mut h, "organdamage", 10.0, None);
    assert!(near(h.vitality, 55.0, 1e-4), "{}", h.vitality);
    f.apply(&mut h, "gunshotwound", 30.0, Some(0));
    assert!(near(h.vitality, -5.0, 1e-4), "{}", h.vitality);
    assert!(h.unconscious(&f.reg));
    assert!(!h.dead);
    // Paralysis at max strength incapacitates.
    f.apply(&mut h, "paralysis", 100.0, None);
    assert!(h.paralysed);
}

#[test]
fn reduction_spreading_over_heals() {
    let mut f = Fixture::new();
    let mut h = f.human();
    for (limb, s) in [(2, 0.1), (3, 1.0), (4, 1.0)] {
        f.apply(&mut h, "burn", s, Some(limb));
    }
    let mut out = HealthOut::default();
    h.reduce(&f.reg, 1.5, Some("burn"), None, &mut out);
    let s: Vec<f32> = (2..5).map(|l| f.strength(&h, "burn", Some(l))).collect();
    assert_eq!(s, [0.0, 0.0, 0.0]);

    let mut h = f.human();
    for (limb, s) in [(2, 1.0), (3, 0.1), (4, 1.0)] {
        f.apply(&mut h, "burn", s, Some(limb));
    }
    h.reduce(&f.reg, 1.5, Some("burn"), None, &mut out);
    let s: Vec<f32> = (2..5).map(|l| f.strength(&h, "burn", Some(l))).collect();
    assert!(
        near(s[0], 0.1, 1e-5) && s[1] == 0.0 && near(s[2], 0.5, 1e-5),
        "{s:?}"
    );
}

#[test]
fn freed_slots_are_reused_most_recent_first() {
    let mut f = Fixture::new();
    let mut h = f.human();
    for limb in 0..3 {
        f.apply(&mut h, "burn", 1.0, Some(limb));
    }
    let mut out = HealthOut::default();
    h.reduce(&f.reg, 100.0, Some("burn"), None, &mut out);
    f.tick(&mut h);
    f.apply(&mut h, "organdamage", 1.0, None);
    f.apply(&mut h, "bleeding", 1.0, Some(1));
    let ids: Vec<&str> = h
        .afflictions()
        .map(|(a, _)| f.reg.prefabs[a.prefab].identifier.as_str())
        .collect();
    // Burns were in slots 4, 5, 6 and removed in that order: the newest
    // free slot (6) is taken first.
    assert_eq!(
        ids,
        [
            "bloodloss",
            "stun",
            "pressure",
            "oxygenlow",
            "bleeding",
            "organdamage"
        ]
    );
    let slots: Vec<usize> = h.slots();
    assert_eq!(slots, [0, 1, 2, 3, 5, 6]);
}

#[test]
fn bleeding_feeds_bloodloss_after_its_own_decay() {
    let mut f = Fixture::new();
    let mut h = f.human();
    f.apply(&mut h, "bleeding", 30.0, Some(1));
    for _ in 0..3600 {
        f.tick(&mut h);
    }
    let bleeding = f.strength(&h, "bleeding", Some(1));
    assert!(near(bleeding, 24.0, 0.01), "{bleeding}");
    assert!(near(h.bloodloss(), 21.0, 0.1), "{}", h.bloodloss());
    assert!(near(h.vitality, 65.2, 0.2), "{}", h.vitality);
}

#[test]
fn removal_on_the_next_tick_and_durations() {
    let mut f = Fixture::new();
    let mut h = f.human();
    f.apply(&mut h, "timed", 10.0, None);
    for _ in 0..59 {
        f.tick(&mut h);
    }
    assert_eq!(f.strength(&h, "timed", None), 10.0);
    f.tick(&mut h);
    f.tick(&mut h);
    assert_eq!(
        h.afflictions().count(),
        4,
        "removed once the duration ran out"
    );
    // Bloodloss decays to 0 and stays in the map.
    f.apply(&mut h, "organdamage", 0.0, None);
    assert_eq!(h.afflictions().count(), 4, "zero strength is not admitted");
}

#[test]
fn suffocation_timeline() {
    for in_water in [false, true] {
        let mut f = Fixture::new();
        f.body.in_water = in_water;
        let mut h = f.human();
        h.oxygen_available = 0.0;
        let mut unconscious = None;
        let mut dead = None;
        for tick in 1..=7000 {
            f.tick(&mut h);
            if unconscious.is_none() && h.unconscious(&f.reg) {
                unconscious = Some(tick);
            }
            if h.dead {
                dead = Some(tick);
                break;
            }
        }
        let unconscious = unconscious.expect("goes unconscious") as f32 * DT;
        let dead = dead.expect("dies") as f32 * DT;
        assert!(near(unconscious, 25.0, 2.0 * DT), "{unconscious}");
        assert!(near(dead, 100.0, 2.0 * DT), "{dead}");
        let cause = h.cause_of_death.as_ref().expect("cause");
        let expected = if in_water {
            CauseOfDeathType::Drowning
        } else {
            CauseOfDeathType::Suffocation
        };
        assert_eq!(cause.kind, expected);
        assert!(f.out.killed.is_some());
    }
}

#[test]
fn oxygen_available_eases_and_uses_hull_oxygen() {
    let mut f = Fixture::new();
    let mut h = f.human();
    let mut hull = HullAir {
        oxygen: 0.0,
        volume: 1_000_000.0,
        water_percentage: 0.0,
        lethal: 0.0,
    };
    let mut ticks = 0;
    while h.oxygen_available >= 30.0 {
        h.update_oxygen_available(Some(&mut hull), &f.body, DT, 0.0);
        ticks += 1;
    }
    assert!(near(ticks as f32 * DT, 1.4, 2.0 * DT), "{ticks}");
    hull.oxygen = 1_000_000.0;
    let before = hull.oxygen;
    h.update_oxygen_available(Some(&mut hull), &f.body, DT, 0.0);
    assert!(near(before - hull.oxygen, 700.0 * DT, 0.1));
    f.body.head_in_water = true;
    let a = h.oxygen_available;
    h.update_oxygen_available(Some(&mut hull), &f.body, DT, 0.0);
    assert!(h.oxygen_available < a, "no air with the head under water");
}

#[test]
fn pressure_implodes_after_five_seconds() {
    let mut f = Fixture::new();
    let mut h = f.human();
    let hull = HullAir {
        oxygen: 0.0,
        volume: 1.0,
        water_percentage: 100.0,
        lethal: 100.0,
    };
    let mut imploded = None;
    for tick in 1..=400 {
        let mut out = HealthOut::default();
        if h.update_pressure(&f.reg, &mut f.rng, &f.body, Some(&hull), 1.0, DT, &mut out) {
            imploded = Some(tick);
            assert!(out.effects.contains(&HealthEffect::Implode));
            break;
        }
    }
    let tick = imploded.expect("implodes");
    assert!((299..=301).contains(&tick), "{tick}");
    let organ = f.strength(&h, "organdamage", None);
    assert!(near(organ, 24.92, 0.1), "{organ}");
    assert!(h.dead);
    // A protected character never accumulates the timer.
    let mut h = f.human();
    h.set_pressure_protection(6000.0, 0.0);
    let mut out = HealthOut::default();
    for _ in 0..600 {
        assert!(!h.update_pressure(&f.reg, &mut f.rng, &f.body, Some(&hull), 1.0, DT, &mut out));
    }
    assert_eq!(h.pressure_timer, 0.0);
    // Protection lapses 0.1 s after it was last set.
    h.update_oxygen_available(None, &f.body, DT, 0.05);
    assert_eq!(h.pressure_protection, 6000.0);
    h.update_oxygen_available(None, &f.body, DT, 0.2);
    assert_eq!(h.pressure_protection, 0.0);
}

#[test]
fn incapacitated_kill_and_revive() {
    let mut f = Fixture::new();
    let mut h = f.human();
    h.job_vitality_modifier = Some(0.0);
    f.apply(&mut h, "organdamage", 150.0, None);
    assert!(h.unconscious(&f.reg) && !h.dead);
    f.apply(&mut h, "organdamage", 50.0, None);
    assert!(h.dead, "vitality −100 = −M with a job");
    assert_eq!(h.vitality_read(), -100.0);
    let mut out = HealthOut::default();
    h.revive(&f.reg, true, &f.body, &mut out);
    assert!(!h.dead);
    assert_eq!(h.vitality, 100.0);
    assert_eq!(h.oxygen(false), 100.0);
}

#[test]
fn husk_setter_cap_and_stages() {
    let mut f = Fixture::new();
    let mut h = f.human();
    // Creation stores the strength as is; the setter caps it.
    f.apply(&mut h, "huskinfection", 10.0, None);
    let slot = h
        .slots()
        .into_iter()
        .find(|&s| {
            h.entry(s)
                .is_some_and(|e| f.reg.prefabs[e.aff.prefab].identifier == "huskinfection")
        })
        .expect("husk");
    if let Some(a) = h.aff_mut(slot) {
        a.strength = 0.0;
    }
    let mut out = HealthOut::default();
    h.set_strength(&f.reg, slot, 80.0, &mut out);
    assert_eq!(f.strength(&h, "huskinfection", None), 49.0);
    let stage = |h: &CharacterHealth| {
        h.entry(slot)
            .and_then(|e| e.aff.husk.as_ref())
            .map(|s| s.stage)
    };
    // Per-tick growth (0.3/s) passes 50 and 75.
    let mut seen = Vec::new();
    for _ in 0..(60 * 100) {
        f.tick(&mut h);
        let s = stage(&h).expect("stage");
        if seen.last() != Some(&s) {
            seen.push(s);
        }
        if s == HuskStage::Active {
            break;
        }
    }
    assert_eq!(
        seen,
        [HuskStage::Dormant, HuskStage::Transition, HuskStage::Active]
    );
    assert!(!h.needs_air, "active husks do not need air");
    let s = f.strength(&h, "huskinfection", None);
    h.set_strength(&f.reg, slot, 90.0, &mut out);
    assert!(near(
        f.strength(&h, "huskinfection", None),
        s.max(76.0),
        1e-4
    ));
    h.set_strength(&f.reg, slot, 0.0, &mut out);
    assert!(h.needs_air, "deactivation restores the need for air");
}

#[test]
fn husk_cap_above_active() {
    let mut f = Fixture::new();
    let mut h = f.human();
    f.apply(&mut h, "huskinfection", 10.0, None);
    let slot = *h.slots().last().expect("slot");
    if let Some(a) = h.aff_mut(slot) {
        a.strength = 77.0;
    }
    let mut out = HealthOut::default();
    h.set_strength(&f.reg, slot, 90.0, &mut out);
    assert_eq!(f.strength(&h, "huskinfection", None), 77.0);
}

#[test]
fn buff_duration_increase_slows_other_buffs() {
    let mut f = Fixture::new();
    let mut h = f.human();
    f.apply(&mut h, "durationincrease", 300.0, None);
    f.apply(&mut h, "buff", 60.0, None);
    let buff = f.reg.index("buff").expect("buff");
    let mut gone = None;
    for tick in 1..=(60 * 120) {
        f.tick(&mut h);
        let s: f32 = h
            .afflictions()
            .filter(|(a, _)| a.prefab == buff)
            .map(|(a, _)| a.strength)
            .sum();
        if s <= 0.0 {
            gone = Some(tick as f32 * DT);
            break;
        }
    }
    let t = gone.expect("the buff runs out");
    assert!(near(t, 85.6, 0.1), "{t}");

    // After the slowdown is gone the diminish value is back to (1, none).
    let mut h = f.human();
    f.apply(&mut h, "durationincrease", 300.0, None);
    f.apply(&mut h, "buff", 1000.0, None);
    for _ in 0..(60 * 302) {
        f.tick(&mut h);
    }
    let (a, _) = h
        .afflictions()
        .find(|(a, _)| a.prefab == buff)
        .expect("long buff");
    assert_eq!(a.diminish, (1.0, None));
}

#[test]
fn stun_decays_and_regeneration_heals() {
    let mut f = Fixture::new();
    let mut h = f.human();
    f.apply(&mut h, "stun", 3.0, None);
    for _ in 0..60 {
        f.tick(&mut h);
    }
    assert!(near(h.stun(), 2.0, 1e-3), "{}", h.stun());
    assert!(h.stun_timer > 0.99);
    f.apply(&mut h, "burn", 1.0, Some(2));
    for _ in 0..60 {
        f.tick(&mut h);
    }
    assert!(near(f.strength(&h, "burn", Some(2)), 0.925, 1e-3));
}
