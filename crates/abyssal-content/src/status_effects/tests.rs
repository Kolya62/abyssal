// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Hand-written fixtures for `status-effects.md` §18 tests 1–2 and
//! `conditionals.md` §12 tests 1–12.

use abyssal_core::collections::HashMap;

use abyssal_xml::{Document, Element};

use super::*;
use crate::characters::LimbType;

fn el(xml: &str) -> Element {
    Document::parse(xml).expect("fixture parses").root
}

fn effect(xml: &str) -> (StatusEffectDef, EffectIssues) {
    parse_status_effect(&el(xml), &AcceptAll, false)
}

fn names(def: &StatusEffectDef) -> Vec<&str> {
    def.property_effects
        .iter()
        .map(|p| p.name.as_str())
        .collect()
}

#[test]
fn classification_of_attributes() {
    let (d, i) = effect(
        r#"<StatusEffect type="OnUse" target="This" Condition="-1.0" setvalue="false" range="100"
            stackable="false" checkconditionalways="true" disabledeltatime="true" interval="1"
            targetslot="2" duration="0" oneshot="true"/>"#,
    );
    assert!(i.errors.is_empty() && i.safe_errors.is_empty(), "{i:?}");
    // `range` without Nearby is a property effect; setvalue and
    // disabledeltatime are not public fields; the typo too.
    assert_eq!(
        names(&d),
        [
            "condition",
            "setvalue",
            "range",
            "checkconditionalways",
            "disabledeltatime"
        ]
    );
    assert!(!d.check_conditional_always && !d.stackable && d.one_shot);
    assert_eq!(d.target_slot, 2);
    assert_eq!(d.action, ActionType::OnUse);

    let (d, _) = effect(r#"<StatusEffect target="NearbyCharacters" range="100" speed="2"/>"#);
    assert_eq!(names(&d), ["speed"]);
    assert_eq!(d.range, 100.0);

    // `tags` with a duration is only the effect's own tag list.
    let (d, _) = effect(r#"<StatusEffect target="This" duration="5" tags="onfire"/>"#);
    assert!(names(&d).is_empty());
    assert_eq!(d.tags, ["onfire"]);
    // Without a duration it also sets the target's tags.
    let (d, _) = effect(r#"<StatusEffect target="This" tags="a,b"/>"#);
    assert_eq!(names(&d), ["tags"]);
    assert_eq!(d.tags, ["a", "b"]);
    // With setvalue too.
    let (d, _) = effect(r#"<StatusEffect target="This" duration="5" setvalue="true" tags="x"/>"#);
    assert_eq!(names(&d), ["setvalue", "tags"]);
    // settags is renamed.
    let (d, _) = effect(r#"<StatusEffect target="This" settags="y"/>"#);
    assert_eq!(names(&d), ["tags"]);
    assert_eq!(d.property_effects[0].value, PropertyValue::Str("y".into()));
}

#[test]
fn defaults_and_target_rules() {
    let (d, i) = effect(r#"<StatusEffect Condition="5"/>"#);
    assert_eq!(d.action, ActionType::OnActive);
    assert!(d.targets.is_empty());
    assert_eq!(i.safe_errors.len(), 1);
    assert!(d.stackable && d.reset_duration_when_reapplied && d.can_give_medical_skill);
    assert_eq!(d.conditional_comparison, LogicOp::Or);

    let (d, i) = effect(
        r#"<StatusEffect type="Bogus" target="This,Nope,Hull" targetlimbs="Head,Wing,torso"/>"#,
    );
    assert_eq!(d.action, ActionType::OnActive);
    assert_eq!(d.targets, TargetFlags::THIS.with(TargetFlags::HULL));
    assert_eq!(i.errors.len(), 2, "{i:?}");
    assert_eq!(d.target_limbs, [LimbType::Head, LimbType::Torso]);

    let (d, _) =
        effect(r#"<StatusEffect type="OnDeath" target="Character" targets="human, crawler"/>"#);
    assert_eq!(d.action, ActionType::OnBroken);
    assert_eq!(d.target_identifiers, ["human", "crawler"]);
}

#[test]
fn delays_reach_cursor_and_spawn_counts() {
    let (d, _) = effect(r#"<StatusEffect target="This" delaytype="Timer"/>"#);
    assert_eq!(
        d.delay,
        Some(Delay {
            seconds: 1.0,
            kind: DelayKind::Timer
        })
    );
    let (d, i) = effect(r#"<StatusEffect target="This" delay="2" delaytype="ReachCursor"/>"#);
    assert_eq!(d.delay.map(|x| x.kind), Some(DelayKind::ReachCursor));
    assert_eq!(i.warnings.len(), 1);
    let (d, i) = effect(
        r#"<StatusEffect target="This"><SpawnItem identifier="a" mincount="3" maxcount="1"/></StatusEffect>"#,
    );
    assert_eq!(d.spawn_items[0].min_count, 3);
    assert_eq!(i.warnings.len(), 1, "D1 load warning");
}

#[test]
fn children() {
    let (d, i) = effect(
        r#"<StatusEffect type="OnBroken" target="This" severlimbs="0.5">
            <Explosion range="150"/>
            <Fire size="400"/>
            <Use/><Use itemcomponent="Holdable"/>
            <Remove/>
            <BreakLimb count="2" allowbeheading="false"/>
            <Conditional condition="gt 10" hastag="neq a,b"/>
            <Conditional IsOn="false"/>
            <Affliction identifier="burn" amount="2.5"/>
            <Affliction identifier="stun"/>
            <ReduceAffliction type="damage" amount="2.0"/>
            <SpawnItem identifiers="rock" spawnposition="ThisInventory" rotation="5"/>
            <AddTag tag="x"/><RemoveTag tag=""/>
            <SteamTimelineEvent title="t" description="d" icon="i"/>
            <Sound file="x.ogg"/>
            <Unknown/>
        </StatusEffect>"#,
    );
    assert!(i.errors.is_empty(), "{i:?}");
    assert_eq!(d.explosions.len(), 1);
    assert_eq!(d.fire_size, 400.0);
    let u = d.use_item.as_ref().expect("use");
    assert_eq!((u.count, u.item_component.as_str()), (2, "Holdable"));
    assert!(d.remove_items && d.sever_limbs && !d.allow_beheading);
    assert_eq!((d.sever_count, d.sever_limbs_probability), (2, 0.5));
    assert_eq!(d.conditionals.len(), 3);
    assert_eq!(d.afflictions[0].strength, 2.5);
    assert_eq!(d.afflictions[1].strength, 1.0);
    assert_eq!(d.reduce_afflictions[0].key, "damage");
    assert_eq!(d.spawn_items[0].position, SpawnPosition::ThisInventory);
    assert_eq!(d.spawn_items[0].rotation_type, SpawnRotation::This);
    assert_eq!(d.add_tags, ["x"]);
    assert!(d.remove_tags.is_empty());
    assert_eq!(d.steam_timeline_events, 1);
    assert_eq!(d.sounds.len(), 1);
    // Sever probability defaults to 1 with a sever child.
    let (d, _) = effect(r#"<StatusEffect target="Character"><SeverLimb/></StatusEffect>"#);
    assert_eq!(d.sever_limbs_probability, 1.0);
    // A required item without type or identifiers.
    let (d, i) = effect(
        r#"<StatusEffect target="This"><RequiredItem items="a"/><RequiredItem type="Contained"/></StatusEffect>"#,
    );
    assert_eq!(d.required_items.len(), 1);
    assert_eq!(d.required_items[0].kind, RelatedItemType::Invalid);
    assert_eq!(i.errors.len(), 2);
}

#[test]
fn lowers_condition() {
    let (d, _) = effect(r#"<StatusEffect target="This" Condition="-1"/>"#);
    assert!(d.lowers_condition());
    let (d, _) = effect(r#"<StatusEffect target="This" Condition="0" setvalue="true"/>"#);
    assert!(d.lowers_condition());
    let (d, _) = effect(r#"<StatusEffect target="This" Condition="1"/>"#);
    assert!(!d.lowers_condition());
}

// ---- conditionals ----

#[test]
fn operator_words() {
    use CompareOp as O;
    assert_eq!(CompareOp::split("gt 0"), (O::GreaterThan, "0"));
    assert_eq!(CompareOp::split("eq Structure"), (O::Equals, "Structure"));
    assert_eq!(CompareOp::split("Team1"), (O::Equals, "Team1"));
    assert_eq!(
        CompareOp::split("! acidcooldown"),
        (O::NotEquals, "acidcooldown")
    );
    assert_eq!(CompareOp::split("gt  5"), (O::GreaterThan, " 5"));
    assert_eq!(CompareOp::split("foo bar"), (O::Equals, "foo bar"));
    assert_eq!(CompareOp::split("GT 1"), (O::GreaterThan, "1"));
    for (w, o) in [
        ("e", O::Equals),
        ("equals", O::Equals),
        ("ne", O::NotEquals),
        ("notequals", O::NotEquals),
        ("!e", O::NotEquals),
        ("!eq", O::NotEquals),
        ("!equals", O::NotEquals),
        ("greaterthan", O::GreaterThan),
        ("lessthan", O::LessThan),
        ("gteq", O::GreaterThanEquals),
        ("greaterthanequals", O::GreaterThanEquals),
        ("lteq", O::LessThanEquals),
        ("lessthanequals", O::LessThanEquals),
    ] {
        assert_eq!(CompareOp::split(&format!("{w} 1")).0, o, "{w}");
    }
}

#[test]
fn element_parsing() {
    let mut errors = Vec::new();
    let list = parse_conditional(
        &el(
            r#"<Conditional targetitemcomponent="Holdable" targetslot="1" itemcomponentcomparison="And"
            HasTag="a, b" weird="" speciesNAME="Crawler"/>"#,
        ),
        &mut errors,
    );
    assert_eq!(errors.len(), 1, "empty value");
    let names: Vec<_> = list.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["itemcomponentcomparison", "hastag", "speciesname"]);
    assert_eq!(list[1].kind, ConditionKind::HasTag);
    assert_eq!(list[1].tags, ["a", " b"]);
    assert_eq!(list[2].kind, ConditionKind::SpeciesName);
    assert!(
        list.iter().all(|c| c.target_item_component == "Holdable"
            && c.item_component_comparison == LogicOp::And)
    );
    let list = parse_conditional(
        &el(r#"<Conditional skillrequirement="true" weapons="lt 90" hastag="x"/>"#),
        &mut errors,
    );
    assert!(
        list.iter()
            .all(|c| c.kind == ConditionKind::SkillRequirement)
    );
    assert_eq!(
        conditional::parse_hostility("gte high".split_once(' ').map_or("", |x| x.1)),
        2
    );
    assert_eq!(conditional::parse_hostility(" 7"), 7);
    assert_eq!(conditional::parse_hostility("Low, High"), 2);
    assert_eq!(conditional::parse_hostility("nope"), 0);
}

/// A tiny world: objects with kinds and property tables.
#[derive(Default)]
struct Obj {
    kind: Option<TargetKind>,
    character: Option<u32>,
    props: HashMap<String, PropRead>,
    afflictions: Option<Vec<(String, f32)>>,
    species: String,
    group: String,
    species_tags: Vec<String>,
    item_tags: Vec<String>,
    status_tags: Vec<String>,
    name: String,
    limb: Option<LimbType>,
    contained: Vec<u32>,
    item: Option<u32>,
    owner: Option<InventoryOwner<u32>>,
    container_item: Option<u32>,
    objects: Vec<u32>,
    skills: HashMap<String, f32>,
}

#[derive(Default)]
struct World {
    objs: Vec<Obj>,
    afflictions: Vec<String>,
    hostility: Option<i64>,
    errors: std::cell::Cell<u32>,
}

impl World {
    fn add(&mut self, o: Obj) -> u32 {
        self.objs.push(o);
        (self.objs.len() - 1) as u32
    }
    fn o(&self, t: u32) -> &Obj {
        &self.objs[t as usize]
    }
}

impl ConditionalEnv for World {
    type T = u32;
    fn kind(&self, t: u32) -> TargetKind {
        self.o(t).kind.unwrap_or(TargetKind::Other)
    }
    fn character_of(&self, t: u32) -> Option<u32> {
        match self.kind(t) {
            TargetKind::Character => Some(t),
            TargetKind::Limb => self.o(t).character,
            _ => None,
        }
    }
    fn affliction_exists(&self, id: &str) -> bool {
        self.afflictions.iter().any(|a| a == id)
    }
    fn affliction_strength(&self, c: u32, id: &str) -> Option<f32> {
        self.o(c)
            .afflictions
            .as_ref()
            .map(|l| l.iter().find(|(a, _)| a == id).map_or(0.0, |x| x.1))
    }
    fn property(&self, t: u32, name: &str) -> Option<PropRead> {
        self.o(t).props.get(name).cloned()
    }
    fn ragdoll_property(&self, _: u32, _: &str) -> Option<PropRead> {
        None
    }
    fn skill_level(&self, c: u32, s: &str) -> f32 {
        self.o(c).skills.get(s).copied().unwrap_or(0.0)
    }
    fn species_has_tag(&self, c: u32, tag: &str) -> bool {
        self.o(c).species_tags.iter().any(|t| t == tag)
    }
    fn item_has_tag(&self, i: u32, tag: &str) -> bool {
        self.o(i).item_tags.iter().any(|t| t == tag)
    }
    fn has_status_tag(&self, t: u32, tag: &str) -> bool {
        self.o(t).status_tags.iter().any(|x| x == tag)
    }
    fn display_name(&self, t: u32) -> Option<String> {
        Some(self.o(t).name.clone())
    }
    fn specifier_tags(&self, _: u32) -> Option<Vec<String>> {
        None
    }
    fn species_name(&self, c: u32) -> String {
        self.o(c).species.clone()
    }
    fn species_group(&self, c: u32) -> String {
        self.o(c).group.clone()
    }
    fn limb_type(&self, t: u32) -> Option<LimbType> {
        self.o(t).limb
    }
    fn world_hostility(&self) -> Option<i64> {
        self.hostility
    }
    fn level_difficulty(&self) -> Option<f32> {
        None
    }
    fn contained_items(&self, t: u32) -> Vec<u32> {
        self.o(t).contained.clone()
    }
    fn item_of(&self, t: u32) -> Option<u32> {
        match self.kind(t) {
            TargetKind::Item => Some(t),
            TargetKind::Component => self.o(t).item,
            _ => None,
        }
    }
    fn component_name(&self, t: u32) -> Option<String> {
        (self.kind(t) == TargetKind::Component).then(|| self.o(t).name.clone())
    }
    fn inventory_owner(&self, item: u32) -> InventoryOwner<u32> {
        self.o(item).owner.unwrap_or(InventoryOwner::NoInventory)
    }
    fn container_item(&self, item: u32) -> Option<u32> {
        self.o(item).container_item
    }
    fn property_objects(&self, item: u32) -> Vec<u32> {
        let mut v = vec![item];
        v.extend(&self.o(item).objects);
        v
    }
    fn components_named(&self, item: u32, name: &str) -> Vec<u32> {
        self.o(item)
            .objects
            .iter()
            .copied()
            .filter(|&c| self.o(c).name == name)
            .collect()
    }
    fn report(&self, _: &str) {
        self.errors.set(self.errors.get() + 1);
    }
}

fn cond(xml: &str) -> Vec<Comparison> {
    let mut e = Vec::new();
    let l = parse_conditional(&el(xml), &mut e);
    assert!(e.is_empty());
    l
}

fn props(list: &[(&str, PropRead)]) -> HashMap<String, PropRead> {
    list.iter()
        .map(|(k, v)| ((*k).to_owned(), v.clone()))
        .collect()
}

#[test]
fn property_or_affliction() {
    let mut w = World {
        afflictions: vec!["stun".into(), "huskinfection".into()],
        ..World::default()
    };
    let ch = w.add(Obj {
        kind: Some(TargetKind::Character),
        props: props(&[
            ("isdead", PropRead::Bool(false)),
            ("stun", PropRead::Float(9.0)),
        ]),
        afflictions: Some(vec![("stun".into(), 3.0), ("stun".into(), 8.0)]),
        ..Obj::default()
    });
    let limb = w.add(Obj {
        kind: Some(TargetKind::Limb),
        character: Some(ch),
        ..Obj::default()
    });
    let item = w.add(Obj {
        kind: Some(TargetKind::Item),
        props: props(&[("condition", PropRead::Float(50.0))]),
        ..Obj::default()
    });
    // The affliction wins over the property; first instance strength.
    let c = &cond(r#"<Conditional stun="eq 3"/>"#)[0];
    assert!(matches(&w, c, Some(ch)));
    // An affliction name on an item: NE (false here).
    assert!(!matches(&w, c, Some(item)));
    let c = &cond(r#"<Conditional stun="neq 3"/>"#)[0];
    assert!(matches(&w, c, Some(item)));
    // Limb falls back to its character's property.
    let c = &cond(r#"<Conditional isdead="False"/>"#)[0];
    assert!(matches(&w, c, Some(limb)));
    // Unknown name: NE.
    let c = &cond(r#"<Conditional foo="1"/>"#)[0];
    assert!(!matches(&w, c, Some(item)));
    let c = &cond(r#"<Conditional condition="50.004"/>"#)[0];
    assert!(matches(&w, c, Some(item)));
    let c = &cond(r#"<Conditional condition="abc"/>"#)[0];
    assert!(!matches(&w, c, Some(item)), "unparseable number → NE");
}

#[test]
fn property_value_types() {
    let mut w = World::default();
    let t = w.add(Obj {
        kind: Some(TargetKind::Item),
        props: props(&[
            ("on", PropRead::Bool(true)),
            ("team", PropRead::Text("Team1".into())),
            ("inv", PropRead::Null),
            ("text", PropRead::Text("hello".into())),
        ]),
        ..Obj::default()
    });
    let m = |x: &str| matches(&w, &cond(x)[0], Some(t));
    assert!(m(r#"<Conditional on="True"/>"#));
    assert!(!m(r#"<Conditional on=" true"/>"#), "no trimming for bools");
    assert!(m(r#"<Conditional team="Team1"/>"#));
    assert!(
        !m(r#"<Conditional team="team1"/>"#),
        "enum text is case-sensitive"
    );
    assert!(m(r#"<Conditional inv="null"/>"#));
    assert!(!m(r#"<Conditional inv="! null"/>"#));
    assert!(!m(r#"<Conditional text="gt a"/>"#));
    assert_eq!(w.errors.get(), 1, "ordering on a string reports an error");
}

#[test]
fn tags_and_status_tags() {
    let mut w = World::default();
    let item = w.add(Obj {
        kind: Some(TargetKind::Item),
        item_tags: vec!["a".into()],
        status_tags: vec!["a".into()],
        ..Obj::default()
    });
    let m = |x: &str| matches(&w, &cond(x)[0], Some(item));
    assert!(!m(r#"<Conditional hastag="a,b"/>"#));
    // HasTag NotEquals: none present → false (a is present).
    assert!(!m(r#"<Conditional hastag="neq a,b"/>"#));
    // HasStatusTag NotEquals: at least one missing → true.
    assert!(m(r#"<Conditional hasstatustag="neq a,b"/>"#));
    assert!(
        m(r#"<Conditional hastag="gt a"/>"#),
        "ordering behaves as Equals"
    );
}

#[test]
fn equality_only_kinds_and_entity_type() {
    let mut w = World::default();
    let ch = w.add(Obj {
        kind: Some(TargetKind::Character),
        species: "Crawler".into(),
        group: "crawler".into(),
        ..Obj::default()
    });
    let limb = w.add(Obj {
        kind: Some(TargetKind::Limb),
        character: Some(ch),
        limb: Some(LimbType::Head),
        ..Obj::default()
    });
    let m = |x: &str, t: Option<u32>| matches(&w, &cond(x)[0], t);
    assert!(m(r#"<Conditional speciesname="gt crawler"/>"#, Some(ch)));
    assert!(!m(
        r#"<Conditional speciesname="neq crawler"/>"#,
        Some(limb)
    ));
    assert!(m(r#"<Conditional speciesgroup="CRAWLER"/>"#, Some(ch)));
    assert!(m(r#"<Conditional entitytype="eq Character"/>"#, Some(ch)));
    assert!(m(r#"<Conditional entitytype="limb"/>"#, Some(limb)));
    assert!(m(r#"<Conditional entitytype="null"/>"#, None));
    assert!(!m(r#"<Conditional entitytype="item"/>"#, None));
    assert!(m(r#"<Conditional limbtype="head"/>"#, Some(limb)));
    assert!(!m(r#"<Conditional limbtype="torso"/>"#, Some(limb)));
    assert!(!m(r#"<Conditional worldhostility="gte high"/>"#, Some(ch)));
}

#[test]
fn hostility_and_skills() {
    let mut w = World {
        hostility: Some(3),
        ..World::default()
    };
    let ch = w.add(Obj {
        kind: Some(TargetKind::Character),
        skills: [("weapons".to_owned(), 50.0)].into_iter().collect(),
        ..Obj::default()
    });
    let m = |x: &str| matches(&w, &cond(x)[0], Some(ch));
    assert!(m(r#"<Conditional worldhostility="gte high"/>"#));
    assert!(!m(r#"<Conditional worldhostility="lt medium"/>"#));
    assert!(m(
        r#"<Conditional skillrequirement="true" weapons="lt 90"/>"#
    ));
}

#[test]
fn contained_items_rule() {
    let mut w = World::default();
    let item = w.add(Obj {
        kind: Some(TargetKind::Item),
        ..Obj::default()
    });
    let c = &cond(r#"<Conditional targetcontaineditem="true" condition="neq 5"/>"#)[0];
    assert!(
        !matches(&w, c, Some(item)),
        "no contents → false, also for NE"
    );
}

#[test]
fn item_matching() {
    let mut w = World::default();
    let ch = w.add(Obj {
        kind: Some(TargetKind::Character),
        ..Obj::default()
    });
    let locker = w.add(Obj {
        kind: Some(TargetKind::Item),
        props: props(&[("condition", PropRead::Float(10.0))]),
        ..Obj::default()
    });
    let c1 = w.add(Obj {
        kind: Some(TargetKind::Component),
        name: "Reactor".into(),
        props: props(&[("temperature", PropRead::Float(5.0))]),
        ..Obj::default()
    });
    let c2 = w.add(Obj {
        kind: Some(TargetKind::Component),
        name: "Reactor".into(),
        props: props(&[("temperature", PropRead::Float(1.0))]),
        ..Obj::default()
    });
    let reactor = w.add(Obj {
        kind: Some(TargetKind::Item),
        objects: vec![c1, c2],
        ..Obj::default()
    });
    let in_char = w.add(Obj {
        kind: Some(TargetKind::Item),
        owner: Some(InventoryOwner::Character(ch)),
        ..Obj::default()
    });
    let in_locker = w.add(Obj {
        kind: Some(TargetKind::Item),
        owner: Some(InventoryOwner::Item(locker)),
        container_item: Some(locker),
        ..Obj::default()
    });
    let c = &cond(r#"<Conditional targetcontainer="true" condition="10"/>"#)[0];
    assert!(item_matches(&w, in_locker, c));
    assert!(
        !item_matches(&w, in_char, c),
        "a character inventory does not count"
    );
    let c = &cond(r#"<Conditional targetcontainer="true" condition="neq 10"/>"#)[0];
    assert!(
        !item_matches(&w, in_char, c),
        "no container → false even with neq"
    );
    let or = &cond(r#"<Conditional targetitemcomponent="Reactor" temperature="gt 2"/>"#)[0];
    assert!(item_matches(&w, reactor, or));
    let and = &cond(
        r#"<Conditional targetitemcomponent="Reactor" itemcomponentcomparison="And" temperature="gt 2"/>"#,
    );
    assert!(!item_matches(&w, reactor, &and[1]));
    let none = &cond(r#"<Conditional targetitemcomponent="reactor" temperature="gt 2"/>"#)[0];
    assert!(
        !item_matches(&w, reactor, none),
        "component names compare exactly"
    );
}

#[test]
fn effect_combination_with_containers() {
    let mut w = World {
        afflictions: vec!["decreasedoxygenconsumption".into()],
        ..World::default()
    };
    let wearer = w.add(Obj {
        kind: Some(TargetKind::Character),
        props: props(&[
            ("isdead", PropRead::Bool(false)),
            ("needsair", PropRead::Bool(true)),
        ]),
        afflictions: Some(vec![]),
        ..Obj::default()
    });
    let suit = w.add(Obj {
        kind: Some(TargetKind::Item),
        owner: Some(InventoryOwner::Character(wearer)),
        ..Obj::default()
    });
    let tank = w.add(Obj {
        kind: Some(TargetKind::Item),
        owner: Some(InventoryOwner::Item(suit)),
        ..Obj::default()
    });
    let list = [
        cond(r#"<Conditional targetcontainer="true" targetgrandparent="true" IsDead="false"/>"#),
        cond(r#"<Conditional targetcontainer="true" targetgrandparent="true" DecreasedOxygenConsumption="lt 99"/>"#),
        cond(r#"<Conditional targetcontainer="true" targetgrandparent="true" NeedsAir="true"/>"#),
    ]
    .concat();
    assert!(effect_conditions_pass(&w, &list, LogicOp::And, &[tank]));
    // In a locker: the grandparent is an item without these properties.
    let locker = w.add(Obj {
        kind: Some(TargetKind::Item),
        ..Obj::default()
    });
    w.objs[suit as usize].owner = Some(InventoryOwner::Item(locker));
    assert!(!effect_conditions_pass(&w, &list, LogicOp::And, &[tank]));
    // Not in an inventory: result = "operator is NotEquals".
    let loose = w.add(Obj {
        kind: Some(TargetKind::Item),
        ..Obj::default()
    });
    let neq = cond(r#"<Conditional targetcontainer="true" condition="neq 1"/>"#);
    assert!(effect_conditions_pass(&w, &neq, LogicOp::Or, &[loose]));
    // An "other owner" yields no result: skipped under And, fails under Or.
    let odd = w.add(Obj {
        kind: Some(TargetKind::Item),
        owner: Some(InventoryOwner::Other),
        ..Obj::default()
    });
    let c = cond(r#"<Conditional targetcontainer="true" condition="1"/>"#);
    assert!(effect_conditions_pass(&w, &c, LogicOp::And, &[odd]));
    assert!(!effect_conditions_pass(&w, &c, LogicOp::Or, &[odd]));
    // Or short-circuits; empty → pass.
    assert!(effect_conditions_pass(&w, &[], LogicOp::Or, &[]));
}

#[test]
fn component_filter_in_effects_is_exact() {
    let mut w = World::default();
    let comp = w.add(Obj {
        kind: Some(TargetKind::Component),
        name: "Holdable".into(),
        props: props(&[("attached", PropRead::Bool(false))]),
        ..Obj::default()
    });
    let item = w.add(Obj {
        kind: Some(TargetKind::Item),
        objects: vec![comp],
        ..Obj::default()
    });
    w.objs[comp as usize].item = Some(item);
    // Detonator: the misspelled second attribute never matches; Or decides
    // with the first.
    let list = cond(r#"<Conditional attached="false" targetitemcomponentname="Holdable"/>"#);
    assert_eq!(list.len(), 2);
    assert!(effect_conditions_pass(
        &w,
        &list,
        LogicOp::Or,
        &[item, comp]
    ));
    let list = cond(r#"<Conditional targetitemcomponent="holdable" attached="false"/>"#);
    assert!(!effect_conditions_pass(
        &w,
        &list,
        LogicOp::Or,
        &[item, comp]
    ));
}

#[test]
fn check_conditionals_generic() {
    let mut w = World::default();
    let t = w.add(Obj {
        kind: Some(TargetKind::Item),
        props: props(&[("a", PropRead::Int(1))]),
        ..Obj::default()
    });
    let list = [
        cond(r#"<Conditional a="1"/>"#),
        cond(r#"<Conditional a="2"/>"#),
    ]
    .concat();
    assert!(check_conditionals(&w, Some(t), &list, LogicOp::Or));
    assert!(!check_conditionals(&w, Some(t), &list, LogicOp::And));
    assert!(check_conditionals(&w, Some(t), &[], LogicOp::And));
}
