// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! `CombatAction`: an event makes its NPCs fight (or flee from) the nearest
//! tagged enemy and says how others react to it.
//! Rules: `docs/specs/event-actions.md` §10.3; the reactions are in
//! `crate::sim::ai::reactions` (`ai-human.md` §6.5.1 steps 5–7).

use abyssal_content::events::actions::{CombatDef, CombatMode};

use super::actions::{characters, with_ai};
use super::runner::Cx;
use super::targets::Target;
use super::world as w;
use crate::sim::ai::conduct::{self, EventCombat};
use crate::sim::ai::objective::{Kind, Objective};
use crate::sim::ai::objectives::combat::{Combat, Mode};

fn mode(m: CombatMode) -> Option<Mode> {
    Some(match m {
        CombatMode::Defensive => Mode::Defensive,
        CombatMode::Offensive => Mode::Offensive,
        CombatMode::Arrest => Mode::Arrest,
        CombatMode::Retreat => Mode::Retreat,
        CombatMode::None => return None,
    })
}

/// Abandons the running objectives of a kind: the current one and what it
/// has started.
fn abandon(o: &mut Objective, which: fn(&Kind) -> bool) {
    o.abandon |= which(&o.kind);
    for s in &mut o.subs {
        abandon(s, which);
    }
}

/// The action's run.
pub(super) fn start(def: &CombatDef, cx: &mut Cx<'_>) {
    let enemies = characters(cx, &def.enemy_tag);
    for npc in characters(cx, &def.npc_tag) {
        let world = cx.sim.world();
        if w::removed(world, Target::Character(npc)) || !crate::sim::npcs::has_human_ai(world, npc)
        {
            continue;
        }
        let Some(at) = w::position(world, Target::Character(npc)) else {
            continue;
        };
        let distance = |e: bevy_ecs::prelude::Entity| {
            w::position(world, Target::Character(e))
                .map(|p| (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2))
        };
        // The nearest one; the first of equals.
        let mut nearest = None;
        for &e in &enemies {
            if let Some(d) = distance(e)
                && nearest.is_none_or(|(n, _)| d < n)
            {
                nearest = Some((d, e));
            }
        }
        let Some((_, enemy)) = nearest else { continue };
        let world = cx.sim.world_mut();
        conduct::set_event_combat(
            world,
            npc,
            EventCombat {
                instigator: def.instigator,
                guard_reaction: mode(def.guard_reaction),
                witness_reaction: mode(def.witness_reaction),
            },
        );
        // A fight without a mode does nothing (only a debug check in the
        // original).
        let Some(mode) = mode(def.mode) else { continue };
        with_ai(world, npc, |c| {
            if let Some(o) = c.manager.current_mut() {
                abandon(o, |k| matches!(k, Kind::GoTo(_)));
            }
            let mut combat = Combat::new(enemy, mode);
            combat.cooldown = def.cooldown;
            c.brain.uids += 1;
            // Replaces the combat objective there is (one per bot).
            c.manager.add(Objective::new(
                c.brain.uids,
                "combat",
                Kind::Combat(Box::new(combat)),
            ));
            c.brain.sort_timer = 0.0;
        });
    }
}

/// The action's reset: the running fights end; the behaviour stays.
pub(super) fn reset(def: &CombatDef, cx: &mut Cx<'_>) {
    if !def.abandon_on_reset {
        return;
    }
    for npc in characters(cx, &def.npc_tag) {
        with_ai(cx.sim.world_mut(), npc, |c| {
            if let Some(o) = c.manager.current_mut() {
                abandon(o, |k| matches!(k, Kind::Combat(_)));
            }
        });
    }
}
