// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Status effects and property conditionals as loaded from content: the
//! format, the attribute classification, typed values, conditionals and
//! their evaluation over an abstract world, and the effect lists of item
//! prefabs. Running effects is the simulation's (`abyssal-sim`).
//!
//! Rules: `docs/specs/status-effects.md` (§2 format, §3.1 action types,
//! §4.0 target types, §5.7 conditions, §6.1 values),
//! `docs/specs/conditionals.md` (§2–§7).

pub mod action;
pub mod conditional;
pub mod effect;
pub mod item;
pub mod value;

#[cfg(test)]
mod tests;

pub use action::{ActionMask, ActionType, TargetFlags};
pub use conditional::{
    CompareOp, Comparison, ConditionKind, ConditionalEnv, InventoryOwner, LogicOp, PropRead,
    TargetKind, check_conditionals, effect_conditions_pass, item_matches, item_matches_all,
    matches, parse_conditional,
};
pub use effect::{
    AcceptAll, AfflictionTemplate, AiTrigger, Delay, DelayKind, EffectIssues, EffectLoadContext,
    ForceSay, GiveSkill, GiveTalentInfo, PropertyEffect, ReduceAffliction, RelatedItemType,
    RequiredAffliction, RequiredItem, SpawnCharacter, SpawnItem, SpawnPosition, SpawnRotation,
    StatusEffectDef, TriggerAnimation, TriggerEvent, UseItem, parse_status_effect,
};
pub use item::{ComponentEffects, ItemEffects, compile_item_effects};
pub use value::{PropertyValue, nearly_equal};

/// Every `<StatusEffect>` / `<StatusEffectOverride>` element under `el`
/// (itself included), depth first in document order.
pub fn find_status_effects<'a>(
    el: &'a abyssal_xml::Element,
    out: &mut Vec<(&'a abyssal_xml::Element, bool)>,
) {
    if el.is("statuseffect") {
        out.push((el, false));
    } else if el.is("statuseffectoverride") {
        out.push((el, true));
    }
    for c in &el.children {
        find_status_effects(c, out);
    }
}

/// Every conditional element under `el` (itself included): `<Conditional>`,
/// `<IsActive>`, `<IsActiveConditional>`, `<ActiveConditional>`,
/// `<AnimationConditional>`.
pub fn find_conditionals<'a>(
    el: &'a abyssal_xml::Element,
    out: &mut Vec<&'a abyssal_xml::Element>,
) {
    const NAMES: [&str; 5] = [
        "conditional",
        "isactive",
        "isactiveconditional",
        "activeconditional",
        "animationconditional",
    ];
    if NAMES.iter().any(|n| el.is(n)) {
        out.push(el);
    }
    for c in &el.children {
        find_conditionals(c, out);
    }
}
