// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Attacks, creatures that hang on to something, what bots do, the crew and permanent stats
//! between the simulation and the wire, both ways.
//!
//! Rules: `docs/specs/net-client-simulation.md` ("Characters"), `docs/specs/net-entity-events.md`
//! §5.1.

use abyssal_content::jobs::Team;
use abyssal_content::orders::OrderPrefabs;
use abyssal_content::prefabs::recipes::identifier_hash;
use abyssal_content::talents::stats::SavedStat;
use abyssal_sim::sim::ai::ObjectiveView;
use abyssal_sim::sim::ai::enemy::told::{NetAttack, NetLatch};
use abyssal_sim::{EntityId, Simulation};

use super::people::{team_number, team_of_number};
use crate::bitstream::{BitReader, BitWriter};
use crate::character_events::{
    AttackState, BotObjective, CharacterEvent, ItemTeamChange, Latch, ObjectiveState, PermanentStat,
};

/// "No limb" on the wire.
const NO_LIMB: u8 = u8::MAX;
/// "No wall of the level".
const NO_WALL: i32 = -1;

fn id_of(number: u16) -> Option<EntityId> {
    (number != 0).then_some(EntityId(number))
}

/// Whether clients take a character into the crew as soon as it appears: a living person of the
/// player's team.
#[must_use]
pub fn joins_crew(sim: &Simulation, id: EntityId) -> bool {
    let duel = sim.duel().is_some();
    let human = |c: &abyssal_sim::sim::net::spawns::NetCharacter| {
        let plays = c.team == Team::Team1 || duel && c.team == Team::Team2;
        c.info.is_some() && plays && c.species.eq_ignore_ascii_case("human")
    };
    sim.net_character(id).as_ref().is_some_and(human)
        && sim.character_health(id).is_some_and(|h| !h.dead)
}

/// An attack that begins or hits.
#[must_use]
pub fn attack_event(attack: &NetAttack) -> CharacterEvent {
    let limb = |l: Option<usize>| l.and_then(|l| u8::try_from(l).ok()).unwrap_or(NO_LIMB);
    let state = AttackState {
        limb: limb(Some(attack.limb)),
        target: attack.target.map_or(0, |t| t.0),
        target_limb: limb(attack.target_limb),
        position: attack.position,
    };
    if attack.hits {
        CharacterEvent::ExecuteAttack(state)
    } else {
        CharacterEvent::SetAttackTarget(state)
    }
}

fn attack_of(character: EntityId, state: &AttackState, hits: bool) -> Option<NetAttack> {
    let limb = |l: u8| (l != NO_LIMB).then_some(usize::from(l));
    Some(NetAttack {
        character,
        limb: limb(state.limb)?,
        target: id_of(state.target),
        target_limb: limb(state.target_limb),
        position: state.position,
        hits,
    })
}

/// What a creature hangs on to.
#[must_use]
pub fn latch_event(latch: Option<&NetLatch>) -> CharacterEvent {
    CharacterEvent::Latch(latch.map(|l| Latch {
        position: l.position,
        normal: l.normal,
        attach_position: l.point,
        level_wall: NO_WALL,
        target: l.target.map_or(0, |t| t.0),
    }))
}

/// What a bot does. An order goes by the number of its prefab and the place of its option.
#[must_use]
pub fn objective_event(orders: &OrderPrefabs, doing: Option<&ObjectiveView>) -> CharacterEvent {
    let Some(o) = doing.filter(|o| !o.identifier.is_empty()) else {
        return CharacterEvent::Objective(BotObjective::Objective(None));
    };
    if !o.is_order {
        return CharacterEvent::Objective(BotObjective::Objective(Some(ObjectiveState {
            identifier: o.identifier.clone(),
            option: o.option.clone(),
            target: o.item.map_or(0, |i| i.0),
        })));
    }
    let mut w = BitWriter::new();
    w.write_u32(identifier_hash(&o.identifier));
    if let Some(p) = orders.get(&o.identifier).filter(|p| p.has_options()) {
        let mut all = p.options.iter().chain(&p.hidden_options);
        let count = i32::try_from(p.options.len() + p.hidden_options.len()).unwrap_or(0);
        let place = all.position(|x| x.eq_ignore_ascii_case(&o.option));
        let place = place.and_then(|i| i32::try_from(i).ok()).unwrap_or(-1);
        w.write_ranged_i32(place, -1, count);
    }
    CharacterEvent::Objective(BotObjective::Order(Some(w.finish())))
}

fn objective_of(orders: &OrderPrefabs, told: &BotObjective) -> Option<ObjectiveView> {
    match told {
        BotObjective::Objective(Some(o)) => Some(ObjectiveView {
            identifier: o.identifier.clone(),
            option: o.option.clone(),
            is_order: false,
            item: id_of(o.target),
            priority: 0.0,
        }),
        BotObjective::Order(Some(bytes)) => {
            let mut r = BitReader::new(bytes);
            let number = r.read_u32().ok()?;
            let mut all = orders.orders.iter();
            let prefab = all.find(|p| identifier_hash(&p.identifier) == number)?;
            let mut option = String::new();
            if prefab.has_options() {
                let options = || prefab.options.iter().chain(&prefab.hidden_options);
                let count = i32::try_from(options().count()).unwrap_or(0);
                let place = r.read_ranged_i32(-1, count).ok()?;
                let named = usize::try_from(place).ok().and_then(|i| options().nth(i));
                option = named.cloned().unwrap_or_default();
            }
            Some(ObjectiveView {
                identifier: prefab.identifier.clone(),
                option,
                is_order: true,
                item: None,
                priority: 0.0,
            })
        }
        _ => None,
    }
}

/// Somebody joins or leaves the crew, with their belongings.
#[must_use]
pub fn crew_event(joined: bool, team: Team, items: &[EntityId]) -> CharacterEvent {
    let change = ItemTeamChange {
        team: team_number(team),
        items: items.iter().map(|i| i.0).collect(),
    };
    if joined {
        CharacterEvent::AddToCrew(change)
    } else {
        CharacterEvent::RemoveFromCrew(change)
    }
}

/// The permanent stats of a kind.
#[must_use]
pub fn stats_event(kind: u8, values: &[SavedStat]) -> CharacterEvent {
    let value = |v: &SavedStat| PermanentStat {
        identifier: v.identifier.clone(),
        value: v.value,
        remove_on_death: v.remove_on_death,
    };
    CharacterEvent::PermanentStats {
        stat: kind,
        values: values.iter().map(value).collect(),
    }
}

/// Carries out what the server tells of a character; false if that is none of the events here.
pub fn apply_character(sim: &mut Simulation, id: EntityId, event: &CharacterEvent) -> bool {
    match event {
        CharacterEvent::SetAttackTarget(a) | CharacterEvent::ExecuteAttack(a) => {
            let hits = matches!(event, CharacterEvent::ExecuteAttack(_));
            if let Some(attack) = attack_of(id, a, hits) {
                sim.as_told(|sim| sim.net_attack(&attack));
            }
        }
        CharacterEvent::Latch(latch) => {
            let latch = latch.as_ref().map(|l| NetLatch {
                position: l.position,
                normal: l.normal,
                point: l.attach_position,
                target: id_of(l.target),
            });
            sim.net_set_latch(id, latch.as_ref());
        }
        CharacterEvent::Objective(told) => {
            let doing = objective_of(&sim.order_prefabs(), told);
            sim.net_set_objective(id, doing);
        }
        CharacterEvent::AddToCrew(change) | CharacterEvent::RemoveFromCrew(change) => {
            let joined = matches!(event, CharacterEvent::AddToCrew(_));
            if joined {
                sim.add_to_crew(id);
            } else {
                sim.remove_from_crew(id, true, true);
            }
            let items: Vec<EntityId> = change.items.iter().map(|&i| EntityId(i)).collect();
            sim.net_change_item_team(&items, team_of_number(change.team), joined);
        }
        CharacterEvent::PermanentStats { stat, values } => {
            let values = values.iter().map(|v| SavedStat {
                identifier: v.identifier.clone(),
                value: v.value,
                remove_on_death: v.remove_on_death,
            });
            sim.net_set_permanent_stats(id, *stat, values.collect());
        }
        _ => return false,
    }
    true
}
