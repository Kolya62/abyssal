// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Tests of `docs/specs/afflictions.md` §13 (unit part) with hand-written
//! fixtures.

use abyssal_core::collections::HashMap;

use abyssal_xml::Document;

use super::*;
use crate::characters::LimbType;

fn build(xml: &str) -> AfflictionPrefabs {
    let doc = Document::parse(xml).expect("fixture parses");
    AfflictionPrefabs::build(&[AfflictionFile {
        root: &doc.root,
        priority: 0,
        file: "test.xml".to_owned(),
    }])
}

#[test]
fn element_names_select_classes() {
    let r = build(
        r#"<Afflictions>
            <Bleeding identifier="a"/>
            <AfflictionHusk identifier="b" targets="human"/>
            <buffdurationincrease identifier="c"/>
            <InternalDamage identifier="d"/>
            <afflictionpsychosis identifier="e"/>
            <SpaceHerpes identifier="f"/>
            <Affliction identifier="g"/>
        </Afflictions>"#,
    );
    let class = |id: &str| r.get(id).expect("prefab").class;
    assert_eq!(class("a"), AfflictionClass::Bleeding);
    assert_eq!(class("b"), AfflictionClass::Husk);
    assert_eq!(class("c"), AfflictionClass::BuffDurationIncrease);
    assert_eq!(class("d"), AfflictionClass::Generic);
    assert_eq!(class("e"), AfflictionClass::Psychosis);
    assert_eq!(class("f"), AfflictionClass::SpaceHerpes);
    assert_eq!(class("G"), AfflictionClass::Generic);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
}

#[test]
fn defaults() {
    let r = build(
        r#"<Afflictions>
            <Affliction identifier="a"/>
            <Affliction identifier="buff" isbuff="true"/>
            <Affliction identifier="stun" activationthreshold="5"/>
            <Affliction identifier="t" type="TalentBuff" activationthreshold="2"/>
            <Husk identifier="h" maxstrength="200"/>
        </Afflictions>"#,
    );
    let a = r.get("a").expect("a");
    assert_eq!(a.max_strength, 100.0);
    assert_eq!(a.activation_threshold, 0.0);
    assert_eq!(a.show_icon_threshold, 0.05);
    assert_eq!(a.show_icon_to_others_threshold, 0.05);
    assert_eq!(a.show_in_health_scanner_threshold, 0.05);
    assert_eq!(a.treatment_threshold, 10.0);
    assert!(a.affected_by_attack_multipliers);
    assert!(a.healable_in_medical_clinic);
    assert!(a.vitality_loss_required_for_treatment);
    assert_eq!(a.indicator_limb, Some(LimbType::Torso));
    let buff = r.get("buff").expect("buff");
    assert!(!buff.affected_by_attack_multipliers);
    assert!(!buff.healable_in_medical_clinic);
    let stun = r.get("stun").expect("stun");
    assert_eq!(stun.activation_threshold, 0.0);
    assert!(r.warnings.iter().any(|(_, w)| w.contains("forced to 0")));
    let t = r.get("t").expect("t");
    assert_eq!(t.show_in_health_scanner_threshold, f32::MAX);
    assert_eq!(t.show_icon_threshold, 2.0);
    let h = r.get("h").expect("h");
    let husk = h.husk.as_ref().expect("husk params");
    assert_eq!(h.targets, ["human"]);
    assert_eq!(husk.husked_species_name, "husk");
    assert_eq!(
        (
            husk.dormant_threshold,
            husk.active_threshold,
            husk.transition_threshold,
            husk.transform_threshold_on_death
        ),
        (100.0, 150.0, 200.0, 150.0)
    );
    assert!(!h.vitality_loss_required_for_treatment);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
}

#[test]
fn indicator_limb_is_case_sensitive() {
    let r = build(
        r#"<Afflictions>
            <Affliction identifier="a" indicatorlimb="torso"/>
            <Affliction identifier="b" indicatorlimb="Head"/>
        </Afflictions>"#,
    );
    assert_eq!(r.get("a").expect("a").indicator_limb, None);
    assert_eq!(r.get("b").expect("b").indicator_limb, Some(LimbType::Head));
    assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
}

fn three_effects() -> AfflictionPrefabs {
    build(
        r#"<Afflictions>
            <Affliction identifier="a">
                <Effect minstrength="0" maxstrength="20" minvitalitydecrease="0" maxvitalitydecrease="2"/>
                <Effect minstrength="20" maxstrength="40" minvitalitydecrease="2" maxvitalitydecrease="4"/>
                <Effect minstrength="40" maxstrength="60" minvitalitydecrease="4" maxvitalitydecrease="6"/>
            </Affliction>
            <Affliction identifier="o">
                <Effect minstrength="0" maxstrength="50"/>
                <Effect minstrength="10" maxstrength="60"/>
            </Affliction>
        </Afflictions>"#,
    )
}

#[test]
fn effect_selection() {
    let r = three_effects();
    let a = r.get("a").expect("a");
    assert_eq!(a.effect_at(0.0), None);
    assert_eq!(a.effect_at(0.01), Some(0));
    assert_eq!(a.effect_at(20.0), Some(0));
    assert_eq!(a.effect_at(20.001), Some(1));
    assert_eq!(a.effect_at(70.0), Some(2));
    // Above all effects: the strongest one at its maximum.
    assert_eq!(a.vitality_decrease(a.effect_at(70.0), 70.0, 100.0), 6.0);
    let o = r.get("o").expect("o");
    assert_eq!(o.effect_at(30.0), Some(0));
    assert!(r.warnings.iter().any(|(_, w)| w.contains("overlaps")));
}

#[test]
fn vitality_decrease_examples() {
    let r = build(
        r#"<Afflictions>
            <InternalDamage identifier="internaldamage" limbspecific="true" maxstrength="200">
                <Effect minstrength="0" maxstrength="200" multiplybymaxvitality="true" minvitalitydecrease="0" maxvitalitydecrease="2"/>
            </InternalDamage>
            <Burn identifier="burn" limbspecific="true" maxstrength="200">
                <Effect minstrength="0" maxstrength="30" multiplybymaxvitality="true" minvitalitydecrease="0" maxvitalitydecrease="0.3"/>
                <Effect minstrength="30" maxstrength="60" multiplybymaxvitality="true" minvitalitydecrease="0.3" maxvitalitydecrease="0.6"/>
                <Effect minstrength="60" maxstrength="200" multiplybymaxvitality="true" minvitalitydecrease="0.6" maxvitalitydecrease="2"/>
            </Burn>
            <Bleeding identifier="bleeding" limbspecific="true">
                <Effect minstrength="0" maxstrength="20" minvitalitydecrease="0" maxvitalitydecrease="2" strengthchange="-0.1"/>
                <Effect minstrength="20" maxstrength="40" minvitalitydecrease="2" maxvitalitydecrease="4" strengthchange="-0.1"/>
            </Bleeding>
        </Afflictions>"#,
    );
    let d = |id: &str, s: f32, m: f32| {
        let p = r.get(id).expect("prefab");
        p.vitality_decrease(p.effect_at(s), s, m)
    };
    let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
    assert!(near(d("internaldamage", 30.0, 100.0), 30.0));
    assert!(near(d("internaldamage", 30.0, 150.0), 45.0));
    assert!(near(d("burn", 45.0, 100.0), 45.0));
    assert!(near(d("bleeding", 30.0, 100.0), 3.0));
    assert!(near(
        r.get("burn").expect("burn").nominal_decrease(45.0),
        45.0
    ));
}

#[test]
fn periodic_effect_forms() {
    let r = build(
        r#"<Afflictions>
            <Affliction identifier="a">
                <PeriodicEffect interval="5" minstrength="50" maxstrength="60"><StatusEffect/></PeriodicEffect>
                <PeriodicEffect mininterval="0.05" maxinterval="0.02" minstrength="-3" maxstrength="1"/>
                <PeriodicEffect mininterval="30" maxinterval="120" minstrength="20"/>
                <PeriodicEffect interval="0.5"/>
            </Affliction>
        </Afflictions>"#,
    );
    let p = &r.get("a").expect("a").periodic_effects;
    assert_eq!((p[0].min_interval, p[0].max_interval), (5.0, 5.0));
    assert_eq!((p[0].min_strength, p[0].max_strength), (0.0, 0.0));
    assert_eq!(p[0].status_effects.len(), 1);
    assert_eq!((p[1].min_interval, p[1].max_interval), (0.1, 0.1));
    assert_eq!((p[1].min_strength, p[1].max_strength), (0.0, 1.0));
    assert_eq!((p[2].min_interval, p[2].max_interval), (30.0, 120.0));
    assert_eq!((p[2].min_strength, p[2].max_strength), (20.0, 20.0));
    assert_eq!(p[3].min_interval, 1.0);
    assert!(!p[2].runs_at(20.0));
    assert!(!p[2].runs_at(20.5), "max strength 20 stops it above 20");
    assert!(p[0].runs_at(1000.0));
}

#[test]
fn effect_children_and_errors() {
    let r = build(
        r#"<Afflictions>
            <Affliction identifier="a">
                <StatValue stattype="MovementSpeed" value="1"/>
                <Effect minstrength="0" maxstrength="10" resistancefor="Burn, damage" resistancelimbs="head,7" minresistance="0.1" maxresistance="0.5">
                    <StatValue stattype="MovementSpeed" value="0.5"/>
                    <StatValue stattype="movementspeed" minvalue="1"/>
                    <StatValue value="1"/>
                    <AbilityFlag flagtype="ImmuneToPressure"/>
                    <AbilityFlag/>
                    <StatusEffect type="Always"/>
                    <Affliction identifier="b"/>
                </Effect>
                <Description text="x" minstrength="5" maxstrength="5"/>
                <Description/>
            </Affliction>
            <Affliction identifier="A"/>
            <Affliction/>
        </Afflictions>"#,
    );
    let a = r.get("a").expect("a");
    let e = &a.effects[0];
    assert_eq!(e.resistance_for, ["burn", "damage"]);
    assert_eq!(e.resistance_limbs, [LimbType::Head, LimbType::LeftLeg]);
    assert_eq!(
        e.stat_values,
        [StatValue {
            stat: "movementspeed".to_owned(),
            min: 0.5,
            max: 0.5
        }]
    );
    assert_eq!(e.ability_flags, ["immunetopressure"]);
    assert_eq!(e.status_effects.len(), 1);
    // Prefab-level stat value, duplicate stat, missing stat type, missing
    // flag type, two bad descriptions, duplicate identifier, no identifier.
    assert_eq!(r.errors.len(), 8, "{:#?}", r.errors);
    assert!(r.warnings.iter().any(|(_, w)| w.contains("status effect")));
}

#[test]
fn overrides_replace_in_place_and_keep_the_network_id() {
    let base = Document::parse(
        r#"<Afflictions><Affliction identifier="a" maxstrength="10"/><Affliction identifier="b"/></Afflictions>"#,
    )
    .expect("base");
    let modded =
        Document::parse(r#"<Override><Bleeding identifier="A" maxstrength="20"/></Override>"#)
            .expect("mod");
    let r = AfflictionPrefabs::build(&[
        AfflictionFile {
            root: &base.root,
            priority: 0,
            file: "a.xml".to_owned(),
        },
        AfflictionFile {
            root: &modded.root,
            priority: 1,
            file: "b.xml".to_owned(),
        },
    ]);
    assert!(r.errors.is_empty(), "{:?}", r.errors);
    assert_eq!(r.prefabs.len(), 2);
    let a = &r.prefabs[0];
    assert_eq!(a.max_strength, 20.0);
    assert_eq!(a.class, AfflictionClass::Bleeding);
    assert_eq!(a.uint_id, uint_identifier("a"));
    assert_eq!(r.index_by_uint(a.uint_id), Some(0));
}

#[test]
fn network_identifier_is_case_insensitive_and_collisions_increment() {
    assert_eq!(uint_identifier("Bleeding"), uint_identifier("bleeding"));
    assert_ne!(uint_identifier("bleeding"), uint_identifier("burn"));
    // Find two identifiers with the same key (birthday search).
    let mut seen: HashMap<u32, String> = HashMap::default();
    let mut pair = None;
    for i in 0..2_000_000u32 {
        let id = format!("x{i}");
        let key = uint_identifier(&id);
        if let Some(first) = seen.get(&key) {
            pair = Some((first.clone(), id));
            break;
        }
        seen.insert(key, id);
    }
    let (first, second) = pair.expect("a collision within 2M identifiers");
    let xml = format!(
        r#"<Afflictions><Affliction identifier="{first}"/><Affliction identifier="{second}"/></Afflictions>"#
    );
    let r = build(&xml);
    let key = uint_identifier(&first);
    assert_eq!(r.prefabs[0].uint_id, key);
    assert_eq!(r.prefabs[1].uint_id, key.wrapping_add(1));
    assert!(r.warnings.iter().any(|(_, w)| w.contains("collides")));
}

#[test]
fn treatments_sum_identifier_and_type() {
    let mut r = build(
        r#"<Afflictions>
            <Bleeding identifier="bleeding" type="bleeding"/>
            <Affliction identifier="burn" type="burn"/>
        </Afflictions>"#,
    );
    let item = Document::parse(
        r#"<Item identifier="bandage">
            <SuitableTreatment identifier="bleeding" suitability="10"/>
            <SuitableTreatment type="bleeding" suitability="5"/>
            <SuitableTreatment type="burn" suitability="-2"/>
            <SuitableTreatment name="old" suitability="1"/>
        </Item>"#,
    )
    .expect("item");
    let mut errors = Vec::new();
    let t = ItemTreatments::read("bandage", &item.root, &mut errors);
    assert_eq!(errors.len(), 1);
    r.set_treatments(std::slice::from_ref(&t));
    // Both entries name "bleeding": the identifier value and the type
    // value are the same key here, so each lookup sees the later one (5).
    assert_eq!(
        r.get("bleeding").expect("b").treatments,
        [("bandage".to_owned(), 10.0)]
    );
    assert_eq!(
        r.get("burn").expect("b").treatments,
        [("bandage".to_owned(), -4.0)]
    );
    assert_eq!(t.suitability(r.get("burn").expect("b")), -2.0);
}

#[test]
fn cpr_settings_clamp() {
    let r = build(
        r#"<Afflictions><CPRSettings revivechancemin="2" revivechancemax="0.5" damageskillthreshold="150" insufficientskillaffliction=""/></Afflictions>"#,
    );
    assert_eq!(r.cpr.revive_chance_min, 1.0);
    assert_eq!(r.cpr.revive_chance_max, 1.0);
    assert_eq!(r.cpr.damage_skill_threshold, 100.0);
    assert_eq!(r.cpr.insufficient_skill_affliction, "internaldamage");
    assert_eq!(r.missing_required().len(), REQUIRED_IDENTIFIERS.len());
}

#[test]
fn description_choice() {
    let r = build(
        r#"<Afflictions><Affliction identifier="a">
            <Description text="self" target="Self" minstrength="0" maxstrength="50"/>
            <Description text="other" target="OtherCharacter" minstrength="0" maxstrength="50"/>
            <Description textidentifier="high" minstrength="50" maxstrength="100"/>
        </Affliction></Afflictions>"#,
    );
    let a = r.get("a").expect("a");
    assert_eq!(
        a.description_for(10.0, true).map(|d| d.text.as_str()),
        Some("self")
    );
    assert_eq!(
        a.description_for(10.0, false).map(|d| d.text.as_str()),
        Some("other")
    );
    assert_eq!(
        a.description_for(50.0, false).map(|d| d.text.as_str()),
        Some("other")
    );
    assert_eq!(
        a.description_for(70.0, true)
            .map(|d| d.text_identifier.as_str()),
        Some("high")
    );
    assert!(a.description_for(120.0, true).is_none());
}
