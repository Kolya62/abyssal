// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Being attacked and temporary target-state changes.
//!
//! Rules: docs/specs/ai-enemy.md §10 (`OnAttacked`), §11.1–§11.3 (changing
//! and restoring target entries), §11.6 (entry reset).
//!
//! Monster missions (§11.4) are in [`crate::sim::missions`], AI triggers
//! (§11.5) in [`super::triggers`].

use abyssal_content::characters::ai::{AiState, TargetParams};
use bevy_ecs::prelude::{Entity, World};

use super::{Enemy, EnemyAis, set_state};
use crate::sim::ai::hulls::friendly;
use crate::sim::characters::{Character, Ragdoll};

// Matches original behaviour: §10, §11 constants.
const REACTION: [f32; 2] = [0.1, 0.3];
const STATE_RESET: f32 = 10.0;

fn id(world: &World, e: Entity) -> Option<crate::EntityId> {
    world.get::<Character>(e).map(|c| c.id)
}

/// Tells the campaign that somebody hit a monster that attacks a submarine
/// (`missions.md` §7.9): the crew there may be thankful.
fn report_help(world: &mut World, en: &Enemy, attacker: Option<Entity>, damage: f32) {
    let attacks = matches!(
        en.state,
        AiState::Attack | AiState::Aggressive | AiState::PassiveAggressive
    );
    let (Some(by), Some(prey), true) = (attacker, en.selected, attacks && damage > 0.0) else {
        return;
    };
    let sub = match world.get::<Ragdoll>(prey) {
        Some(r) => r.sub,
        None => world.get::<crate::sim::SubIndex>(prey).map(|s| s.0),
    };
    let by = id(world, by);
    if let (Some(prey_sub), Some(attacker)) = (sub, by) {
        crate::sim::campaign::push_event(
            world,
            crate::sim::campaign::CampaignEvent::MonsterAttacked {
                attacker,
                damage,
                prey_sub,
            },
        );
    }
}

/// `OnAttacked` (§10).
pub fn on_attacked(
    world: &mut World,
    e: Entity,
    en: &mut Enemy,
    attacker: Option<Entity>,
    damage: f32,
) {
    if let (Some(me), Some(by)) = (id(world, e), attacker.and_then(|a| id(world, a))) {
        world
            .get_resource_or_insert_with(crate::sim::presentation::MonsterHits::default)
            .0
            .push((me, by));
    }
    report_help(world, en, attacker, damage);
    if let Some(a) = attacker
        && damage > 0.0
    {
        super::add_attacker(&mut en.attackers, a, damage);
    }
    // 1.
    let r = super::rand(world, REACTION[0], REACTION[1]);
    en.target_timer = en.target_timer.min(r);
    let was_latched = en.latched_to_sub();
    if damage > 0.0 && en.latch.attached {
        super::latch::detach(world, e, en, Some(1.0), true);
    }
    // 2.
    let Some(a) = attacker else {
        return;
    };
    let alive = world
        .get::<Character>(a)
        .is_some_and(|c| c.alive && !c.removed);
    if !alive {
        return;
    }
    // 3.
    let vit = super::vitality(world, e).unwrap_or(1.0).max(1.0);
    let pos = super::perception::world_pos(world, a).unwrap_or([0.0; 2]);
    let hurt = en.params.aggression_hurt;
    let m = en.memory_mut(a, pos, true);
    m.priority = (m.priority + damage / vit * hurt).clamp(1.0, 100.0);
    if damage >= en.params.damage_threshold {
        crate::sim::characters::drag::release(world, e);
    }
    let unfriendly = !friendly(world, e, a);
    // 4.
    if was_latched {
        set_state(world, e, en, AiState::Escape);
        en.avoid_timer = en.params.avoid_time * 0.5 * super::rand(world, 0.75, 1.25);
        if unfriendly {
            super::select_target(world, e, en, a, None);
        }
        return;
    }
    if en.state == AiState::Flee {
        if unfriendly {
            super::select_target(world, e, en, a, None);
        }
        return;
    }
    let my_sub = world.get::<Ragdoll>(e).and_then(|r| r.sub);
    let their_sub = world.get::<Ragdoll>(a).and_then(|r| r.sub);
    // 5.
    if unfriendly && damage > 0.0 {
        let can_attack =
            (their_sub == my_sub && en.caps.characters) || (their_sub.is_some() && en.caps.walls);
        if can_attack && matches!(en.state, AiState::PlayDead | AiState::Hiding) {
            if en.state == AiState::PlayDead && super::value(world) < 0.5 {
                return;
            }
            super::select_target(world, e, en, a, None);
            set_state(world, e, en, AiState::Attack);
        }
        let species = world
            .get::<Character>(a)
            .map(|c| c.species.to_lowercase())
            .unwrap_or_default();
        let husk = is_husk(world, a, &species);
        let has_species_entry = en.params.targets.iter().any(|p| p.tag == species);
        let human = species == "human";
        if en.params.attack_when_provoked && can_attack {
            en.ignored.retain(|t| *t != a);
            if husk {
                change_tag(world, en, "husk", AiState::Attack, Some(100.0), false, true);
            } else {
                change_target_state(world, en, a, AiState::Attack, Some(100.0));
            }
        } else if !has_species_entry {
            let state = if can_attack {
                AiState::Attack
            } else {
                AiState::Escape
            };
            if husk {
                change_tag(world, en, "husk", state, Some(100.0), false, true);
            } else if let Some(other) = world.get_resource::<EnemyAis>().and_then(|x| x.0.get(&a)) {
                let (theirs, mine) = (other.params.combat_strength, en.params.combat_strength);
                let tag = if theirs > mine {
                    "stronger"
                } else if theirs < mine {
                    "weaker"
                } else {
                    "equal"
                };
                if !en.params.targets.iter().any(|p| p.tag == tag) {
                    change_target_state(world, en, a, state, Some(100.0));
                }
            } else {
                change_target_state(world, en, a, state, Some(100.0));
            }
        } else if can_attack && human {
            let aggressive = en
                .params
                .targets
                .iter()
                .any(|p| matches!(p.state, AiState::Aggressive | AiState::PassiveAggressive));
            if aggressive {
                change_target_state(world, en, a, AiState::Attack, Some(100.0));
            }
        }
    }
    // 6.
    let retaliate = unfriendly && en.selected != Some(a) && their_sub == my_sub;
    let gunfire = en.params.avoid_gunfire && their_sub != my_sub;
    let attacking = en.limbs.iter().any(|l| l.running);
    let cooling = en.limb().is_some_and(|l| l.cooling());
    let busy = en.state == AiState::Attack && (attacking || cooling);
    if retaliate && !busy {
        for l in &mut en.limbs {
            l.cooldown *= r;
        }
    } else if gunfire
        && !(en.state == AiState::Attack && attacking)
        && damage >= en.params.damage_threshold
    {
        set_state(world, e, en, AiState::Escape);
        en.avoid_timer = en.params.avoid_time * super::rand(world, 0.75, 1.25);
        super::select_target(world, e, en, a, None);
    }
    // 7.
    // Matches original behaviour: health % is not below 0 here either, so
    // a threshold of 0 never flees (§12.4).
    let health = super::health_pct(world, e).unwrap_or(100.0).max(0.0);
    if health < en.params.flee_health_threshold {
        set_state(world, e, en, AiState::Flee);
        en.avoid_timer = en.params.min_flee_time * super::rand(world, 0.75, 1.25);
        super::select_target(world, e, en, a, None);
    }
    // 8. A bot takes an attack on its pet as one on itself.
    if let Some(owner) = en.pet_state.as_ref().and_then(|p| p.owner) {
        crate::sim::ai::report_human_attack(world, owner, attacker, damage);
    }
}

/// `ChangeTargetState(character, state, priority)` (§11.1).
pub fn change_target_state(
    world: &mut World,
    en: &mut Enemy,
    target: Entity,
    state: AiState,
    priority: Option<f32>,
) {
    en.states_changed = true;
    en.reset_timer = STATE_RESET * super::rand(world, 0.75, 1.25);
    let Some(ch) = world.get::<Character>(target) else {
        return;
    };
    let species = ch.species.to_lowercase();
    let human = species == "human";
    if !(en.pet && human) {
        change_tag(world, en, &species, state, priority, false, !human);
    }
    if human {
        let p = en
            .params
            .targets
            .iter()
            .filter(|p| p.tag == "human")
            .map(|p| p.priority)
            .fold(None, |a: Option<f32>, b| Some(a.map_or(b, |a| a.max(b))))
            .or(priority);
        if matches!(state, AiState::Attack | AiState::Escape) {
            change_tag(world, en, "weapon", state, p, false, true);
            change_tag(world, en, "tool", state, p, false, true);
        }
        if state == AiState::Attack {
            let target_in_sub = world.get::<Ragdoll>(target).and_then(|r| r.sub).is_some();
            let creature_outside = en.inside_hint.is_none();
            if target_in_sub && creature_outside && (en.caps.doors || en.caps.walls) {
                let half = p.map(|p| p / 2.0);
                change_tag(world, en, "room", state, half, false, true);
                if en.caps.walls {
                    change_tag(world, en, "wall", state, half, false, true);
                }
                if en.caps.doors && en.params.aggressive_boarding {
                    change_tag(world, en, "door", state, half, false, true);
                }
            }
            if !en.pet {
                change_tag(world, en, "provocative", state, p, true, true);
            }
        }
    }
}

/// `ChangeParams` of a tag (§11.2).
fn change_tag(
    world: &mut World,
    en: &mut Enemy,
    tag: &str,
    state: AiState,
    priority: Option<f32>,
    only_existing: bool,
    ignore_if_not_in_same_sub: bool,
) {
    let _ = world;
    let tag = tag.to_lowercase();
    let existing: Vec<usize> = en
        .params
        .targets
        .iter()
        .enumerate()
        .filter(|(_, p)| p.tag == tag)
        .map(|(i, _)| i)
        .collect();
    if existing.is_empty() {
        if !only_existing {
            en.params.targets.push(TargetParams::temporary(
                &tag,
                state,
                priority.unwrap_or(10.0),
            ));
        }
        return;
    }
    for i in existing {
        let p = &mut en.params.targets[i];
        if let Some(v) = priority {
            p.priority = p.priority.max(v);
        }
        p.state = state;
        if state == AiState::Attack {
            p.ignore_if_not_in_same_sub = ignore_if_not_in_same_sub;
            p.ignore_inside = false;
            p.ignore_outside = false;
            p.ignore_target_inside = false;
            p.ignore_target_outside = false;
            p.ignore_incapacitated = false;
        }
    }
    if !en.modified.contains(&tag) {
        en.modified.push(tag);
    }
}

/// `ResetOriginalState` (§11.3).
pub fn reset_original(en: &mut Enemy) {
    en.states_changed = false;
    let tags = std::mem::take(&mut en.modified);
    for tag in tags {
        if !en.params.targets.iter().any(|p| p.tag == tag) {
            continue;
        }
        if en
            .params
            .targets
            .iter()
            .any(|p| p.tag == tag && p.element.is_none())
        {
            super::triggers::remove_entries(en, |_, p| p.element.is_none());
            en.entry = None;
        }
        let Some(i) = en.params.targets.iter().position(|p| p.tag == tag) else {
            continue;
        };
        if let Some(el) = en.params.targets[i].element.clone() {
            en.params.targets[i] = TargetParams::read(&el, &mut Vec::new());
        }
        if en.entry == Some(i) || matches!(en.state, AiState::Idle | AiState::Patrol) {
            en.selected = None;
            en.state = AiState::Idle;
            en.prev_state = AiState::Idle;
        }
    }
}

/// The attacker is a husk: by its species' data, else by its name (human
/// husks steered by another AI).
fn is_husk(world: &World, a: Entity, species: &str) -> bool {
    match world.get_resource::<EnemyAis>().and_then(|x| x.0.get(&a)) {
        Some(o) => o.husk,
        None => species.contains("husk"),
    }
}
