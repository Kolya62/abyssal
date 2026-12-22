// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! What one bot can see of another bot's objectives: the crew cooperation
//! rules of `ai-objectives.md` (leak taken, enough fixers, repaired or
//! operated by another) read these summaries, taken before each decision.

use bevy_ecs::prelude::Entity;

use super::manager::Manager;
use super::objective::{Kind, Objective, Tag};
use super::objectives::goto::GoToTarget;
use super::objectives::loops::LoopTag;

/// A bot's objective facts for other bots.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    /// The bot.
    pub e: Entity,
    /// Its current objective's tag.
    pub current: Option<Tag>,
    /// The current objective is one of its orders.
    pub current_is_order: bool,
    /// Current priority.
    pub priority: f32,
    /// Target gap of its first active fix-leak objective.
    pub fix_leak_gap: Option<Entity>,
    /// Item of the first child of its current repair-items loop.
    pub repair_item: Option<Entity>,
    /// Items of the operate objectives it gave itself (not its orders).
    pub operate_items: Vec<Entity>,
    /// The item the current objective operates (if it is an operate
    /// objective).
    pub current_operate: Option<Entity>,
    /// The current order operates this item.
    pub order_operate: Option<Entity>,
    /// Operate target (gap) of its active objective.
    pub active_operate_target: Option<Entity>,
    /// The character one of its orders tells it to follow.
    pub follows: Option<Entity>,
    /// The loops it has (objectives and orders).
    pub loops: Vec<LoopTag>,
    /// The bot is a player-controlled character right now.
    pub controlled: bool,
    /// It fights, flees or treats somebody (rescuers leave it alone).
    pub hands_full: bool,
    /// It has the order to rescue.
    pub rescues: bool,
    /// The item it takes apart.
    pub scraps: Option<Entity>,
    /// The character it searches or fights.
    pub after: Option<Entity>,
    /// Standing still: idle with its stand-still timer running, or a
    /// go-to that is done following (`ai-human.md` §13.5 step 2).
    pub standing_still: bool,
}

impl Summary {
    /// Builds the summary of a manager.
    pub fn of(e: Entity, m: &Manager, controlled: bool) -> Self {
        let current = m.current_objective();
        let operate_items = m
            .objectives
            .iter()
            .filter_map(|o| match &o.kind {
                Kind::Operate(op) => Some(op.item),
                _ => None,
            })
            .collect();
        let loops = m
            .objectives
            .iter()
            .chain(m.orders.iter().map(|(_, o)| o))
            .filter_map(|o| match &o.kind {
                Kind::Loop(l) => Some(l.tag()),
                _ => None,
            })
            .collect();
        let active = current.map(Objective::active);
        let fix_leak_gap = current.and_then(|c| {
            let mut chain = Vec::new();
            c.walk(&mut chain);
            chain.into_iter().find_map(|o| match &o.kind {
                Kind::FixLeak(f) => Some(f.gap),
                _ => None,
            })
        });
        let repair_item = current.and_then(|c| match &c.kind {
            Kind::Loop(l) if l.tag() == LoopTag::Repair => {
                c.subs.first().and_then(|s| match &s.kind {
                    Kind::RepairItem(r) => Some(r.item),
                    _ => None,
                })
            }
            _ => None,
        });
        let op = |o: Option<&Objective>| {
            o.and_then(|o| match &o.kind {
                Kind::Operate(op) => Some(op.item),
                _ => None,
            })
        };
        Self {
            e,
            current: current.map(Objective::tag),
            current_is_order: current.is_some_and(|c| c.is_order),
            priority: current.map_or(0.0, Objective::current_priority),
            fix_leak_gap,
            repair_item,
            operate_items,
            current_operate: op(current),
            order_operate: op(m.current_order_objective()),
            active_operate_target: active.and_then(|a| match &a.kind {
                Kind::Operate(op) => op.target,
                _ => None,
            }),
            follows: m.orders.iter().find_map(|(_, o)| match &o.kind {
                Kind::GoTo(g) if g.follow => match g.target {
                    GoToTarget::Entity(e) => Some(e),
                    GoToTarget::World(_) => None,
                },
                _ => None,
            }),
            loops,
            controlled,
            hands_full: current.is_some_and(|c| {
                c.any_active(&|o| {
                    matches!(
                        o.kind,
                        Kind::Combat(_) | Kind::FindSafety(_) | Kind::Rescue(_)
                    )
                })
            }),
            rescues: m.orders.iter().any(|(o, _)| o.identifier() == "rescue"),
            scraps: active_of(current, |k| match k {
                Kind::Scrap(s) => Some(s.item),
                _ => None,
            }),
            after: active_of(current, |k| match k {
                Kind::Search(s) => Some(s.target),
                Kind::Combat(c) => Some(c.enemy),
                _ => None,
            }),
            standing_still: current.is_some_and(|c| match &c.kind {
                Kind::Idle(i) => i.stand > 0.0,
                Kind::GoTo(g) => g.done_following,
                _ => false,
            }),
        }
    }

    /// The current objective is a loop of this kind.
    pub fn current_is(&self, tag: LoopTag) -> bool {
        self.current == Some(Tag::Loop(tag))
    }
}

/// The first answer of the active chain.
fn active_of(current: Option<&Objective>, f: impl Fn(&Kind) -> Option<Entity>) -> Option<Entity> {
    let mut at = current;
    while let Some(o) = at {
        if let Some(e) = f(&o.kind) {
            return Some(e);
        }
        at = o.subs.first();
    }
    None
}
