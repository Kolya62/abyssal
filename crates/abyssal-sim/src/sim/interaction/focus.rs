// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Focus finding for the controlled character: interactables in range,
//! the closest item under the cursor, the focused character.
//! Rules: `docs/specs/interaction.md` §4.

use bevy_ecs::prelude::{Entity, Resource, World};

use super::Interactor;
use super::data::ItemInteract;
use super::geometry::{WRect, focus_distance};
use super::reach::{self, ItemGeo, Spaces, Who};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::inventory::Inventories;
use crate::sim::weapons::Weapon;
use crate::sim::{EntityOrder, GameId, Physics};

/// One tick (s).
const DT: f32 = crate::sim::clock::STEP as f32;
// Matches original behaviour: focus constants (§1.4).
const REFRESH: f32 = 0.05;
/// The default `aimassistamount` (`config_player.xml`).
pub const AIM_ASSIST: f32 = 0.05;

/// The aim assist the player chose (settings).
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct AimAssist(pub f32);

/// The aim assist of a character: none while it lays a wire, so that a new
/// node does not grab the item beside it.
pub(super) fn aim_assist_of(world: &World, id: crate::EntityId) -> f32 {
    let wiring = world.get_resource::<Inventories>().is_some_and(|s| {
        let index = world.resource::<crate::sim::EntityIndex>();
        s.held_items(id).into_iter().any(|w| {
            index
                .get(w)
                .and_then(|e| world.get::<crate::sim::wiring::WireState>(e))
                .is_some_and(|w| w.active)
        })
    });
    if wiring {
        return 0.0;
    }
    world
        .get_resource::<AimAssist>()
        .map_or(AIM_ASSIST, |a| a.0)
}

impl crate::sim::Simulation {
    /// Sets the aim assist (0…1, `interaction.md` §4.3).
    pub fn set_aim_assist(&mut self, amount: f32) {
        self.world_mut().insert_resource(AimAssist(amount));
    }
}
const CHARACTER_FOCUS: f32 = 150.0;

/// The focus refresh of §4.1 for the controlled character.
pub(crate) fn refresh(world: &mut World, e: Entity, who: &Who, spaces: &Spaces) {
    let Some(st) = world.get::<Interactor>(e).cloned() else {
        return;
    };
    if let Some(told) = st.told_focus {
        // Their word is not enough: it must be in reach.
        let item = told
            .item
            .filter(|&i| reach::can_interact_with(world, who, i, spaces, true).is_some());
        let character = told
            .character
            .filter(|&c| reach::can_interact_character(world, who, c, spaces));
        if let Some(mut s) = world.get_mut::<Interactor>(e) {
            s.focused_item = item;
            s.focused_character = character;
        }
        return;
    }
    let cursor = world.get::<Character>(e).and_then(|c| c.cursor);
    let blocked =
        st.input.cursor_over_ui || st.view_target.is_some_and(|v| v != e) || cursor.is_none();
    let (mut item, mut character) = (st.focused_item, st.focused_character);
    let mut timer = st.focus_timer;
    if blocked {
        item = None;
        character = None;
    } else if st.input.label_mode {
        // §4.6: the hovered label is the focus (`character-hud.md` §10.3).
        item = st
            .input
            .label_focus
            .and_then(|id| world.get_resource::<crate::sim::EntityIndex>()?.get(id))
            .filter(|_| who.can_interact)
            .filter(|&i| reach::can_interact_with(world, who, i, spaces, true).is_some());
        character = None;
    } else if timer <= 0.0 {
        let cursor = cursor.unwrap_or(who.pos);
        if st.input.primary_mouse_held {
            // Keep the focus but drop what is no longer reachable.
            item =
                item.filter(|&i| reach::can_interact_with(world, who, i, spaces, true).is_some());
            character = character.filter(|&c| reach::can_interact_character(world, who, c, spaces));
        } else {
            let range = interactables_in_range(world, who, spaces);
            item = if who.can_interact {
                closest_item(&range, cursor, who, st.selected.is_some())
            } else {
                None
            };
            character = focused_character(world, who, cursor, spaces)
                .filter(|&c| item.is_none_or(|i| !item_wins(world, c, i, cursor)));
            timer = REFRESH;
        }
    }
    timer -= DT;
    if let Some(mut s) = world.get_mut::<Interactor>(e) {
        s.focused_item = item;
        s.focused_character = character;
        s.focus_timer = timer;
    }
}

/// The item takes the focus from a character that can be played or talked
/// with, when the cursor is closer to it (`pets.md` §5).
fn item_wins(world: &World, character: Entity, item: Entity, cursor: [f32; 2]) -> bool {
    let special = crate::sim::talents::is_pet(world, character)
        || crate::sim::npcs::interaction_type(world, character)
            != crate::sim::npcs::InteractionType::None;
    let far = |e| {
        crate::sim::ai::items::world_pos(world, e).map_or(f32::INFINITY, |p| {
            (p[0] - cursor[0]).hypot(p[1] - cursor[1])
        })
    };
    special && far(item) < far(character)
}

/// An item with its geometry and whether it has a physics body.
pub struct Candidate {
    /// The item.
    pub entity: Entity,
    /// Where it is.
    pub geo: ItemGeo,
    /// It has a physics body.
    pub body: bool,
    /// `requirecursorinsidetrigger`.
    pub cursor_trigger_only: bool,
}

/// Interactables in range (§4.2): every item in list order that has no
/// body or an enabled one, is in no inventory, is not campaign-gated and
/// passes §3.4.
pub fn interactables_in_range(world: &World, who: &Who, spaces: &Spaces) -> Vec<Candidate> {
    let Some(order) = world.get_resource::<EntityOrder>() else {
        return Vec::new();
    };
    let physics = world.get_resource::<Physics>();
    let mut out = Vec::new();
    for e in crate::sim::having::having::<ItemInteract>(world, &order.items) {
        let Some(ii) = world.get::<ItemInteract>(e) else {
            continue;
        };
        if ii.def.require_campaign_interact && !crate::sim::events::item_examinable(world, e) {
            continue;
        }
        let id = world.get::<GameId>(e).map(|g| g.0);
        let (body, enabled) = match (physics, id) {
            (Some(p), Some(id)) if p.0.has_item_body(id) => {
                let on =
                    p.0.body(id)
                        .and_then(|b| p.0.solver().body(b))
                        .is_some_and(|b| b.is_enabled());
                (true, on)
            }
            // A projectile that sticks somewhere has a body of its own.
            _ => match world.get::<Weapon>(e).and_then(|w| w.body) {
                Some(b) => (
                    true,
                    physics
                        .and_then(|p| p.0.solver().body(b.handle))
                        .is_some_and(|b| b.is_enabled()),
                ),
                None => (false, true),
            },
        };
        if !enabled || reach::parent_inventory(world, e).is_some() {
            continue;
        }
        // Cheap reject before the full test: far beyond any reach.
        let Some(geo) = reach::item_geo(world, e, spaces) else {
            continue;
        };
        let far = geo.rect.distance(who.pos) > ii.def.interact_distance + 200.0
            && !geo.triggers.iter().any(|t| t.distance(who.pos) < 200.0);
        if far && !ii.display_side_by_side {
            continue;
        }
        if reach::can_interact_with(world, who, e, spaces, true).is_none() {
            continue;
        }
        out.push(Candidate {
            entity: e,
            geo,
            body,
            cursor_trigger_only: ii.def.require_cursor_inside_trigger,
        });
    }
    out
}

fn center_of(t: &WRect) -> [f32; 2] {
    [t.left + (t.width / 2.0).trunc(), t.top - t.height / 2.0]
}

/// The closest item under the cursor (§4.3).
pub fn closest_item(
    candidates: &[Candidate],
    cursor: [f32; 2],
    who: &Who,
    has_selection: bool,
) -> Option<Entity> {
    let assist = who.aim_assist * if who.in_water { 1.5 } else { 1.0 };
    let base = if has_selection { 1.0 } else { 100.0 * assist };
    let mut best: Option<(usize, f32)> = None;
    let mut best_d = base.max(2.0);
    for (n, c) in candidates.iter().enumerate() {
        let trigger = c.geo.triggers.iter().find(|t| t.contains_strict(cursor));
        let d = if let Some(t) = trigger {
            focus_distance(center_of(t), t.width, t.height, cursor)
        } else if !c.cursor_trigger_only {
            let r = &c.geo.rect;
            if r.contains(cursor) {
                focus_distance(c.geo.int_center, r.width, r.height, cursor)
            } else {
                if best_d < 2.0 {
                    continue;
                }
                2.0 + r.distance(cursor)
            }
        } else {
            continue;
        };
        if let Some((b, _)) = best
            && best_d < 1.0
            && d < 1.0
            && candidates[b].body != c.body
        {
            // The body-less one loses.
            if !c.body {
                continue;
            }
            best = Some((n, d));
            best_d = d;
            continue;
        }
        if d > best_d {
            continue;
        }
        best = Some((n, d));
        best_d = d;
    }
    best.map(|(n, _)| candidates[n].entity)
}

/// The focused character (§4.4): the closest limb within 150 px of the
/// cursor, if this character can see it.
pub fn focused_character(
    world: &World,
    who: &Who,
    cursor: [f32; 2],
    spaces: &Spaces,
) -> Option<Entity> {
    let can_eat = world
        .get::<Interactor>(who.entity)
        .is_some_and(|s| s.can_eat_param);
    if !who.can_interact && !can_eat {
        return None;
    }
    let order = world.get_resource::<EntityOrder>()?;
    let physics = world.get_resource::<Physics>()?;
    let solver = physics.0.solver();
    let mut best: Option<(Entity, f32)> = None;
    for &other in &order.characters {
        if !reach::can_interact_character(world, who, other, spaces) {
            continue;
        }
        let Some(rd) = world.get::<Ragdoll>(other) else {
            continue;
        };
        if rd.simple_physics {
            continue;
        }
        let c = spaces.to_solver(cursor, rd.sub);
        let d = rd
            .limbs
            .iter()
            .filter(|l| !l.severed)
            .filter_map(|l| {
                let p = solver.body(l.body)?.position();
                let extent = l.extent();
                Some(((p - c).length() - extent[0].max(extent[1]) / 2.0).max(0.0))
            })
            .fold(f32::INFINITY, f32::min)
            * crate::physics::SIM_TO_DISPLAY;
        // A character offering a campaign interaction wins when 0.9 × its
        // distance is below the best (`npc-interactions.md` §3).
        let ranked = if crate::sim::npcs::interaction_type(world, other)
            != crate::sim::npcs::InteractionType::None
        {
            0.9 * d
        } else {
            d
        };
        if d < CHARACTER_FOCUS && best.is_none_or(|(_, b)| ranked < b) {
            best = Some((other, d));
        }
    }
    let (other, _) = best?;
    // The sight check: a clear ray to its collider.
    let rd = world.get::<Ragdoll>(other)?;
    let target = rd.collider_pose(solver)?.position;
    let world_target = spaces.to_world(target, rd.sub);
    let me = spaces.to_solver(who.pos, who.sub);
    let end = spaces.to_solver(world_target, who.sub);
    reach::ray(world, me, end).is_none().then_some(other)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn who() -> Who {
        Who {
            entity: Entity::PLACEHOLDER,
            id: crate::EntityId(1),
            pos: [0.0; 2],
            up: [0.0, 1.0],
            sub: None,
            allow_input: true,
            can_interact: true,
            can_climb: true,
            humanoid: true,
            arm: 57.2,
            dir: 1.0,
            selected: None,
            secondary: None,
            alive: true,
            head_in_water: false,
            in_water: false,
            knocked_down: false,
            remote: Vec::new(),
            aim_assist: AIM_ASSIST,
        }
    }

    fn cand(world: &mut World, rect: [f32; 4], body: bool, triggers: Vec<[f32; 4]>) -> Candidate {
        let w = |r: [f32; 4]| WRect {
            left: r[0],
            top: r[1],
            width: r[2],
            height: r[3],
        };
        let rect = w(rect);
        Candidate {
            entity: world.spawn_empty().id(),
            geo: ItemGeo {
                int_center: [
                    rect.left + (rect.width / 2.0).trunc(),
                    rect.top - (rect.height / 2.0).trunc(),
                ],
                position: rect.center(),
                rect,
                triggers: triggers.into_iter().map(w).collect(),
                sub: None,
            },
            body,
            cursor_trigger_only: false,
        }
    }

    #[test]
    fn closest_item_rules() {
        let mut world = World::new();
        let who = who();
        // A big installation and a small loose item under the cursor: the
        // one with a body wins even though it comes first.
        let small = cand(&mut world, [0.0, 10.0, 10.0, 10.0], true, vec![]);
        let big = cand(&mut world, [-100.0, 100.0, 200.0, 200.0], false, vec![]);
        let list = vec![small, big];
        assert_eq!(
            closest_item(&list, [5.0, 5.0], &who, false),
            Some(list[0].entity)
        );
        // Near but outside a rect: within 3 px (5 − 2) without a selection.
        let a = cand(&mut world, [0.0, 10.0, 10.0, 10.0], false, vec![]);
        let list = vec![a];
        assert_eq!(
            closest_item(&list, [12.9, 5.0], &who, false),
            Some(list[0].entity)
        );
        assert_eq!(closest_item(&list, [13.1, 5.0], &who, false), None);
        // With a selection only items under the cursor count.
        assert_eq!(closest_item(&list, [11.0, 5.0], &who, true), None);
        assert_eq!(
            closest_item(&list, [9.0, 5.0], &who, true),
            Some(list[0].entity)
        );
        // Ties go to the later item.
        let b = cand(&mut world, [0.0, 10.0, 10.0, 10.0], false, vec![]);
        let c = cand(&mut world, [0.0, 10.0, 10.0, 10.0], false, vec![]);
        let list = vec![b, c];
        assert_eq!(
            closest_item(&list, [5.0, 5.0], &who, false),
            Some(list[1].entity)
        );
        // A trigger under the cursor uses the trigger's centre and size.
        let t = cand(
            &mut world,
            [100.0, 10.0, 10.0, 10.0],
            false,
            vec![[0.0, 10.0, 10.0, 10.0]],
        );
        let list = vec![t];
        assert_eq!(
            closest_item(&list, [5.0, 5.0], &who, false),
            Some(list[0].entity)
        );
        // requirecursorinsidetrigger: the rect alone does not focus.
        let mut r = cand(
            &mut world,
            [0.0, 10.0, 10.0, 10.0],
            false,
            vec![[50.0, 10.0, 5.0, 5.0]],
        );
        r.cursor_trigger_only = true;
        let list = vec![r];
        assert_eq!(closest_item(&list, [5.0, 5.0], &who, false), None);
    }

    /// Two lockers side by side sharing a 1 px column (as on Humpback): with
    /// the cursor on one of them, the focus stays on it while the moving
    /// submarine shifts both rects and the cursor by fractional amounts.
    #[test]
    fn adjacent_lockers_keep_focus_while_the_sub_moves() {
        let mut world = World::new();
        let who = who();
        let at = |world: &mut World, left: f32, o: [f32; 2]| {
            let mut c = cand(world, [left, 351.0, 49.0, 127.0], false, vec![]);
            let local_center = [left + 24.0, 351.0 - 63.0];
            c.geo.rect.left += o[0];
            c.geo.rect.top += o[1];
            c.geo.int_center = [local_center[0] + o[0], local_center[1] + o[1]];
            c
        };
        let mut focused = Vec::new();
        for k in 0..200 {
            let o = [-1234.567 + k as f32 * 0.37, 8765.432 - k as f32 * 0.113];
            let list = vec![at(&mut world, 369.0, o), at(&mut world, 417.0, o)];
            for cursor in [
                [380.0, 300.0],
                [405.5, 250.0],
                [430.0, 300.0],
                [460.0, 240.0],
            ] {
                let p = [cursor[0] + o[0], cursor[1] + o[1]];
                let got = closest_item(&list, p, &who, false);
                let index = list.iter().position(|c| Some(c.entity) == got);
                focused.push(index);
            }
        }
        for chunk in focused.chunks(4) {
            assert_eq!(chunk, [Some(0), Some(0), Some(1), Some(1)]);
        }
    }
}
