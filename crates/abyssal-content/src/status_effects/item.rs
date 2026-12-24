// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The status effect lists of an item prefab: per component (with
//! `inheritstatuseffectsfrom`), per connection of the connection panel,
//! overrides, and the components' active-state conditionals.
//! Rules: `docs/specs/status-effects.md` §2.1, §2.12, §4.2;
//! `docs/specs/conditionals.md` §1, §8.1; `docs/specs/signals.md` §7.3.

use std::sync::Arc;

use super::action::ActionMask;
use super::conditional::{Comparison, LogicOp, parse_conditional};
use super::effect::{EffectIssues, EffectLoadContext, StatusEffectDef, parse_status_effect};
use crate::prefabs::ItemPrefab;

/// One component's effects.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ComponentEffects {
    /// Element name as written.
    pub name: String,
    /// It is a `Wearable` (asked for every component in every tick).
    pub wearable: bool,
    /// It is a `Controller`.
    pub controller: bool,
    /// Effect indices in list order: inherited first, then its own.
    pub effects: Vec<u32>,
    /// It inherits another component's lists (left out of the item's
    /// merged lists).
    pub inherits: bool,
    /// Action types in `effects`.
    pub mask: ActionMask,
    /// Connection effects of a connection panel: lower-case connection
    /// name and effect indices (applied as OnUse, `signals.md` §7.3).
    pub connections: Vec<(String, Vec<u32>)>,
    /// What turret ammunition does to what the turret hits.
    pub hits: Vec<u32>,
    /// Active-state conditionals (`<IsActive>` and its aliases).
    pub active_conditionals: Vec<Comparison>,
    /// `isactiveconditionalcomparison` (default And).
    pub active_comparison: LogicOp,
}

/// All effects of an item prefab. Indices into [`ItemEffects::effects`]
/// identify an effect object within one item instance.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ItemEffects {
    /// The effect definitions.
    pub effects: Vec<Arc<StatusEffectDef>>,
    /// Per prefab component, in component order.
    pub components: Vec<ComponentEffects>,
    /// Override indices (`<StatusEffectOverride>`), first per identifier.
    pub overrides: Vec<u32>,
    /// Action types of the item's merged lists (components that do not
    /// inherit).
    pub mask: ActionMask,
}

impl ItemEffects {
    /// Whether the prefab has any effect at all.
    pub fn is_empty(&self) -> bool {
        self.effects.is_empty()
    }

    /// The merged list (§2.1): every component that does not inherit, in
    /// component order, its effects in order.
    pub fn merged(&self) -> impl Iterator<Item = (usize, u32)> + '_ {
        self.components
            .iter()
            .enumerate()
            .filter(|(_, c)| !c.inherits)
            .flat_map(|(k, c)| c.effects.iter().map(move |&i| (k, i)))
    }

    /// The override with this identifier.
    pub fn override_named(&self, identifier: &str) -> Option<u32> {
        self.overrides
            .iter()
            .copied()
            .find(|&i| self.effects[i as usize].identifier == identifier)
    }
}

/// Compiles an item prefab's effects. Problems go to the returned issues.
pub fn compile_item_effects(
    prefab: &ItemPrefab,
    ctx: &dyn EffectLoadContext,
) -> (ItemEffects, EffectIssues) {
    let mut out = ItemEffects::default();
    let mut issues = EffectIssues::default();
    let push = |out: &mut ItemEffects, el, is_override, issues: &mut EffectIssues| {
        let (def, i) = parse_status_effect(el, ctx, is_override);
        issues.extend(i);
        out.effects.push(Arc::new(def));
        (out.effects.len() - 1) as u32
    };
    for (k, comp) in prefab.components.iter().enumerate() {
        let lower = comp.name.to_ascii_lowercase();
        let el = &comp.element;
        if lower == "statuseffectoverride" {
            let index = push(&mut out, el, true, &mut issues);
            let id = out.effects[index as usize].identifier.clone();
            if id.is_empty() {
                // Reported by the parser; ignored.
            } else if out.override_named(&id).is_some() {
                issues.errors.push(format!(
                    "item \"{}\": duplicate status effect override \"{id}\"",
                    prefab.identifier
                ));
            } else {
                out.overrides.push(index);
            }
            out.components.push(ComponentEffects {
                name: comp.name.clone(),
                inherits: true,
                ..ComponentEffects::default()
            });
            continue;
        }
        let mut c = ComponentEffects {
            name: comp.name.clone(),
            wearable: lower == "wearable",
            controller: lower == "controller",
            active_comparison: LogicOp::parse(
                el.attr("isactiveconditionalcomparison").unwrap_or(""),
                LogicOp::And,
            ),
            ..ComponentEffects::default()
        };
        if let Some(parent) = el.attr("inheritstatuseffectsfrom") {
            let parent = parent.trim();
            match out.components[..k]
                .iter()
                .position(|p| p.name.eq_ignore_ascii_case(parent))
            {
                Some(p) => {
                    c.effects = out.components[p].effects.clone();
                    c.inherits = true;
                }
                None => issues.errors.push(format!(
                    "item \"{}\": component {} inherits status effects from unknown component \"{parent}\"",
                    prefab.identifier, comp.name
                )),
            }
        }
        for child in &el.children {
            let name = child.name.to_ascii_lowercase();
            match name.as_str() {
                "statuseffect" => {
                    let index = push(&mut out, child, false, &mut issues);
                    c.effects.push(index);
                }
                "isactive" | "isactiveconditional" | "activeconditional" => {
                    let mut errors = Vec::new();
                    c.active_conditionals
                        .extend(parse_conditional(child, &mut errors));
                    issues.errors.extend(errors);
                }
                "hitstatuseffect" if lower == "turretammo" => {
                    let index = push(&mut out, child, false, &mut issues);
                    c.hits.push(index);
                }
                "input" | "output" if lower == "connectionpanel" => {
                    let conn = child.attr("name").unwrap_or("").trim().to_lowercase();
                    let list: Vec<u32> = child
                        .children
                        .iter()
                        .filter(|s| s.is("statuseffect"))
                        .map(|s| push(&mut out, s, false, &mut issues))
                        .collect();
                    if !list.is_empty() {
                        c.connections.push((conn, list));
                    }
                }
                _ => {}
            }
        }
        for &i in &c.effects {
            c.mask.insert(out.effects[i as usize].action);
        }
        if !c.inherits {
            out.mask.0 |= c.mask.0;
        }
        out.components.push(c);
    }
    (out, issues)
}
