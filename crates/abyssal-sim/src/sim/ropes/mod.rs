// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Ropes: the `Rope` item component of harpoon spears, coilgun and railgun
//! harpoons and monster tendons. A rope is a set of forces between its
//! source (the launcher item or a limb) and its target (the projectile
//! item), plus the rules that snap it; there is no joint and no length
//! state.
//!
//! Rules: `docs/specs/ropes.md` (§3 ends and bodies, §4 attaching, §5 the
//! update, §7 snapping, §8 character flags, §11–§12 client hooks); the
//! formulas are in [`rules`]. Implementation status: the spec's last
//! section.
//!
//! Design: a [`Rope`] component is created on a projectile item the first
//! time a rope is attached to it (the prefab data lives in the
//! [`RopeLibrary`]). The update runs in the item stage right after the
//! projectile's own update (impacts and sticking of the tick are applied
//! first, §1). Snaps and the reel state go to the client as
//! [`RopeEvent`]s and [`RopeView`]s. Multiplayer is not modelled: the two
//! client decisions of the spec (`ropes.md` "Decisions for the user") are
//! hooks at [`set_snapped`].

pub mod rules;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::status_effects::ActionType;
use abyssal_physics::{BodyHandle, BodyType, Vec2};
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use super::characters::{Character, Ragdoll};
use super::effects::{ApplyArgs, apply_component_effects};
use super::weapons::{self, Weapon};
use super::{EntityOrder, GameId, ItemRef, Physics, StructureRef, SubIndex};
use crate::EntityId;
use crate::physics::{DISPLAY_TO_SIM, category};

use rules::RopeDef;

/// One tick (s).
const DT: f32 = super::clock::STEP as f32;

/// The rope data of every item prefab with a `<Rope>` component.
#[derive(Resource, Debug, Default, Clone)]
pub struct RopeLibrary(pub Vec<Option<(usize, RopeDef)>>);

/// Builds the rope library from the item prefabs.
pub fn build(world: &mut World, prefabs: &MapPrefabs) {
    let lib = prefabs
        .items
        .iter()
        .map(|p| {
            p.components
                .iter()
                .position(|c| c.name.eq_ignore_ascii_case("rope"))
                .map(|k| (k, RopeDef::parse(&p.components[k].element)))
        })
        .collect();
    world.insert_resource(RopeLibrary(lib));
    world.insert_resource(RopeEvents::default());
}

/// The source end of a rope (§3.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RopeSource {
    /// A launcher item (handheld weapon, turret) or any positioned item.
    Item(Entity),
    /// A limb: the character and the limb index.
    Limb(Entity, usize),
}

/// Runtime state of a rope (§2.4).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct Rope {
    /// The data.
    pub def: RopeDef,
    /// Component index.
    pub component: usize,
    /// Source end.
    pub source: Option<RopeSource>,
    /// Target end (the projectile item).
    pub target: Option<Entity>,
    /// Launch direction (limb sources, §3.1; kept across attachments).
    pub launch_dir: Option<[f32; 2]>,
    /// `snapped`.
    pub snapped: bool,
    /// Snap animation timer (s).
    pub snap_timer: f32,
    /// Collision ray timer (s).
    pub ray_timer: f32,
    /// Current length L (px).
    pub length: f32,
    /// Reeling in this update.
    pub reeling: bool,
    /// The previous update's reeling flag (the reel sound reads it, §12).
    pub reeling_before: bool,
    /// Active (updates run).
    pub active: bool,
    /// The projectile joined the item's update list before the rope, so
    /// the projectile updates first (`ropes.md` §1: activation order).
    pub projectile_first: bool,
}

/// The character rope flags (§8): holding, hanging, dragged, each with
/// its "set this tick" companion.
#[derive(Component, Debug, Clone, Copy, PartialEq, Default)]
pub struct RopeFlags {
    /// Holding a rope.
    pub holding: bool,
    /// Hanging on a rope.
    pub hanging: bool,
    /// Dragged by a rope.
    pub dragged: bool,
    set: [bool; 3],
}

/// What the client hears and draws (§11–§12).
#[derive(Debug, Clone, PartialEq)]
pub enum RopeEvent {
    /// A rope snapped (single player: the snap sound at both ends, §7.1).
    Snapped {
        /// The rope item.
        item: EntityId,
        /// Its prefab.
        prefab: usize,
        /// Source world position (px).
        source: [f32; 2],
        /// Target world position (px).
        target: [f32; 2],
    },
}

/// The event outbox.
#[derive(Resource, Debug, Default)]
pub struct RopeEvents(pub Vec<RopeEvent>);

/// A rope as the client draws it (§11).
#[derive(Debug, Clone, PartialEq)]
pub struct RopeView {
    /// The rope item.
    pub item: EntityId,
    /// Its prefab.
    pub prefab: usize,
    /// The `<Rope>` component index.
    pub component: usize,
    /// The rope data.
    pub def: RopeDef,
    /// Start point (world px, §3.2 logic start).
    pub start: [f32; 2],
    /// The source is a turret (draw adds the barrel length, §11.2).
    pub turret_source: Option<EntityId>,
    /// Target world position (px).
    pub target: [f32; 2],
    /// Target body angle (rad, counter-clockwise) and facing left.
    pub target_angle: f32,
    /// The target faces left.
    pub target_flipped: bool,
    /// Snapped, with its timer.
    pub snapped: bool,
    /// Snap timer (s).
    pub snap_timer: f32,
    /// The previous update's reeling flag and the last length (px).
    pub reeling: bool,
    /// Length (px).
    pub length: f32,
}

// ---------------------------------------------------------------------------
// Ends and positions (§3)
// ---------------------------------------------------------------------------

fn character_removed(world: &World, c: Entity) -> bool {
    world.get_entity(c).is_err() || world.get::<Character>(c).is_none_or(|x| x.removed)
}

fn item_removed(world: &World, e: Entity) -> bool {
    world.get_entity(e).is_err() || !world.resource::<EntityOrder>().items.contains(&e)
}

fn source_removed(world: &World, s: RopeSource) -> bool {
    match s {
        RopeSource::Item(e) => item_removed(world, e) && world.get::<Character>(e).is_none(),
        RopeSource::Limb(c, i) => {
            character_removed(world, c)
                || world
                    .get::<Ragdoll>(c)
                    .is_none_or(|rd| rd.limbs.get(i).is_none_or(|l| l.severed))
        }
    }
}

/// World position of a limb (px).
fn limb_position(world: &World, c: Entity, i: usize) -> Option<[f32; 2]> {
    let rd = world.get::<Ragdoll>(c)?;
    let body = rd.limbs.get(i)?.body;
    let p = world
        .resource::<Physics>()
        .0
        .solver()
        .body(body)?
        .position();
    Some(weapons::to_world(world, rd.sub, p))
}

/// The source's plain world position.
fn source_position(world: &World, s: RopeSource) -> Option<[f32; 2]> {
    match s {
        RopeSource::Item(e) => Some(weapons::item_world_position(world, e)),
        RopeSource::Limb(c, i) => limb_position(world, c, i),
    }
}

/// §3.2: the rope start (turret barrel pivot, ranged weapon barrel, else
/// the source's world position).
fn start_position(world: &World, s: RopeSource) -> Option<[f32; 2]> {
    if let RopeSource::Item(e) = s
        && let Some(w) = world.get::<Weapon>(e)
    {
        if w.turret.is_some() {
            return weapons::turret::barrel_pivot(world, e);
        }
        if let Some(def) = &w.defs.defs.ranged
            && let Some(holder) = w.hold.holder
            && let Some(pose) = weapons::hold::pose(world, holder, e)
        {
            let scale = weapons::item_scale(world, e);
            let p = pose.point(def.barrel_pos, scale);
            return Some(weapons::to_world(world, pose.space, p));
        }
    }
    source_position(world, s)
}

/// The character owning an item through the inventories (holder first).
fn owner_character(world: &World, e: Entity) -> Option<Entity> {
    if let Some(h) = world.get::<Weapon>(e).and_then(|w| w.hold.holder) {
        return Some(h);
    }
    let id = world.get::<GameId>(e)?.0;
    let store = world.get_resource::<super::inventory::Inventories>()?;
    let inv = store.parent(id)?;
    let owner = store.get(inv)?.owner_character()?;
    weapons::entity_of(world, owner)
}

fn collider_body(world: &World, c: Entity) -> Option<BodyHandle> {
    world.get::<Ragdoll>(c)?.collider().map(|x| x.body)
}

/// The projectile's stick of an item.
fn stick_of(world: &World, e: Entity) -> Option<weapons::projectile::Stick> {
    world.get::<Weapon>(e)?.projectile.as_ref()?.stick
}

/// §3.3: the body a force pulls on for an item end.
fn item_pull_body(world: &World, e: Entity) -> Option<BodyHandle> {
    if let Some(owner) = owner_character(world, e) {
        if character_removed(world, owner) {
            return None;
        }
        return collider_body(world, owner);
    }
    let physics = &world.resource::<Physics>().0;
    if let Some(st) = stick_of(world, e) {
        return match st.entity {
            Some(t) if world.get::<Ragdoll>(t).is_some() => {
                // A limb: its body; the collider: none.
                (collider_body(world, t) != Some(st.target)).then_some(st.target)
            }
            Some(t) if world.get::<StructureRef>(t).is_some() => world
                .get::<SubIndex>(t)
                .and_then(|s| physics.submarine_body(s.0)),
            Some(_) => Some(st.target),
            None => physics.submarine_of_body(st.target).map(|_| st.target),
        };
    }
    if let Some(b) = world.get::<Weapon>(e).and_then(|w| w.body) {
        return Some(b.handle);
    }
    if let Some(id) = world.get::<GameId>(e).map(|g| g.0)
        && let Some(b) = physics.body(id)
    {
        return Some(b);
    }
    // Turrets and other static-body items: their submarine's body.
    let sub = world.get::<SubIndex>(e)?.0;
    world.get::<ItemRef>(e)?;
    physics.submarine_body(sub)
}

/// §3.3 for a source end.
fn source_pull_body(world: &World, s: RopeSource) -> Option<BodyHandle> {
    match s {
        RopeSource::Item(e) => item_pull_body(world, e),
        RopeSource::Limb(c, i) => world.get::<Ragdoll>(c)?.limbs.get(i).map(|l| l.body),
    }
}

/// §3.4: the target mass for `TargetMinMass`.
fn target_mass(world: &World, st: &weapons::projectile::Stick) -> f32 {
    let physics = &world.resource::<Physics>().0;
    let Some(body) = physics.solver().body(st.target) else {
        return f32::INFINITY;
    };
    if body.body_type() != BodyType::Dynamic {
        return f32::INFINITY;
    }
    match st.entity {
        Some(t) if world.get::<Ragdoll>(t).is_some() => {
            world.get::<Ragdoll>(t).map_or(0.0, |r| r.mass)
        }
        Some(t) if world.get::<StructureRef>(t).is_some() => f32::INFINITY,
        Some(_) => body.mass(),
        None => f32::INFINITY,
    }
}

/// The character a stick body belongs to.
fn stuck_character(st: &weapons::projectile::Stick, world: &World) -> Option<Entity> {
    st.entity.filter(|t| world.get::<Character>(*t).is_some())
}

// ---------------------------------------------------------------------------
// Attach and snap (§4, §7)
// ---------------------------------------------------------------------------

/// The rope of an item, created from the library on first use.
fn ensure_rope(world: &mut World, e: Entity) -> bool {
    if world.get::<Rope>(e).is_some() {
        return true;
    }
    let Some(prefab) = world.get::<ItemRef>(e).map(|r| r.prefab) else {
        return false;
    };
    let Some((component, def)) = world
        .get_resource::<RopeLibrary>()
        .and_then(|l| l.0.get(prefab).copied().flatten())
    else {
        return false;
    };
    world.entity_mut(e).insert(Rope {
        def,
        component,
        source: None,
        target: None,
        launch_dir: None,
        snapped: false,
        snap_timer: 0.0,
        ray_timer: 0.0,
        length: 0.0,
        reeling: false,
        reeling_before: false,
        active: false,
        projectile_first: true,
    });
    true
}

fn projectile_active(world: &World, e: Entity) -> bool {
    world
        .get::<Weapon>(e)
        .and_then(|w| w.projectile.as_ref())
        .is_some_and(|p| p.active)
}

/// §1: the projectile of item `e` became active; with the rope already
/// active it joins the list after it, so the rope updates first.
pub(crate) fn projectile_activated(world: &mut World, e: Entity) {
    if let Some(mut r) = world.get_mut::<Rope>(e)
        && r.active
    {
        r.projectile_first = false;
    }
}

/// True when the rope of item `e` updates before its projectile.
pub(crate) fn rope_first(world: &World, e: Entity) -> bool {
    world
        .get::<Rope>(e)
        .is_some_and(|r| r.active && !r.projectile_first)
}

/// True when the item's prefab has a rope.
pub fn has_rope(world: &World, e: Entity) -> bool {
    world.get::<Rope>(e).is_some()
        || world.get::<ItemRef>(e).is_some_and(|r| {
            world
                .get_resource::<RopeLibrary>()
                .is_some_and(|l| l.0.get(r.prefab).is_some_and(Option::is_some))
        })
}

/// §4.1: attaches the rope of item `target` between `source` and it.
pub fn attach(world: &mut World, target: Entity, source: RopeSource) {
    if !ensure_rope(world, target) {
        return;
    }
    let launch = match source {
        RopeSource::Limb(c, i) => world.get::<Ragdoll>(c).and_then(|rd| {
            let l = rd.limbs.get(i)?;
            let angle = world.resource::<Physics>().0.solver().body(l.body)?.angle();
            // Sprite orientation offsets are not modelled per limb yet: 90°.
            let orientation = std::f32::consts::FRAC_PI_2;
            let a = angle - (orientation - std::f32::consts::FRAC_PI_2) * rd.dir;
            Some([a.cos(), a.sin()])
        }),
        RopeSource::Item(_) => None,
    };
    let component = {
        let Some(mut r) = world.get_mut::<Rope>(target) else {
            return;
        };
        r.target = Some(target);
        r.source = Some(source);
        if launch.is_some() {
            r.launch_dir = launch;
        }
        r.component
    };
    set_snapped(world, target, false);
    let position = weapons::item_world_position(world, target);
    apply_component_effects(
        world,
        target,
        component,
        ActionType::OnUse,
        &ApplyArgs {
            position: Some(position),
            ..ApplyArgs::new(1.0)
        },
    );
    // §1: a rope that becomes active joins the end of the update list.
    let projectile_active = projectile_active(world, target);
    if let Some(mut r) = world.get_mut::<Rope>(target) {
        if !r.active {
            r.projectile_first = projectile_active;
        }
        r.active = true;
    }
}

/// §7.1: the snapped flag setter. Single player: a real change to true
/// with both ends present plays the snap sound at both ends.
// Decisions for the user (ropes.md §12, §16): multiplayer clients never
// play the snap sound and keep a stale snap timer. Networking does not
// exist yet; the hook for both is here.
pub fn set_snapped(world: &mut World, e: Entity, value: bool) {
    let Some(r) = world.get::<Rope>(e).cloned() else {
        return;
    };
    if r.snapped == value {
        return;
    }
    if let Some(mut x) = world.get_mut::<Rope>(e) {
        x.snapped = value;
        if !value {
            x.snap_timer = 0.0;
        }
    }
    if value
        && let (Some(s), Some(t)) = (r.source, r.target)
        && RopeSource::Item(t) != s
    {
        let source = source_position(world, s).unwrap_or([0.0; 2]);
        let target = weapons::item_world_position(world, t);
        let (Some(item), Some(prefab)) = (
            world.get::<GameId>(e).map(|g| g.0),
            world.get::<ItemRef>(e).map(|p| p.prefab),
        ) else {
            return;
        };
        if let Some(mut out) = world.get_resource_mut::<RopeEvents>() {
            out.0.push(RopeEvent::Snapped {
                item,
                prefab,
                source,
                target,
            });
            if out.0.len() > 1024 {
                out.0.drain(..512);
            }
        }
    }
}

/// Snaps the rope of item `e`, if it has an active one.
pub fn snap(world: &mut World, e: Entity) {
    if world.get::<Rope>(e).is_some_and(|r| r.active) {
        set_snapped(world, e, true);
    }
}

/// §4.3 turret rule, then the attach: a turret launched `projectile`.
pub fn turret_launched(
    world: &mut World,
    turret: Entity,
    projectile: Entity,
    previous: Option<Entity>,
) {
    if !has_rope(world, projectile) {
        return;
    }
    if let Some(prev) = previous.filter(|&p| p != projectile)
        && world
            .get::<Rope>(prev)
            .is_some_and(|r| r.def.snap_when_fired_again)
    {
        snap(world, prev);
    }
    attach(world, projectile, RopeSource::Item(turret));
}

/// The holdable's rope checks (§7.2 "not aimed", "not in hands"): the rope
/// of the weapon's last projectile snaps.
pub fn holdable_check(world: &mut World, weapon: Entity, aiming: bool, in_hands: bool) {
    let Some(last) = world
        .get::<Weapon>(weapon)
        .and_then(|w| w.ranged)
        .and_then(|r| r.last_projectile)
    else {
        return;
    };
    let Some(r) = world.get::<Rope>(last).cloned() else {
        return;
    };
    if !r.active || r.snapped {
        return;
    }
    if !in_hands {
        snap(world, last);
        return;
    }
    let in_inventory = world.get::<GameId>(last).is_some_and(|g| {
        world
            .get_resource::<super::inventory::Inventories>()
            .is_some_and(|s| s.parent(g.0).is_some())
    });
    if !aiming && r.def.snap_when_not_aimed && !in_inventory {
        snap(world, last);
    }
}

// ---------------------------------------------------------------------------
// Update (§5)
// ---------------------------------------------------------------------------

fn with_rope(world: &mut World, e: Entity, f: impl FnOnce(&mut Rope)) {
    if let Some(mut r) = world.get_mut::<Rope>(e) {
        f(&mut r);
    }
}

fn deactivate(world: &mut World, e: Entity) {
    with_rope(world, e, |r| {
        r.source = None;
        r.target = None;
        r.active = false;
    });
}

/// The capped force of §5.9 (the shared helper, `physics.md` §6.6) on a
/// dynamic body.
fn apply_force(world: &mut World, body: BodyHandle, force: [f32; 2], cap: f32) {
    let Some(mut physics) = world.get_resource_mut::<Physics>() else {
        return;
    };
    let solver = physics.0.solver_mut();
    let Some(b) = solver.body(body) else {
        return;
    };
    if b.body_type() != BodyType::Dynamic {
        return;
    }
    let Some(f) = crate::physics::limit_force(
        Vec2::new(force[0], force[1]),
        b.linear_velocity(),
        b.mass(),
        cap,
    ) else {
        return;
    };
    if let Err(e) = solver.apply_force_at_origin(body, f) {
        tracing::debug!("rope force: {e}");
    }
}

fn body_velocity(world: &World, body: BodyHandle) -> [f32; 2] {
    world
        .resource::<Physics>()
        .0
        .solver()
        .body(body)
        .map_or([0.0; 2], |b| {
            let v = b.linear_velocity();
            [v.x, v.y]
        })
}

fn body_mass(world: &World, body: BodyHandle) -> f32 {
    world
        .resource::<Physics>()
        .0
        .solver()
        .body(body)
        .map_or(0.0, |b| b.mass())
}

/// The character a body belongs to (its collider or a limb).
fn body_character(world: &World, body: BodyHandle) -> Option<Entity> {
    world
        .resource::<EntityOrder>()
        .characters
        .iter()
        .copied()
        .find(|&c| {
            world.get::<Ragdoll>(c).is_some_and(|rd| {
                rd.collider().is_some_and(|x| x.body == body)
                    || rd.limbs.iter().any(|l| l.body == body)
            })
        })
}

/// One rope update in the item stage (§5).
pub(crate) fn update(world: &mut World, e: Entity) {
    let Some(rope) = world.get::<Rope>(e).cloned() else {
        return;
    };
    if !rope.active {
        return;
    }
    with_rope(world, e, |r| {
        r.reeling_before = r.reeling;
        r.reeling = false;
    });
    let user = world
        .get::<Weapon>(e)
        .and_then(|w| w.projectile.as_ref())
        .and_then(|p| p.user);
    // §5.1 validity.
    let (Some(source), Some(target)) = (rope.source, rope.target) else {
        deactivate(world, e);
        return;
    };
    if item_removed(world, target)
        || source_removed(world, source)
        || user.is_some_and(|u| character_removed(world, u))
    {
        deactivate(world, e);
        return;
    }
    // §5.2 snapped.
    if rope.snapped {
        with_rope(world, e, |r| {
            r.snap_timer += DT;
            if r.snap_timer >= r.def.snap_anim_duration {
                r.active = false;
            }
        });
        return;
    }
    let def = rope.def;
    // §5.3 length and angle.
    let Some(start) = start_position(world, source) else {
        return;
    };
    let target_pos = weapons::item_world_position(world, target);
    let v = [target_pos[0] - start[0], target_pos[1] - start[1]];
    let dist2 = v[0] * v[0] + v[1] * v[1];
    if dist2 > def.max_length * def.max_length {
        set_snapped(world, e, true);
        return;
    }
    if def.max_angle < 180.0 && dist2 > rules::ANGLE_MIN_SQUARED {
        let launch = match rope.launch_dir {
            Some(l) => l,
            None => {
                with_rope(world, e, |r| r.launch_dir = Some(v));
                v
            }
        };
        if rules::rope_angle(launch, v) > def.max_angle {
            set_snapped(world, e, true);
            return;
        }
    }
    // §5 step 7: forces need a projectile.
    let Some(projectile) = world.get::<Weapon>(e).and_then(|w| w.projectile.clone()) else {
        return;
    };
    // §5.4 collision ray.
    if def.snap_on_collision {
        let mut timer = rope.ray_timer + DT;
        if timer > rules::RAY_INTERVAL {
            if ray_blocked(world, source, target, &projectile) {
                with_rope(world, e, |r| r.ray_timer = timer);
                set_snapped(world, e, true);
                return;
            }
            timer = 0.0;
        }
        with_rope(world, e, |r| r.ray_timer = timer);
    }
    // Step 9: direction and length.
    let length = dist2.sqrt();
    let d = if length > rules::NORMALISE_MIN {
        [v[0] / length, v[1] / length]
    } else {
        v
    };
    with_rope(world, e, |r| r.length = length);
    // §5.5 projectile pull.
    if def.projectile_pull.abs() > rules::FORCE_EPSILON
        && let Some(b) = world.get::<Weapon>(e).and_then(|w| w.body)
    {
        apply_force(
            world,
            b.handle,
            [-d[0] * def.projectile_pull, -d[1] * def.projectile_pull],
            rules::MAX_VELOCITY,
        );
    }
    // Step 11: the rest only while stuck.
    let Some(stick) = projectile.stick else {
        return;
    };
    let mass_t = target_mass(world, &stick);
    let stuck = stuck_character(&stick, world);
    character_flags(world, user, projectile.launcher, stuck);
    source_pull(
        world, e, &def, source, target, user, stuck, mass_t, length, d,
    );
    target_pull(world, e, &def, target, user, stuck, length, d);
}

/// §5.6.
fn character_flags(
    world: &mut World,
    user: Option<Entity>,
    launcher: Option<Entity>,
    stuck: Option<Entity>,
) {
    let Some(user) = user else {
        return;
    };
    let holdable_launcher = launcher.is_none_or(|l| {
        world
            .get::<Weapon>(l)
            .is_some_and(|w| !w.defs.defs.holdables.is_empty() && w.turret.is_none())
    });
    if !holdable_launcher {
        return;
    }
    set_flag(world, user, 0);
    if let Some(c) = stuck {
        set_flag(world, c, 2);
    }
    let in_water = world.get::<Ragdoll>(user).is_some_and(|r| r.in_water);
    if in_water {
        set_flag(world, user, 1);
        // Hanging: pull joints reset, off the ground, no levitation.
        let rd = world.get::<Ragdoll>(user).cloned();
        if let Some(rd) = rd
            && let Some(mut physics) = world.get_resource_mut::<Physics>()
        {
            rd.reset_pull_joints(physics.0.solver_mut());
        }
        if let Some(mut rd) = world.get_mut::<Ragdoll>(user) {
            rd.on_ground = false;
            rd.levitating = false;
        }
    }
}

fn set_flag(world: &mut World, c: Entity, which: usize) {
    if world.get::<RopeFlags>(c).is_none() {
        world.entity_mut(c).insert(RopeFlags::default());
    }
    if let Some(mut f) = world.get_mut::<RopeFlags>(c) {
        match which {
            0 => f.holding = true,
            1 => f.hanging = true,
            _ => f.dragged = true,
        }
        f.set[which] = true;
    }
}

/// §8: the per-cycle reset after the animation stage.
pub(crate) fn reset_flags(world: &mut World) {
    let characters = world.resource::<EntityOrder>().characters.clone();
    for c in characters {
        if let Some(mut f) = world.get_mut::<RopeFlags>(c) {
            if !f.set[0] {
                f.holding = false;
            }
            if !f.set[1] {
                f.hanging = false;
            }
            if !f.set[2] {
                f.dragged = false;
            }
            f.set = [false; 3];
        }
    }
}

/// §5.7.
#[allow(clippy::too_many_arguments)]
fn source_pull(
    world: &mut World,
    e: Entity,
    def: &RopeDef,
    source: RopeSource,
    target: Entity,
    user: Option<Entity>,
    stuck: Option<Entity>,
    mass_t: f32,
    length: f32,
    d: [f32; 2],
) {
    if def.source_pull.abs() <= rules::FORCE_EPSILON
        || mass_t <= def.target_min_mass
        || length <= def.min_pull_distance
    {
        return;
    }
    let Some(s) = source_pull_body(world, source) else {
        return;
    };
    let s_character = body_character(world, s);
    if let (Some(_), Some(user)) = (s_character, user) {
        let (in_water, ragdolled) = (
            world.get::<Ragdoll>(user).is_some_and(|r| r.in_water),
            world.get::<Character>(user).is_some_and(|c| c.ragdolled),
        );
        let live_target = stuck.is_some_and(|c| {
            world
                .get::<Character>(c)
                .is_some_and(|x| !x.removed && !x.incapacitated && x.alive)
        });
        let (reeling, k, force) = rules::holder_source_force(
            def,
            rules::SourceInputs {
                in_water,
                ragdolled,
                live_target,
                length,
            },
        );
        if !reeling {
            return;
        }
        with_rope(world, e, |r| r.reeling = true);
        apply_force(world, s, [d[0] * force, d[1] * force], rules::MAX_VELOCITY);
        let Some(t) = item_pull_body(world, target) else {
            return;
        };
        let (vt, vs) = (body_velocity(world, t), body_velocity(world, s));
        let (mt, ms) = (body_mass(world, t), body_mass(world, s));
        if stuck.is_some() {
            for f in rules::velocity_terms(d, vt, mt, vs, ms, k) {
                apply_force(world, s, f, rules::MAX_VELOCITY);
            }
            catch_up(world, user, s);
        } else {
            apply_force(world, s, [vt[0] * ms, vt[1] * ms], rules::MAX_VELOCITY);
        }
        return;
    }
    let Some(sp) = source_position(world, source) else {
        return;
    };
    let tp = weapons::item_world_position(world, target);
    let distance = (tp[0] - sp[0]).hypot(tp[1] - sp[1]);
    let force = rules::other_source_force(def, distance);
    apply_force(world, s, [d[0] * force, d[1] * force], rules::MAX_VELOCITY);
}

/// §5.7 (a) ragdoll catch-up of the user's main limb.
fn catch_up(world: &mut World, user: Entity, s: BodyHandle) {
    let Some(rd) = world.get::<Ragdoll>(user).cloned() else {
        return;
    };
    let Some(main) = rd.main_limb().and_then(|i| rd.limbs.get(i)).cloned() else {
        return;
    };
    let Some(mut physics) = world.get_resource_mut::<Physics>() else {
        return;
    };
    let solver = physics.0.solver_mut();
    let (Some(sb), Some(mb)) = (solver.body(s), solver.body(main.body)) else {
        return;
    };
    let (sp, theta) = (sb.position(), sb.angle());
    let delta = (mb.position() - sp).length();
    let Some(strength) = rules::catch_up_strength(delta) else {
        return;
    };
    let off = rules::CATCH_UP.2;
    let target = sp + Vec2::new((-theta).sin() * off, (-theta).cos() * off);
    super::characters::anim::move_limb(solver, &main, target, strength, false);
}

/// §5.8.
#[allow(clippy::too_many_arguments)]
fn target_pull(
    world: &mut World,
    e: Entity,
    def: &RopeDef,
    target: Entity,
    user: Option<Entity>,
    stuck: Option<Entity>,
    length: f32,
    d: [f32; 2],
) {
    if def.target_pull.abs() <= rules::FORCE_EPSILON {
        return;
    }
    if user.is_some_and(|u| world.get::<Character>(u).is_some_and(|c| c.ragdolled)) {
        return;
    }
    let Some(t) = item_pull_body(world, target) else {
        return;
    };
    let info = stuck.and_then(|c| {
        let ch = world.get::<Character>(c)?;
        let rd = world.get::<Ragdoll>(c)?;
        Some(rules::StuckCharacter {
            ragdolled: ch.ragdolled,
            unconscious: ch.incapacitated || !ch.alive,
            in_water: rd.in_water,
        })
    });
    let Some((force, cap)) = rules::target_force(def, length, info) else {
        return;
    };
    apply_force(world, t, [-d[0] * force, -d[1] * force], cap);
    let Some(c) = stuck else {
        return;
    };
    let Some(collider) = collider_body(world, c) else {
        return;
    };
    with_rope(world, e, |r| r.reeling = true);
    let (in_water, on_ground, movement, mass) = match world.get::<Ragdoll>(c) {
        Some(rd) => (
            rd.in_water,
            rd.on_ground,
            [rd.target_movement.x, rd.target_movement.y],
            rd.mass,
        ),
        None => return,
    };
    if !(in_water || on_ground) {
        return;
    }
    let able = world
        .get::<Character>(c)
        .is_some_and(|x| !x.ragdolled && !x.incapacitated && x.alive);
    let multiplier = rules::escape_multiplier(def, able, movement, d, mass);
    apply_force(
        world,
        collider,
        [-d[0] * force * multiplier, -d[1] * force * multiplier],
        cap,
    );
}

/// §5.4: a level wall or another submarine between the two ends.
fn ray_blocked(
    world: &World,
    source: RopeSource,
    target: Entity,
    projectile: &weapons::projectile::ProjectileState,
) -> bool {
    let Some(a) = source_position(world, source) else {
        return false;
    };
    let b = weapons::item_world_position(world, target);
    let (p1, p2) = (
        Vec2::new(a[0] * DISPLAY_TO_SIM, a[1] * DISPLAY_TO_SIM),
        Vec2::new(b[0] * DISPLAY_TO_SIM, b[1] * DISPLAY_TO_SIM),
    );
    if (p2 - p1).length() < 0.01 {
        return false;
    }
    let physics = &world.resource::<Physics>().0;
    // Submarines the ray may cross: those in the hit list, the target's
    // and the source's.
    let mut allowed: Vec<usize> = Vec::new();
    for h in &projectile.hits {
        if let Some(s) = physics.submarine_of_body(*h) {
            allowed.push(s);
        }
    }
    let target_sub = projectile
        .stick
        .and_then(|st| physics.submarine_of_body(st.target))
        .or_else(|| world.get::<SubIndex>(target).map(|s| s.0));
    allowed.extend(target_sub);
    let source_sub = match source {
        RopeSource::Item(s) => world.get::<SubIndex>(s).map(|x| x.0),
        RopeSource::Limb(c, _) => world.get::<Ragdoll>(c).and_then(|r| r.sub),
    };
    allowed.extend(source_sub);
    let solver = physics.solver();
    let mut blocked = false;
    solver.ray_cast_filtered(
        p1,
        p2,
        category::LEVEL | category::WALL,
        |fh, _, _, fraction| {
            let Some(f) = solver.fixture(fh) else {
                return -1.0;
            };
            let cats = f.filter().categories;
            if f.is_sensor() || cats == 0 || cats & category::ITEM != 0 {
                return -1.0;
            }
            if cats & !(category::LEVEL | category::WALL) != 0 {
                return -1.0;
            }
            match physics.submarine_of_body(f.body()) {
                Some(s) if allowed.contains(&s) => -1.0,
                Some(_) => {
                    blocked = true;
                    0.0
                }
                // Hidden-space interiors never lie on a world-space ray;
                // anything else with Wall/Level blocks (level walls).
                None => {
                    if physics.submarine_count() > 0 && is_hidden_space(physics, f.body()) {
                        -1.0
                    } else {
                        blocked = true;
                        fraction.min(0.0)
                    }
                }
            }
        },
    );
    blocked
}

/// Interior bodies live in hidden space, far above the level (y > 5 000 m
/// for every sub's hidden position).
fn is_hidden_space(physics: &crate::PhysicsScene, body: BodyHandle) -> bool {
    physics
        .solver()
        .body(body)
        .is_some_and(|b| b.position().y > 50.0)
}

// ---------------------------------------------------------------------------
// Views and the simulation API
// ---------------------------------------------------------------------------

fn view(world: &World, e: Entity) -> Option<RopeView> {
    let r = world.get::<Rope>(e)?;
    let (source, target) = (r.source?, r.target?);
    if item_removed(world, target) || source_removed(world, source) {
        return None;
    }
    // Not drawn while the target is in an inventory (§11.1).
    let tid = world.get::<GameId>(target)?.0;
    if world
        .get_resource::<super::inventory::Inventories>()
        .is_some_and(|s| s.parent(tid).is_some())
    {
        return None;
    }
    let start = start_position(world, source)?;
    let (target_angle, target_flipped) = world
        .get::<Weapon>(target)
        .and_then(|w| w.body)
        .and_then(|b| world.resource::<Physics>().0.solver().body(b.handle))
        .map_or((0.0, false), |b| (b.angle(), b.angle().cos() < 0.0));
    let turret_source = match source {
        RopeSource::Item(s) if world.get::<Weapon>(s).is_some_and(|w| w.turret.is_some()) => {
            world.get::<GameId>(s).map(|g| g.0)
        }
        _ => None,
    };
    Some(RopeView {
        item: world.get::<GameId>(e)?.0,
        prefab: world.get::<ItemRef>(e)?.prefab,
        component: r.component,
        def: r.def,
        start,
        turret_source,
        target: weapons::item_world_position(world, target),
        target_angle,
        target_flipped,
        snapped: r.snapped,
        snap_timer: r.snap_timer,
        reeling: r.reeling_before,
        length: r.length,
    })
}

impl super::Simulation {
    /// Every rope that is drawn (§11.1), in item-list order.
    pub fn ropes(&self) -> Vec<RopeView> {
        let world = self.world();
        world
            .resource::<EntityOrder>()
            .items
            .iter()
            .filter(|&&e| world.get::<Rope>(e).is_some())
            .filter_map(|&e| view(world, e))
            .collect()
    }

    /// The rope of an item (also an inactive one, while both ends exist).
    pub fn rope(&self, item: EntityId) -> Option<RopeView> {
        let e = weapons::entity_of(self.world(), item)?;
        view(self.world(), e)
    }

    /// The rope state of an item: active, snapped, snap timer, length.
    pub fn rope_state(&self, item: EntityId) -> Option<(bool, bool, f32, f32)> {
        let e = weapons::entity_of(self.world(), item)?;
        let r = self.world().get::<Rope>(e)?;
        Some((r.active, r.snapped, r.snap_timer, r.length))
    }

    /// Attaches item `rope_item`'s rope to the item `source` (tests,
    /// scripts). Returns false when either is unknown or it has no rope.
    pub fn attach_rope(&mut self, rope_item: EntityId, source: EntityId) -> bool {
        let (Some(t), Some(s)) = (
            weapons::entity_of(self.world(), rope_item),
            weapons::entity_of(self.world(), source),
        ) else {
            return false;
        };
        if !has_rope(self.world(), t) {
            return false;
        }
        attach(self.world_mut(), t, RopeSource::Item(s));
        true
    }

    /// True when an item's rope updates before its projectile (activation
    /// order, `ropes.md` §1).
    pub fn rope_updates_first(&self, item: EntityId) -> bool {
        weapons::entity_of(self.world(), item).is_some_and(|e| rope_first(self.world(), e))
    }

    /// Snaps an item's rope.
    pub fn snap_rope(&mut self, item: EntityId) -> bool {
        let Some(e) = weapons::entity_of(self.world(), item) else {
            return false;
        };
        snap(self.world_mut(), e);
        true
    }

    /// The rope flags of a character: holding, hanging, dragged (§8).
    pub fn rope_flags(&self, character: EntityId) -> (bool, bool, bool) {
        weapons::entity_of(self.world(), character)
            .and_then(|e| self.world().get::<RopeFlags>(e))
            .map_or((false, false, false), |f| (f.holding, f.hanging, f.dragged))
    }

    /// The rope events since the last call (snap sounds).
    pub fn take_rope_events(&mut self) -> Vec<RopeEvent> {
        self.world_mut()
            .get_resource_mut::<RopeEvents>()
            .map(|mut e| std::mem::take(&mut e.0))
            .unwrap_or_default()
    }
}
