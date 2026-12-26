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
  <Affliction identifier="honoured" maxstrength="100" achievementonreceived="Ascension" achievementonremoved="healhusk">
    <Effect minstrength="0" maxstrength="100" strengthchange="-60"/>
  </Affliction>
  <Affliction identifier="unknown" maxstrength="100" achievementonreceived="nosuchthing" achievementonremoved="healpsychosis"/>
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
        sim_position: [x / 100.0, 0.0],
        dir: 1.0,
        angle: 0.0,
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
fn unarmoured_bite_on_a_human_arm() {
    // No modifiers at all: the templates land unchanged.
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

/// A `<damagemodifier>` from XML.
fn modifier(xml: &str) -> std::sync::Arc<abyssal_content::damage_modifier::DamageModifier> {
    let doc = Document::parse(xml).expect("modifier");
    let mut errors = Vec::new();
    std::sync::Arc::new(abyssal_content::damage_modifier::DamageModifier::parse(
        &doc.root,
        &mut errors,
    ))
}

/// The vanilla human limb modifiers (§5.5.1).
fn human_modifiers() -> Vec<std::sync::Arc<abyssal_content::damage_modifier::DamageModifier>> {
    vec![
        modifier(
            r#"<damagemodifier afflictionidentifiers="gunshotwound,lacerations,blunttrauma" damagemultiplier="0.5"/>"#,
        ),
        modifier(
            r#"<damagemodifier afflictionidentifiers="bleeding,bitewounds" damagemultiplier="0.75"/>"#,
        ),
    ]
}

/// The diving suit's modifiers (§5.5.1 vanilla data).
fn suit_modifiers() -> Vec<std::sync::Arc<abyssal_content::damage_modifier::DamageModifier>> {
    vec![
        modifier(
            r#"<damagemodifier afflictionidentifiers="blunttrauma,gunshotwound,bitewounds,lacerations,bleeding,explosiondamage" damagemultiplier="0.9" damagesound="LimbArmor" deflectprojectiles="true"/>"#,
        ),
        modifier(
            r#"<damagemodifier afflictiontypes="burn" damagemultiplier="0.75" deflectprojectiles="true"/>"#,
        ),
        modifier(
            r#"<damagemodifier afflictionidentifiers="huskinfection" probabilitymultiplier="0.5" damagesound="LimbArmor"/>"#,
        ),
    ]
}

fn with_modifiers(
    body: &mut BodyView,
    per_limb: Vec<std::sync::Arc<abyssal_content::damage_modifier::DamageModifier>>,
) {
    body.modifiers = std::sync::Arc::new(vec![per_limb; body.limbs.len()]);
}

#[test]
fn example_a_bite_on_a_human_arm() {
    // §5.6 A: k = 0.75 → 15 and 7.5; result 15.75; vitality 91.75.
    let mut f = Fixture::new();
    with_modifiers(&mut f.body, human_modifiers());
    let mut h = f.human();
    let templates = [f.t("bitewounds", 20.0), f.t("bleeding", 10.0)];
    let result = h.damage_limb(
        &f.reg, &mut f.rng, &f.body, &mut f.out, 2, &templates, 0.0, 1.0, None, true,
    );
    assert!(near(result.damage, 15.75, 1e-4), "{}", result.damage);
    assert!(near(h.vitality, 91.75, 1e-4), "{}", h.vitality);
    assert!(near(f.strength(&h, "bitewounds", Some(2)), 15.0, 1e-5));
    assert!(near(f.strength(&h, "bleeding", Some(2)), 7.5, 1e-5));
    assert_eq!(result.applied_modifiers.len(), 2);
}

#[test]
fn example_d_diving_suit_vs_a_crawler_bite() {
    // §5.6 D: k = 0.75 × 0.9 = 0.675 → 8.1; front and back alike.
    for point in [[20.0, 0.0], [0.0, 0.0]] {
        let mut f = Fixture::new();
        let mut mods = human_modifiers();
        mods.extend(suit_modifiers());
        with_modifiers(&mut f.body, mods);
        let mut h = f.human();
        let mut bleed = f.t("bleeding", 12.0);
        bleed.probability = 1.0;
        let templates = [f.t("stun", 0.25), f.t("bitewounds", 12.0), bleed];
        let hit = super::LimbHit {
            point: Some(point),
            ..super::LimbHit::default()
        };
        let r = h.damage_limb_hit(
            &f.reg, &mut f.rng, &f.body, &mut f.out, 1, &templates, 0.0, 1.0, None, true, &hit,
        );
        let bite = r
            .afflictions
            .iter()
            .find(|(i, _)| f.reg.prefabs[*i].identifier == "bitewounds")
            .map(|a| a.1)
            .expect("bite");
        assert!(near(bite, 8.1, 1e-5), "{bite}");
        assert!(near(r.damage, 8.91, 1e-3), "{}", r.damage);
        // The first collected modifier with a sound is the suit's.
        let sound = r
            .applied_modifiers
            .iter()
            .find(|m| !m.damage_sound.is_empty())
            .map(|m| m.damage_sound.clone());
        assert_eq!(sound.as_deref(), Some("LimbArmor"));
        let heard = h.heard(&f.reg, &r).expect("heard");
        assert_eq!(heard.armour.as_deref(), Some("LimbArmor"));
        // Without the suit it is a bite like any other.
        with_modifiers(&mut f.body, human_modifiers());
        let mut h = f.human();
        let r = h.damage_limb_hit(
            &f.reg, &mut f.rng, &f.body, &mut f.out, 1, &templates, 0.0, 1.0, None, true, &hit,
        );
        let bare = h.heard(&f.reg, &r).expect("heard");
        assert_eq!(bare.armour, None);
        assert!(bare.damage > heard.damage);
        assert!(h.heard(&f.reg, &super::AttackResult::default()).is_none());
    }
}

#[test]
fn example_f_impact_on_a_foot() {
    // §5.6 F: blunt trauma 10 → × 0.5 = 5 on a leg health (× 0.5) → −2.5;
    // with a suit 0.45 → 4.5.
    let mut f = Fixture::new();
    with_modifiers(&mut f.body, human_modifiers());
    let mut h = f.human();
    let t = [f.t("blunttrauma", 10.0)];
    let r = h.damage_limb(
        &f.reg, &mut f.rng, &f.body, &mut f.out, 4, &t, 0.0, 1.0, None, true,
    );
    assert!(near(r.damage, 5.0, 1e-5));
    assert!(near(h.vitality, 97.5, 1e-4), "{}", h.vitality);
    let mut f = Fixture::new();
    let mut mods = human_modifiers();
    mods.extend(suit_modifiers());
    with_modifiers(&mut f.body, mods);
    let mut h = f.human();
    let t = [f.t("blunttrauma", 10.0)];
    let r = h.damage_limb(
        &f.reg, &mut f.rng, &f.body, &mut f.out, 4, &t, 0.0, 1.0, None, true,
    );
    assert!(near(r.damage, 4.5, 1e-5), "{}", r.damage);
    assert!(near(h.vitality, 97.75, 1e-4), "{}", h.vitality);
}

#[test]
fn penetration_against_body_armour() {
    // `attacks-and-explosions.md` §5.2 step 3: revolver 24 × 0.5 × 0.37 =
    // 4.44; SMG 12.5 × 1.3 × 0.5 × 0.405 = 3.2906253; without armour 12
    // and 8.125; without a target limb penetration 0 → 0.3.
    let armour = modifier(
        r#"<damagemodifier afflictionidentifiers="gunshotwound" damagemultiplier="0.3" deflectprojectiles="true"/>"#,
    );
    let own = modifier(
        r#"<damagemodifier afflictionidentifiers="gunshotwound" damagemultiplier="0.5"/>"#,
    );
    let cases = [
        (24.0, 1.0, 0.1, true, 4.44),
        (12.5, 1.3, 0.15, true, 3.290_625_3),
        (24.0, 1.0, 0.1, false, 12.0),
        (12.5, 1.3, 0.15, false, 8.125),
        (24.0, 1.0, 0.0, true, 3.6),
    ];
    for (strength, mult, pen, armoured, want) in cases {
        let mut f = Fixture::new();
        let mods = if armoured {
            vec![own.clone(), armour.clone()]
        } else {
            vec![own.clone()]
        };
        with_modifiers(&mut f.body, mods);
        let mut h = f.human();
        let t = [f.t("gunshotwound", strength)];
        let hit = super::LimbHit {
            penetration: pen,
            point: Some([10.0, 5.0]),
            ..super::LimbHit::default()
        };
        let r = h.damage_limb_hit(
            &f.reg, &mut f.rng, &f.body, &mut f.out, 1, &t, 0.0, mult, None, true, &hit,
        );
        let got = r.afflictions[0].1;
        assert!(
            near(got, want, 1e-5),
            "{strength} × {mult}, p {pen}: {got} vs {want}"
        );
    }
}

#[test]
fn example_e_sectored_armour() {
    // §5.6 E: "0,180" × 0.1 deflecting, penetration 0.25: 6.5 from the
    // armoured side, 20 from the other.
    let m = modifier(
        r#"<damagemodifier afflictiontypes="damage,bleeding" armorsector="0,180" damagemultiplier="0.1" deflectprojectiles="true"/>"#,
    );
    for (dir, from, want) in [
        (1.0, 50.0, 6.5),
        (1.0, -50.0, 20.0),
        (-1.0, -50.0, 6.5),
        (-1.0, 50.0, 20.0),
        (1.0, 0.0, 20.0),
    ] {
        let mut f = Fixture::new();
        with_modifiers(&mut f.body, vec![m.clone()]);
        f.body.limbs[1].dir = dir;
        let mut h = f.human();
        let t = [f.t("gunshotwound", 20.0)];
        let hit = super::LimbHit {
            penetration: 0.25,
            point: Some([10.0 + from, 0.0]),
            ..super::LimbHit::default()
        };
        let r = h.damage_limb_hit(
            &f.reg, &mut f.rng, &f.body, &mut f.out, 1, &t, 0.0, 1.0, None, true, &hit,
        );
        assert!(
            near(r.afflictions[0].1, want, 1e-4),
            "dir {dir} from {from}: {:?}",
            r.afflictions
        );
    }
}

#[test]
fn probability_zero_armour_blocks_the_affliction() {
    // `probabilitymultiplier="0"` makes the wearer immune.
    let mut f = Fixture::new();
    with_modifiers(
        &mut f.body,
        vec![modifier(
            r#"<damagemodifier afflictionidentifiers="burn" probabilitymultiplier="0"/>"#,
        )],
    );
    let mut h = f.human();
    let t = [f.t("burn", 10.0)];
    let r = h.damage_limb(
        &f.reg, &mut f.rng, &f.body, &mut f.out, 1, &t, 0.0, 1.0, None, true,
    );
    assert!(r.afflictions.is_empty());
    assert_eq!(f.strength(&h, "burn", Some(1)), 0.0);
}

#[test]
fn last_damage_is_recorded_and_impacts_clear_the_source() {
    let mut f = Fixture::new();
    let mut h = f.human();
    let t = [f.t("blunttrauma", 10.0)];
    let hit = super::LimbHit {
        source: Some(crate::EntityId(9)),
        ..super::LimbHit::default()
    };
    h.damage_limb_hit(
        &f.reg,
        &mut f.rng,
        &f.body,
        &mut f.out,
        1,
        &t,
        0.0,
        1.0,
        Some(crate::EntityId(7)),
        true,
        &hit,
    );
    let last = h.last_damage.clone().expect("recorded");
    assert_eq!(last.attacker, Some(crate::EntityId(7)));
    assert_eq!(last.source, Some(crate::EntityId(9)));
    h.clear_last_damage_source();
    assert_eq!(h.last_damage.as_ref().and_then(|l| l.source), None);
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
    // §8.2 first tick: 30 → 29.998333, bloodloss +29.998333 / 3600.
    f.tick(&mut h);
    assert!(near(f.strength(&h, "bleeding", Some(1)), 29.998_333, 1e-5));
    assert!(near(h.bloodloss(), 0.008_332_9, 1e-6), "{}", h.bloodloss());
    // Bloodloss reaches 5 after 240 − √51600 ≈ 12.84 s.
    let mut reached = None;
    for tick in 2..=3600 {
        f.tick(&mut h);
        if reached.is_none() && h.bloodloss() >= 5.0 {
            reached = Some(tick as f32 * DT);
        }
    }
    let reached = reached.expect("bloodloss 5");
    assert!(
        near(reached, 240.0 - 51_600f32.sqrt(), 2.0 * DT),
        "{reached}"
    );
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

/// §9.4 exact run: a hull at 0 % oxygen, oxygen available easing from 100
/// (the oxygen-available step before the health update), dt 1/60: vitality
/// ≤ 0 first at tick 1583 (26.383 s), killed at tick 6084 (101.400 s), the
/// cause Affliction/`oxygenlow` in or out of water (§11.1: never
/// Suffocation or Drowning in 1.15.40.0).
#[test]
fn suffocation_timeline() {
    for in_water in [false, true] {
        let mut f = Fixture::new();
        f.body.in_water = in_water;
        let mut h = f.human();
        let mut hull = HullAir {
            oxygen: 0.0,
            volume: 1_000_000.0,
            water_percentage: 0.0,
            lethal: 0.0,
        };
        let mut unconscious = None;
        let mut dead = None;
        for tick in 1..=7000 {
            h.update_oxygen_available(Some(&mut hull), &f.body, DT, 0.0);
            f.tick(&mut h);
            if unconscious.is_none() && h.vitality <= 0.0 {
                unconscious = Some(tick);
            }
            if h.dead {
                dead = Some(tick);
                break;
            }
        }
        assert_eq!(unconscious, Some(1583), "in water: {in_water}");
        assert_eq!(dead, Some(6084), "in water: {in_water}");
        assert!(h.unconscious(&f.reg));
        let cause = h.cause_of_death.as_ref().expect("cause");
        assert_eq!(cause.kind, CauseOfDeathType::Affliction);
        assert_eq!(cause.affliction, f.reg.index("oxygenlow"));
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

/// §12.5: lethal 100 → implosion on tick 300 with organ damage 24.916113
/// (f32), vitality 75.08 just before; lethal 80 → tick 375, 31.166264.
/// The cause is Affliction/`pressure` (§12.3).
#[test]
fn pressure_implodes_after_five_seconds() {
    for (lethal, at, organ_damage) in [(100.0, 300, 24.916_113), (80.0, 375, 31.166_264)] {
        let mut f = Fixture::new();
        let mut h = f.human();
        let hull = HullAir {
            oxygen: 0.0,
            volume: 1.0,
            water_percentage: 100.0,
            lethal,
        };
        let mut imploded = None;
        for tick in 1..=600 {
            let mut out = HealthOut::default();
            if h.update_pressure(&f.reg, &mut f.rng, &f.body, Some(&hull), 1.0, DT, &mut out) {
                imploded = Some(tick);
                assert!(out.effects.contains(&HealthEffect::Implode));
                break;
            }
        }
        assert_eq!(imploded, Some(at), "lethal {lethal}");
        // The implosion tick's own organ damage is in.
        let organ = f.strength(&h, "organdamage", None);
        assert_eq!(organ, organ_damage, "lethal {lethal}");
        assert!(h.dead);
        let cause = h.cause_of_death.as_ref().expect("cause");
        assert_eq!(cause.kind, CauseOfDeathType::Affliction);
        assert_eq!(cause.affliction, f.reg.index("pressure"));
    }
    let mut f = Fixture::new();
    let hull = HullAir {
        oxygen: 0.0,
        volume: 1.0,
        water_percentage: 100.0,
        lethal: 100.0,
    };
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

/// `fire.md` §18.5 / the damage audit: a vanilla human has 15 visible
/// limbs; per limb per tick w 100 → 0.011111111, w 200 → 0.0157135 (14.142
/// HP/s in total), w ≥ 500 → 0.024845202, w 50 → 0.0078567425.
#[test]
fn fire_burn_per_human_limb() {
    let per_limb = |w: f32| super::fire_burn_per_limb(w.min(500.0).sqrt(), DT, 15);
    assert_eq!(per_limb(100.0), 0.011_111_111);
    assert_eq!(15.0 * per_limb(100.0), 0.166_666_67);
    assert!((per_limb(200.0) - 0.015_713_5).abs() < 1e-7);
    assert!((per_limb(200.0) * 15.0 * 60.0 - 14.142).abs() < 1e-3);
    assert_eq!(per_limb(600.0), 0.024_845_202);
    assert_eq!(per_limb(50.0), 0.007_856_742_5);
}

/// `afflictions.md` §7.2 step 6: the husk final damage lands on the first
/// call and then on every 8th tick (f32 cooldown 0.1 s at dt 1/60).
#[test]
fn husk_final_damage_every_eighth_tick() {
    let mut timer = 0.0f32;
    let hits: Vec<u32> = (1..=40)
        .filter(|_| super::tick::husk_final_due(&mut timer, DT))
        .collect();
    assert_eq!(hits, [1, 9, 17, 25, 33]);
}

#[test]
fn explosion_sectors_face_the_explosion() {
    // `attacks-and-explosions.md` §9.3 step 4 with the §5.6 E limb: the
    // hit point 0.01 px towards the centre, mirrored by DamageLimb.
    use crate::sim::weapons::explosion::explosion_hit_point;
    let m = modifier(
        r#"<damagemodifier afflictiontypes="damage" armorsector="0,180" damagemultiplier="0.1"/>"#,
    );
    let strength = |limb_world: [f32; 2], centre: [f32; 2]| {
        let mut f = Fixture::new();
        with_modifiers(&mut f.body, vec![m.clone()]);
        f.body.limbs[1].position = limb_world;
        f.body.limbs[1].sim_position = [limb_world[0] / 100.0, limb_world[1] / 100.0];
        let mut h = f.human();
        let point = explosion_hit_point(limb_world, centre, &mut f.rng);
        let hit = super::LimbHit {
            point: Some(point),
            ..super::LimbHit::default()
        };
        let t = [f.t("gunshotwound", 20.0)];
        let r = h.damage_limb_hit(
            &f.reg, &mut f.rng, &f.body, &mut f.out, 1, &t, 0.0, 1.0, None, true, &hit,
        );
        r.afflictions[0].1
    };
    assert!(
        near(strength([10.0, 0.0], [110.0, 0.0]), 2.0, 1e-5),
        "right: armoured"
    );
    assert!(
        near(strength([10.0, 0.0], [-90.0, 0.0]), 20.0, 1e-5),
        "left"
    );
    assert!(
        near(strength([10.0, 0.0], [10.0, 100.0]), 20.0, 1e-5),
        "above: π/2"
    );
    // Far from the origin the 0.01 px offset vanishes in f32 (grid
    // 0.03125 px at 262 144 px): w = 0 → no sectored modifier.
    let far = [262_144.0, 262_144.0];
    assert!(
        near(strength(far, [far[0] + 100.0, far[1]]), 20.0, 1e-5),
        "quantised away"
    );
    // At 65 536 px the grid is 0.0078 px: the offset survives.
    let mid = [65_536.0, 0.0];
    assert!(near(strength(mid, [mid[0] + 100.0, 0.0]), 2.0, 1e-5));
}

#[test]
fn bleeding_hits_note_blood_decals() {
    // `decals.md` §16.1: bleeding 16 → B = lerp(0, 2, 16 / 20) = 1.6.
    let mut f = Fixture::new();
    let mut h = f.human();
    let templates = [f.t("gunshotwound", 24.0), f.t("bleeding", 16.0)];
    h.damage_limb(
        &f.reg, &mut f.rng, &f.body, &mut f.out, 1, &templates, 0.0, 1.0, None, true,
    );
    let blood = h.take_blood();
    assert_eq!(blood.len(), 1);
    assert_eq!(blood[0].0, 1);
    assert!(near(blood[0].1, 1.6, 1e-5), "{}", blood[0].1);
    assert_eq!(crate::sim::decals::blood_scale(blood[0].1), 0.5);
    assert!(h.take_blood().is_empty(), "taken");
    // No bleeding affliction, no blood; a character that does not bleed
    // never notes any.
    let gunshot = [f.t("gunshotwound", 5.0)];
    h.damage_limb(
        &f.reg, &mut f.rng, &f.body, &mut f.out, 1, &gunshot, 0.0, 1.0, None, true,
    );
    assert!(h.take_blood().is_empty());
    h.params.does_bleed = false;
    h.damage_limb(
        &f.reg, &mut f.rng, &f.body, &mut f.out, 1, &templates, 0.0, 1.0, None, true,
    );
    assert!(h.take_blood().is_empty());
}

/// `character-health.md` §17 load: whole-body and limb afflictions in order,
/// an irremovable one sets the existing instance (clamped by its setter),
/// others keep their stored strength unclamped; a bad limb index and an
/// unknown identifier are errors and skipped.
#[test]
fn saved_health_loads_in_order_with_its_errors() {
    use super::saved::SavedAffliction;
    let mut f = Fixture::new();
    let mut h = f.human();
    let saved = |limb: Option<i32>, id: &str, strength: f32| SavedAffliction {
        limb,
        identifier: id.to_owned(),
        strength,
    };
    let errors = h.load_saved(
        &f.reg,
        &mut f.rng,
        &mut f.out,
        &[
            saved(None, "organdamage", 250.0),
            saved(None, "bloodloss", 500.0),
            saved(Some(1), "blunttrauma", 12.5),
            saved(Some(99), "blunttrauma", 1.0),
            saved(None, "nosuchthing", 1.0),
        ],
    );
    assert_eq!(errors.len(), 2, "{errors:?}");
    let list: Vec<(&str, f32, Option<usize>)> = h
        .afflictions()
        .map(|(a, l)| (f.reg.prefabs[a.prefab].identifier.as_str(), a.strength, l))
        .collect();
    assert_eq!(list[0], ("bloodloss", 100.0, None), "setter clamps");
    assert_eq!(
        list[4],
        ("organdamage", 250.0, None),
        "stored strength unclamped"
    );
    assert_eq!(list[5], ("blunttrauma", 12.5, Some(1)));
    assert_eq!(list.len(), 6);
}

/// `achievements.md` §3.1: an affliction that comes, and one that has gone.
#[test]
fn afflictions_bring_achievements() {
    let mut f = Fixture::new();
    let mut h = f.human();
    let told = |f: &mut Fixture| -> Vec<&'static str> {
        { f.out.effects.drain(..) }
            .filter_map(|e| match e {
                HealthEffect::Achievement(name) => Some(name),
                _ => None,
            })
            .collect()
    };
    f.apply(&mut h, "unknown", 10.0, None);
    assert!(told(&mut f).is_empty());
    f.apply(&mut h, "honoured", 1.0, None);
    assert_eq!(told(&mut f), ["ascension"]);
    // More of the same is nothing new.
    f.apply(&mut h, "honoured", 1.0, None);
    assert!(told(&mut f).is_empty());
    let mut heard = Vec::new();
    for _ in 0..10 {
        f.tick(&mut h);
        heard.extend(told(&mut f));
    }
    assert_eq!(heard, ["healhusk"], "told once when it has gone");

    // A treatment that takes all that is left tells it at once.
    f.apply(&mut h, "honoured", 1.0, None);
    told(&mut f);
    h.reduce(&f.reg, 5.0, Some("honoured"), None, &mut f.out);
    assert_eq!(told(&mut f), ["healhusk"]);
}
