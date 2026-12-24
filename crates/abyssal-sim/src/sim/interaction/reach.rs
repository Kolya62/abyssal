// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The predicates of interaction: character gates, the item interactable
//! test, triggers, "can interact with an item" with its distance, the
//! visibility ray, "can interact with a character", inventory access and
//! required items.
//! Rules: `docs/specs/interaction.md` §3; `docs/specs/inventory.md` §6.13;
//! `docs/specs/item-containers.md` §11.1.

use abyssal_content::characters::LimbType;
use abyssal_content::prefabs::interaction::{
    ComponentInteraction, ComponentRole, ItemRequirement, RequirementKind,
};
use abyssal_content::prefabs::inventory::PickableKind;
use abyssal_physics::{BodyHandle, Vec2};
use bevy_ecs::prelude::{Entity, World};

use super::data::ItemInteract;
use super::geometry::{WRect, body_distance, int_center, transform_trigger};
use super::{Interactor, Notice, Tone};
use crate::physics::category;
use crate::sim::characters::{Character, CharacterStatics, Ragdoll};
use crate::sim::doors::DoorState;
use crate::sim::inventory::{InvId, Inventories, InventoryDefs, Kind, Owner, Placements};
use crate::sim::walls::WallState;
use crate::sim::water::SubFrames;
use crate::sim::{
    Disabled, EntityIndex, GameId, ItemCondition, ItemRef, LocalRect, Physics, SubIndex,
};
use crate::{EntityId, Rect};

/// px → m.
const TO_SIM: f32 = crate::physics::DISPLAY_TO_SIM;
/// m → px.
const TO_PX: f32 = crate::physics::SIM_TO_DISPLAY;

// Matches original behaviour: the constants of §1.4.
/// Max character interaction distance (px).
pub const MAX_CHARACTER_DISTANCE: f32 = 200.0;
/// Upper body probe offset (px).
const PROBE_UP: f32 = 20.0;
/// Lower body probe offset (px).
const PROBE_DOWN: f32 = 60.0;
/// Secondary-item reach factor of the arm length.
const SECONDARY_REACH: f32 = 0.75;
/// Cursor-follow margin (px).
const FOLLOW_MARGIN: f32 = 40.0;

/// Submarine frames of this tick.
#[derive(Debug, Clone, Default)]
pub struct Spaces {
    /// World position of each sub's local origin (px).
    pub world: Vec<[f32; 2]>,
    /// Hidden position of each sub (px).
    pub hidden: Vec<[f32; 2]>,
}

impl Spaces {
    /// Reads the frames from the physics scene (falling back to the load
    /// frames).
    pub fn capture(world: &World) -> Self {
        let frames = world
            .get_resource::<SubFrames>()
            .cloned()
            .unwrap_or_default();
        let Some(physics) = world.get_resource::<Physics>() else {
            return Self {
                world: frames.world.clone(),
                hidden: frames.hidden,
            };
        };
        let count = physics.0.submarine_count().max(frames.world.len());
        Self {
            world: (0..count)
                .map(|i| {
                    physics
                        .0
                        .submarine_world_position(i)
                        .or_else(|| frames.world.get(i).copied())
                        .unwrap_or([0.0; 2])
                })
                .collect(),
            hidden: (0..count)
                .map(|i| {
                    physics
                        .0
                        .hidden_position(i)
                        .or_else(|| frames.hidden.get(i).copied())
                        .unwrap_or([0.0; 2])
                })
                .collect(),
        }
    }

    /// World position of a sub's local origin.
    pub fn origin(&self, sub: usize) -> [f32; 2] {
        self.world.get(sub).copied().unwrap_or([0.0; 2])
    }

    /// Solver space → world offset (px) of a body space (`None` = world).
    pub fn position(&self, sub: Option<usize>) -> [f32; 2] {
        match sub {
            Some(s) => {
                let w = self.origin(s);
                let h = self.hidden.get(s).copied().unwrap_or([0.0; 2]);
                [w[0] - h[0], w[1] - h[1]]
            }
            None => [0.0; 2],
        }
    }

    /// World px → solver space of `sub` (m).
    pub fn to_solver(&self, p: [f32; 2], sub: Option<usize>) -> Vec2 {
        let o = self.position(sub);
        Vec2::new((p[0] - o[0]) * TO_SIM, (p[1] - o[1]) * TO_SIM)
    }

    /// Solver space of `sub` (m) → world px.
    pub fn to_world(&self, p: Vec2, sub: Option<usize>) -> [f32; 2] {
        let o = self.position(sub);
        [p.x * TO_PX + o[0], p.y * TO_PX + o[1]]
    }
}

/// What the predicates need to know about the acting character.
#[derive(Debug, Clone)]
pub struct Who {
    /// Entity.
    pub entity: Entity,
    /// Game id.
    pub id: EntityId,
    /// Collider position (world px).
    pub pos: [f32; 2],
    /// The collider's up axis.
    pub up: [f32; 2],
    /// Body space.
    pub sub: Option<usize>,
    /// Allow input (§3.1).
    pub allow_input: bool,
    /// Can interact (§3.1).
    pub can_interact: bool,
    /// Can climb (§3.1).
    pub can_climb: bool,
    /// Humanoid.
    pub humanoid: bool,
    /// Arm length (px, `animation.md` §7.3).
    pub arm: f32,
    /// Facing.
    pub dir: f32,
    /// Selected item.
    pub selected: Option<Entity>,
    /// Secondary item.
    pub secondary: Option<Entity>,
    /// Alive.
    pub alive: bool,
    /// Head (or body) in water.
    pub head_in_water: bool,
    /// In water.
    pub in_water: bool,
    /// Knocked down, ragdolled or stunned.
    pub knocked_down: bool,
    /// Items worked from anywhere through a remote control
    /// (`misc-item-components.md` §14).
    pub remote: Vec<Entity>,
    /// Aim assist (§4.3), the share of 100 px.
    pub aim_assist: f32,
}

/// "Both hands disabled" (§3.1): locked by handcuffs
/// (`cpr-and-dragging.md` §2.6) or lost.
pub fn hands_disabled(rd: &Ragdoll) -> bool {
    rd.hands_locked() || hands_lost(rd)
}

/// Both hands missing or severed.
pub fn hands_lost(rd: &Ragdoll) -> bool {
    let has = |t| rd.limbs.iter().any(|l| l.limb_type == t && !l.severed);
    !has(LimbType::LeftHand) && !has(LimbType::RightHand)
}

/// The facts of character `e`.
pub fn who(world: &World, e: Entity, spaces: &Spaces) -> Option<Who> {
    let ch = world.get::<Character>(e)?;
    let rd = world.get::<Ragdoll>(e)?;
    let st = world.get::<Interactor>(e)?;
    let physics = world.get_resource::<Physics>()?;
    let pose = rd.collider_pose(physics.0.solver())?;
    let pos = spaces.to_world(pose.position, rd.sub);
    let up = super::super::characters::anim::up(pose.angle);
    let allow_input = ch.input_allowed();
    let can_interact = allow_input && st.can_interact_param && !hands_disabled(rd);
    Some(Who {
        entity: e,
        id: ch.id,
        pos,
        up: [up.x, up.y],
        sub: rd.sub,
        allow_input,
        can_interact,
        can_climb: st.can_climb_param && can_interact,
        humanoid: ch.humanoid,
        arm: (rd.anim.lengths.upper_arm + rd.anim.lengths.forearm) * TO_PX,
        dir: rd.dir,
        selected: st.selected,
        secondary: st.secondary,
        alive: ch.alive,
        head_in_water: rd.head_in_water,
        in_water: rd.in_water,
        knocked_down: ch.ragdolled || ch.stun_value() > 0.0 || ch.incapacitated || !ch.alive,
        remote: crate::sim::remote::targets(world, e),
        aim_assist: super::focus::aim_assist_of(world, ch.id),
    })
}

/// Where an item is: its rect (world px), integer centre, position,
/// triggers and body space.
#[derive(Debug, Clone)]
pub struct ItemGeo {
    /// The rect.
    pub rect: WRect,
    /// The rect's integer centre (world px).
    pub int_center: [f32; 2],
    /// The item position (world px): the rect centre, or the body.
    pub position: [f32; 2],
    /// Transformed triggers (world px).
    pub triggers: Vec<WRect>,
    /// Submarine.
    pub sub: Option<usize>,
}

impl ItemGeo {
    /// A point strictly inside a trigger (§3.3).
    pub fn inside_trigger(&self, p: [f32; 2]) -> bool {
        self.triggers.iter().any(|t| t.contains_strict(p))
    }
}

/// The local rect of an item: its map rect, re-centred on its body when it
/// has one.
pub fn local_rect(world: &World, e: Entity) -> Option<Rect> {
    let mut r = world.get::<LocalRect>(e)?.0;
    let id = world.get::<GameId>(e)?.0;
    if let Some(t) = world
        .get_resource::<Physics>()
        .and_then(|p| p.0.item_transform(id))
    {
        r.x = (t.position[0] - r.w as f32 / 2.0) as i32;
        r.y = (t.position[1] + r.h as f32 / 2.0) as i32;
    }
    Some(r)
}

/// The geometry of item `e`.
pub fn item_geo(world: &World, e: Entity, spaces: &Spaces) -> Option<ItemGeo> {
    let ii = world.get::<ItemInteract>(e)?;
    let r = local_rect(world, e)?;
    let sub = world.get::<SubIndex>(e).map(|s| s.0);
    let origin = sub.map_or([0.0; 2], |s| spaces.origin(s));
    let rect = WRect::from_rect(&r, origin);
    let c = int_center(&r);
    let triggers = ii
        .def
        .triggers
        .iter()
        .map(|&t| WRect::from_rect(&transform_trigger(&r, t, ii.scale, ii.flipped), origin))
        .collect();
    Some(ItemGeo {
        rect,
        int_center: [c[0] as f32 + origin[0], c[1] as f32 + origin[1]],
        position: rect.center(),
        triggers,
        sub,
    })
}

/// Hidden for interaction: hidden in game or a disabled entity.
pub fn hidden(world: &World, e: Entity) -> bool {
    world.get::<Disabled>(e).is_some() || world.get::<ItemInteract>(e).is_none_or(|i| i.hidden)
}

/// Interactable by the character (§3.2; humanoids count as the player
/// team).
pub fn interactable(world: &World, who: &Who, e: Entity) -> bool {
    let Some(ii) = world.get::<ItemInteract>(e) else {
        return false;
    };
    if hidden(world, e) {
        return false;
    }
    if who.humanoid {
        !ii.non_interactable && !ii.non_player_team_interactable
    } else {
        !ii.non_interactable
    }
}

fn entity_of(world: &World, id: EntityId) -> Option<Entity> {
    world.resource::<EntityIndex>().get(id)
}

fn game_id(world: &World, e: Entity) -> Option<EntityId> {
    world.get::<GameId>(e).map(|g| g.0)
}

/// The inventory an item is in.
pub fn parent_inventory(world: &World, e: Entity) -> Option<InvId> {
    let id = game_id(world, e)?;
    world.get_resource::<Inventories>()?.parent(id)
}

/// The probe points of the body (§3.4 step 11), world px.
pub fn probe_points(who: &Who) -> ([f32; 2], [f32; 2]) {
    let upper = [
        who.pos[0] + PROBE_UP * who.up[0],
        who.pos[1] + PROBE_UP * who.up[1],
    ];
    let lower = [
        who.pos[0] - PROBE_DOWN * who.up[0],
        who.pos[1] - PROBE_DOWN * who.up[1],
    ];
    (lower, upper)
}

/// Can interact with an item (§3.4): `Some(distance)` when it can.
pub fn can_interact_with(
    world: &World,
    who: &Who,
    e: Entity,
    spaces: &Spaces,
    check_links: bool,
) -> Option<f32> {
    let ii = world.get::<ItemInteract>(e)?;
    // 2. Attached to this character's controller.
    let attached = ii.components.iter().enumerate().any(|(k, c)| {
        c.controller
            .as_ref()
            .is_some_and(|d| d.force_user_to_stay_attached)
            && ii.controller(k).is_some_and(|u| u.user == Some(who.entity))
    });
    if attached && (who.selected == Some(e) || who.secondary == Some(e)) {
        return Some(0.0);
    }
    // 3–4. A catalog in hand reaches what it can take back, too
    // (`home-harbor/11-catalogs.md` §1).
    let taken_back = || crate::sim::misc_items::furnishing::can_take_back(world, who.entity, e);
    if !who.can_interact || !(interactable(world, who, e) || taken_back()) {
        return None;
    }
    // 5. In an inventory: access to that inventory decides.
    if let Some(inv) = parent_inventory(world, e) {
        return can_access_inventory(world, who, inv, spaces, 0).then_some(0.0);
    }
    // 6. Wires are the wiring spec's (no rewiring yet).
    if ii.components.iter().any(|c| c.name == "wire") {
        return None;
    }
    // 7. Linked display.
    if check_links && ii.display_side_by_side {
        for &l in &ii.links {
            if contained_in(world, l, e) {
                continue;
            }
            if world.get::<ItemInteract>(l).is_some()
                && let Some(d) = can_interact_with(world, who, l, spaces, false)
            {
                return Some(d);
            }
        }
    }
    let def = &ii.def;
    // 8.
    if def.interact_distance == 0.0 && def.triggers.is_empty() {
        return None;
    }
    if who.remote.contains(&e) {
        return Some(0.0);
    }
    let geo = item_geo(world, e, spaces)?;
    // 11. Body probe.
    let (lower, upper) = probe_points(who);
    let inside = geo.inside_trigger(lower) || geo.inside_trigger(upper);
    if !geo.triggers.is_empty() && def.require_body_inside_trigger && !inside {
        return None;
    }
    // 12. Distance.
    let distance = body_distance(&geo.rect, geo.int_center, lower, upper);
    // 13. Reach.
    let mut reach = def.interact_distance;
    let item_secondary = ii.is_secondary();
    if who.humanoid && (who.secondary.is_some() || item_secondary) && who.arm > 0.0 {
        reach = reach.min(SECONDARY_REACH * who.arm);
    }
    if distance > reach && def.interact_distance > 0.0 {
        return None;
    }
    // 14. Facing rules while holding a secondary item.
    if let Some(sec) = who.secondary
        && !item_secondary
    {
        if let Some(c) = def.first_controller()
            && c.direction != 0
            && f32::from(c.direction) != who.dir
        {
            return None;
        }
        let pose = world
            .get::<ItemInteract>(sec)
            .and_then(|s| s.def.first_controller().map(|c| c.controls_pose()))
            .unwrap_or(false);
        if pose && (geo.position[0] - who.pos[0]) * who.dir < -FOLLOW_MARGIN {
            return None;
        }
    }
    // 15. Line of sight.
    if def.interact_through_walls || inside || distance <= 0.1 {
        return Some(distance);
    }
    let id = game_id(world, e)?;
    if acceptable(world, id, visibility_ray(world, who, geo.position, spaces)) {
        return Some(distance);
    }
    if def.require_cursor_inside_trigger {
        for t in &geo.triggers {
            let p = t.nearest(who.pos);
            if acceptable(world, id, visibility_ray(world, who, p, spaces)) {
                return Some(distance);
            }
        }
    }
    None
}

/// `l` is contained (recursively) in item `e`.
fn contained_in(world: &World, l: Entity, e: Entity) -> bool {
    let (Some(lid), Some(eid)) = (game_id(world, l), game_id(world, e)) else {
        return false;
    };
    let Some(store) = world.get_resource::<Inventories>() else {
        return false;
    };
    let mut current = lid;
    for _ in 0..64 {
        match store.container_of(current) {
            Some(c) if c == eid => return true,
            Some(c) => current = c,
            None => return false,
        }
    }
    false
}

/// A visibility ray hit (§3.5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RayHit {
    /// The body hit.
    pub body: BodyHandle,
    /// Its fraction along the ray.
    pub fraction: f32,
}

/// The visibility ray (§3.5) from the character to a world point, in the
/// character's body space.
pub fn visibility_ray(world: &World, who: &Who, to: [f32; 2], spaces: &Spaces) -> Option<RayHit> {
    let from = spaces.to_solver(who.pos, who.sub);
    let end = spaces.to_solver(to, who.sub);
    ray(world, from, end)
}

/// The closest acceptable fixture hit between two solver points.
pub fn ray(world: &World, from: Vec2, to: Vec2) -> Option<RayHit> {
    if (from - to).length_squared() < 0.01 {
        return None;
    }
    let physics = world.get_resource::<Physics>()?;
    let statics = world.get_resource::<CharacterStatics>();
    let subs: Vec<BodyHandle> = (0..physics.0.submarine_count())
        .filter_map(|i| physics.0.submarine_body(i))
        .collect();
    let solver = physics.0.solver();
    // The body of a holed wall that only repair tools feel, and what is left
    // of a wall's own body beside the hole: a hit on a missing section lets
    // the ray through.
    let through_hole = |body: BodyHandle, point: Vec2| {
        let wall = solver
            .body(body)
            .and_then(|b| u16::try_from(b.user_data).ok())
            .and_then(|id| entity_of(world, EntityId(id)))
            .and_then(|e| world.get::<WallState>(e));
        wall.is_some_and(|w| {
            let hidden = physics.0.hidden_position(w.sub).unwrap_or([0.0; 2]);
            let local = [point.x * TO_PX - hidden[0], point.y * TO_PX - hidden[1]];
            w.section_at(local).is_some_and(|i| w.is_hole(i))
        })
    };
    let mut best: Option<RayHit> = None;
    solver.ray_cast_filtered(
        from,
        to,
        category::WALL | category::REPAIRABLE_WALL,
        |fh, point, _, fraction| {
            let Some(f) = solver.fixture(fh) else {
                return -1.0;
            };
            let hull = statics.is_some_and(|s| {
                u16::try_from(f.user_data).is_ok_and(|u| s.hulls.contains(&EntityId(u)))
            });
            if f.is_sensor() || hull || subs.contains(&f.body()) || through_hole(f.body(), point) {
                return -1.0;
            }
            if best.is_none_or(|b| fraction < b.fraction) {
                best = Some(RayHit {
                    body: f.body(),
                    fraction,
                });
            }
            fraction
        },
    );
    best
}

/// The hit is acceptable for item `id` (§3.4 step 15): nothing hit, its own
/// body, or an open door.
fn acceptable(world: &World, id: EntityId, hit: Option<RayHit>) -> bool {
    let Some(hit) = hit else {
        return true;
    };
    let Some(physics) = world.get_resource::<Physics>() else {
        return true;
    };
    if physics.0.body(id) == Some(hit.body) {
        return true;
    }
    let Some(owner) = physics
        .0
        .solver()
        .body(hit.body)
        .and_then(|b| u16::try_from(b.user_data).ok())
        .map(EntityId)
    else {
        return false;
    };
    physics.0.body(owner) == Some(hit.body)
        && entity_of(world, owner)
            .and_then(|e| world.get::<DoorState>(e))
            .is_some_and(|d| d.open)
}

/// Can interact with a character (§3.6, without the sight check).
pub fn can_interact_character(world: &World, who: &Who, other: Entity, spaces: &Spaces) -> bool {
    if other == who.entity {
        return false;
    }
    let (Some(ch), Some(rd)) = (world.get::<Character>(other), world.get::<Ragdoll>(other)) else {
        return false;
    };
    if ch.removed || !ch.enabled || crate::sim::presentation::is_invisible(world, other) {
        return false;
    }
    let Some(physics) = world.get_resource::<Physics>() else {
        return false;
    };
    let solver = physics.0.solver();
    let limit = (MAX_CHARACTER_DISTANCE * TO_SIM).max(rd.collider().map_or(0.0, |c| c.max_size()));
    let me = spaces.to_solver(who.pos, rd.sub);
    let far = |p: Option<Vec2>| p.is_none_or(|p| (p - me).length() > limit);
    let collider = rd.collider_pose(solver).map(|p| p.position);
    let main = rd
        .main_limb()
        .map(|m| super::super::characters::ragdoll::pose(solver, rd.limbs[m].body).position);
    !(far(collider) && far(main))
}

/// Can access an inventory (`inventory.md` §6.13).
pub fn can_access_inventory(
    world: &World,
    who: &Who,
    inv: InvId,
    spaces: &Spaces,
    depth: usize,
) -> bool {
    if depth > 16 || !who.can_interact {
        return false;
    }
    let Some(store) = world.get_resource::<Inventories>() else {
        return false;
    };
    let Some(i) = store.get(inv) else {
        return false;
    };
    if i.locked {
        return false;
    }
    match i.owner {
        Owner::Character(owner) => {
            if owner == who.id {
                return true;
            }
            let Some(oe) = entity_of(world, owner) else {
                return false;
            };
            let Some(och) = world.get::<Character>(oe) else {
                return false;
            };
            let Kind::Character(slots) = &i.kind else {
                return false;
            };
            if och.removed || (och.alive && !slots.accessible_when_alive) {
                return false;
            }
            let down = och.ragdolled
                || och.stun_value() > 0.0
                || och.incapacitated
                || !och.alive
                || world.get::<Ragdoll>(oe).is_some_and(hands_disabled);
            // Of the conscious only friendly pets open their inventory here
            // (`pets.md` §5); bots and opt-in need the access levels.
            let pet = crate::sim::talents::is_pet(world, oe)
                && crate::sim::ai::hulls::friendly(world, who.entity, oe);
            (down || pet) && can_interact_character(world, who, oe, spaces)
        }
        Owner::Item { item, index } => {
            let Some(ie) = entity_of(world, item) else {
                return false;
            };
            if can_interact_with(world, who, ie, spaces, true).is_none() {
                return false;
            }
            let Some(ii) = world.get::<ItemInteract>(ie) else {
                return false;
            };
            ii.components
                .iter()
                .enumerate()
                .find(|(_, c)| c.role == ComponentRole::ItemContainer(index))
                .is_none_or(|(k, _)| has_required_items(world, who.entity, ie, k).0)
        }
    }
}

/// A candidate item's facts for rule matching.
struct Candidate<'a> {
    identifier: &'a str,
    tags: &'a [String],
    variant_of: Option<&'a str>,
    condition: f32,
}

fn candidate<'a>(
    world: &'a World,
    defs: &'a InventoryDefs,
    placements: &'a Placements,
    id: EntityId,
) -> Option<(Candidate<'a>, Option<Entity>)> {
    let e = entity_of(world, id)?;
    let prefab = world.get::<ItemRef>(e)?.prefab;
    let def = defs.0.get(prefab)?;
    let tags = placements
        .0
        .get(&id)
        .map_or(def.tags.as_slice(), |p| p.tags.as_slice());
    let id_card = def.pickables.iter().any(|p| p.kind == PickableKind::IdCard);
    Some((
        Candidate {
            identifier: &def.identifier,
            tags,
            variant_of: def.variant_of.as_deref(),
            condition: world.get::<ItemCondition>(e).map_or(0.0, |c| c.value),
        },
        id_card.then_some(e),
    ))
}

/// Does a candidate match a rule of `asker` (§3.8)? A matching ID card
/// must also pass the card check (`character-info.md` §9.3).
fn rule_matches(
    world: &World,
    asker: Entity,
    rule: &ItemRequirement,
    c: &Candidate<'_>,
    id_card: Option<Entity>,
) -> bool {
    if c.condition <= 0.0 {
        return false;
    }
    let listed = |name: &str| {
        rule.identifiers
            .iter()
            .any(|i| i.eq_ignore_ascii_case(name))
    };
    let excluded = |name: &str| rule.excluded.iter().any(|i| i.eq_ignore_ascii_case(name));
    if excluded(c.identifier) || c.tags.iter().any(|t| excluded(t)) {
        return false;
    }
    let matched = listed(c.identifier)
        || c.tags.iter().any(|t| listed(t))
        || (rule.allow_variants && c.variant_of.is_some_and(listed));
    matched
        && id_card.is_none_or(|card| {
            crate::sim::info::idcard::card_access(world, card, asker, &rule.identifiers)
        })
}

/// Does `item` match a rule of `asker`?
pub fn item_matches(world: &World, asker: Entity, rule: &ItemRequirement, item: Entity) -> bool {
    let (Some(defs), Some(placements), Some(id)) = (
        world.get_resource::<InventoryDefs>(),
        world.get_resource::<Placements>(),
        game_id(world, item),
    ) else {
        return false;
    };
    candidate(world, defs, placements, id)
        .is_some_and(|(c, card)| rule_matches(world, asker, rule, &c, card))
}

/// Has required items (§3.8, with the `Controller` and `ItemContainer`
/// overrides of §9.2 and `item-containers.md` §11.1) for component `k` of
/// item `e`: the result and the first failing rule's message.
pub fn has_required_items(
    world: &World,
    character: Entity,
    e: Entity,
    k: usize,
) -> (bool, Option<Notice>) {
    let Some(ii) = world.get::<ItemInteract>(e) else {
        return (false, None);
    };
    let Some(c) = ii.components.get(k) else {
        return (false, None);
    };
    match c.role {
        ComponentRole::Controller => {
            if let (Some(d), Some(u)) = (&c.controller, ii.controller(k)) {
                let live_user = u
                    .user
                    .and_then(|x| world.get::<Character>(x))
                    .is_some_and(|ch| !ch.removed);
                let can_kick = d.selecting_kicks_character_out && live_user;
                let can_use = d.can_be_selected_by_characters;
                let dragged = d
                    .allow_putting_in_other_characters
                    .then(|| crate::sim::characters::drag::selected(world, character))
                    .flatten();
                let can_put = dragged.is_some_and(|c| can_be_put_inside(world, c));
                let fail = |text: &str| Notice {
                    text: text.to_owned(),
                    tone: Tone::PickFail,
                };
                if can_put && can_kick {
                    return (false, Some(fail("ItemMsgAlreadyHasCharacterFail")));
                }
                if !can_kick && !can_use && !can_put {
                    return (false, None);
                }
                if !can_kick && super::controller::spawn_container_full(world, e, d) {
                    return (false, Some(fail("ItemMsgNotEnoughSpaceCharacterFail")));
                }
            }
        }
        // A broken door has nothing to say; another one tells how it opens,
        // whatever its rules say (`doors.md` §5.3).
        ComponentRole::Door => {
            if world.get::<DoorState>(e).is_some_and(|d| d.broken) {
                return (false, None);
            }
            let text = if c.integrated_buttons {
                "AccessDenied"
            } else {
                "DoorMsgCannotOpen"
            };
            let (has, _) = generic_required_items(world, character, e, c);
            return (has, (!has).then(|| Notice::plain(text)));
        }
        ComponentRole::ItemContainer(index) if !container_accessible(world, e, index) => {
            return (false, None);
        }
        _ => {}
    }
    let (has, text) = generic_required_items(world, character, e, c);
    (has, text.map(Notice::plain))
}

/// The character drags somebody who fits into no machine to one that takes
/// people (§9.2).
pub(crate) fn drags_somebody_too_big(
    world: &World,
    character: Entity,
    e: Entity,
    k: usize,
) -> bool {
    let takes = world
        .get::<ItemInteract>(e)
        .and_then(|i| i.components.get(k)?.controller.as_ref())
        .is_some_and(|d| d.allow_putting_in_other_characters);
    takes
        && crate::sim::characters::drag::selected(world, character).is_some_and(|c| {
            let enters = world.get::<Ragdoll>(c).is_some_and(|r| {
                r.can_enter() == abyssal_content::characters::CanEnterSubmarine::True
            });
            enters && !containable(world, c)
        })
}

fn containable(world: &World, c: Entity) -> bool {
    world
        .get::<super::data::Containable>(c)
        .is_some_and(|c| c.0)
}

/// Whether somebody dragged can be put into a machine (§9.2 "Can be put
/// inside").
pub(crate) fn can_be_put_inside(world: &World, c: Entity) -> bool {
    use crate::sim::characters::drag::knocked_down_or_ragdolled;
    let (Some(ch), Some(rd)) = (world.get::<Character>(c), world.get::<Ragdoll>(c)) else {
        return false;
    };
    rd.can_enter() == abyssal_content::characters::CanEnterSubmarine::True
        && containable(world, c)
        && (knocked_down_or_ragdolled(ch)
            || rd.hands_locked()
            || crate::sim::talents::is_pet(world, c))
}

/// Accessible container (`item-containers.md` §11.1).
pub fn container_accessible(world: &World, e: Entity, index: usize) -> bool {
    let (Some(store), Some(id)) = (world.get_resource::<Inventories>(), game_id(world, e)) else {
        return true;
    };
    let Some(inv) = store.owned_by(id).get(index).and_then(|&i| store.get(i)) else {
        return true;
    };
    let Some(c) = inv.container() else {
        return true;
    };
    if !c.def.allow_access {
        return false;
    }
    if c.def.access_only_when_broken {
        return world
            .get::<ItemCondition>(e)
            .is_some_and(|c| c.value <= 0.0);
    }
    true
}

/// The generic required-items check (§3.8): `Equipped` rules against the
/// held items, then `Picked` rules against the whole inventory.
pub fn generic_required_items(
    world: &World,
    character: Entity,
    asker: Entity,
    c: &ComponentInteraction,
) -> (bool, Option<String>) {
    let rules: Vec<&ItemRequirement> = c
        .required
        .iter()
        .filter(|r| matches!(r.kind, RequirementKind::Equipped | RequirementKind::Picked))
        .collect();
    if rules.is_empty() {
        return (true, None);
    }
    let Some(id) = game_id(world, character) else {
        return (false, None);
    };
    let (Some(store), Some(defs), Some(placements)) = (
        world.get_resource::<Inventories>(),
        world.get_resource::<InventoryDefs>(),
        world.get_resource::<Placements>(),
    ) else {
        return (false, None);
    };
    let Some(inv) = store.character_inventory(id) else {
        return (false, None);
    };
    let held = store.held_items(id);
    let all = store.get(inv).map(|i| i.all_items()).unwrap_or_default();
    // Equipped rules first, then Picked rules (§3.8).
    let mut ordered = Vec::new();
    for kind in [RequirementKind::Equipped, RequirementKind::Picked] {
        let pool = if kind == RequirementKind::Equipped {
            &held
        } else {
            &all
        };
        for rule in rules.iter().filter(|r| r.kind == kind) {
            let any = pool.iter().any(|&x| {
                candidate(world, defs, placements, x)
                    .is_some_and(|(c, card)| rule_matches(world, asker, rule, &c, card))
            });
            ordered.push((*rule, any));
        }
    }
    fold_rules(&ordered)
}

/// `HasAccess` of a component (`doors.md` §5, `ai-pathfinding.md` §7.3):
/// simpler than [`generic_required_items`] — only the `Picked` rules
/// count, any one matched by an inventory item (ID cards also passing the
/// card check) grants access; a component whose rules are all `Contained`
/// or `Container` is always accessible.
pub fn has_access(
    world: &World,
    character: Entity,
    asker: Entity,
    c: &ComponentInteraction,
) -> bool {
    if c.required.iter().all(|r| {
        matches!(
            r.kind,
            RequirementKind::Contained | RequirementKind::Container
        )
    }) {
        return true;
    }
    let Some(id) = game_id(world, character) else {
        return false;
    };
    let (Some(store), Some(defs), Some(placements)) = (
        world.get_resource::<Inventories>(),
        world.get_resource::<InventoryDefs>(),
        world.get_resource::<Placements>(),
    ) else {
        return false;
    };
    let Some(inv) = store.character_inventory(id) else {
        return false;
    };
    let all = store.get(inv).map(|i| i.all_items()).unwrap_or_default();
    c.required
        .iter()
        .filter(|r| r.kind == RequirementKind::Picked)
        .any(|rule| {
            all.iter().any(|&x| {
                candidate(world, defs, placements, x)
                    .is_some_and(|(cand, card)| rule_matches(world, asker, rule, &cand, card))
            })
        })
}

/// The running result of §3.8 over rules in check order with "any item
/// matched" per rule: optional rules can only turn it on; a failing
/// non-optional rule stops the scan. The message is that of the first rule
/// that has one and left the result off.
pub fn fold_rules(rules: &[(&ItemRequirement, bool)]) -> (bool, Option<String>) {
    let mut r = false;
    let mut msg: Option<&str> = None;
    for &(rule, any) in rules {
        r = if rule.optional {
            r || any
        } else if any {
            !rule.require_empty
        } else {
            rule.match_on_empty || rule.require_empty
        };
        if !r {
            if !rule.msg.is_empty() {
                msg.get_or_insert(&rule.msg);
            }
            if !rule.optional {
                break;
            }
        }
    }
    (r, msg.filter(|_| !r).map(str::to_owned))
}

/// The character holds (in a hand) an item matching one of the component's
/// `Equipped` rules (crowbar forcing, `doors.md` §5.3).
pub fn holds_equipped_requirement(
    world: &World,
    character: Entity,
    asker: Entity,
    c: &ComponentInteraction,
) -> bool {
    let Some(id) = game_id(world, character) else {
        return false;
    };
    let (Some(store), Some(defs), Some(placements)) = (
        world.get_resource::<Inventories>(),
        world.get_resource::<InventoryDefs>(),
        world.get_resource::<Placements>(),
    ) else {
        return false;
    };
    let held = store.held_items(id);
    c.required
        .iter()
        .filter(|r| r.kind == RequirementKind::Equipped)
        .any(|rule| {
            held.iter().any(|&x| {
                candidate(world, defs, placements, x)
                    .is_some_and(|(c, card)| rule_matches(world, asker, rule, &c, card))
            })
        })
}

/// The character's position in a body space (m).
pub fn solver_position(who: &Who, spaces: &Spaces, sub: Option<usize>) -> Vec2 {
    spaces.to_solver(who.pos, sub)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(optional: bool, require_empty: bool, match_on_empty: bool) -> ItemRequirement {
        ItemRequirement {
            identifiers: vec!["x".into()],
            excluded: Vec::new(),
            kind: RequirementKind::Picked,
            optional,
            ignore_in_editor: false,
            require_empty,
            match_on_empty,
            exclude_broken: true,
            allow_variants: true,
            msg: "m".into(),
        }
    }

    #[test]
    fn required_items_truth_table() {
        let opt = rule(true, false, false);
        let req = rule(false, false, false);
        let empty = rule(false, true, false);
        let on_empty = rule(false, false, true);
        // Only optional rules: no match → no (quirk), a match → yes.
        assert!(!fold_rules(&[(&opt, false), (&opt, false)]).0);
        assert!(fold_rules(&[(&opt, false), (&opt, true)]).0);
        // A later non-optional rule decides after a matched optional one.
        assert_eq!(
            fold_rules(&[(&opt, true), (&req, false)]),
            (false, Some("m".into()))
        );
        assert!(fold_rules(&[(&opt, false), (&req, true)]).0);
        // requireempty: a match fails, no match passes.
        assert!(!fold_rules(&[(&empty, true)]).0);
        assert!(fold_rules(&[(&empty, false)]).0);
        // matchonempty passes without a match.
        assert!(fold_rules(&[(&on_empty, false)]).0);
        // A failing rule stops the scan: later optional matches do not help.
        assert!(!fold_rules(&[(&req, false), (&opt, true)]).0);
    }

    #[test]
    fn spaces_convert_between_frames() {
        let s = Spaces {
            world: vec![[1000.0, 500.0]],
            hidden: vec![[0.0, 40_000.0]],
        };
        assert_eq!(s.position(Some(0)), [1000.0, -39_500.0]);
        let p = s.to_solver([1100.0, 600.0], Some(0));
        let back = s.to_world(p, Some(0));
        assert!((back[0] - 1100.0).abs() < 1e-2 && (back[1] - 600.0).abs() < 1e-2);
        assert_eq!(s.position(None), [0.0, 0.0]);
    }
}
