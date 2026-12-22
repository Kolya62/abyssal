// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The place where the game's systems say that something happened that a
//! talent may answer (ADR 0028). They call [`raise`] on the spot and read
//! back what the abilities changed in the [`AbilityObject`].
//! Rules: docs/specs/talents/03-abilities.md §2.4, §5, §6.

use abyssal_content::talents::program::Trigger;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::TalentBody;
use crate::sim::characters::health::AttackAffliction;
use crate::sim::effects::Target;

/// Which triggers any body in the round waits for.
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct AbilityHooks {
    /// One bit for each [`Trigger`].
    pub triggers: u64,
    /// Some body has abilities that run by time.
    pub intervals: bool,
}

/// A hit that is being made (`OnAttack`, `OnAttacked`).
#[derive(Debug, Clone, PartialEq)]
pub struct AttackData {
    /// The attack stuns or has an affliction that is not a buff.
    pub harmful: bool,
    /// The projectile or melee weapon.
    pub item: Option<Entity>,
    /// Who attacks.
    pub attacker: Option<Entity>,
    /// Multiplies the damage.
    pub multiplier: f32,
    /// Added to the penetration of the armour.
    pub penetration: f32,
    /// Afflictions besides those of the attack.
    pub afflictions: Vec<AttackAffliction>,
    /// The list of afflictions belongs to this ability (it grows with what
    /// other abilities add, as in the original).
    pub(super) list_of: Option<super::AbilityKey>,
    /// A limb that is hit implodes.
    pub implode: bool,
}

impl AttackData {
    /// A hit nobody has changed yet.
    pub fn new(harmful: bool, item: Option<Entity>, attacker: Option<Entity>) -> Self {
        Self {
            harmful,
            item,
            attacker,
            multiplier: 1.0,
            penetration: 0.0,
            afflictions: Vec::new(),
            list_of: None,
            implode: false,
        }
    }
}

/// What a hit did (`OnAttackResult`, `OnAttackedResult`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HitResult {
    /// The character hit, if a limb was.
    pub target: Option<Entity>,
    /// Identifiers of the admitted afflictions.
    pub afflictions: Vec<String>,
}

/// A skill that rose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillGain {
    /// Skill identifier.
    pub skill: String,
    /// An ability gave it.
    pub from_ability: bool,
}

/// What conditions ask about a mission.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MissionFacts {
    /// Mission type.
    pub kind: String,
    /// It improves the standing with a faction that likes the crew.
    pub affiliated: bool,
}

/// What conditions ask about a location.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LocationFacts {
    /// Location type.
    pub kind: String,
    /// It has an outpost.
    pub has_outpost: bool,
    /// The standing there, where there is one.
    pub reputation: Option<f32>,
}

/// What a trigger is about. A place fills in what its trigger has (§5) and
/// reads back what may have changed: the value, the attack, the affliction,
/// the ingredients.
#[derive(Debug, Clone, PartialEq, Default)]
#[allow(missing_docs)]
pub struct AbilityObject {
    pub value: Option<f32>,
    pub character: Option<Entity>,
    /// The character killed somebody (then `character` is the victim).
    pub killer: Option<Entity>,
    pub item: Option<Entity>,
    /// Item prefab (index).
    pub item_prefab: Option<usize>,
    pub skill: Option<SkillGain>,
    pub affliction: Option<AttackAffliction>,
    pub attack: Option<AttackData>,
    pub result: Option<HitResult>,
    pub mission: Option<MissionFacts>,
    pub location: Option<LocationFacts>,
    pub submarine: Option<usize>,
    pub ingredients: Option<Vec<Entity>>,
    /// The treated limb.
    pub limb: Option<Target>,
    /// `<TalentTrigger>` identifier.
    pub effect: Option<String>,
}

impl AbilityObject {
    /// An object with a character.
    pub fn character(c: Entity) -> Self {
        Self {
            character: Some(c),
            ..Self::default()
        }
    }

    /// An object with an item.
    pub fn item(item: Entity) -> Self {
        Self {
            item: Some(item),
            ..Self::default()
        }
    }

    /// An object with a value.
    pub fn value(v: f32) -> Self {
        Self {
            value: Some(v),
            ..Self::default()
        }
    }
}

/// Whether anybody waits for a trigger: ask before an object is expensive
/// to make.
pub fn wanted(world: &World, trigger: Trigger) -> bool {
    world
        .get_resource::<AbilityHooks>()
        .is_some_and(|h| h.triggers & trigger.bit() != 0)
}

fn waits(world: &World, who: Entity, trigger: Trigger) -> bool {
    wanted(world, trigger)
        && world
            .get::<TalentBody>(who)
            .is_some_and(|b| b.triggers & trigger.bit() != 0)
}

/// Runs the abilities of a character that wait for a trigger.
pub fn raise(world: &mut World, who: Entity, trigger: Trigger, object: &mut AbilityObject) {
    if waits(world, who, trigger) {
        super::run::trigger(world, who, trigger, Some(object));
    }
}

/// [`raise`] for a trigger that has no object.
pub fn raise_plain(world: &mut World, who: Entity, trigger: Trigger) {
    if waits(world, who, trigger) {
        super::run::trigger(world, who, trigger, None);
    }
}

/// Raises a trigger for the living crew of a character, itself included
/// (`GetFriendlyCrew`).
pub fn raise_for_crew(world: &mut World, of: Entity, trigger: Trigger, object: &mut AbilityObject) {
    if !wanted(world, trigger) {
        return;
    }
    for c in super::friendly_crew(world, of) {
        raise(world, c, trigger, object);
    }
}

/// Raises a trigger for the crew of the session (`None` = no object).
pub fn raise_for_session(
    world: &mut World,
    trigger: Trigger,
    mut object: Option<&mut AbilityObject>,
) {
    if !wanted(world, trigger) {
        return;
    }
    for c in super::session_crew(world) {
        match object.as_deref_mut() {
            Some(o) => raise(world, c, trigger, o),
            None => raise_plain(world, c, trigger),
        }
    }
}

/// Raises a trigger for the session's crew as a whole: a talent that does
/// not stack acts once, for the first who has it (§2.4 "crew variant").
pub fn raise_for_session_once(world: &mut World, trigger: Trigger, object: &mut AbilityObject) {
    if wanted(world, trigger) {
        let crew = super::session_crew(world);
        super::run::trigger_crew(world, &crew, trigger, object);
    }
}

/// Changes the object as the talents of a character would, and nothing
/// else (§2.4 "preview").
pub fn preview(world: &World, who: Entity, trigger: Trigger, object: &mut AbilityObject) {
    if waits(world, who, trigger) {
        super::run::preview(world, who, trigger, object);
    }
}
