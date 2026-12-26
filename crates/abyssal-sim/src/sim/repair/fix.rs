// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Working on an item: starting an action with the success roll, the best
//! repair tool, repair progress and completion, sabotage, tinkering, the
//! quick-time boost and stopping.
//! Rules: `docs/specs/repair.md` §2.4, §3 step 7, §7.2–§7.11.

use abyssal_content::prefabs::interaction::{ItemRequirement, RequirementKind};
use abyssal_content::status_effects::ActionType;
use abyssal_content::talents::program::Trigger;
use abyssal_content::talents::stats::{AbilityFlag, StatType};
use abyssal_core::random::range_f32;
use bevy_ecs::prelude::{Entity, World};

use super::damage::set_repair_multiplier;
use super::{
    Durability, ItemRepair, RepairAction, RepairError, RepairEvent, RepairLibrary, RepairStats,
    RepairUnit, math, push_event, set_condition,
};
use crate::EntityId;
use crate::sim::characters::health::{AfflictionRegistry, Healths};
use crate::sim::characters::{Character, use_item};
use crate::sim::effects::{ApplyArgs, apply_component_effects, apply_item_effects};
use crate::sim::interaction::data::ItemInteract;
use crate::sim::interaction::reach::{self, Spaces};
use crate::sim::interaction::{Interactor, act};
use crate::sim::inventory::{Inventories, InventoryDefs, Placements};
use crate::sim::machines::{PumpState, ReactorState};
use crate::sim::net::deeds::{self, What};
use crate::sim::power::{PowerNet, PoweredKind};
use crate::sim::talents::{AbilityObject, raise, raise_plain};
use crate::sim::{EntityIndex, GameId, ItemCondition, ItemRef, Unsynced};

// Matches original behaviour: unpowered electrical safety threshold
// (repair.md §7.2 step 3.3, §14).
const UNPOWERED_VOLTAGE: f32 = 0.1;
// Matches original behaviour: fix animation hand motion (repair.md §3 step
// 7.1): 100 px × the condition ratio modulo 0.1.
const FIX_HAND_MOVE: f32 = 100.0;
const FIX_HAND_PERIOD: f32 = 0.1;
/// The tinkering exhaustion affliction blocks tinkering (§2.4).
const TINKER_EXHAUSTION: &str = "tinkerexhaustion";

fn game_id(world: &World, e: Entity) -> Option<EntityId> {
    world.get::<GameId>(e).map(|g| g.0)
}

fn unit(world: &World, e: Entity, k: usize) -> Option<RepairUnit> {
    world.get::<ItemRepair>(e)?.unit(k).cloned()
}

fn with_unit<R>(
    world: &mut World,
    e: Entity,
    k: usize,
    f: impl FnOnce(&mut RepairUnit) -> R,
) -> Option<R> {
    let mut r = world.get_mut::<ItemRepair>(e)?;
    r.unit_mut(k).map(f)
}

/// The repair stats and flags of a character's talents, with what the
/// component adds.
fn stats(world: &World, character: Entity) -> RepairStats {
    let own = world
        .get::<RepairStats>(character)
        .cloned()
        .unwrap_or_default();
    let stat = |s: StatType| crate::sim::info::stat_value(world, character, s.key());
    let flag =
        |f: AbilityFlag| crate::sim::characters::drag::ability_flag(world, character, f.key());
    RepairStats {
        repair_speed: own.repair_speed + stat(StatType::RepairSpeed),
        mechanical_repair_speed: own.mechanical_repair_speed
            + stat(StatType::MechanicalRepairSpeed),
        electrical_repair_speed: own.electrical_repair_speed
            + stat(StatType::ElectricalRepairSpeed),
        max_repair_mechanical: own.max_repair_mechanical
            + stat(StatType::MaxRepairConditionMultiplierMechanical),
        max_repair_electrical: own.max_repair_electrical
            + stat(StatType::MaxRepairConditionMultiplierElectrical),
        can_tinker: own.can_tinker || flag(AbilityFlag::CanTinker),
        can_tinker_fabricators: own.can_tinker_fabricators
            || flag(AbilityFlag::CanTinkerFabricatorsAndDeconstructors),
        tinkering_duration: own.tinkering_duration + stat(StatType::TinkeringDuration),
        tinkering_strength: own.tinkering_strength + stat(StatType::TinkeringStrength),
        tinkering_damage: own.tinkering_damage + stat(StatType::TinkeringDamage),
        tinkering_powers_devices: own.tinkering_powers_devices
            || flag(AbilityFlag::TinkeringPowersDevices),
        traitor: own.traitor,
    }
}

/// Degree of success of `character` for this unit (§2.4).
pub(crate) fn degree_of_success(
    world: &World,
    unit: &RepairUnit,
    character: Option<Entity>,
) -> f32 {
    let level = character.map(|c| move |id: &str| crate::sim::info::skill_level(world, c, id));
    let level_ref: Option<&dyn Fn(&str) -> f32> = level.as_ref().map(|f| f as &dyn Fn(&str) -> f32);
    math::degree_of_success(
        &unit.def.skills,
        unit.def.skill_requirement_multiplier,
        level_ref,
    )
}

/// The action a request turns into (§10): a non-traitor's sabotage
/// becomes a repair; `None` and unavailable tinkering are refused.
pub(crate) fn validated_action(
    world: &World,
    character: Entity,
    action: RepairAction,
) -> Result<RepairAction, RepairError> {
    let s = stats(world, character);
    match action {
        RepairAction::None => Err(RepairError::Unavailable),
        RepairAction::Sabotage if !s.traitor => Ok(RepairAction::Repair),
        RepairAction::Tinker if !s.can_tinker => Err(RepairError::Unavailable),
        a => Ok(a),
    }
}

fn alive(world: &World, character: Entity) -> bool {
    world
        .get::<Character>(character)
        .is_some_and(|c| c.alive && !c.removed)
}

/// The item's `Repairable` required-item rules (instance overrides
/// applied).
fn rules(world: &World, e: Entity, k: usize) -> Vec<ItemRequirement> {
    world
        .get::<ItemInteract>(e)
        .and_then(|ii| ii.components.get(k))
        .map(|c| c.required.clone())
        .unwrap_or_default()
}

/// Matches a held item against a rule by identifier, tag or variant
/// parent (§7.1, `interaction.md` §3.8 without the condition test).
fn matches_rule(world: &World, rule: &ItemRequirement, item: Entity) -> bool {
    if !matches!(
        rule.kind,
        RequirementKind::Equipped | RequirementKind::Picked
    ) {
        return false;
    }
    let (Some(prefab), Some(id)) = (
        world.get::<ItemRef>(item).map(|r| r.prefab),
        game_id(world, item),
    ) else {
        return false;
    };
    let Some(def) = world
        .get_resource::<InventoryDefs>()
        .and_then(|d| d.0.get(prefab))
    else {
        return false;
    };
    let tags: &[String] = world
        .get_resource::<Placements>()
        .and_then(|p| p.0.get(&id))
        .map_or(def.tags.as_slice(), |p| p.tags.as_slice());
    let has = |list: &[String], name: &str| list.iter().any(|s| s.eq_ignore_ascii_case(name));
    if has(&rule.excluded, &def.identifier) || tags.iter().any(|t| has(&rule.excluded, t)) {
        return false;
    }
    has(&rule.identifiers, &def.identifier)
        || tags.iter().any(|t| has(&rule.identifiers, t))
        || (rule.allow_variants
            && def
                .variant_of
                .as_deref()
                .is_some_and(|v| has(&rule.identifiers, v)))
}

fn added_repair_speed(world: &World, item: Entity) -> f32 {
    world
        .get::<ItemRef>(item)
        .and_then(|r| {
            world
                .get_resource::<RepairLibrary>()?
                .durability
                .get(r.prefab)
        })
        .map_or(0.0, |d| d.added_repair_speed_multiplier)
}

/// The best repair item (§7.3): held items (right hand first), those that
/// match a required-item rule first, then by `addedrepairspeedmultiplier`
/// descending; ties keep hand order.
pub(crate) fn best_tool(world: &World, e: Entity, k: usize, character: Entity) -> Option<Entity> {
    let id = game_id(world, character)?;
    let store = world.get_resource::<Inventories>()?;
    let index = world.resource::<EntityIndex>();
    let held: Vec<Entity> = store
        .held_items(id)
        .into_iter()
        .filter_map(|i| index.get(i))
        .collect();
    let rules = rules(world, e, k);
    let mut ranked: Vec<(bool, f32, usize, Entity)> = held
        .into_iter()
        .enumerate()
        .map(|(n, item)| {
            let matched = rules.iter().any(|r| matches_rule(world, r, item));
            (matched, added_repair_speed(world, item), n, item)
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal))
            .then(a.2.cmp(&b.2))
    });
    ranked.first().map(|r| r.3)
}

fn holds(world: &World, character: Entity, item: Entity) -> bool {
    let (Some(cid), Some(iid)) = (game_id(world, character), game_id(world, item)) else {
        return false;
    };
    world
        .get_resource::<Inventories>()
        .is_some_and(|s| s.held_items(cid).contains(&iid))
}

/// §7.2 step 3.3: an electrical item without power never fails.
fn unpowered_electrical(world: &World, e: Entity, unit: &RepairUnit) -> bool {
    if !unit.def.requires_skill("electrical") {
        return false;
    }
    let Some(id) = game_id(world, e) else {
        return false;
    };
    let net = world.resource::<PowerNet>();
    if let Some(r) = world.get::<ReactorState>(e) {
        return net
            .device_of(id, r.component)
            .is_none_or(|d| d.curr_consumption.abs() < UNPOWERED_VOLTAGE);
    }
    match net
        .item_index(id)
        .and_then(|i| net.items()[i].devices.first().copied())
        .and_then(|d| net.devices().get(d))
    {
        Some(dev) => net.voltage(dev) < UNPOWERED_VOLTAGE,
        None => false,
    }
}

/// Applies this component's and the tool's effects of a roll (§7.2 step
/// 3.5): OnSuccess or OnFailure, then OnUse.
fn roll_effects(
    world: &mut World,
    e: Entity,
    k: usize,
    character: Entity,
    tool: Option<Entity>,
    success: bool,
) {
    let args = ApplyArgs {
        character: Some(character),
        user: game_id(world, character),
        ..ApplyArgs::new(1.0)
    };
    let outcome = if success {
        ActionType::OnSuccess
    } else {
        ActionType::OnFailure
    };
    apply_component_effects(world, e, k, outcome, &args);
    apply_component_effects(world, e, k, ActionType::OnUse, &args);
    let holdable = tool.and_then(|t| {
        let prefab = world.get::<ItemRef>(t)?.prefab;
        let k = world
            .get_resource::<RepairLibrary>()?
            .kinds
            .get(prefab)?
            .holdable?;
        Some((t, k))
    });
    if let Some((t, hk)) = holdable {
        apply_component_effects(world, t, hk, outcome, &args);
        apply_component_effects(world, t, hk, ActionType::OnUse, &args);
    }
}

/// Starts `action` by `character` (§7.2). Returns false when the success
/// roll failed or the start was refused.
pub(crate) fn start(
    world: &mut World,
    e: Entity,
    k: usize,
    character: Entity,
    action: RepairAction,
) -> bool {
    let Some(u) = unit(world, e, k) else {
        return false;
    };
    if !alive(world, character) || action == RepairAction::None {
        tracing::warn!("repair: start refused (dead character or no action)");
        return false;
    }
    // Step 1: "stopped tinkering" talents.
    if u.action == RepairAction::Tinker
        && action != RepairAction::Tinker
        && let Some(fixer) = u.fixer
    {
        raise_plain(world, fixer, Trigger::OnStopTinkering);
    }
    // Step 2.
    let tool = best_tool(world, e, k, character);
    let item_id = game_id(world, e);
    let char_id = game_id(world, character);
    // Step 3: only when the fixer or the action changes.
    if u.fixer != Some(character) || u.action != action {
        let cannot_fail = tool.is_some_and(|t| {
            world
                .get::<ItemRef>(t)
                .and_then(|r| {
                    world
                        .get_resource::<RepairLibrary>()?
                        .durability
                        .get(r.prefab)
                })
                .is_some_and(|d| d.cannot_repair_fail)
        });
        let rolls = u.def.has_status_effects && !cannot_fail && !unpowered_electrical(world, e, &u);
        if rolls {
            let d = degree_of_success(world, &u, Some(character));
            let draw = range_f32(&mut world.resource_mut::<Unsynced>().0, 0.0, 0.5);
            let success = draw < d;
            roll_effects(world, e, k, character, tool, success);
            if !success {
                if let (Some(item), Some(character)) = (item_id, char_id) {
                    push_event(world, RepairEvent::StartFailed { item, character });
                }
                return false;
            }
        }
        if let (Some(item), Some(character)) = (item_id, char_id) {
            push_event(
                world,
                RepairEvent::Started {
                    item,
                    character,
                    action,
                },
            );
        }
    }
    // Steps 5–6.
    let s = stats(world, character);
    let tinker_duration = {
        let kinds = world
            .get::<ItemRef>(e)
            .and_then(|r| {
                world
                    .get_resource::<RepairLibrary>()?
                    .kinds
                    .get(r.prefab)
                    .copied()
            })
            .unwrap_or_default();
        if kinds.fabricator || (s.can_tinker_fabricators && kinds.deconstructor) {
            f32::INFINITY
        } else {
            s.tinkering_duration
        }
    };
    with_unit(world, e, k, |u| {
        u.fixer = Some(character);
        u.repair_item = tool;
        u.action = action;
        if action == RepairAction::Tinker {
            u.tinkering_strength = 1.0 + s.tinkering_strength;
            u.tinkering_powers_devices = s.tinkering_powers_devices;
            u.tinkering_duration = tinker_duration;
        }
    });
    true
}

/// Stops the fixer's action (§7.7). Only the current fixer can stop.
pub(crate) fn stop(world: &mut World, e: Entity, k: usize, character: Entity) -> bool {
    let Some(u) = unit(world, e, k) else {
        return false;
    };
    if u.fixer != Some(character) {
        return false;
    }
    if let Some(tool) = u.repair_item {
        let args = ApplyArgs {
            character: Some(character),
            user: game_id(world, character),
            ..ApplyArgs::new(1.0)
        };
        apply_item_effects(world, tool, ActionType::OnSuccess, &args);
    }
    if u.action == RepairAction::Tinker {
        raise_plain(world, character, Trigger::OnStopTinkering);
    }
    // The item-use animation stops.
    use_item::stop_use_item(world, character);
    with_unit(world, e, k, |u| {
        u.fixer = None;
        u.repair_item = None;
        u.action = RepairAction::None;
    });
    if let (Some(item), Some(character)) = (game_id(world, e), game_id(world, character)) {
        push_event(
            world,
            RepairEvent::Stopped {
                item,
                character,
                action: u.action,
            },
        );
    }
    true
}

/// §3 step 2: "is tinkering" is cleared at the start of every update, and
/// with it the powered-by-tinkering flags and the pump's tinkering.
pub(crate) fn clear_tinkering(world: &mut World, e: Entity, k: usize) {
    let Some((was, powers)) = with_unit(world, e, k, |u| {
        let r = (u.is_tinkering, u.tinkering_powers_devices);
        u.is_tinkering = false;
        r
    }) else {
        return;
    };
    if !was {
        return;
    }
    set_tinkering_effects(world, e, None, powers);
}

/// Writes the tinkering state the machines read (§7.11): pump flow boost
/// and powered-by-tinkering on every powered component except batteries.
fn set_tinkering_effects(world: &mut World, e: Entity, strength: Option<f32>, powers: bool) {
    if let Some(mut p) = world.get_mut::<PumpState>(e) {
        p.tinkering = strength;
    }
    if !powers {
        return;
    }
    let Some(id) = game_id(world, e) else {
        return;
    };
    let mut net = world.resource_mut::<PowerNet>();
    let Some(i) = net.item_index(id) else {
        return;
    };
    let devices = net.items()[i].devices.clone();
    for d in devices {
        if let Some(dev) = net.devices_mut().get_mut(d)
            && dev.kind() != PoweredKind::Battery
        {
            dev.powered_by_tinkering = strength.is_some();
        }
    }
}

/// Can `character` reach and use the item (§3 step 7.4)?
fn can_interact(world: &World, character: Entity, e: Entity) -> bool {
    let spaces = Spaces::capture(world);
    reach::who(world, character, &spaces)
        .is_some_and(|who| reach::can_interact_with(world, &who, e, &spaces, true).is_some())
}

/// §3 step 7.1: the fixer's hands work at the item's world position, moving
/// up by 100 × ((c ÷ M) mod 0.1) px as the condition rises (`animation.md`
/// §12.1). Movement is never allowed while fixing (any action, climbing or
/// not): the fixer stops, faces the item and walks to it only when it is
/// out of reach.
fn fix_animation(world: &mut World, e: Entity, character: Entity) {
    let spaces = Spaces::capture(world);
    let Some(position) = reach::item_geo(world, e, &spaces).map(|g| g.position) else {
        return;
    };
    let ratio = world
        .get::<ItemCondition>(e)
        .map_or(0.0, |c| if c.max > 0.0 { c.value / c.max } else { 0.0 });
    use_item::update_use_item(
        world,
        character,
        false,
        position,
        [0.0, FIX_HAND_MOVE * (ratio % FIX_HAND_PERIOD)],
    );
}

/// How far beyond the usual maximum a character of these talents can repair (§7.4).
fn limit_of(u: &RepairUnit, s: &RepairStats) -> f32 {
    if u.def.requires_skill("mechanical") {
        1.0 + s.max_repair_mechanical
    } else if u.def.requires_skill("electrical") {
        1.0 + s.max_repair_electrical
    } else {
        1.0
    }
}

/// Raises the maximum condition to what this fixer can reach.
pub(crate) fn raise_limit(world: &mut World, e: Entity, k: usize, fixer: Entity) {
    if let Some(u) = unit(world, e, k) {
        let m = limit_of(&u, &stats(world, fixer));
        set_repair_multiplier(world, e, m);
    }
}

/// §3 step 7: the update while a fixer is present.
pub(crate) fn fixer_update(world: &mut World, e: Entity, k: usize, character: Entity, dt: f32) {
    // 7.1: the fix animation.
    fix_animation(world, e, character);
    let selected = world
        .get::<Interactor>(character)
        .is_some_and(|st| st.selected == Some(e));
    // 7.2: losing the tools clears the selection.
    let has_items = reach::has_required_items(world, character, e, k).0;
    if selected && !has_items {
        act::set_selected(world, character, None);
    }
    let selected = selected && has_items;
    // 7.4.
    if !selected || !alive(world, character) || !can_interact(world, character, e) {
        stop(world, e, k, character);
        return;
    }
    // 7.5.
    let current = unit(world, e, k).and_then(|u| u.repair_item);
    if current.is_none_or(|t| !holds(world, character, t)) {
        let tool = best_tool(world, e, k, character);
        with_unit(world, e, k, |u| u.repair_item = tool);
    }
    // 7.6.
    match unit(world, e, k).map(|u| u.action) {
        Some(RepairAction::Repair) => repair_step(world, e, k, character, dt, false),
        Some(RepairAction::Sabotage) => repair_step(world, e, k, character, dt, true),
        Some(RepairAction::Tinker) => tinker_step(world, e, k, character, dt),
        _ => {}
    }
}

/// §7.4 steps 1–5 (shared by sabotage): the bookkeeping, the fix duration
/// F and the max repair condition multiplier. Returns F.
fn prepare(world: &mut World, e: Entity, k: usize, character: Entity) -> Option<f32> {
    let u = unit(world, e, k)?;
    let s = stats(world, character);
    let degree = if u.def.skills.is_empty() {
        1.0
    } else {
        degree_of_success(world, &u, Some(character))
    };
    let percent = super::percent_of_default_max(world, e)?;
    let ratio_percent = world.get::<ItemCondition>(e)?.ratio() * 100.0;
    with_unit(world, e, k, |u| {
        if u.def.below_threshold(percent) {
            u.was_broken = true;
        }
        if ratio_percent > u.def.min_sabotage_condition {
            u.was_good = true;
        }
    });
    let mut talents = s.repair_speed;
    for skill in &u.def.skills {
        if skill.identifier.eq_ignore_ascii_case("mechanical") {
            talents += s.mechanical_repair_speed;
        } else if skill.identifier.eq_ignore_ascii_case("electrical") {
            talents += s.electrical_repair_speed;
        }
    }
    let tool = u.repair_item.map(|t| added_repair_speed(world, t));
    let quality = crate::sim::weapons::quality_modifier(world, e, "repairspeed");
    let f = math::fix_duration(&u.def, degree, talents, tool, quality);
    set_repair_multiplier(world, e, limit_of(&u, &s));
    Some(f)
}

fn prefab_health(world: &World, e: Entity) -> f32 {
    world
        .get::<Durability>(e)
        .map(|d| d.def.health)
        .or_else(|| world.get::<ItemCondition>(e).map(|c| c.max))
        .unwrap_or(100.0)
}

/// One repair or sabotage update (§7.4, §7.10).
fn repair_step(world: &mut World, e: Entity, k: usize, character: Entity, dt: f32, sabotage: bool) {
    let Some(f) = prepare(world, e, k, character) else {
        return;
    };
    let h = prefab_health(world, e);
    let Some(c) = world.get::<ItemCondition>(e).copied() else {
        return;
    };
    let Some(u) = unit(world, e, k) else { return };
    if sabotage {
        let floor = c.max * u.def.min_sabotage_condition / 100.0;
        if f <= 0.0 {
            set_condition(world, e, floor);
        } else {
            // Matches original behaviour: repair.md §7.4 step 6, dt ÷ (F ÷ H) in f32.
            set_condition(world, e, c.value - math::repair_increment(dt, f, h));
        }
        let Some(c) = world.get::<ItemCondition>(e).copied() else {
            return;
        };
        if c.ratio() * 100.0 <= u.def.min_sabotage_condition {
            if u.was_good {
                with_unit(world, e, k, |u| {
                    u.deterioration_timer = 0.0;
                    u.forced_timer = u.def.sabotage_deterioration_duration;
                    u.was_good = false;
                });
                set_condition(world, e, floor);
                if let (Some(item), Some(ch)) = (game_id(world, e), game_id(world, character)) {
                    let skills: Vec<String> =
                        u.def.skills.iter().map(|s| s.identifier.clone()).collect();
                    crate::sim::info::skills::on_sabotaged(world, character, &skills);
                    push_event(
                        world,
                        RepairEvent::Sabotaged {
                            item,
                            character: ch,
                            skills,
                        },
                    );
                }
            }
            stop(world, e, k, character);
        }
        return;
    }
    if f <= 0.0 {
        set_condition(world, e, c.max);
    } else {
        // Matches original behaviour: repair.md §7.4 step 6, dt ÷ (F ÷ H) in f32.
        set_condition(world, e, c.value + math::repair_increment(dt, f, h));
    }
    if f > 0.0 {
        let by = u.def.skill_requirement_multiplier;
        let skilled = u.def.skills.iter().all(|s| {
            crate::sim::info::skill_level(world, character, &s.identifier) >= s.level * by
        });
        let what = What::Repaired(math::repair_increment(dt, f, h), skilled);
        deeds::plain(world, Some(character), what);
    }
    if world
        .get::<ItemCondition>(e)
        .is_some_and(ItemCondition::is_full)
    {
        complete(world, e, k, character);
    }
}

/// Completion (§7.5).
fn complete(world: &mut World, e: Entity, k: usize, character: Entity) {
    let Some(u) = unit(world, e, k) else { return };
    let skills: Vec<String> = if u.was_broken {
        u.def.skills.iter().map(|s| s.identifier.clone()).collect()
    } else {
        Vec::new()
    };
    crate::sim::info::skills::on_repaired(world, character, &skills);
    if u.was_broken {
        raise(
            world,
            character,
            Trigger::OnRepairComplete,
            &mut AbilityObject::item(e),
        );
        crate::sim::feats::repaired(world, character);
    }
    if let (Some(item), Some(ch)) = (game_id(world, e), game_id(world, character)) {
        push_event(
            world,
            RepairEvent::Completed {
                item,
                character: ch,
                skills,
            },
        );
    }
    if world
        .get::<Interactor>(character)
        .is_some_and(|st| st.selected == Some(e))
    {
        act::set_selected(world, character, None);
    }
    let timer = range_f32(
        &mut world.resource_mut::<Unsynced>().0,
        u.def.min_deterioration_delay,
        u.def.max_deterioration_delay,
    );
    with_unit(world, e, k, |u| {
        u.deterioration_timer = timer;
        u.was_broken = false;
    });
    stop(world, e, k, character);
}

/// Can `character` tinker with the item now (§2.4)?
/// Can `character` tinker with the item right now (§2.4 "can tinker"):
/// tinkerable and not exhausted.
pub(crate) fn can_tinker(world: &World, e: Entity, character: Entity) -> bool {
    if !tinkerable(world, e, character) {
        return false;
    }
    let Some(id) = game_id(world, character) else {
        return false;
    };
    let exhausted = match (
        world.get_resource::<Healths>().and_then(|h| h.0.get(&id)),
        world.get_resource::<AfflictionRegistry>(),
    ) {
        (Some(h), Some(reg)) => h.afflictions().any(|(a, _)| {
            reg.0
                .prefabs
                .get(a.prefab)
                .is_some_and(|p| p.identifier.eq_ignore_ascii_case(TINKER_EXHAUSTION))
        }),
        _ => false,
    };
    !exhausted
}

/// Is the item tinkerable for `character` (§2.4 "tinkerable")?
pub(crate) fn tinkerable(world: &World, e: Entity, character: Entity) -> bool {
    let s = stats(world, character);
    let kinds = world
        .get::<ItemRef>(e)
        .and_then(|r| {
            world
                .get_resource::<RepairLibrary>()?
                .kinds
                .get(r.prefab)
                .copied()
        })
        .unwrap_or_default();
    let ammo_source = game_id(world, e)
        .and_then(|id| world.get_resource::<Placements>()?.0.get(&id).cloned())
        .is_some_and(|p| {
            p.tags
                .iter()
                .any(|t| t.eq_ignore_ascii_case("turretammosource"))
        });
    (s.can_tinker && (kinds.engine || kinds.pump || ammo_source))
        || (s.can_tinker && s.can_tinker_fabricators && (kinds.fabricator || kinds.deconstructor))
}

/// One tinkering update (§7.11).
fn tinker_step(world: &mut World, e: Entity, k: usize, character: Entity, dt: f32) {
    let s = stats(world, character);
    let h = prefab_health(world, e);
    let Some(duration) = with_unit(world, e, k, |u| {
        u.tinkering_duration -= dt;
        u.tinkering_duration
    }) else {
        return;
    };
    if let Some(c) = world.get::<ItemCondition>(e).copied() {
        set_condition(world, e, c.value - dt * (s.tinkering_damage / h) * 100.0);
    }
    if !can_tinker(world, e, character) || duration <= 0.0 {
        stop(world, e, k, character);
        return;
    }
    let Some((strength, powers)) = with_unit(world, e, k, |u| {
        u.is_tinkering = true;
        (u.tinkering_strength, u.tinkering_powers_devices)
    }) else {
        return;
    };
    set_tinkering_effects(world, e, Some(strength), powers);
}

/// A quick-time press applied for the current fixer (§7.6).
pub(crate) fn boost(world: &mut World, e: Entity, k: usize, success: bool) {
    let Some(u) = unit(world, e, k) else { return };
    let Some(fixer) = u.fixer else { return };
    let d = degree_of_success(world, &u, Some(fixer));
    if success {
        let sign = if u.action == RepairAction::Repair {
            1.0
        } else {
            -1.0
        };
        if let Some(c) = world.get::<ItemCondition>(e).map(|c| c.value) {
            set_condition(world, e, c + sign * math::QTE_BOOST * d);
        }
    } else {
        let draw = range_f32(&mut world.resource_mut::<Unsynced>().0, 0.0, 2.0);
        if draw > d {
            let args = ApplyArgs {
                character: Some(fixer),
                user: game_id(world, fixer),
                ..ApplyArgs::new(1.0)
            };
            apply_component_effects(world, e, k, ActionType::OnFailure, &args);
        }
    }
    if let Some(item) = game_id(world, e) {
        push_event(world, RepairEvent::Boost { item, success });
    }
}
