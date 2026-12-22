// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The actions of effects on characters, events and the AI: dropping and
//! removing, hiding limbs, new characters, scripted events, forced AI
//! states and forced speech. Explosions, item use, severing and item
//! spawns are in [`crate::sim::weapons`], talents, skills and recipes in
//! [`crate::sim::talents`] and [`crate::sim::info`].
//!
//! Rules: `docs/specs/status-effects.md` §10.2, §11.4–§11.6, §11.8.

use abyssal_content::status_effects::StatusEffectDef;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::{EffectHook, HookKind, Target};
use crate::EntityId;
use crate::sim::Simulation;
use crate::sim::ai::enemy::{EnemyAis, triggers as ai_triggers};
use crate::sim::ai::items::{id_of, inventory_items};
use crate::sim::characters::health::Healths;
use crate::sim::characters::{Character, Ragdoll, limbs};
use crate::sim::events::effect_events::{self, EventCall};
use crate::sim::inventory::{Inventories, with_world_inventories};

/// Something a character must say.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ForcedLine {
    speaker: EntityId,
    /// Text tag, else the text itself.
    text: String,
    radio: bool,
    even_if_mute: bool,
}

/// Lines effects make characters say, spoken after the tick.
#[derive(Resource, Debug, Default)]
pub(crate) struct ForcedLines(Vec<ForcedLine>);

/// Carries out one reported action.
pub(crate) fn carry_out(world: &mut World, hook: &EffectHook) {
    match &hook.kind {
        HookKind::DropItem(Target::Item(e)) => drop_loose(world, *e),
        HookKind::DropContained(t) => {
            for item in contents(world, *t) {
                drop_loose(world, item);
            }
        }
        HookKind::RemoveCharacter(t) => {
            if let Some(e) = living_or_dead(world, *t) {
                let container = hook.effect.remove_character.clone().unwrap_or_default();
                crate::sim::spawner::remove_by_effect(world, e, &container);
            }
        }
        HookKind::HideLimb(t) => {
            if let Some((e, limb)) = limb_to_hide(world, *t, &hook.effect) {
                limbs::hide(world, e, limb, hook.effect.hide_limb.unwrap_or(0.0));
            }
        }
        HookKind::SpawnCharacter { entry, targets } => {
            crate::sim::spawner::queue_spawn(world, hook, *entry, targets);
        }
        HookKind::AiTriggers(t) => launch_ai_triggers(world, hook, *t),
        HookKind::ForceSay(t) => {
            let Some(speaker) = living_or_dead(world, *t).and_then(|e| id_of(world, e)) else {
                return;
            };
            let lines = hook.effect.force_say.iter().map(|s| ForcedLine {
                speaker,
                text: s.message.clone(),
                radio: s.in_radio,
                even_if_mute: s.even_if_cant_speak,
            });
            world
                .get_resource_or_insert_with(ForcedLines::default)
                .0
                .extend(lines);
        }
        HookKind::TriggerEvents(targets) => {
            for ev in &hook.effect.trigger_events {
                let call = EventCall {
                    identifier: ev.identifier.clone(),
                    inline: ev.inline.clone(),
                    tags: tagged(world, hook, targets),
                };
                effect_events::call(world, call);
            }
        }
        HookKind::AuthorityActions(t) if t.is_entity() => {
            for (event, tag) in &hook.effect.event_targets {
                effect_events::add_target(world, event, tag, *t);
            }
        }
        _ => {}
    }
}

fn living_or_dead(world: &World, t: Target) -> Option<Entity> {
    t.character()
        .filter(|&e| world.get::<Character>(e).is_some_and(|c| !c.removed))
}

/// Targets of a triggered event with the tags of the effect (§11.8).
fn tagged(world: &World, hook: &EffectHook, targets: &[Target]) -> Vec<(String, Target)> {
    let [for_targets, for_entity, for_user] = &hook.effect.event_tags;
    let mut out = Vec::new();
    let mut add = |tag: &str, t: Target| {
        if !tag.trim().is_empty() {
            out.push((tag.trim().to_owned(), t));
        }
    };
    for &t in targets {
        add(for_targets, t);
    }
    if let Some(e) = hook.entity {
        add(for_entity, as_target(world, e));
    }
    let user = hook
        .user
        .and_then(|u| world.get_resource::<crate::sim::EntityIndex>()?.get(u));
    if let Some(u) = user {
        add(for_user, Target::Character(u));
    }
    out
}

fn as_target(world: &World, e: Entity) -> Target {
    if world.get::<Character>(e).is_some() {
        Target::Character(e)
    } else {
        Target::Item(e)
    }
}

/// Drops an item where it is; nobody is its dropper.
fn drop_loose(world: &mut World, item: Entity) {
    if let Some(id) = id_of(world, item) {
        with_world_inventories(world, |s, f| s.drop_item(f, id, None, true, false));
    }
}

/// What an item's containers hold, or a character carries.
fn contents(world: &World, t: Target) -> Vec<Entity> {
    match t {
        Target::Character(e) => inventory_items(world, e),
        Target::Item(e) => {
            let (Some(store), Some(index), Some(id)) = (
                world.get_resource::<Inventories>(),
                world.get_resource::<crate::sim::EntityIndex>(),
                id_of(world, e),
            ) else {
                return Vec::new();
            };
            let own = store.owned_by(id).iter();
            own.filter_map(|&inv| store.get(inv))
                .flat_map(|i| i.all_items())
                .filter_map(|i| index.get(i))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The limb a `<HideLimb>` hides: the target, or the first limb of a kind
/// the effect names.
fn limb_to_hide(world: &World, t: Target, def: &StatusEffectDef) -> Option<(Entity, usize)> {
    match t {
        Target::Limb(e, k) => Some((e, usize::from(k))),
        Target::Character(e) => {
            let rd = world.get::<Ragdoll>(e)?;
            let of = |t| rd.limbs.iter().position(|l| l.limb_type == t);
            Some((e, def.target_limbs.iter().find_map(|&t| of(t))?))
        }
        _ => None,
    }
}

/// `<AITrigger>`s (§11.6): the first one that applies is launched.
fn launch_ai_triggers(world: &mut World, hook: &EffectHook, t: Target) {
    let Some(e) = living_or_dead(world, t) else {
        return;
    };
    let creature = world
        .get_resource::<EnemyAis>()
        .is_some_and(|a| a.0.contains_key(&e));
    if !creature || crate::sim::events::world::is_player(world, e) {
        return;
    }
    let last = world
        .get::<Character>(e)
        .and_then(|c| {
            let h = world.get_resource::<Healths>()?;
            h.0.get(&c.id)?.last_damage.as_ref()
        })
        .map(|l| (l.result.damage, l.limb));
    let (damage, hit_limb) = last.map_or((0.0, None), |(d, l)| (d, Some(l)));
    for (i, trigger) in hook.effect.ai_triggers.iter().enumerate() {
        if crate::sim::ai::enemy::value(world) > trigger.probability {
            continue;
        }
        if hook.entity != Some(e)
            && let (Target::Limb(_, k), Some(hit)) = (t, hit_limb)
            && hit != usize::from(k)
        {
            continue;
        }
        if damage < trigger.min_damage {
            continue;
        }
        ai_triggers::launch(world, e, (hook.key, i), trigger);
        break;
    }
}

/// Speaks the lines effects asked for since the last call.
pub(crate) fn speak(sim: &mut Simulation) {
    let lines = match sim.world_mut().get_resource_mut::<ForcedLines>() {
        Some(mut l) if !l.0.is_empty() => std::mem::take(&mut l.0),
        _ => return,
    };
    for l in lines {
        let text = crate::sim::events::text(sim.world(), &l.text).unwrap_or(l.text);
        sim.force_say(l.speaker, &text, l.radio, l.even_if_mute);
    }
}
