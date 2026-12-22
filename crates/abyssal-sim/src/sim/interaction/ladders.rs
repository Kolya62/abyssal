// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ladders: selecting one, the auto-grab scan, the grip (with stacked
//! ladders) handed to the climbing animation, and letting go.
//! Rules: `docs/specs/interaction.md` §8; `docs/specs/animation.md` §10
//! (the climbing itself, `characters::ladder`).

use bevy_ecs::prelude::{Entity, World};

use super::data::{ItemInteract, Ladders};
use super::geometry::WRect;
use super::reach::{self, Spaces, Who};
use super::{Interactor, act};
use crate::sim::characters::{Character, LadderGrip, Ragdoll, anim};

// Matches original behaviour: stacked-ladder threshold (§1.4, §8.4).
const STACK_THRESHOLD: f32 = 16.0;

/// `Ladder.Select` (§8.2): refused without hands, when removed or unable
/// to climb; otherwise starts climbing.
pub(crate) fn select(world: &mut World, e: Entity, ladder: Entity) -> bool {
    let spaces = Spaces::capture(world);
    let Some(who) = reach::who(world, e, &spaces) else {
        return false;
    };
    let removed = world.get::<Character>(e).is_none_or(|c| c.removed);
    let hands = world.get::<Ragdoll>(e).is_some_and(reach::hands_disabled);
    if removed || hands || !who.can_climb {
        return false;
    }
    let Some(grip) = grip(world, &who, ladder, &spaces) else {
        return false;
    };
    if let Some(mut rd) = world.get_mut::<Ragdoll>(e) {
        anim::start_climbing(&mut rd.anim, grip);
    }
    if let Some(mut st) = world.get_mut::<Interactor>(e) {
        st.climbing_selected = true;
    }
    true
}

/// The rect of a ladder (world px).
fn rect(world: &World, ladder: Entity, spaces: &Spaces) -> Option<WRect> {
    reach::item_geo(world, ladder, spaces).map(|g| g.rect)
}

/// The grip the animation climbs (§8.4): the ladder rect, its height
/// extended over the first stacked ladder below (one level).
pub fn grip(world: &World, who: &Who, ladder: Entity, spaces: &Spaces) -> Option<LadderGrip> {
    let r = rect(world, ladder, spaces)?;
    let mut height = r.height;
    let cx = r.center()[0];
    let cy = r.center()[1];
    let list = world.get_resource::<Ladders>()?;
    for &other in &list.0 {
        if other == ladder || !reach::interactable(world, who, other) {
            continue;
        }
        let Some(o) = rect(world, other, spaces) else {
            continue;
        };
        let oc = o.center();
        if (oc[0] - cx).abs() > STACK_THRESHOLD || oc[1] > cy {
            continue;
        }
        if o.top >= r.bottom() - STACK_THRESHOLD {
            height = r.top - o.bottom();
            break;
        }
    }
    Some(LadderGrip {
        left: r.left,
        top: r.top,
        width: r.width,
        height,
        sub: world.get::<crate::sim::SubIndex>(ladder).map(|s| s.0),
    })
}

/// The auto-grab scan (§8.2) of the interaction update.
pub(crate) fn auto_grab(world: &mut World, e: Entity, who: &Who, spaces: &Spaces) {
    if let Some(mut st) = world.get_mut::<Interactor>(e) {
        st.ladder_candidate = None;
    }
    let Some(st) = world.get::<Interactor>(e) else {
        return;
    };
    let current = st.secondary.filter(|&s| {
        world
            .get::<ItemInteract>(s)
            .is_some_and(ItemInteract::is_ladder)
    });
    if st.secondary.is_some() && current.is_none() {
        return;
    }
    if who.head_in_water {
        return;
    }
    let input = world.get::<Character>(e).and_then(|c| c.input);
    let up = input.is_some_and(|i| i.up);
    let climb = input.is_some_and(|i| i.up || i.down);
    // Only the controlled character scans without climb input.
    if input.is_none() && !climb {
        return;
    }
    let current_y = current
        .and_then(|c| rect(world, c, spaces))
        .map(|r| r.center()[1]);
    let Some(list) = world.get_resource::<Ladders>().map(|l| l.0.clone()) else {
        return;
    };
    let mut candidate = None;
    for l in list {
        if Some(l) == current {
            continue;
        }
        if let Some(cy) = current_y {
            let above = rect(world, l, spaces).is_some_and(|r| r.center()[1] > cy);
            if above != up {
                continue;
            }
        }
        if reach::can_interact_with(world, who, l, spaces, false).is_some() {
            candidate = Some(l);
            break;
        }
    }
    let Some(l) = candidate else {
        return;
    };
    if let Some(mut st) = world.get_mut::<Interactor>(e) {
        st.ladder_candidate = Some(l);
    }
    if climb && select(world, e, l) {
        act::set_secondary(world, e, Some(l));
    }
}

/// After the body update: refreshes the grip of the selected ladder, and
/// releases it when the animation let go (Left/Right without Up/Down,
/// §8.5) or the ladder has no triggers.
pub(crate) fn sync_grip(world: &mut World, e: Entity) {
    let Some(st) = world.get::<Interactor>(e) else {
        return;
    };
    if !st.climbing_selected {
        return;
    }
    let ladder = st.secondary.filter(|&s| {
        world
            .get::<ItemInteract>(s)
            .is_some_and(ItemInteract::is_ladder)
    });
    let Some(ladder) = ladder else {
        act::set_secondary(world, e, None);
        return;
    };
    let climbing = world
        .get::<Ragdoll>(e)
        .is_some_and(|rd| rd.anim.state.climbing());
    let triggers = world
        .get::<ItemInteract>(ladder)
        .is_some_and(|i| !i.def.triggers.is_empty());
    if !climbing || !triggers {
        act::set_secondary(world, e, None);
        return;
    }
    let spaces = Spaces::capture(world);
    let Some(who) = reach::who(world, e, &spaces) else {
        return;
    };
    let Some(g) = grip(world, &who, ladder, &spaces) else {
        return;
    };
    if let Some(mut rd) = world.get_mut::<Ragdoll>(e) {
        rd.anim.ladder = Some(g);
    }
}
