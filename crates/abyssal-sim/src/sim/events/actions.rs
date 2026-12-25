// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The actions that are not flow control: checks, tags, data, world, NPC
//! and UI actions.
//!
//! Rules: `docs/specs/event-actions.md` §6 (spawn), §7 (trigger), §9
//! (checks, data, tags), §10 (world, NPC, event control), §11 (UI).
//! Deviations and gaps are listed in the spec's implementation status.

use std::sync::Arc;

use abyssal_content::events::actions::{
    ActionDef, ActionKind, Check, CheckItemDef, CountTargetsDef, DataOp, FabricatedDef,
    MessageBoxDef, SpawnDef, TagDef, TextDef, TriggerDef, UsedDef, VisibilityDef,
};
use abyssal_content::home_harbor::events::Deed;
use abyssal_content::status_effects::{LogicOp, check_conditionals, item_matches, matches};
use abyssal_core::random::{GameRng, random_index, range_f32, vector};
use bevy_ecs::prelude::{Entity, World};

use super::news::{Audience, EventNews, ObjectiveNews};
use super::residents::{self, Stage};
use super::runner::{Cx, St};
use super::targets::{Predicate, Target};
use super::world::{self as w, Requirements};
use super::{CampaignRequest, EventUi, MetaValue, Objective, Payee, Shared, campaign};
use crate::sim::Simulation;
use crate::sim::effects::WorldEnv;
use crate::sim::interaction::Interactor;

/// Finished? of the actions with their own state.
pub(crate) fn finished(def: &ActionDef, st: &mut St, cx: &mut Cx<'_>) -> (bool, Option<String>) {
    match (&def.kind, st) {
        (ActionKind::WaitFabricated(d), St::Count(n)) => (*n >= d.amount, None),
        // One use at least, whatever the content asks for.
        (ActionKind::WaitUsed(d), St::Count(n)) => (*n >= d.count.max(1), None),
        (ActionKind::Spawn(s), St::Spawn { spawned, entity }) => {
            if requirements_fail(s, cx) {
                (true, None)
            } else {
                (*spawned && (*entity || s.continue_if_failed), None)
            }
        }
        (
            ActionKind::Tag(t),
            St::Tag {
                done,
                not_found,
                recheck,
            },
        ) => {
            if !*done {
                return (false, None);
            }
            if t.continue_if_none {
                return (true, None);
            }
            if *not_found {
                return (false, None);
            }
            if *recheck {
                return (!cx.targets(&t.tag).is_empty(), None);
            }
            (true, None)
        }
        (ActionKind::Trigger(_), St::Trigger(s)) => (s.triggered, None),
        (_, St::Talk(_, stage)) => (*stage == Stage::Done, None),
        (_, St::Mission(done, _)) => (*done, None),
        (_, St::Npc { done, .. }) => (*done, None),
        (_, St::Once(done)) => (*done, None),
        _ => (true, None),
    }
}

/// Reset of the actions with their own state.
pub(crate) fn reset(def: &ActionDef, st: &mut St, key: u32, cx: &mut Cx<'_>) {
    match (&def.kind, st) {
        (_, St::Count(n)) => *n = 0,
        (ActionKind::Spawn(_), St::Spawn { spawned, entity }) => {
            *spawned = false;
            *entity = false;
        }
        (
            ActionKind::Tag(_),
            St::Tag {
                done, not_found, ..
            },
        ) => {
            // The "must recheck" flag survives (§9.25 quirk).
            *done = false;
            *not_found = false;
        }
        (ActionKind::Trigger(_), St::Trigger(s)) => {
            cx.sh.interactions.retain(|i| i.owner != key);
            s.triggered = false;
        }
        (
            kind,
            St::Npc {
                done,
                affected,
                chosen,
                ..
            },
        ) => {
            npc_reset(kind, affected, chosen, cx);
            affected.clear();
            chosen.clear();
            *done = false;
        }
        (ActionKind::Combat(c), St::Once(done)) => {
            if *done {
                super::combat::reset(c, cx);
            }
            *done = false;
        }
        (_, St::Once(done) | St::Mission(done, _)) => *done = false,
        (_, St::Talk(id, stage)) => {
            cx.sh.conversation_box.retain(|b| b != id);
            cx.sh.talks.retain(|(k, _)| *k != key);
            *stage = Stage::New;
        }
        _ => {}
    }
}

/// Update of the actions with their own state and the one-shot actions.
pub(crate) fn update(def: &ActionDef, st: &mut St, key: u32, cx: &mut Cx<'_>) {
    match (&def.kind, st) {
        (ActionKind::WaitUsed(d), St::Count(n)) => count_uses(d, n, cx),
        // Counted wherever the event stands ([`count_made`]).
        (ActionKind::WaitFabricated(_), _) => {}
        (ActionKind::Spawn(s), St::Spawn { spawned, entity }) => {
            if requirements_fail(s, cx) || *spawned {
                return;
            }
            *entity = spawn(s, cx);
            *spawned = true;
        }
        (
            ActionKind::Tag(t),
            St::Tag {
                done,
                not_found,
                recheck,
            },
        ) => {
            // Matches original behaviour: for people of the player's outpost
            // it waits until the player is there.
            let waits = t.residents.is_some() && !crate::sim::makers::own_outpost(cx.sim.world());
            if !*done && !waits {
                tag_action(t, not_found, recheck, cx);
                *done = true;
            }
        }
        (ActionKind::Trigger(t), St::Trigger(s)) => {
            if !s.triggered {
                trigger_update(t, s, key, cx);
            }
        }
        (
            kind,
            St::Npc {
                done,
                affected,
                chosen,
                pool,
            },
        ) => {
            if !*done {
                *done = npc_update(kind, affected, chosen, pool, cx);
            }
        }
        (ActionKind::Mission(m), St::Mission(done, generator)) if !*done => {
            campaign::request_mission(cx.sim, cx.sh, key, cx.ev, m, generator);
            *done = true;
        }
        (ActionKind::Service(t), St::Talk(id, stage)) => residents::talk(t, *id, stage, key, cx),
        (kind, St::Once(done)) if !*done => *done = once(def, kind, cx),
        _ => {}
    }
}

/// One-shot effects; returns whether the action is done (some retry).
fn once(def: &ActionDef, kind: &ActionKind, cx: &mut Cx<'_>) -> bool {
    match kind {
        ActionKind::TriggerEvent {
            identifier,
            tag,
            next_round,
        } => {
            if *next_round {
                cx.sh.next_round.push(identifier.clone());
            } else {
                cx.sh.trigger.push((identifier.clone(), tag.clone()));
            }
        }
        ActionKind::CancelEvent { identifier } => {
            let id = if identifier.is_empty() {
                cx.ev.prefab.identifier.clone()
            } else {
                identifier.clone()
            };
            cx.sh.cancel.push(id);
        }
        ActionKind::SetEventState { state, target_tag } => {
            cx.ev.state = *state;
            let id = cx.ev.prefab.identifier.clone();
            // Nobody else may learn of a traitor's task before the round is over.
            let secret = cx.ev.plot.is_some() && !cx.sh.ending;
            let to = match target_tag.as_str() {
                "" if secret => cx.audience(super::traitors::ANY_TRAITOR),
                "" => Audience::Everyone,
                tag => cx.audience(tag),
            };
            let news = EventNews::LogState {
                event: id.clone(),
                state: *state,
            };
            cx.sh.tell(to, news);
            let log = &mut cx.sh.log;
            match { log.iter_mut() }.find(|(e, ..)| e.eq_ignore_ascii_case(&id)) {
                Some(r) => r.1 = *state,
                None => log.push((id, *state, Vec::new())),
            }
        }
        ActionKind::ClearTag { tag } => cx.ev.targets.remove_tag(tag),
        ActionKind::SetData {
            op,
            value,
            identifier,
        } => {
            if let Some(v) = set_data(*op, value.as_deref(), identifier, cx.sh) {
                campaign::request(
                    cx.sim,
                    CampaignRequest::Metadata {
                        key: identifier.clone(),
                        value: v,
                    },
                );
            }
        }
        ActionKind::Residents(p) => return residents::happens(p, cx),
        ActionKind::HomeHarbor(deed) => {
            if let Deed::Ceasefire(on) = **deed {
                residents::ceasefire(cx.sim, on);
            } else if let Deed::Menu {
                speaker_tag,
                target_tag,
                kind,
            } = &**deed
            {
                residents::menu(speaker_tag, target_tag, kind, cx);
            } else if cx.sh.campaign {
                campaign::request(
                    cx.sim,
                    CampaignRequest::HomeHarbor {
                        deed: deed.clone(),
                        mission: cx.ev.mission,
                    },
                );
            }
        }
        ActionKind::MissionState(def) => campaign::request(
            cx.sim,
            CampaignRequest::MissionState {
                def: (**def).clone(),
                mission: cx.ev.mission,
            },
        ),
        ActionKind::SetPriceMultiplier {
            multiplier,
            operation,
            mechanical,
        } => {
            if cx.sh.campaign {
                let request = CampaignRequest::PriceMultiplier {
                    multiplier: *multiplier,
                    operation: *operation,
                    mechanical: *mechanical,
                };
                campaign::request(cx.sim, request);
            }
        }
        ActionKind::ModifyLocation(def) => {
            if cx.sh.campaign {
                campaign::request(
                    cx.sim,
                    CampaignRequest::ModifyLocation {
                        def: (**def).clone(),
                        event: cx.ev.prefab.identifier.clone(),
                    },
                );
            }
        }
        // Outside a campaign these only finish.
        ActionKind::Money { amount, target_tag } => {
            if cx.sh.campaign
                && let Some(payee) = payee(cx, target_tag)
            {
                let amount = *amount;
                campaign::request(cx.sim, CampaignRequest::Money { amount, payee });
            }
        }
        ActionKind::Reputation {
            increase,
            range,
            identifier,
            target,
        } => {
            if cx.sh.campaign {
                campaign::request(
                    cx.sim,
                    CampaignRequest::Reputation {
                        target: *target,
                        faction: identifier.clone(),
                        increase: *increase,
                        range: *range,
                        event: cx.ev.prefab.identifier.clone(),
                    },
                );
            }
        }
        ActionKind::UnlockPath => {
            if cx.sh.campaign {
                campaign::request(cx.sim, CampaignRequest::UnlockPath);
            }
        }
        ActionKind::UnhideEncounter => {
            campaign::request(cx.sim, CampaignRequest::UnhideEncounter);
        }
        ActionKind::Layer {
            layer,
            enabled,
            submarine_type,
            go_on,
        } => {
            let world = cx.sim.world_mut();
            let found = crate::sim::layers::set_layer(world, layer, *enabled, *submarine_type);
            return found || *go_on;
        }
        ActionKind::DamageBeacon {
            wires,
            walls,
            devices,
        } => cx
            .sim
            .damage_beacon_station(crate::sim::beacon::BeaconDamage {
                wires: *wires,
                walls: *walls,
                devices: *devices,
            }),
        ActionKind::Combat(c) => super::combat::start(c, cx),
        ActionKind::AddScore {
            team,
            target_tag,
            amount,
        } => {
            use abyssal_content::jobs::Team;
            let team = if target_tag.is_empty() {
                team_of(*team)
            } else {
                let first = characters(cx, target_tag).first().copied();
                first.map_or(Team::None, |e| crate::sim::info::team_of(cx.sim.world(), e))
            };
            if team == Team::None {
                // Until somebody is there to have the points.
                return false;
            }
            crate::sim::pvp::score(cx.sim.world_mut(), team, *amount);
        }
        ActionKind::GiveExp { amount, target_tag } => {
            for e in characters(cx, target_tag) {
                crate::sim::info::give_experience(cx.sim.world_mut(), e, *amount);
            }
        }
        ActionKind::GiveSkillExp {
            skill,
            amount,
            target_tag,
        } => {
            for e in characters(cx, target_tag) {
                crate::sim::info::skills::increase_skill_level(
                    cx.sim.world_mut(),
                    e,
                    skill,
                    *amount,
                    false,
                );
            }
        }
        ActionKind::StatusEffect {
            target_tag,
            effects,
        } => status_effects(def, target_tag, effects, cx),
        ActionKind::Affliction {
            affliction,
            strength,
            limb,
            target_tag,
            multiply_by_max_vitality,
        } => {
            for e in characters(cx, target_tag) {
                let Some(id) = w::game_id(cx.sim.world(), e) else {
                    continue;
                };
                let mut s = *strength;
                if *multiply_by_max_vitality {
                    s *= cx
                        .sim
                        .character_health(id)
                        .map_or(100.0, |h| h.max_vitality);
                }
                let limb_index = if limb == "none" {
                    None
                } else {
                    limb_health_index(cx.sim.world(), e, limb)
                };
                if s > 0.0 {
                    cx.sim.apply_affliction(id, affliction, s, limb_index, true);
                } else if s < 0.0 {
                    cx.sim.reduce_affliction(id, Some(affliction), -s);
                }
            }
        }
        ActionKind::GodMode {
            enabled,
            update_afflictions,
            target_tag,
        } => {
            for e in characters(cx, target_tag) {
                let Some(id) = w::game_id(cx.sim.world(), e) else {
                    continue;
                };
                if let Some(h) = cx.sim.character_health_mut(id) {
                    if !*enabled {
                        h.unkillable = false;
                        h.god_mode = false;
                    } else if *update_afflictions {
                        h.unkillable = true;
                    } else {
                        h.god_mode = true;
                    }
                }
            }
        }
        ActionKind::Teleport {
            outpost,
            spawn_type,
            spawn_point_tag,
            target_tag,
        } => teleport(*outpost, *spawn_type, spawn_point_tag, target_tag, cx),
        ActionKind::NpcChangeTeam {
            npc_tag,
            team,
            add_to_crew,
            remove_from_crew,
        } => change_team(npc_tag, *team, *add_to_crew, *remove_from_crew, cx),
        ActionKind::RemoveItem {
            target_tag,
            identifiers,
            tags,
            amount,
            remove_contained,
        } => {
            return remove_items(
                target_tag,
                identifiers,
                tags,
                *amount,
                *remove_contained,
                cx,
            );
        }
        ActionKind::Fire { size, target_tag } => {
            for t in cx.targets(target_tag) {
                if let Some(p) = w::position(cx.sim.world(), t) {
                    cx.sim.start_fire(p, Some([*size, *size]));
                }
            }
        }
        ActionKind::ForceSay {
            target_tag,
            message,
            radio,
        } => {
            let line = cx.sh.text(message);
            for e in characters(cx, target_tag) {
                if let Some(id) = w::game_id(cx.sim.world(), e) {
                    let kind = (*radio && cx.sim.can_use_radio(id))
                        .then_some(crate::sim::crew::chat::ChatKind::Radio);
                    cx.sim.speak(id, &line, kind, 0.0, None, 0.0);
                }
            }
        }
        ActionKind::MessageBox(m) => message_box(m, cx),
        ActionKind::EventObjective {
            op,
            identifier,
            objective_tag,
            can_be_completed,
            parent,
            target_tag,
            text_tag: box_text,
            autoplay_video,
            video_file,
            size,
        } => {
            if cx.sh.serves {
                let to = cx.audience(target_tag);
                let news = EventNews::Objective(ObjectiveNews {
                    op: *op,
                    identifier: identifier.clone(),
                    objective_tag: objective_tag.clone(),
                    text_tag: box_text.clone(),
                    parent: parent.clone(),
                    can_be_completed: *can_be_completed,
                });
                cx.sh.tell(to, news);
                return true;
            }
            let text_tag = if objective_tag.is_empty() {
                identifier.clone()
            } else {
                objective_tag.clone()
            };
            if *op == 0 {
                // The obsolete info box: the client shows it (and its video
                // panel, `video-playback.md` §9).
                cx.sh.outbox.push(EventUi::InfoBox {
                    id: identifier.clone(),
                    text_tag: box_text.clone(),
                    objective_tag: text_tag.clone(),
                    video_file: video_file.clone(),
                    autoplay: *autoplay_video,
                    size: *size,
                });
            }
            objective_op(cx.sh, *op, identifier, &text_tag, parent, *can_be_completed);
        }
        ActionKind::Highlight {
            target_tag,
            target_character,
            state,
        } => {
            if !target_character.is_empty() {
                let c = w::controlled(cx.sim.world());
                let ok =
                    c.is_some_and(|c| cx.targets(target_character).contains(&Target::Character(c)));
                if !ok {
                    return true;
                }
            }
            for t in cx.targets(target_tag) {
                if let Some(id) = t.entity().and_then(|e| w::game_id(cx.sim.world(), e)) {
                    cx.sh.outbox.push(EventUi::Highlight {
                        entity: id,
                        on: *state,
                    });
                }
            }
        }
        ActionKind::InventoryHighlight {
            target_tag,
            item_identifier,
            container_index,
            recursive,
        } => {
            for t in cx.targets(target_tag) {
                if matches!(t, Target::Character(_) | Target::Item(_))
                    && let Some(id) = t.entity().and_then(|e| w::game_id(cx.sim.world(), e))
                {
                    cx.sh.outbox.push(EventUi::InventoryHighlight {
                        owner: id,
                        container_index: *container_index,
                        item: item_identifier.clone(),
                        recursive: *recursive,
                    });
                }
            }
        }
        ActionKind::UiHighlight(u) => cx.sh.outbox.push(EventUi::UiHighlight {
            id: u.id.clone(),
            entity_identifier: u.entity_identifier.clone(),
            order: (
                u.order_identifier.clone(),
                u.order_option.clone(),
                u.order_category.clone(),
                u.order_target_tag.clone(),
            ),
            bounce: u.bounce,
            multiple: u.highlight_multiple,
        }),
        ActionKind::TutorialIcon {
            op,
            target_tag,
            icon_style,
        } => {
            // Every type needs a resolvable target (§10.33 quirk).
            let Some(first) = cx.targets(target_tag).first().copied() else {
                return true;
            };
            let icons = &mut cx.sh.tutorial_icons;
            match op {
                0 => icons.push((first, icon_style.clone())),
                1 => icons.retain(|(t, s)| !(*t == first && s.eq_ignore_ascii_case(icon_style))),
                2 => icons.retain(|(t, _)| *t != first),
                3 => icons.retain(|(_, s)| !s.eq_ignore_ascii_case(icon_style)),
                _ => icons.clear(),
            }
            let list = cx
                .sh
                .tutorial_icons
                .iter()
                .filter_map(|(t, s)| Some((w::game_id(cx.sim.world(), t.entity()?)?, s.clone())))
                .collect();
            cx.sh.outbox.push(EventUi::TutorialIcons(list));
        }
        ActionKind::TutorialComplete => {
            cx.sh.tutorial_completed = true;
            cx.sh.outbox.push(EventUi::TutorialComplete);
        }
        ActionKind::EventLog(l) => event_log(l, cx),
        ActionKind::Unsupported => cx.sh.report_unsupported(&def.name),
        _ => {}
    }
    true
}

/// The characters among the targets of a tag.
pub(super) fn characters(cx: &mut Cx<'_>, tag: &str) -> Vec<Entity> {
    cx.targets(tag)
        .into_iter()
        .filter_map(Target::character)
        .collect()
}

/// The limb health index of a character's limb of a type.
fn limb_health_index(world: &World, e: Entity, limb: &str) -> Option<usize> {
    let rd = world.get::<crate::sim::Ragdoll>(e)?;
    let l = rd
        .limbs
        .iter()
        .find(|l| format!("{:?}", l.limb_type).eq_ignore_ascii_case(limb))?;
    rd.params
        .limbs
        .iter()
        .find(|p| p.id >= 0 && p.id as usize == l.id)
        .and_then(|p| usize::try_from(p.health_index).ok())
}

/// A display name of a target (§9.6 replacement hook).
pub(crate) fn entity_name(world: &World, t: Target) -> Option<String> {
    match t {
        Target::Character(e) => crate::sim::info::info_of(world, e)
            .map(|i| i.name.clone())
            .or_else(|| {
                world
                    .get::<crate::sim::Character>(e)
                    .map(|c| c.species.clone())
            }),
        Target::Item(e) => w::item_identifier(world, e),
        Target::Hull(e) => w::hull_room_name(world, e),
        Target::Submarine(s) => w::submarine_type(world, s).map(str::to_owned),
        _ => None,
    }
}

/// The display text of a conversation or log entry (§5.3, §11.1).
pub(crate) fn display_text(def: &TextDef, cx: &mut Cx<'_>) -> String {
    let mut text = cx.sh.text(&def.tag);
    for (tag, value, color) in &def.replace {
        let mut v = replacement(value, cx);
        if v.trim().is_empty() {
            v = value
                .split(',')
                .map(|p| cx.sh.text(p.trim()))
                .collect::<Vec<_>>()
                .join(", ");
        }
        if let Some(c) = color {
            let c = if c.is_empty() { "255,255,255,255" } else { c };
            v = format!("‖color:{c}‖{v}‖color:end‖");
        }
        text = text.replace(tag.as_str(), &v);
    }
    // Event variables: no campaign locations yet.
    for var in ["[location]", "[location1]", "[location2]"] {
        text = text.replace(var, "");
    }
    if cx.ev.plot.is_some() {
        text = plot_text(text, cx);
    }
    text
}

/// The words of a traitor event (`net-traitors.md` §3).
fn plot_text(text: String, cx: &mut Cx<'_>) -> String {
    let target = cx.targets("target").first().copied();
    let target = target.filter(|t| t.character().is_some());
    let target = target.and_then(|t| entity_name(cx.sim.world(), t));
    let drawn = cx.sh.text("traitor.codeword");
    let Some(plot) = &mut cx.ev.plot else {
        return text;
    };
    // The same word in all texts of the event.
    let word = plot.code_word.get_or_insert(drawn);
    text.replace("[traitor]", &plot.name)
        .replace("[target]", target.as_deref().unwrap_or("none"))
        .replace("[codeword]", word)
}

/// The scripted event's replacement hook (§9.6).
fn replacement(value: &str, cx: &mut Cx<'_>) -> String {
    if let Some(tag) = value.strip_prefix("eventtag:") {
        return match cx.targets(tag).first() {
            Some(t) => entity_name(cx.sim.world(), *t).unwrap_or_else(|| format!("{t:?}")),
            None => format!("[target \"{tag}\" not found]"),
        };
    }
    if value == "location" {
        return "unknown".to_owned();
    }
    String::new()
}

/// `WaitForItemUsedAction` (§10.26), with the uses since the last update.
fn count_uses(d: &UsedDef, n: &mut i32, cx: &mut Cx<'_>) {
    let uses = std::mem::take(&mut cx.sh.uses);
    for u in &uses {
        if *n >= d.count.max(1) {
            break;
        }
        let item = Target::Item(u.item);
        let by = u.user.map(Target::Character);
        if !cx.targets(&d.item_tag).contains(&item)
            || !d.component.is_empty() && !u.component.eq_ignore_ascii_case(&d.component)
            || !d.user_tag.is_empty() && !by.is_some_and(|by| cx.targets(&d.user_tag).contains(&by))
        {
            continue;
        }
        *n += 1;
        if *n < d.count {
            continue;
        }
        cx.tag(&d.tag_item, item);
        if let Some(by) = by {
            cx.tag(&d.tag_user, by);
        }
        if let Some(h) = w::hull_of(cx.sim.world(), item) {
            cx.tag(&d.tag_hull, Target::Hull(h));
            cx.tag(&d.tag_linked_hulls, Target::Hull(h));
            for l in w::linked_hulls(cx.sim.world(), h) {
                cx.tag(&d.tag_linked_hulls, Target::Hull(l));
            }
        }
    }
    cx.sh.uses = uses;
}

/// `WaitForItemFabricatedAction` (§10.25): somebody has made an item.
pub(super) fn count_made(
    d: &FabricatedDef,
    n: &mut i32,
    (item, who): (Entity, Option<Entity>),
    cx: &mut Cx<'_>,
) {
    let by = who.map(Target::Character);
    if !d.character_tag.is_empty()
        && !by.is_some_and(|by| cx.targets(&d.character_tag).contains(&by))
    {
        return;
    }
    let world = cx.sim.world();
    let named = !d.identifier.is_empty()
        && w::item_identifier(world, item).is_some_and(|i| i.eq_ignore_ascii_case(&d.identifier));
    if named || !d.tag.is_empty() && w::item_has_tag(world, item, &d.tag) {
        cx.tag(&d.apply_tag, Target::Item(item));
        *n += 1;
    }
}

/// Spawn requirements (§6.2 step 1): single player counts as one
/// player.
fn requirements_fail(s: &SpawnDef, cx: &Cx<'_>) -> bool {
    let players = || i32::try_from(w::player_and_bot_counts(cx.sim.world()).0).unwrap_or(1);
    let count = if cx.sh.serves { players() } else { 1 };
    s.multiplayer_only && !cx.sh.serves || s.min_player_count > count.max(1)
}

fn parse_meta(value: &str) -> MetaValue {
    if let Ok(b) = abyssal_xml::values::parse_bool(value) {
        MetaValue::Bool(b)
    } else if let Ok(f) = abyssal_xml::values::parse_f32(value) {
        MetaValue::Float(f)
    } else {
        MetaValue::Str(value.to_owned())
    }
}

/// `SetDataAction` (§9.5) on the mirror of the metadata; returns the value
/// the campaign has to store.
fn set_data(op: DataOp, value: Option<&str>, key: &str, sh: &mut Shared) -> Option<MetaValue> {
    if !sh.campaign {
        return None;
    }
    let Some(value) = value else {
        // E1: a missing value is reported and not written until checked.
        tracing::error!("SetDataAction \"{key}\" has no value; nothing written");
        return None;
    };
    let new = combine_data(op, sh.meta(key), value).or_else(|| {
        tracing::error!("SetDataAction \"{key}\": {value} or the stored value is not a number");
        None
    })?;
    sh.set_meta(key, new.clone());
    Some(new)
}

/// The value `SetDataAction` and a mission's data reward store (§9.5
/// steps 1–2); `None` = a value that is not a number.
pub fn combine_data(op: DataOp, current: Option<&MetaValue>, value: &str) -> Option<MetaValue> {
    let new = parse_meta(value);
    if op == DataOp::Set {
        return Some(new);
    }
    let current = match current {
        None => 0.0,
        Some(MetaValue::Float(f)) => *f,
        Some(MetaValue::Int(i)) => *i as f32,
        _ => return None,
    };
    let MetaValue::Float(n) = new else {
        return None;
    };
    Some(MetaValue::Float(if op == DataOp::Add {
        current + n
    } else {
        current * n
    }))
}

/// `StatusEffectAction` (§10.21).
fn status_effects(
    def: &ActionDef,
    target_tag: &str,
    effects: &[Arc<abyssal_content::status_effects::StatusEffectDef>],
    cx: &mut Cx<'_>,
) {
    let targets = cx.targets(target_tag);
    if cx.sh.serves {
        let world = cx.sim.world();
        let ids = targets
            .iter()
            .filter_map(|t| w::game_id(world, t.entity()?))
            .collect();
        let news = EventNews::Effects {
            event: cx.ev.prefab.identifier.clone(),
            action: def.index,
            targets: ids,
        };
        cx.sh.tell(Audience::Everyone, news);
    }
    let key = (cx.ev.uid << 24, def.index);
    apply_status_effects(cx.sim, effects, &targets, key, cx.dt);
}

/// Applies the effects of a `StatusEffectAction` to its targets; `key`: the
/// event and the number of the action in it.
pub(super) fn apply_status_effects(
    sim: &mut Simulation,
    effects: &[Arc<abyssal_content::status_effects::StatusEffectDef>],
    targets: &[Target],
    key: (u64, u32),
    dt: f32,
) {
    use crate::sim::effects::{EffectRef, StateKey, Target as T};
    for (i, eff) in effects.iter().enumerate() {
        let r = EffectRef {
            def: Arc::clone(eff),
            key: StateKey::External(key.0 ^ (u64::from(key.1) << 8) ^ i as u64),
        };
        for &t in targets {
            let world = sim.world_mut();
            let pos = w::position(world, t);
            match t {
                Target::Item(e) => {
                    let mut objs = Vec::new();
                    crate::sim::effects::target::property_objects(world, e, &mut objs);
                    crate::sim::effects::apply_effect_list(
                        world,
                        &r,
                        eff.action,
                        dt,
                        Some(e),
                        objs,
                        pos,
                    );
                }
                Target::Character(e) => crate::sim::effects::apply_effect_single(
                    world,
                    &r,
                    eff.action,
                    dt,
                    Some(e),
                    T::Character(e),
                    pos,
                ),
                Target::Hull(e) => crate::sim::effects::apply_effect_single(
                    world,
                    &r,
                    eff.action,
                    dt,
                    None,
                    T::Hull(e),
                    pos,
                ),
                Target::Structure(e) => crate::sim::effects::apply_effect_single(
                    world,
                    &r,
                    eff.action,
                    dt,
                    None,
                    T::Structure(e),
                    pos,
                ),
                Target::WayPoint(_) | Target::Submarine(_) => {
                    crate::sim::effects::apply_effect_list(
                        world,
                        &r,
                        eff.action,
                        dt,
                        None,
                        Vec::new(),
                        pos,
                    )
                }
            }
        }
    }
}

/// `TeleportAction` (§10.22).
fn teleport(outpost: bool, spawn_type: u8, tag: &str, target_tag: &str, cx: &mut Cx<'_>) {
    let world = cx.sim.world();
    let sub = if outpost {
        sub_of_type(world, &["outpost"])
    } else {
        main_sub(world)
    };
    let points: Vec<_> = world
        .get_resource::<w::EventWorld>()
        .map(|ew| {
            ew.waypoints
                .iter()
                .filter(|p| {
                    p.sub == sub
                        && !p.disabled
                        && p.spawn == spawn_type
                        && (tag.is_empty() || p.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)))
                })
                .map(|p| Target::WayPoint(p.id))
                .collect()
        })
        .unwrap_or_default();
    if points.is_empty() {
        return;
    }
    let i = cx.rng().0.next_below(points.len() as i32) as usize;
    let Some(pos) = w::position(cx.sim.world(), points[i]) else {
        return;
    };
    for e in characters(cx, target_tag) {
        if let Some(id) = w::game_id(cx.sim.world(), e) {
            cx.sim.teleport_character(id, pos);
        }
    }
}

/// The main submarine: the first player submarine, else submarine 0.
pub(crate) fn main_sub(world: &World) -> Option<usize> {
    if w::submarine_count(world) == 0 {
        return None;
    }
    sub_of_type(world, &["player"]).or(Some(0))
}

fn sub_of_type(world: &World, types: &[&str]) -> Option<usize> {
    (0..w::submarine_count(world)).find(|&s| {
        w::submarine_type(world, s).is_some_and(|t| types.iter().any(|x| t.eq_ignore_ascii_case(x)))
    })
}

/// `NPCChangeTeamAction` (§10.13).
fn change_team(
    npc_tag: &str,
    team: abyssal_content::events::actions::TeamId,
    add: bool,
    remove: bool,
    cx: &mut Cx<'_>,
) {
    use abyssal_content::jobs::Team;
    let new = team_of(team);
    let player_team = matches!(new, Team::Team1 | Team::Team2);
    for e in characters(cx, npc_tag) {
        if w::dead(cx.sim.world(), e) {
            continue;
        }
        if let Some(mut info) = cx.sim.world_mut().get_mut::<crate::sim::info::Info>(e) {
            info.0.team = new;
        }
        let Some(id) = w::game_id(cx.sim.world(), e) else {
            continue;
        };
        let joined = add && player_team;
        if joined {
            cx.sim.add_to_crew(id);
        } else if remove && player_team {
            cx.sim.remove_from_crew(id, true, true);
        } else {
            continue;
        }
        campaign::request(cx.sim, CampaignRequest::Crew { who: id, joined });
    }
}

/// `RemoveItemAction` (§10.18); false = no valid target yet (retry).
fn remove_items(
    target_tag: &str,
    identifiers: &[String],
    tags: &[String],
    amount: i32,
    contained: bool,
    cx: &mut Cx<'_>,
) -> bool {
    let targets = cx.targets(target_tag);
    let world = cx.sim.world();
    let store = world.get_resource::<crate::sim::inventory::Inventories>();
    let has_inv = |e: Entity| {
        store.is_some_and(|s| {
            w::game_id(world, e).is_some_and(|id| s.character_inventory(id).is_some())
        })
    };
    let valid = targets.iter().any(|t| match t {
        Target::Character(e) => has_inv(*e),
        Target::Item(_) => true,
        _ => false,
    });
    if !valid {
        return false;
    }
    let passes = |e: Entity| {
        (tags.is_empty() || tags.iter().any(|t| w::item_has_tag(world, e, t)))
            && (identifiers.is_empty()
                || w::item_identifier(world, e)
                    .is_some_and(|i| identifiers.iter().any(|x| x.eq_ignore_ascii_case(&i))))
    };
    let mut chosen: Vec<Entity> = Vec::new();
    'targets: for t in &targets {
        match *t {
            Target::Character(e) => {
                for item in inventory_items(world, e, true) {
                    if chosen.len() as i32 >= amount {
                        break;
                    }
                    if !chosen.contains(&item) && passes(item) {
                        chosen.push(item);
                    }
                }
            }
            Target::Item(e) if passes(e) => {
                if contained {
                    for item in contained_items(world, e, -1, false) {
                        if chosen.len() as i32 >= amount {
                            break 'targets;
                        }
                        chosen.push(item);
                    }
                } else {
                    chosen.push(e);
                    if chosen.len() as i32 >= amount {
                        break 'targets;
                    }
                }
            }
            _ => {}
        }
    }
    for e in chosen {
        crate::sim::weapons::queue_removal(cx.sim.world_mut(), e, 0.0);
    }
    true
}

/// The message box auto-close conditions that read the world
/// (`event-actions.md` §11.4 table, kinds 2–6) for character `c`: 2 the
/// selected item has the tag, 3 the inventory (recursive) holds an item
/// with it, 4 an equipped item has it, 5 the character left the room named
/// (no hull, or another room name), 6 it is in that room. Kind 1 (input)
/// is the client's.
pub(crate) fn box_close_condition(world: &World, c: Entity, kind: u8, value: &str) -> bool {
    match kind {
        2 => world
            .get::<Interactor>(c)
            .and_then(|i| i.selected)
            .is_some_and(|e| w::item_has_tag(world, e, value)),
        3 => inventory_items(world, c, true)
            .into_iter()
            .any(|e| w::item_has_tag(world, e, value)),
        4 => inventory_items(world, c, false)
            .into_iter()
            .any(|e| equipped(world, c, e) && w::item_has_tag(world, e, value)),
        5 | 6 => {
            let room =
                w::hull_of(world, Target::Character(c)).and_then(|h| w::hull_room_name(world, h));
            let same = room
                .as_deref()
                .is_some_and(|r| r.eq_ignore_ascii_case(value));
            if kind == 5 { !same } else { same }
        }
        _ => false,
    }
}

/// Items in a character's inventory: top-level slots first, then
/// recursively into containers.
fn inventory_items(world: &World, e: Entity, recursive: bool) -> Vec<Entity> {
    let mut out = Vec::new();
    let (Some(store), Some(id)) = (
        world.get_resource::<crate::sim::inventory::Inventories>(),
        w::game_id(world, e),
    ) else {
        return out;
    };
    let Some(inv) = store.character_inventory(id).and_then(|i| store.get(i)) else {
        return out;
    };
    let top: Vec<Entity> = inv
        .all_items()
        .into_iter()
        .filter_map(|i| w::entity(world, i))
        .collect();
    out.extend(top.iter().copied());
    if recursive {
        for t in top {
            out.extend(contained_items(world, t, -1, true));
        }
    }
    out
}

/// Items in an item's containers (`index` −1 = all).
fn contained_items(world: &World, e: Entity, index: i32, recursive: bool) -> Vec<Entity> {
    let mut out = Vec::new();
    let (Some(store), Some(id)) = (
        world.get_resource::<crate::sim::inventory::Inventories>(),
        w::game_id(world, e),
    ) else {
        return out;
    };
    for (i, inv) in store.owned_by(id).iter().enumerate() {
        if index >= 0 && i as i32 != index {
            continue;
        }
        let Some(inv) = store.get(*inv) else { continue };
        for item in inv.all_items() {
            if let Some(ie) = w::entity(world, item) {
                out.push(ie);
                if recursive {
                    out.extend(contained_items(world, ie, -1, true));
                }
            }
        }
    }
    out
}

/// `MessageBoxAction` (§11.4).
fn message_box(m: &MessageBoxDef, cx: &mut Cx<'_>) {
    if cx.sh.serves {
        let to = cx.audience(&m.target_tag);
        cx.sh.tell(to, EventNews::MessageBox(Box::new(m.clone())));
    } else {
        show_message_box(m, cx.sh);
    }
}

/// Makes or closes a message box for the player of this machine.
pub(super) fn show_message_box(m: &MessageBoxDef, sh: &mut Shared) {
    match m.op {
        2 => sh
            .outbox
            .push(EventUi::CloseMessageBoxes { tag: m.tag.clone() }),
        3 => sh.outbox.push(EventUi::ClearMessageBoxes),
        op => {
            let conditions = [
                (1, &m.close_on_input),
                (2, &m.close_on_select_tag),
                (3, &m.close_on_pick_up_tag),
                (4, &m.close_on_equip_tag),
                (5, &m.close_on_exit_room),
                (6, &m.close_on_in_room),
            ];
            let close_on = conditions
                .iter()
                .find(|(_, v)| !v.is_empty())
                .map(|(k, v)| (*k as u8, (*v).clone()));
            let objective = (!m.objective_tag.is_empty()).then(|| {
                if m.identifier.is_empty() {
                    m.text.clone()
                } else {
                    m.identifier.clone()
                }
            });
            let (header, text) = (sh.text(&m.header), sh.text(&m.text));
            sh.outbox.push(EventUi::MessageBox {
                identifier: m.identifier.clone(),
                tag: m.tag.clone(),
                header,
                text,
                icon_style: m.icon_style.clone(),
                style: m.style,
                hide_close_button: m.hide_close_button,
                close_on,
                objective: objective.clone(),
            });
            if let Some(id) = objective {
                let connect = op == 1;
                if !connect || !sh.objectives.iter().any(|o| o.id.eq_ignore_ascii_case(&id)) {
                    objective_op(
                        sh,
                        1,
                        &id,
                        &m.objective_tag,
                        &m.parent_objective_id,
                        m.objective_can_be_completed,
                    );
                }
            }
        }
    }
}

/// The objective manager's trigger routine (§11.2).
pub(crate) fn objective_op(
    sh: &mut Shared,
    op: u8,
    id: &str,
    text_tag: &str,
    parent: &str,
    can_be_completed: bool,
) {
    let active = |sh: &Shared| {
        sh.objectives
            .iter()
            .position(|o| o.id.eq_ignore_ascii_case(id))
    };
    if op == 2 && active(sh).is_some() {
        return;
    }
    match op {
        0 => {
            // Obsolete info-box segment: the box itself goes to the client
            // (`EventUi::InfoBox`), which adds the segment after OK.
        }
        1 | 2 => {
            let pre = sh.campaign && sh.meta(id) == Some(&MetaValue::Bool(true));
            let o = Objective {
                id: id.to_owned(),
                text_tag: text_tag.to_owned(),
                parent: parent.to_owned(),
                can_be_completed,
                completed: pre,
                failed: false,
                removing: None,
            };
            let index = if parent.is_empty() {
                sh.objectives.len()
            } else {
                match sh
                    .objectives
                    .iter()
                    .position(|x| x.id.eq_ignore_ascii_case(parent))
                {
                    Some(p) => {
                        p + 1
                            + sh.objectives
                                .iter()
                                .filter(|x| x.parent.eq_ignore_ascii_case(parent))
                                .count()
                    }
                    None => {
                        tracing::error!("objective {id}: parent {parent} not found");
                        sh.objectives.len()
                    }
                }
            };
            sh.objectives.insert(index.min(sh.objectives.len()), o);
        }
        _ => {
            if let Some(i) = active(sh) {
                let o = &mut sh.objectives[i];
                let complete = matches!(op, 3 | 4);
                let fail = matches!(op, 6 | 7);
                if complete && !o.completed && o.can_be_completed {
                    o.completed = true;
                }
                if fail {
                    o.completed = true;
                    o.failed = true;
                }
                if matches!(op, 4 | 5 | 7) && o.removing.is_none() {
                    o.removing = Some(super::OBJECTIVE_FADE);
                }
            }
        }
    }
    let v = sh.objective_views();
    sh.outbox.push(EventUi::Objectives(v));
}

/// `EventLogAction` (§11.1).
fn event_log(l: &abyssal_content::events::actions::EventLogDef, cx: &mut Cx<'_>) {
    let event = if l.event_identifier.is_empty() {
        cx.ev.prefab.identifier.clone()
    } else {
        l.event_identifier.clone()
    };
    if l.remove {
        cx.sh.log.retain(|(e, ..)| !e.eq_ignore_ascii_case(&event));
        cx.sh.tell(
            Audience::Everyone,
            EventNews::LogRemove {
                event: event.clone(),
            },
        );
        cx.sh.outbox.push(EventUi::LogRemove { event });
        return;
    }
    let entry = format!("{}{}", l.id, l.target_tag);
    let text = display_text(&l.text, cx);
    let news = cx.sh.log_entry(&event, &entry, &text, l.persistent);
    if news && cx.sh.serves && cx.ev.plot.is_some() {
        cx.sh.server_log.push(text.clone());
    }
    if cx.sh.serves && news {
        let to = cx.audience(&l.target_tag);
        let news = EventNews::LogEntry {
            event: event.clone(),
            entry: entry.clone(),
            text: text.clone(),
            send_message: l.send_message,
            persistent: l.persistent,
        };
        cx.sh.tell(to, news);
    }
    cx.sh.outbox.push(EventUi::LogEntry {
        event,
        entry,
        text,
        send_message: l.send_message,
    });
}

// ---------------------------------------------------------------- TagAction

fn requirements(t: &TagDef) -> Requirements {
    Requirements {
        ignore_incapacitated: t.ignore_incapacitated,
        team: t.team,
        module_tag: t.required_module_tag.clone(),
        sub_type: t.submarine_type,
        allow_hidden: t.allow_hidden_items,
        allow_non_interactable: t.allow_non_interactable,
        residents: t.residents.clone(),
    }
}

/// `TagAction` (§9.25).
fn tag_action(t: &TagDef, not_found: &mut bool, recheck: &mut bool, cx: &mut Cx<'_>) {
    let r = requirements(t);
    let random = t.choose_percentage > 0.0 || t.choose_random;
    for (key, value) in &t.criteria {
        let world = cx.sim.world();
        let predicate = match key.as_str() {
            "players" | "player" => Some((Predicate::Player(r.clone()), t.tag.clone())),
            "bot" => Some((Predicate::Bot(r.clone()), t.tag.clone())),
            // Matches original behaviour: these have tags of their own, whatever the action says.
            "traitor" | "nontraitor" | "nontraitorplayer" => {
                let predicate = Predicate::Traitor {
                    are: key == "traitor",
                    players: key == "nontraitorplayer",
                    filter: r.clone(),
                };
                Some((predicate, key.clone()))
            }
            "structureidentifier" => Some((
                Predicate::StructureIdentifier(value.clone(), r.clone()),
                t.tag.clone(),
            )),
            "structurespecialtag" => Some((
                Predicate::StructureSpecialTag(value.clone(), r.clone()),
                t.tag.clone(),
            )),
            "itemidentifier" => Some((
                Predicate::ItemIdentifier(value.clone(), r.clone()),
                t.tag.clone(),
            )),
            "itemtag" => Some((Predicate::ItemTag(value.clone(), r.clone()), t.tag.clone())),
            "hull" => Some((Predicate::Hull(r.clone()), t.tag.clone())),
            "hullname" => Some((Predicate::HullName(value.clone(), r.clone()), t.tag.clone())),
            "submarine" => Some((
                Predicate::Submarine(value.clone(), r.clone()),
                t.tag.clone(),
            )),
            _ => None,
        };
        let (set, tag): (Vec<Target>, String) = match predicate {
            Some((p, tag)) if !random => {
                cx.ev.targets.add_predicate(&tag, p);
                *recheck = true;
                continue;
            }
            Some((p, tag)) => {
                let mut v = Vec::new();
                p.evaluate(world, &mut v);
                (v, tag)
            }
            None => {
                let set: Vec<Target> = match key.as_str() {
                    "crew" => world
                        .get_resource::<crate::sim::crew::CrewState>()
                        .map(|c| {
                            c.members
                                .iter()
                                .filter_map(|id| w::entity(world, *id))
                                .map(Target::Character)
                                .collect()
                        })
                        .unwrap_or_default(),
                    "humanprefabidentifier" | "humanprefabtag" => w::characters(world)
                        .into_iter()
                        .filter(|&e| r.character_filter(world, e))
                        .filter(|&e| w::outpost_npcs(world, &value.to_lowercase()).contains(&e))
                        .map(Target::Character)
                        .collect(),
                    "jobidentifier" => w::characters(world)
                        .into_iter()
                        .filter(|&e| r.character_filter(world, e))
                        .filter(|&e| {
                            crate::sim::info::info_of(world, e)
                                .and_then(|i| i.job.as_ref())
                                .is_some_and(|j| j.identifier().eq_ignore_ascii_case(value))
                        })
                        .map(Target::Character)
                        .collect(),
                    "speciesname" => w::characters(world)
                        .into_iter()
                        .filter(|&e| r.character_filter(world, e))
                        .filter(|&e| {
                            world
                                .get::<crate::sim::Character>(e)
                                .is_some_and(|c| c.species.eq_ignore_ascii_case(value))
                        })
                        .map(Target::Character)
                        .collect(),
                    "persistenttag" => {
                        if !cx.sh.campaign {
                            continue;
                        }
                        Vec::new()
                    }
                    "eventtag" => {
                        let list = cx.targets(value);
                        let world = cx.sim.world();
                        list.into_iter().filter(|x| r.general(world, *x)).collect()
                    }
                    _ => {
                        // playersubmarineoutpostentrancehull: needs docking
                        // connections to an outpost.
                        if main_sub(world).is_none() {
                            continue;
                        }
                        Vec::new()
                    }
                };
                (set, t.tag.clone())
            }
        };
        tag_set(t, set, &tag, not_found, cx);
    }
}

/// Tags a direct or random set with the selection modes (§9.25).
fn tag_set(t: &TagDef, mut set: Vec<Target>, tag: &str, not_found: &mut bool, cx: &mut Cx<'_>) {
    if t.choose_percentage > 0.0 {
        if set.is_empty() {
            *not_found = true;
            return;
        }
        let n = (set.len() as f32 * t.choose_percentage / 100.0).ceil() as usize;
        for _ in 0..n {
            let i = random_index(&mut cx.rng().0, set.len()).unwrap_or(0);
            let x = set[i];
            cx.tag(tag, x);
        }
    } else if t.choose_random {
        let excluded = cx.targets(&t.exclude_tag);
        set.retain(|x| !excluded.contains(x));
        if set.is_empty() {
            *not_found = true;
            return;
        }
        let i = random_index(&mut cx.rng().0, set.len()).unwrap_or(0);
        let x = set[i];
        cx.tag(tag, x);
    } else {
        if set.is_empty() {
            *not_found = true;
            return;
        }
        for x in set {
            cx.tag(tag, x);
        }
    }
}

// ------------------------------------------------------------- SpawnAction

/// Runs a spawn (§6.2); returns whether a spawned entity is known.
fn spawn(s: &SpawnDef, cx: &mut Cx<'_>) -> bool {
    if !s.npc_set.is_empty() && !s.npc.is_empty() {
        return spawn_npc(s, cx);
    }
    if !s.species.is_empty() {
        return spawn_creature(s, cx);
    }
    if !s.item.is_empty() || !s.item_tag.is_empty() {
        return spawn_items(s, cx);
    }
    false
}

fn item_prefab(s: &SpawnDef, cx: &mut Cx<'_>) -> Option<usize> {
    let world = cx.sim.world();
    let defs = world.get_resource::<crate::sim::inventory::InventoryDefs>()?;
    if !s.item.is_empty() {
        let found = defs
            .0
            .iter()
            .position(|d| d.identifier.eq_ignore_ascii_case(&s.item));
        if found.is_none() {
            tracing::error!("SpawnAction: no item prefab \"{}\"", s.item);
        }
        return found;
    }
    let with_tag: Vec<usize> = defs
        .0
        .iter()
        .enumerate()
        .filter(|(_, d)| d.tags.iter().any(|t| t.eq_ignore_ascii_case(&s.item_tag)))
        .map(|(i, _)| i)
        .collect();
    let i = random_index(&mut cx.rng().0, with_tag.len())?;
    Some(with_tag[i])
}

fn spawn_items(s: &SpawnDef, cx: &mut Cx<'_>) -> bool {
    use crate::sim::weapons::spawn::{Place, spawn_item};
    let Some(prefab) = item_prefab(s, cx) else {
        return false;
    };
    let mut place = None;
    if !s.target_inventory.is_empty() {
        let targets = cx.targets(&s.target_inventory);
        let world = cx.sim.world();
        place = targets.iter().find_map(|t| match *t {
            Target::Character(e) => w::game_id(world, e).map(Place::Character),
            Target::Item(e) => w::game_id(world, e).map(|id| Place::Container(id, 0)),
            _ => None,
        });
        if place.is_none() {
            tracing::error!(
                "SpawnAction: no inventory with the tag \"{}\"; spawning at a position",
                s.target_inventory
            );
        }
    }
    let base = if place.is_none() {
        let Some(p) = spawn_position(s, cx) else {
            return false;
        };
        Some(p)
    } else {
        None
    };
    let mut any = false;
    for _ in 0..s.amount.max(0) {
        let target_place = match (place, base) {
            (Some(p), _) => p,
            (None, Some(b)) => Place::World {
                position: offset_position(b, s, cx),
                sub: None,
            },
            _ => break,
        };
        let mut e = spawn_item(cx.sim.world_mut(), prefab, target_place);
        if e.is_none()
            && s.spawn_if_full
            && let Some(id) = match target_place {
                Place::Character(c) | Place::Container(c, _) => Some(c),
                _ => None,
            }
            && let Some(pos) = w::entity(cx.sim.world(), id)
                .and_then(|x| w::position(cx.sim.world(), entity_target(cx.sim.world(), x)))
        {
            e = spawn_item(
                cx.sim.world_mut(),
                prefab,
                Place::World {
                    position: pos,
                    sub: None,
                },
            );
        }
        if let Some(e) = e {
            any = true;
            let t = Target::Item(e);
            cx.tag(&s.target_tag, t);
            if s.ignore_by_ai
                && let Some(id) = w::game_id(cx.sim.world(), e)
                && let Some(mut p) = cx
                    .sim
                    .world_mut()
                    .get_resource_mut::<crate::sim::inventory::Placements>()
                && let Some(pl) = p.0.get_mut(&id)
                && !pl.tags.iter().any(|x| x == "ignorebyai")
            {
                pl.tags.push("ignorebyai".to_owned());
            }
            cx.sh.spawned.push(t);
        }
    }
    any
}

fn entity_target(world: &World, e: Entity) -> Target {
    if world.get::<crate::sim::Character>(e).is_some() {
        Target::Character(e)
    } else {
        Target::Item(e)
    }
}

fn spawn_creature(s: &SpawnDef, cx: &mut Cx<'_>) -> bool {
    let Some(chars) = cx.sh.spawn.characters.clone() else {
        tracing::error!("SpawnAction: no character prefabs given to the event manager");
        return false;
    };
    if !s.allow_duplicates
        && w::characters(cx.sim.world()).iter().any(|&e| {
            cx.sim
                .world()
                .get::<crate::sim::Character>(e)
                .is_some_and(|c| c.species.eq_ignore_ascii_case(&s.species))
        })
    {
        return false;
    }
    let Some(base) = spawn_position(s, cx) else {
        return false;
    };
    let mut any = false;
    for _ in 0..s.amount.max(0) {
        let p = offset_position(base, s, cx);
        let seed = crate::sim::spawner::random_seed(cx.sim.world_mut());
        match cx.sim.spawn_creature(&chars, &s.species, p, &seed) {
            Ok(id) => {
                if s.disable_creature_saving {
                    cx.sim.never_save_creature(id);
                }
                if let Some(e) = w::entity(cx.sim.world(), id) {
                    any = true;
                    cx.tag(&s.target_tag, Target::Character(e));
                    cx.sh.spawned.push(Target::Character(e));
                }
            }
            Err(e) => tracing::error!("SpawnAction: {} could not spawn: {e:?}", s.species),
        }
    }
    any
}

fn spawn_npc(s: &SpawnDef, cx: &mut Cx<'_>) -> bool {
    let (Some(chars), Some(outposts)) =
        (cx.sh.spawn.characters.clone(), cx.sh.spawn.outposts.clone())
    else {
        tracing::error!("SpawnAction: no character or outpost content given to the event manager");
        return false;
    };
    // No level: `[faction]` is replaced by `coalition` (§6.2 step 3).
    let npc = s.npc.replace("[faction]", "coalition");
    let Some(prefab) = outposts
        .npc_sets
        .find(&s.npc_set, &npc)
        .or_else(|| outposts.npc_sets.find(&s.npc_set, &s.npc))
        .cloned()
    else {
        tracing::error!("SpawnAction: no NPC \"{}\" in set \"{}\"", s.npc, s.npc_set);
        return false;
    };
    let key = prefab.identifier.to_lowercase();
    if !s.allow_duplicates && !w::outpost_npcs(cx.sim.world(), &key).is_empty() {
        return false;
    }
    let Some(base) = spawn_position(s, cx) else {
        return false;
    };
    let job = cx
        .sim
        .crew_content()
        .jobs
        .get(&prefab.job)
        .cloned()
        .map(|j| (j, 0));
    let mut any = false;
    for _ in 0..s.amount.max(0) {
        let p = offset_position(base, s, cx);
        let info = cx.sim.create_info(&chars, "human", job.clone(), "");
        let Ok(id) = cx.sim.spawn_with_info(&chars, info, p) else {
            tracing::error!("SpawnAction: NPC \"{}\" could not spawn", prefab.identifier);
            continue;
        };
        cx.sim.give_job_items(id, None);
        let Some(e) = w::entity(cx.sim.world(), id) else {
            continue;
        };
        if let Some(mut info) = cx.sim.world_mut().get_mut::<crate::sim::info::Info>(e) {
            info.0.team = team_of(s.team);
            info.0.start_items_given = true;
        }
        if let Some(mut n) = cx.sim.world_mut().get_resource_mut::<w::OutpostNpcs>() {
            n.0.entry(key.clone()).or_default().push(e);
        }
        any = true;
        cx.tag(&s.target_tag, Target::Character(e));
        cx.sh.spawned.push(Target::Character(e));
    }
    any
}

fn team_of(t: abyssal_content::events::actions::TeamId) -> abyssal_content::jobs::Team {
    use abyssal_content::events::actions::TeamId;
    use abyssal_content::jobs::Team;
    match t {
        TeamId::None => Team::None,
        TeamId::Team1 => Team::Team1,
        TeamId::Team2 => Team::Team2,
        TeamId::FriendlyNpc => Team::FriendlyNpc,
    }
}

/// The submarines a spawn location allows (§6.4); `None` in the list =
/// no submarine.
fn location_subs(world: &World, location: &str) -> Option<Vec<Option<usize>>> {
    let n = w::submarine_count(world);
    let of = |types: &[&str]| -> Vec<Option<usize>> {
        (0..n)
            .filter(|&s| {
                w::submarine_type(world, s)
                    .is_some_and(|t| types.iter().any(|x| t.eq_ignore_ascii_case(x)))
            })
            .map(Some)
            .collect()
    };
    Some(match location {
        "any" => {
            let mut v: Vec<Option<usize>> = (0..n).map(Some).collect();
            v.push(None);
            v
        }
        "mainsub" => vec![main_sub(world)],
        "outpost" | "outsideoutpost" => of(&["outpost", "outpostmodule"]),
        "wreck" => of(&["wreck"]),
        "ruin" => of(&["ruin"]),
        "beaconstation" => of(&["beaconstation"]),
        _ => vec![None],
    })
}

/// The spawn position search (§6.4), simplified where the level is
/// missing (no level waypoints, no view test).
fn spawn_position(s: &SpawnDef, cx: &mut Cx<'_>) -> Option<[f32; 2]> {
    let world = cx.sim.world();
    let subs = location_subs(world, &s.location)?;
    if !s.spawn_point_tag.is_empty() {
        let items: Vec<Entity> = w::items(world)
            .into_iter()
            .filter(|&e| {
                subs.contains(&w::submarine_of(world, Target::Item(e)))
                    && w::item_has_tag(world, e, &s.spawn_point_tag)
            })
            .collect();
        if let Some(i) = random_index(&mut cx.rng().0, items.len()) {
            return w::position(cx.sim.world(), Target::Item(items[i]));
        }
        let targets: Vec<Target> = cx
            .targets(&s.spawn_point_tag)
            .into_iter()
            .filter(|t| !matches!(t, Target::WayPoint(_)))
            .filter(|t| subs.contains(&w::submarine_of(cx.sim.world(), *t)))
            .collect();
        if let Some(i) = random_index(&mut cx.rng().0, targets.len()) {
            return w::position(cx.sim.world(), targets[i]);
        }
    }
    let q = SpawnPointQuery {
        subs,
        spawn_type: s.spawn_point_type,
        modules: s.module_tags.clone(),
        tags: (!s.spawn_point_tag.is_empty())
            .then(|| s.spawn_point_tag.clone())
            .into_iter()
            .collect(),
        require_tag: s.require_spawn_point_tag,
        far_from_airlock: false,
    };
    cx.sim.find_spawn_point(&q).map(|(_, p)| p)
}

/// A search for a spawn point (§6.4, steps 2–8).
#[derive(Debug, Clone, Default)]
pub struct SpawnPointQuery {
    /// The submarines it may be in; `None` = the open level.
    pub subs: Vec<Option<usize>>,
    /// `SpawnType` flags, when only these will do.
    pub spawn_type: Option<u8>,
    /// Outpost module tags.
    pub modules: Vec<String>,
    /// Spawn point tags (any of them).
    pub tags: Vec<String>,
    /// Without a tagged point there is none.
    pub require_tag: bool,
    /// The point farthest from the airlock instead of a random one.
    pub far_from_airlock: bool,
}

impl Simulation {
    /// The spawn point of a search: its id and world position.
    pub fn find_spawn_point(&mut self, q: &SpawnPointQuery) -> Option<(EntityIdOf, [f32; 2])> {
        let points = spawn_points(self.world(), q)?;
        let far = if q.far_from_airlock {
            farthest_from_airlock(self.world(), q, &points)
        } else {
            None
        };
        let id = match far {
            Some(id) => id,
            None => {
                let mut rng = self.world_mut().resource_mut::<crate::sim::Unsynced>();
                random_index(&mut rng.0, points.len()).map(|i| points[i])?
            }
        };
        Some((id, w::position(self.world(), Target::WayPoint(id))?))
    }
}

/// The candidate farthest from the first airlock spawn point.
fn farthest_from_airlock(
    world: &World,
    q: &SpawnPointQuery,
    points: &[EntityIdOf],
) -> Option<EntityIdOf> {
    let airlock = ["airlock".to_owned()];
    let first = world
        .get_resource::<w::EventWorld>()?
        .waypoints
        .iter()
        .filter(|p| q.subs.contains(&p.sub) && p.spawn != 0)
        .find(|p| {
            w::hull_of(world, Target::WayPoint(p.id))
                .is_some_and(|h| w::hull_in_module(world, h, &airlock))
        })
        .and_then(|p| w::position(world, Target::WayPoint(p.id)))?;
    let d = |id: EntityIdOf| {
        w::position(world, Target::WayPoint(id)).map_or(0.0, |p| {
            (p[0] - first[0]).powi(2) + (p[1] - first[1]).powi(2)
        })
    };
    points
        .iter()
        .copied()
        .reduce(|a, b| if d(b) > d(a) { b } else { a })
}

/// The points a search may choose from.
fn spawn_points(world: &World, s: &SpawnPointQuery) -> Option<Vec<EntityIdOf>> {
    let ew = world.get_resource::<w::EventWorld>()?;
    let wanted: Vec<String> = s.tags.iter().map(|t| t.to_lowercase()).collect();
    let mut points: Vec<&w::EventWayPoint> = ew
        .waypoints
        .iter()
        .filter(|p| s.subs.contains(&p.sub) && !p.door_or_ladder && !p.disabled)
        .collect();
    if let Some(ty) = s.spawn_type {
        let typed: Vec<_> = points
            .iter()
            .copied()
            .filter(|p| {
                if ty == 0 {
                    p.spawn == 0
                } else {
                    p.spawn & ty != 0
                }
            })
            .collect();
        if !typed.is_empty() {
            points = typed;
        }
    }
    // Step 4: the outpost modules asked for, if there are any.
    let modules: Vec<String> = s.modules.iter().map(|t| t.to_lowercase()).collect();
    let point_in = |p: &w::EventWayPoint, wanted: &[String]| {
        w::hull_of(world, Target::WayPoint(p.id))
            .is_some_and(|h| w::hull_in_module(world, h, wanted))
    };
    if !modules.is_empty() {
        let inside: Vec<_> = points
            .iter()
            .copied()
            .filter(|p| point_in(p, &modules) || p.tags.iter().any(|t| modules.contains(t)))
            .collect();
        if !inside.is_empty() {
            points = inside;
        } else if modules.iter().any(|m| m != "none") {
            tracing::warn!("no outpost module with the flags {modules:?}");
        }
    }
    if !wanted.is_empty() {
        let tagged: Vec<_> = points
            .iter()
            .copied()
            .filter(|p| p.tags.iter().any(|t| wanted.contains(t)))
            .collect();
        if !tagged.is_empty() || s.require_tag {
            points = tagged;
        } else {
            let untagged: Vec<_> = points
                .iter()
                .copied()
                .filter(|p| p.tags.is_empty())
                .collect();
            if !untagged.is_empty() {
                points = untagged;
            }
        }
    } else {
        let untagged: Vec<_> = points
            .iter()
            .copied()
            .filter(|p| p.tags.is_empty())
            .collect();
        if !untagged.is_empty() {
            points = untagged;
        }
    }
    if points.is_empty() {
        if s.require_tag {
            tracing::info!("no spawn point with one of the tags {:?}", s.tags);
        } else {
            tracing::error!("no spawn point found");
        }
        return None;
    }
    if s.spawn_type != Some(0) {
        let non_path: Vec<_> = points.iter().copied().filter(|p| p.spawn != 0).collect();
        if !non_path.is_empty() {
            points = non_path;
        }
    }
    // Step 7: not in an airlock module when there is another place.
    let airlock = ["airlock".to_owned()];
    let elsewhere: Vec<_> = points
        .iter()
        .copied()
        .filter(|p| !point_in(p, &airlock))
        .collect();
    if !elsewhere.is_empty() {
        points = elsewhere;
    }
    Some(points.iter().map(|p| p.id).collect())
}

type EntityIdOf = crate::EntityId;

/// The position offset of one spawned entity (§6.5).
fn offset_position(base: [f32; 2], s: &SpawnDef, cx: &mut Cx<'_>) -> [f32; 2] {
    let (r, dir) = {
        let mut rng = cx.rng();
        let r = range_f32(&mut rng.0, 0.0, s.offset);
        (r, vector(&mut rng.0, r))
    };
    let _ = r;
    let world = cx.sim.world();
    let hull = crate::sim::effects::target::hull_at(world, base);
    let mut p = [
        base[0] + dir[0] + s.pos_offset[0],
        base[1] + dir[1] + s.pos_offset[1],
    ];
    if let Some(h) = hull.and_then(|h| world.get::<crate::sim::water::HullState>(h)) {
        let o = crate::sim::effects::target::sub_origin(world, h.sub);
        let (x0, x1) = (
            o[0] + h.rect.x as f32 + 50.0,
            o[0] + (h.rect.x + h.rect.w) as f32 - 50.0,
        );
        let (y1, y0) = (
            o[1] + h.rect.y as f32 - 50.0,
            o[1] + (h.rect.y - h.rect.h) as f32 + 50.0,
        );
        if x0 <= x1 {
            p[0] = p[0].clamp(x0, x1);
        }
        if y0 <= y1 {
            p[1] = p[1].clamp(y0, y1);
        }
    }
    p
}

// ----------------------------------------------------------- TriggerAction

/// `TriggerAction` state.
#[derive(Debug, Default)]
pub(crate) struct Trig {
    pub triggered: bool,
}

fn trigger_now(
    t: &TriggerDef,
    s: &mut Trig,
    key: u32,
    a: Target,
    b: Option<Target>,
    cx: &mut Cx<'_>,
) {
    cx.sh.interactions.retain(|i| i.owner != key);
    cx.tag(&t.apply1, a);
    if let Some(b) = b {
        cx.tag(&t.apply2, b);
    }
    if t.select_on_trigger {
        let world = cx.sim.world();
        let (player, other) = match (a, b) {
            (Target::Character(p), Some(o)) if w::is_player(world, p) => (Some(p), Some(o)),
            (o, Some(Target::Character(p))) if w::is_player(world, p) => (Some(p), Some(o)),
            _ => (None, None),
        };
        if let (Some(p), Some(o)) = (player, other)
            && let Some(mut i) = cx.sim.world_mut().get_mut::<Interactor>(p)
        {
            match o {
                Target::Character(c) => i.selected_character = Some(c),
                Target::Item(item) => i.selected = Some(item),
                _ => {}
            }
        }
    }
    s.triggered = true;
}

/// Interaction mode: the player used the NPC (§7.2).
pub(crate) fn trigger_interacted(
    t: &TriggerDef,
    s: &mut Trig,
    npc: Entity,
    who: Entity,
    cx: &mut Cx<'_>,
) {
    if s.triggered {
        return;
    }
    let t1 = cx.targets(&t.target1);
    let t2 = cx.targets(&t.target2);
    let (n, p) = (Target::Character(npc), Target::Character(who));
    let key = cx
        .sh
        .interactions
        .iter()
        .find(|i| i.npc == npc)
        .map_or(0, |i| i.owner);
    if t1.contains(&n) && t2.contains(&p) {
        trigger_now(t, s, key, n, Some(p), cx);
    } else if t1.contains(&p) && t2.contains(&n) {
        trigger_now(t, s, key, p, Some(n), cx);
    }
}

fn excluded(t: &TriggerDef, world: &World, x: Target) -> bool {
    // "In combat" is not modelled (no hostile AI state is read).
    match x {
        Target::Character(e) => t.disable_if_incapacitated && w::incapacitated(world, e),
        _ => false,
    }
}

fn within(world: &World, a: Target, b: Target, radius: f32) -> bool {
    let (Some(pa), Some(pb)) = (w::position(world, a), w::position(world, b)) else {
        return false;
    };
    let rect_contains = |t: Target, p: [f32; 2]| match t {
        Target::Hull(e) => world
            .get::<crate::sim::water::HullState>(e)
            .is_some_and(|h| {
                let o = crate::sim::effects::target::sub_origin(world, h.sub);
                h.rect.contains([p[0] - o[0], p[1] - o[1]])
            }),
        _ => false,
    };
    if rect_contains(a, pb) || rect_contains(b, pa) {
        return true;
    }
    let d = [pa[0] - pb[0], pa[1] - pb[1]];
    d[0] * d[0] + d[1] * d[1] < radius * radius
}

/// The module test (§7): in a hull of the module, or with a radius within
/// that many px of one.
fn in_module(world: &World, e: Target, module: &str, radius: f32) -> bool {
    let wanted = [module.to_lowercase()];
    if radius <= 0.0 {
        return w::hull_of(world, e).is_some_and(|h| w::hull_in_module(world, h, &wanted));
    }
    let Some(p) = w::position(world, e) else {
        return false;
    };
    // Matches original behaviour: the inflation is in whole px.
    let r = radius.trunc();
    let Some(ew) = world.get_resource::<w::EventWorld>() else {
        return false;
    };
    ew.module_tags
        .iter()
        .filter(|(_, tags)| tags.contains(&wanted[0]))
        .filter_map(|(id, _)| w::entity(world, *id))
        .filter_map(|e| world.get::<crate::sim::water::HullState>(e))
        .any(|h| {
            let o = crate::sim::effects::target::sub_origin(world, h.sub);
            let (x, y) = (o[0] + h.rect.x as f32, o[1] + h.rect.y as f32);
            p[0] >= x - r
                && p[0] <= x + h.rect.w as f32 + r
                && p[1] <= y + r
                && p[1] >= y - h.rect.h as f32 - r
        })
}

fn trigger_update(t: &TriggerDef, s: &mut Trig, key: u32, cx: &mut Cx<'_>) {
    let t1 = cx.targets(&t.target1);
    if t1.is_empty() {
        return;
    }
    let mut pending = Vec::new();
    for &e1 in &t1 {
        if excluded(t, cx.sim.world(), e1) {
            if t.check_all {
                return;
            }
            continue;
        }
        if !t.module_type.is_empty() {
            let inside = in_module(cx.sim.world(), e1, &t.module_type, t.radius);
            if inside != t.outside {
                if !t.check_all {
                    trigger_now(t, s, key, e1, None, cx);
                    return;
                }
                pending.push((e1, None));
            } else if t.check_all {
                return;
            }
            continue;
        }
        let t2 = cx.targets(&t.target2);
        for &e2 in &t2 {
            if e2 == e1 || excluded(t, cx.sim.world(), e2) {
                if e2 != e1 && t.check_all {
                    return;
                }
                continue;
            }
            if t.wait_for_interaction {
                let world = cx.sim.world();
                let player = [e1, e2]
                    .into_iter()
                    .find(|x| matches!(x, Target::Character(c) if w::is_player(world, *c)));
                let Some(Target::Character(player)) = player else {
                    continue;
                };
                let npc = [e1, e2]
                    .into_iter()
                    .find(|x| matches!(x, Target::Character(c) if *c != player));
                if let Some(Target::Character(npc)) = npc {
                    let talk_pending = cx.sh.interactions.iter().any(|i| i.npc == npc && i.talk);
                    if talk_pending {
                        continue;
                    }
                    if !cx
                        .sh
                        .interactions
                        .iter()
                        .any(|i| i.npc == npc && i.owner == key)
                    {
                        cx.sh.interactions.push(super::CampaignInteraction {
                            npc,
                            talk: false,
                            owner: key,
                            priority: 0,
                        });
                    }
                    if !t.allow_multiple {
                        return;
                    }
                    continue;
                }
                let item = [e1, e2].into_iter().find_map(Target::item);
                if let Some(item) = item {
                    // The item offers `Examine` until the trigger ends: that
                    // alone makes campaign-gated items (the notice board)
                    // focusable (`npc-interactions.md` §2.3, §6.6).
                    if !cx
                        .sh
                        .interactions
                        .iter()
                        .any(|i| i.npc == item && i.owner == key)
                    {
                        cx.sh.interactions.push(super::CampaignInteraction {
                            npc: item,
                            talk: false,
                            owner: key,
                            priority: 0,
                        });
                    }
                    let used = cx.sim.world().get::<Interactor>(player).is_some_and(|i| {
                        i.selected == Some(item)
                            || i.secondary == Some(item)
                            || (i.focused_item == Some(item) && i.input.use_key.hit)
                    }) || inventory_items(cx.sim.world(), player, true).contains(&item);
                    if used {
                        trigger_now(t, s, key, e1, Some(e2), cx);
                        return;
                    }
                }
                continue;
            }
            let inside = within(cx.sim.world(), e1, e2, t.radius);
            if inside != t.outside {
                if !t.check_all {
                    trigger_now(t, s, key, e1, Some(e2), cx);
                    return;
                }
                pending.push((e1, Some(e2)));
            } else if t.check_all {
                return;
            }
        }
    }
    if let Some((a, b)) = pending.first().copied() {
        for (x, y) in pending {
            cx.tag(&t.apply1, x);
            if let Some(y) = y {
                cx.tag(&t.apply2, y);
            }
        }
        trigger_now(t, s, key, a, b, cx);
    }
}

// ---------------------------------------------------------------- NPC AI

fn npc_targets(cx: &mut Cx<'_>, tag: &str) -> Vec<Entity> {
    let list = characters(cx, tag);
    let world = cx.sim.world();
    list.into_iter()
        .filter(|&e| {
            !w::removed(world, Target::Character(e))
                && world
                    .get_resource::<crate::sim::ai::HumanAis>()
                    .is_some_and(|h| h.0.contains_key(&e))
        })
        .collect()
}

pub(super) fn with_ai(
    world: &mut World,
    e: Entity,
    f: impl FnOnce(&mut crate::sim::ai::Controller),
) {
    if let Some(mut ais) = world.get_resource_mut::<crate::sim::ai::HumanAis>()
        && let Some(c) = ais.0.get_mut(&e)
    {
        f(c);
    }
}

fn goto_objective(
    c: &mut crate::sim::ai::Controller,
    target: crate::sim::ai::objectives::goto::GoToTarget,
    close: f32,
    priority: f32,
    follow: bool,
    force_walk: bool,
) -> u64 {
    use crate::sim::ai::objective::{Kind, Objective};
    use crate::sim::ai::objectives::goto::GoTo;
    let mut g = GoTo::new(target, close);
    g.repeat = true;
    g.follow = follow;
    g.wait = !follow;
    g.force_walk = force_walk;
    g.priority = Some(priority);
    c.brain.uids += 1;
    let uid = c.brain.uids;
    c.manager
        .add(Objective::new(uid, "goto", Kind::GoTo(Box::new(g))));
    c.manager.wait = 0.0;
    uid
}

fn npc_update(
    kind: &ActionKind,
    affected: &mut Vec<Entity>,
    chosen: &mut Vec<Target>,
    pool: &mut Vec<Target>,
    cx: &mut Cx<'_>,
) -> bool {
    use crate::sim::ai::objective::Kind;
    use crate::sim::ai::objectives::goto::GoToTarget;
    match kind {
        ActionKind::NpcWait {
            npc_tag,
            wait,
            priority,
            ..
        } => {
            let npcs = npc_targets(cx, npc_tag);
            for &e in &npcs {
                if *wait {
                    let target = w::hull_of(cx.sim.world(), Target::Character(e)).unwrap_or(e);
                    let mut uid = 0;
                    with_ai(cx.sim.world_mut(), e, |c| {
                        uid = goto_objective(
                            c,
                            GoToTarget::Entity(target),
                            100.0,
                            *priority,
                            false,
                            false,
                        );
                    });
                    cx.ev.gotos.entry(e).or_default().push(uid);
                } else {
                    let mine = cx.ev.gotos.get(&e).cloned().unwrap_or_default();
                    with_ai(cx.sim.world_mut(), e, |c| {
                        for o in &mut c.manager.objectives {
                            if mine.contains(&o.uid) {
                                o.abandon = true;
                            }
                        }
                    });
                }
            }
            *affected = npcs;
            true
        }
        ActionKind::NpcFollow {
            npc_tag,
            target_tag,
            follow,
            force_walk,
            max_targets,
            priority,
            randomize_target,
            ..
        } => {
            let candidates = cx.targets(target_tag);
            if candidates.is_empty() {
                return false;
            }
            *chosen = if *randomize_target {
                candidates.clone()
            } else {
                vec![candidates[0]]
            };
            let npcs = npc_targets(cx, npc_tag);
            let mut count = 0;
            for &e in &npcs {
                if *follow {
                    let target = if *randomize_target {
                        if pool.is_empty() {
                            let mut keyed: Vec<(f32, Target)> = Vec::new();
                            for t in chosen.iter().copied() {
                                if !w::removed(cx.sim.world(), t) {
                                    let k = range_f32(&mut cx.rng().0, 0.0, 1.0);
                                    keyed.push((k, t));
                                }
                            }
                            keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
                            *pool = keyed.into_iter().map(|(_, t)| t).collect();
                        }
                        if pool.is_empty() {
                            continue;
                        }
                        pool.remove(0)
                    } else {
                        chosen[0]
                    };
                    let Some(te) = target.entity() else { continue };
                    with_ai(cx.sim.world_mut(), e, |c| {
                        goto_objective(
                            c,
                            GoToTarget::Entity(te),
                            100.0,
                            *priority,
                            true,
                            *force_walk,
                        );
                    });
                } else {
                    let targets: Vec<Entity> = chosen.iter().filter_map(|t| t.entity()).collect();
                    with_ai(cx.sim.world_mut(), e, |c| {
                        for o in &mut c.manager.objectives {
                            if let Kind::GoTo(g) = &o.kind
                                && matches!(g.target, GoToTarget::Entity(x) if targets.contains(&x))
                            {
                                o.abandon = true;
                            }
                        }
                    });
                }
                count += 1;
                if *max_targets > -1 && count >= *max_targets {
                    break;
                }
            }
            *affected = npcs;
            true
        }
        ActionKind::NpcOperateItem {
            npc_tag,
            target_tag,
            option,
            require_equip,
            operate,
            max_targets,
            priority,
            ..
        } => {
            let items: Vec<Entity> = cx
                .targets(target_tag)
                .into_iter()
                .filter_map(Target::item)
                .collect();
            let Some(i) = random_index(&mut cx.rng().0, items.len()) else {
                return false;
            };
            let item = items[i];
            *chosen = vec![Target::Item(item)];
            let npcs = npc_targets(cx, npc_tag);
            let mut count = 0;
            for &e in &npcs {
                with_ai(cx.sim.world_mut(), e, |c| {
                    use crate::sim::ai::objective::Objective;
                    use crate::sim::ai::objectives::operate::Operate;
                    if *operate {
                        let mut op = Operate::new(item, option);
                        op.require_equip = *require_equip;
                        c.brain.uids += 1;
                        let mut o = Objective::new(
                            c.brain.uids,
                            "operateitem",
                            Kind::Operate(Box::new(op)),
                        );
                        o.base_priority = *priority;
                        c.manager.add(o);
                        c.manager.wait = 0.0;
                        c.manager
                            .objectives
                            .retain(|o| !matches!(o.kind, Kind::GoTo(_)));
                    } else {
                        for o in &mut c.manager.objectives {
                            if let Kind::Operate(op) = &o.kind
                                && op.item == item
                            {
                                o.abandon = true;
                            }
                        }
                    }
                });
                count += 1;
                if *max_targets > -1 && count >= *max_targets {
                    break;
                }
            }
            *affected = npcs;
            true
        }
        _ => true,
    }
}

fn npc_reset(kind: &ActionKind, affected: &[Entity], chosen: &[Target], cx: &mut Cx<'_>) {
    use crate::sim::ai::objective::Kind;
    use crate::sim::ai::objectives::goto::GoToTarget;
    match kind {
        ActionKind::NpcWait {
            abandon_on_reset: true,
            ..
        } => {
            for &e in affected {
                let mine = cx.ev.gotos.get(&e).cloned().unwrap_or_default();
                with_ai(cx.sim.world_mut(), e, |c| {
                    for o in &mut c.manager.objectives {
                        if mine.contains(&o.uid) {
                            o.abandon = true;
                        }
                    }
                });
            }
        }
        ActionKind::NpcFollow {
            abandon_on_reset: true,
            ..
        } => {
            let targets: Vec<Entity> = chosen.iter().filter_map(|t| t.entity()).collect();
            for &e in affected {
                with_ai(cx.sim.world_mut(), e, |c| {
                    for o in &mut c.manager.objectives {
                        if let Kind::GoTo(g) = &o.kind
                            && matches!(g.target, GoToTarget::Entity(x) if targets.contains(&x))
                        {
                            o.abandon = true;
                        }
                    }
                });
            }
        }
        ActionKind::NpcOperateItem {
            abandon_on_reset: true,
            ..
        } => {
            let items: Vec<Entity> = chosen.iter().filter_map(|t| t.item()).collect();
            for &e in affected {
                with_ai(cx.sim.world_mut(), e, |c| {
                    for o in &mut c.manager.objectives {
                        if let Kind::Operate(op) = &o.kind
                            && items.contains(&op.item)
                        {
                            o.abandon = true;
                        }
                    }
                });
            }
        }
        _ => {}
    }
}

// ------------------------------------------------------------------ checks

/// Evaluates a binary option's condition (§2.4); `None` = undecided.
pub(crate) fn evaluate(def: &ActionDef, check: &Check, key: u32, cx: &mut Cx<'_>) -> Option<bool> {
    Some(match check {
        Check::Affliction {
            identifier,
            target_tag,
            source_character,
            target_limb,
            allow_limb_afflictions,
            min_strength,
        } => check_affliction(
            identifier,
            target_tag,
            source_character,
            target_limb,
            *allow_limb_afflictions,
            *min_strength,
            cx,
        ),
        Check::Conditional {
            target_tag,
            op,
            tag_linked_hulls,
            tag_hull,
            tag_target,
            fail_if_not_found,
            conditionals,
        } => {
            let targets: Vec<Target> = cx
                .targets(target_tag)
                .into_iter()
                .filter(|t| t.effect_target().is_some())
                .collect();
            if targets.is_empty() {
                return Some(!fail_if_not_found);
            }
            let mut any = false;
            for t in targets {
                let ok = conditionals.is_empty()
                    || conditional_match(cx.sim.world(), t, conditionals, *op);
                if ok {
                    any = true;
                    cx.tag(tag_target, t);
                    if matches!(t, Target::Item(_) | Target::Character(_))
                        && let Some(h) = w::hull_of(cx.sim.world(), t)
                    {
                        cx.tag(tag_hull, Target::Hull(h));
                        cx.tag(tag_linked_hulls, Target::Hull(h));
                        let linked = cx
                            .sim
                            .world()
                            .get::<crate::sim::water::HullState>(h)
                            .map(|s| s.linked.clone())
                            .unwrap_or_default();
                        for l in linked {
                            cx.tag(tag_linked_hulls, Target::Hull(l));
                        }
                    }
                }
            }
            any
        }
        Check::Connection {
            item_tag,
            connection,
            connected_item_tag,
            other_connection,
            min_amount,
        } => check_connection(
            item_tag,
            connection,
            connected_item_tag,
            other_connection,
            *min_amount,
            cx,
        ),
        Check::Data {
            identifier,
            condition,
            force_string,
            against_metadata,
            reputation,
        } => {
            let number = reputation.map(|t| campaign::reputation(cx.sim, t, identifier));
            check_data(
                identifier,
                condition,
                *force_string,
                *against_metadata,
                number,
                cx.sh,
            )
        }
        Check::Item(d) => return check_item(d, cx),
        Check::Selected {
            character_tag,
            target_tag,
            item_type,
        } => {
            let Some(c) = characters(cx, character_tag).first().copied() else {
                tracing::error!("CheckSelectedAction: no character \"{character_tag}\"");
                return Some(false);
            };
            let (sel, sec, selc) = cx
                .sim
                .world()
                .get::<Interactor>(c)
                .map_or((None, None, None), |i| {
                    (i.selected, i.secondary, i.selected_character)
                });
            if target_tag.is_empty() {
                match item_type {
                    0 => sel.is_none(),
                    1 => sec.is_none(),
                    _ => sel.is_none() && sec.is_none(),
                }
            } else {
                let targets = cx.targets(target_tag);
                if targets.is_empty() {
                    tracing::error!("CheckSelectedAction: no targets \"{target_tag}\"");
                    return Some(false);
                }
                targets.iter().any(|t| match *t {
                    Target::Character(e) => *item_type == 2 && selc == Some(e),
                    Target::Item(e) => match item_type {
                        0 => sel == Some(e),
                        1 => sec == Some(e),
                        _ => sel == Some(e) || sec == Some(e),
                    },
                    _ => false,
                })
            }
        }
        Check::Order {
            target_tag,
            order,
            option,
            order_target_tag,
            top,
        } => {
            let chars = characters(cx, target_tag);
            if chars.is_empty() {
                tracing::error!("CheckOrderAction: no targets \"{target_tag}\"");
                return Some(false);
            }
            chars.into_iter().any(|e| {
                let Some(id) = w::game_id(cx.sim.world(), e) else {
                    return false;
                };
                let orders = cx.sim.character_orders(id);
                let list: Vec<_> = if *top {
                    orders
                        .into_iter()
                        .filter(|o| !o.is_dismissal() && o.manual_priority >= 1)
                        .take(1)
                        .collect()
                } else {
                    orders
                };
                list.iter().any(|o| {
                    o.identifier().eq_ignore_ascii_case(order)
                        && (option.is_empty() || o.option.eq_ignore_ascii_case(option))
                        && (order_target_tag.is_empty()
                            || o.target_entity()
                                .and_then(|t| w::entity(cx.sim.world(), t))
                                .is_some_and(|t| {
                                    w::item_has_tag(cx.sim.world(), t, order_target_tag)
                                }))
                })
            })
        }
        Check::Objective { kind, identifier } => {
            let objectives = &cx.sh.objectives;
            if identifier.is_empty() {
                objectives
                    .iter()
                    .all(|o| !o.can_be_completed || o.completed)
            } else {
                match objectives
                    .iter()
                    .find(|o| o.id.eq_ignore_ascii_case(identifier))
                {
                    Some(o) => match kind {
                        0 => true,
                        1 => o.completed,
                        _ => !o.completed,
                    },
                    None => *kind == 2,
                }
            }
        }
        Check::HomeHarbor(q) => return campaign::ask(cx, key, q),
        Check::Workstation(p) => residents::works(p, cx),
        Check::Money { amount, target_tag } => {
            let bank = cx.sh.facts.balance;
            let has = |b: i32| b >= *amount;
            match payee(cx, target_tag) {
                Some(Payee::Player(who)) => bank.is_some() && has(cx.sim.purse(who).money),
                Some(_) => bank.is_some_and(has),
                None => false,
            }
        }
        Check::Mission {
            kind,
            identifier,
            tag,
            count,
            state,
        } => cx
            .sh
            .facts
            .check_mission(*kind, identifier, tag, *count, *state),
        Check::Difficulty { min, max } => cx
            .sh
            .facts
            .difficulty
            .is_some_and(|d| *min <= d && d <= *max),
        Check::PurchasedItems {
            sold,
            identifier,
            tag,
            min_count,
        } => cx.sh.facts.check_trade(*sold, identifier, tag, *min_count),
        Check::Fire {
            submarine_type,
            connected: _,
            min_size,
        } => {
            let fires = cx.sim.fires();
            let world = cx.sim.world();
            let mut sums = vec![0.0f32; w::submarine_count(world)];
            for f in fires.iter().filter(|f| !f.fake) {
                if let Some(s) = w::entity(world, f.hull)
                    .and_then(|h| world.get::<crate::sim::water::HullState>(h))
                    .map(|h| h.sub)
                    && let Some(x) = sums.get_mut(s)
                {
                    *x += f.size[0];
                }
            }
            sums.iter().enumerate().any(|(s, sum)| {
                w::submarine_type(world, s).is_some_and(|t| t.eq_ignore_ascii_case(submarine_type))
                    && *sum >= *min_size
            })
        }
        Check::CountTargets(d) => count_targets(d, cx),
        Check::Skill {
            skill,
            level,
            probability_based,
            target_tag,
        } => {
            use abyssal_content::status_effects::ConditionalEnv;
            let chars = characters(cx, target_tag);
            let mut ok = false;
            for e in chars {
                let s = WorldEnv {
                    world: cx.sim.world(),
                }
                .skill_level(crate::sim::effects::Target::Character(e), skill);
                if *probability_based {
                    let u = cx.rng().0.next_double() as f32;
                    if s / level > u {
                        ok = true;
                        break;
                    }
                } else if s >= *level {
                    ok = true;
                    break;
                }
            }
            ok
        }
        Check::Rng { chance } => cx.rng().0.next_double() <= f64::from(*chance),
        Check::Visibility(v) => check_visibility(v, cx),
        Check::TraitorState { state } => cx.ev.state == *state,
        Check::TraitorVote { target_tag } => {
            let accused = cx.sh.accused.map(Target::Character);
            accused.is_some_and(|a| cx.targets(target_tag).contains(&a))
        }
        Check::Unsupported => {
            cx.sh.report_unsupported(&def.name);
            false
        }
    })
}

/// `CheckVisibilityAction` (§9.20): somebody sees a target, through glass
/// too.
fn check_visibility(v: &VisibilityDef, cx: &mut Cx<'_>) -> bool {
    use crate::sim::ai::rays;
    let excluded = if v.excluded_tag.is_empty() {
        Vec::new()
    } else {
        cx.targets(&v.excluded_tag)
    };
    let targets = cx.targets(&v.target_tag);
    let seers = cx.targets(&v.entity_tag);
    let seen = {
        let world = cx.sim.world();
        let place = |t: &Target| {
            let e = t.character().or(t.item())?;
            Some((
                e,
                crate::sim::ai::conduct::position(world, e)?,
                crate::sim::ai::conduct::sub_of(world, e),
            ))
        };
        seers
            .into_iter()
            .filter(|s| !excluded.contains(s))
            .find_map(|s| {
                let (seer, from, sub) = place(&s)?;
                let target = targets.iter().copied().find(|t| {
                    let Some((e, to, to_sub)) = place(t) else {
                        return false;
                    };
                    if (!v.allow_same && s == *t)
                        || (from[0] - to[0]).hypot(from[1] - to[1]) > v.max_distance
                    {
                        return false;
                    }
                    // The character has to look that way.
                    if v.check_facing
                        && let Some(rd) = world.get::<crate::sim::characters::Ragdoll>(seer)
                        && (to[0] - from[0]) * rd.dir <= 0.0
                    {
                        return false;
                    }
                    if t.character().is_some() {
                        match s.character() {
                            Some(c) => rays::sees_character(world, c, e, true),
                            None => rays::character_seen_from(world, (from, sub), e, true),
                        }
                    } else {
                        let id = crate::sim::ai::items::id_of(world, e);
                        rays::clear(world, (from, sub), (to, to_sub), id)
                    }
                })?;
                Some((s, target))
            })
    };
    let Some((entity, target)) = seen else {
        return false;
    };
    cx.tag(&v.apply_to_entity, entity);
    cx.tag(&v.apply_to_target, target);
    true
}

fn conditional_match(
    world: &World,
    t: Target,
    list: &[abyssal_content::status_effects::Comparison],
    op: LogicOp,
) -> bool {
    let env = WorldEnv { world };
    let Some(et) = t.effect_target() else {
        return false;
    };
    match t {
        Target::Item(e) => {
            let one = |c: &abyssal_content::status_effects::Comparison| {
                if !c.target_item_component.is_empty()
                    && !item_has_component(world, e, &c.target_item_component)
                {
                    return false;
                }
                item_matches(&env, et, c)
            };
            match op {
                LogicOp::And => list.iter().all(one),
                LogicOp::Or => list.iter().any(one),
            }
        }
        _ => check_conditionals(&env, Some(et), list, op),
    }
}

/// Whether an item has a component of a class name (case-sensitive).
fn item_has_component(world: &World, e: Entity, name: &str) -> bool {
    let mut objs = Vec::new();
    crate::sim::effects::target::property_objects(world, e, &mut objs);
    objs.into_iter().any(|o| match o {
        crate::sim::effects::Target::Component(e, k) => {
            crate::sim::effects::target::component_name(world, e, k).is_some_and(|n| n == name)
        }
        _ => false,
    })
}

fn passes_strength(s: f32, min: f32) -> bool {
    if min <= 0.0 { s > min } else { s >= min }
}

fn check_affliction(
    identifier: &str,
    target_tag: &str,
    source: &str,
    limb: &str,
    allow_limb: bool,
    min: f32,
    cx: &mut Cx<'_>,
) -> bool {
    if identifier.is_empty() || target_tag.is_empty() {
        return false;
    }
    let chars = characters(cx, target_tag);
    let sources: Vec<Entity> = if source.is_empty() {
        Vec::new()
    } else {
        characters(cx, source)
    };
    let world = cx.sim.world();
    let Some(reg) = world.get_resource::<crate::sim::characters::health::AfflictionRegistry>()
    else {
        return false;
    };
    for e in chars {
        let Some(id) = w::game_id(world, e) else {
            continue;
        };
        let Some(h) = cx.sim.character_health(id) else {
            continue;
        };
        if limb == "none" {
            let mut sum = 0.0;
            for (a, l) in h.afflictions() {
                let p = &reg.0.prefabs[a.prefab];
                if p.identifier.eq_ignore_ascii_case(identifier)
                    && a.strength >= p.activation_threshold
                    && (allow_limb || l.is_none())
                {
                    sum += a.strength;
                }
            }
            if passes_strength(sum, min) {
                return true;
            }
        }
        for (a, l) in h.afflictions() {
            let p = &reg.0.prefabs[a.prefab];
            if p.limb_specific {
                let Some(li) = l else { continue };
                let ok = world.get::<crate::sim::Ragdoll>(e).is_some_and(|rd| {
                    rd.params
                        .limbs
                        .iter()
                        .find(|x| usize::try_from(x.health_index).ok() == Some(li))
                        .and_then(|x| rd.limbs.iter().find(|r| x.id >= 0 && r.id == x.id as usize))
                        .is_some_and(|r| format!("{:?}", r.limb_type).eq_ignore_ascii_case(limb))
                });
                if !ok {
                    continue;
                }
            }
            if !sources.is_empty()
                && !a
                    .source
                    .and_then(|s| w::entity(world, s))
                    .is_some_and(|s| sources.contains(&s))
            {
                continue;
            }
            if passes_strength(a.strength, min) && p.identifier.eq_ignore_ascii_case(identifier) {
                return true;
            }
        }
    }
    false
}

fn check_connection(
    item_tag: &str,
    connection: &str,
    connected_tag: &str,
    other: &str,
    min: i32,
    cx: &mut Cx<'_>,
) -> bool {
    let items: Vec<Entity> = cx
        .targets(item_tag)
        .into_iter()
        .filter_map(Target::item)
        .collect();
    let connected: Vec<Entity> = if connected_tag.is_empty() {
        Vec::new()
    } else {
        cx.targets(connected_tag)
            .into_iter()
            .filter_map(Target::item)
            .collect()
    };
    let mut counter = 0;
    for e in items {
        let Some(id) = w::game_id(cx.sim.world(), e) else {
            continue;
        };
        let Some(panel) = cx.sim.panel_view(id) else {
            continue;
        };
        for c in panel
            .connections
            .iter()
            .filter(|c| c.name.eq_ignore_ascii_case(connection))
        {
            if connected_tag.is_empty() && other.is_empty() {
                counter += c.wires.len() as i32;
                if counter >= min {
                    return true;
                }
                continue;
            }
            for wire in &c.wires {
                let Some((far_item, far_index)) = wire.far else {
                    continue;
                };
                if !connected_tag.is_empty() {
                    let name_ok = cx
                        .sim
                        .panel_view(far_item)
                        .and_then(|p| p.connections.get(far_index).map(|x| x.name.clone()))
                        .is_some_and(|n| n.eq_ignore_ascii_case(other));
                    let item_ok =
                        w::entity(cx.sim.world(), far_item).is_some_and(|x| connected.contains(&x));
                    if !(name_ok && item_ok) {
                        continue;
                    }
                }
                counter += 1;
                if counter >= min {
                    return true;
                }
            }
        }
    }
    false
}

fn split_condition(condition: &str) -> (&'static str, String) {
    if let Some((word, rest)) = condition.split_once(' ') {
        let op = match word.to_ascii_lowercase().as_str() {
            "e" | "eq" | "equals" => Some("eq"),
            "ne" | "neq" | "notequals" | "!" | "!e" | "!eq" | "!equals" => Some("ne"),
            "gt" | "greaterthan" => Some("gt"),
            "lt" | "lessthan" => Some("lt"),
            "gte" | "gteq" | "greaterthanequals" => Some("gte"),
            "lte" | "lteq" | "lessthanequals" => Some("lte"),
            _ => None,
        };
        if let Some(op) = op {
            return (op, rest.to_owned());
        }
    }
    ("eq", condition.to_owned())
}

fn compare_float(op: &str, a: f32, b: f32) -> bool {
    match op {
        "eq" => abyssal_content::status_effects::nearly_equal(a, b),
        "ne" => !abyssal_content::status_effects::nearly_equal(a, b),
        "gt" => a > b,
        "lt" => a < b,
        "gte" => a >= b,
        _ => a <= b,
    }
}

/// `CheckDataAction` (§9.4).
pub(super) fn check_data(
    key: &str,
    condition: &str,
    force_string: bool,
    against: bool,
    reputation: Option<f32>,
    sh: &Shared,
) -> bool {
    if !sh.campaign {
        return false;
    }
    let (op, value) = split_condition(condition);
    if against {
        let (a, b) = (sh.meta(key), sh.meta(&value));
        return match (a, b) {
            (None, None) => op == "eq",
            (None, _) | (_, None) => op == "ne",
            (Some(a), Some(b)) => match (a, b, force_string) {
                (MetaValue::Bool(x), MetaValue::Bool(y), false) => match op {
                    "eq" => x == y,
                    "ne" => x != y,
                    _ => false,
                },
                (MetaValue::Float(x), MetaValue::Float(y), false) => compare_float(op, *x, *y),
                (MetaValue::Str(x), MetaValue::Str(y), _) => match op {
                    "eq" => x.eq_ignore_ascii_case(y),
                    "ne" => !x.eq_ignore_ascii_case(y),
                    _ => false,
                },
                _ => false,
            },
        };
    }
    if !force_string {
        if let Ok(b) = abyssal_xml::values::parse_bool(&value) {
            let stored = match sh.meta(key) {
                _ if reputation.is_some() => {
                    tracing::error!("CheckReputationAction: a reputation is not a bool");
                    false
                }
                None => false,
                Some(MetaValue::Bool(x)) => *x,
                Some(_) => {
                    tracing::error!("CheckDataAction \"{key}\": the stored value is not a bool");
                    false
                }
            };
            return match op {
                "eq" => stored == b,
                "ne" => stored != b,
                _ => false,
            };
        }
        if let Ok(f) = abyssal_xml::values::parse_f32(&value) {
            let stored = match sh.meta(key) {
                _ if reputation.is_some() => reputation.unwrap_or(0.0),
                None => 0.0,
                Some(MetaValue::Float(x)) => *x,
                Some(_) => {
                    tracing::error!("CheckDataAction \"{key}\": the stored value is not a float");
                    0.0
                }
            };
            return compare_float(op, stored, f);
        }
    }
    let stored = match sh.meta(key) {
        None => String::new(),
        Some(MetaValue::Str(s)) => s.clone(),
        Some(_) => {
            tracing::error!("CheckDataAction \"{key}\": the stored value is not a string");
            String::new()
        }
    };
    match op {
        "eq" => stored.eq_ignore_ascii_case(&value),
        "ne" => !stored.eq_ignore_ascii_case(&value),
        _ => false,
    }
}

/// `CheckItemAction` (§9.9).
fn check_item(d: &CheckItemDef, cx: &mut Cx<'_>) -> Option<bool> {
    let mut targets = cx.targets(&d.target_tag);
    if !d.hull_tag.is_empty() {
        let hulls = cx.targets(&d.hull_tag);
        let world = cx.sim.world();
        targets.retain(|t| {
            matches!(t, Target::Item(_) | Target::Character(_))
                && w::hull_of(world, *t).is_some_and(|h| hulls.contains(&Target::Hull(h)))
        });
    }
    if targets.is_empty() {
        return if d.conditionals.is_empty() {
            None
        } else {
            Some(false)
        };
    }
    let initial = cx.ev.targets.initial_count(&d.target_tag);
    let mut tag_targets: Vec<Target> = Vec::new();
    for t in &d.tags {
        tag_targets.extend(cx.targets(t));
    }
    let enough = |matched: usize, total: usize| match d.percentage {
        Some(p) => {
            let total = if d.compare_to_initial { initial } else { total };
            100.0 * matched as f32 / total as f32 >= p
        }
        None => matched as i32 >= d.amount,
    };
    let world = cx.sim.world();
    let item_ok = |e: Entity, character: Option<Entity>| -> bool {
        let env = WorldEnv { world };
        if !d
            .conditionals
            .iter()
            .all(|c| item_matches(&env, crate::sim::effects::Target::Item(e), c))
        {
            return false;
        }
        if d.require_equipped || d.require_worn {
            let Some(c) = character else { return false };
            return equipped(world, c, e);
        }
        true
    };
    let wanted = |e: Entity| {
        d.tags.iter().any(|t| w::item_has_tag(world, e, t))
            || w::item_identifier(world, e)
                .is_some_and(|i| d.identifiers.iter().any(|x| x.eq_ignore_ascii_case(&i)))
    };
    // Phase 1: the targets are the items.
    if targets.len() as i32 >= d.amount {
        let any_list = d.tags.is_empty() && d.identifiers.is_empty() && !d.conditionals.is_empty();
        let collected: Vec<Entity> = targets
            .iter()
            .filter_map(|t| t.item())
            .filter(|&e| any_list || wanted(e))
            .filter(|&e| item_ok(e, None))
            .collect();
        if enough(collected.len(), targets.len())
            && !(d.percentage.is_none() && collected.is_empty() && d.amount > 0)
        {
            for e in collected {
                cx.tag(&d.tag_item, Target::Item(e));
            }
            return Some(true);
        }
    }
    // Phase 2: the targets hold the items. Event tags named in ItemTags
    // count too.
    let world = cx.sim.world();
    for t in targets {
        let (found, character) = match t {
            Target::Character(c) => (inventory_items(world, c, d.recursive), Some(c)),
            Target::Item(e) => (
                contained_items(world, e, d.container_index, d.recursive),
                None,
            ),
            _ => continue,
        };
        let found: Vec<Entity> = found
            .into_iter()
            .filter(|&e| wanted(e) || tag_targets.contains(&Target::Item(e)))
            .collect();
        let matched: Vec<Entity> = found
            .iter()
            .copied()
            .filter(|&e| item_ok(e, character))
            .collect();
        if enough(matched.len(), found.len())
            && (d.percentage.is_some() || !matched.is_empty() || d.amount <= 0)
        {
            for e in matched {
                cx.tag(&d.tag_item, Target::Item(e));
            }
            cx.tag(&d.tag_target, t);
            return Some(true);
        }
    }
    Some(false)
}

/// The item sits in one of the character's non-`Any` slots.
fn equipped(world: &World, c: Entity, item: Entity) -> bool {
    let (Some(store), Some(cid), Some(iid)) = (
        world.get_resource::<crate::sim::inventory::Inventories>(),
        w::game_id(world, c),
        w::game_id(world, item),
    ) else {
        return false;
    };
    let Some(inv) = store.character_inventory(cid).and_then(|i| store.get(i)) else {
        return false;
    };
    inv.find_all(iid).into_iter().any(|slot| {
        inv.slot_type(slot)
            .is_some_and(|t| t != abyssal_content::prefabs::inventory::slot::ANY)
    })
}

/// `CountTargetsAction` (§9.21).
fn count_targets(d: &CountTargetsDef, cx: &mut Cx<'_>) -> bool {
    let mut targets = cx.targets(&d.target_tag);
    if !d.second_tag.is_empty() {
        let second = cx.targets(&d.second_tag);
        targets.retain(|t| second.contains(t));
    }
    if !d.hull_tag.is_empty() {
        let hulls = cx.targets(&d.hull_tag);
        let world = cx.sim.world();
        targets.retain(|t| {
            matches!(t, Target::Item(_) | Target::Character(_))
                && w::hull_of(world, *t).is_some_and(|h| hulls.contains(&Target::Hull(h)))
        });
    }
    if !d.conditionals.is_empty() {
        let world = cx.sim.world();
        let env = WorldEnv { world };
        targets.retain(|t| {
            let et = t.effect_target();
            d.conditionals.iter().any(|c| matches(&env, c, et))
        });
    }
    let count = targets.len() as i32;
    if d.compare_to.is_empty() {
        !((d.min > -1 && count < d.min) || (d.max > -1 && count > d.max))
    } else {
        let compare = cx.targets(&d.compare_to).len();
        if compare == 0 {
            return false;
        }
        let pct = 100.0 * count as f32 / compare as f32;
        !((d.min_percentage > -1.0 && pct < d.min_percentage)
            || (d.max_percentage > -1.0 && pct > d.max_percentage))
    }
}

/// Whose money an action with this target tag is about: alone always the bank's (§9.12, §10.11), in a
/// multiplayer campaign that of the first player among the targets. `None`: there is none.
fn payee(cx: &mut Cx<'_>, tag: &str) -> Option<Payee> {
    if tag.is_empty() || !cx.sh.serves {
        return Some(Payee::Bank);
    }
    let players = crate::sim::net::players::players(cx.sim.world());
    let found = cx.targets(tag).into_iter().find_map(|t| match t {
        Target::Character(e) if players.contains(&e) => Some(e),
        _ => None,
    })?;
    let id = cx.sim.world().get::<crate::sim::GameId>(found)?;
    Some(Payee::Player(id.0))
}
