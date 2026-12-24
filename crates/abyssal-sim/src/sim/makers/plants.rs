// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Plants of an outpost: they bear as much as they have grown, and grow on
//! while nobody is there.
//!
//! Rules: `docs/specs/home-harbor/04-makers.md` §3.

use abyssal_content::home_harbor::makers::Work;
use bevy_ecs::prelude::{Entity, World};

use super::{Book, Maker, Makers};
use crate::sim::components::SubIndex;
use crate::sim::gardening::Plant;

/// Seconds in a world step.
const WORLD_STEP: f32 = 600.0;

/// What a plant remembers.
#[derive(Debug, Clone, Default)]
pub(super) struct Growing {
    /// The world step it was saved in; none: it was not growing.
    saved: Option<i32>,
    /// It has grown for the time nobody was there.
    caught_up: bool,
}

impl Growing {
    pub fn new(saved: Option<i32>) -> Self {
        Self {
            saved,
            caught_up: false,
        }
    }

    /// The world step a save made now tells.
    pub fn saved_step(&self, now: i32, active: bool) -> Option<i32> {
        if self.caught_up {
            active.then_some(now)
        } else {
            self.saved
        }
    }
}

/// Vines that come in a world step while nobody is there.
fn vines_a_step(p: &Plant, away: f32) -> f32 {
    if p.props.growth_interval > 0.0 {
        WORLD_STEP / p.props.growth_interval * away
    } else {
        0.0
    }
}

/// How much of what it can bear it bears now, and in each step until it is
/// grown.
fn outlook(p: &Plant, away: f32) -> Vec<f32> {
    let mut out = vec![p.product_multiplier()];
    let most = p.props.maximum_vines;
    if most <= 0 {
        return Vec::new();
    }
    let a_step = vines_a_step(p, away) / most as f32;
    let mut at = p.vine_fraction();
    while !p.grown && at < 1.0 && a_step > 0.0 {
        at = (at + a_step).min(1.0);
        out.push(p.multiplier_at(at));
    }
    out
}

/// What it bears of each product now and in the coming steps.
pub(super) fn amounts(world: &World, e: Entity, m: &Maker) -> Option<Vec<Vec<f32>>> {
    let Work::Plant { away, .. } = &m.def.work else {
        return None;
    };
    let steps = outlook(world.get::<Plant>(e)?, *away);
    let products = m.def.generator.products.iter();
    let of = |full: f32| steps.iter().map(|s| full * s).collect();
    Some(products.map(|p| of(p.amount.flat)).collect())
}

/// It is planted, alive, and who is to tend it is at work in the outpost.
pub(super) fn tended(world: &World, e: Entity, by: &str) -> bool {
    let planted = world.get::<Plant>(e).is_some_and(|p| !p.decayed)
        && crate::sim::gardening::planter_of(world, e).is_some();
    if !planted || by.is_empty() {
        return planted;
    }
    let sub = world.get::<SubIndex>(e).map(|s| s.0);
    world.resource::<Book>().items.iter().any(|&s| {
        let at_work = |m: &Makers| {
            let stations = { m.0.iter() }.filter(|m| m.def.station().is_some());
            { stations }.any(|m| m.active)
        };
        let there = world.get::<SubIndex>(s).map(|s| s.0);
        world.get::<Makers>(s).is_some_and(at_work)
            && super::is_named(world, s, by)
            && crate::sim::ai::conduct::subs_connected(world, sub, there)
    })
}

/// The first tick: it grows what it has grown meanwhile.
pub(super) fn update(world: &mut World, e: Entity) {
    let (now, own) = {
        let book = world.resource::<Book>();
        (book.steps, book.own_outpost)
    };
    let mut away_for: Option<(i32, f32)> = None;
    let Some(mut makers) = world.get_mut::<Makers>(e) else {
        return;
    };
    for m in &mut makers.0 {
        let Work::Plant { away, .. } = &m.def.work else {
            continue;
        };
        if std::mem::replace(&mut m.plant.caught_up, true) {
            continue;
        }
        if let Some(saved) = m.plant.saved.filter(|s| now > *s) {
            away_for = Some((now - saved, *away));
        }
    }
    let Some((steps, away)) = away_for.filter(|_| own) else {
        return;
    };
    let Some(p) = world.get::<Plant>(e).filter(|p| !p.decayed) else {
        return;
    };
    // Matches original behaviour: halves go to the even number.
    let vines = (steps as f32 * vines_a_step(p, away)).round_ties_even();
    crate::sim::gardening::grow_at_once(world, e, vines as usize);
}
