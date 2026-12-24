// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Fixing one hit body: walls, characters and limbs, items (doors and
//! damageable items); the per-hit status effects and the HUD bars.
//!
//! Rules: `docs/specs/repair-tool.md` §7 (`FixBody`), §8.1 (per-hit target
//! sets), §9 (progress values), §10.2 (hit emitters).

use abyssal_content::prefabs::interaction::ComponentRole;
use abyssal_content::status_effects::{ActionType, TargetFlags as F};
use abyssal_content::talents::program::Trigger;
use abyssal_content::talents::stats::StatType;
use abyssal_physics::{BodyHandle, Vec2, World as Solver};
use bevy_ecs::prelude::{Entity, World};

use super::pass::Ctx;
use super::{BAR_SIZE, HitTarget, RepairToolEvent, RepairToolLibrary, RepairToolStates, event};
use crate::physics::{DISPLAY_TO_SIM, limit_force};
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::effects::{EffectRef, EffectStates, ItemFx, StateKey, Target, apply_effect_list};
use crate::sim::hud::{ProgressColors, ProgressKey, ProgressRequest, request_progress};
use crate::sim::interaction::ItemInteract;
use crate::sim::weapons::projectile::{Contacted, classify};
use crate::sim::weapons::{self, Weapon, WeaponLibrary};
use crate::sim::{DoorState, GameId, ItemCondition, ItemRef, Physics, StructureRef, WallState};

// Matches original behaviour: repair-tool.md §1.
const PUSH_SPEED_CAP: f32 = 10.0;
const PUSH_FALLBACK_DIST_SQ: f32 = 0.0001;
// Matches original behaviour: the item bar's "nearly equal" epsilon (§9.2).
const BAR_EPSILON: f32 = 0.0001;

/// The owner type of a body, the multi-hit walk's "kind" (§6.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A wall.
    Structure,
    /// An item.
    Item,
    /// A limb.
    Limb,
    /// A character collider.
    Character,
    /// A submarine body.
    Submarine,
    /// A ballast flora branch (`ballast-flora.md` §10.3).
    FloraBranch,
}

/// The owner of a body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// A wall or platform.
    Structure(Entity),
    /// An item (its body, a door body).
    Item(Entity),
    /// A limb of a character.
    Limb(Entity, usize),
    /// A character's collider.
    Character(Entity),
    /// A submarine body.
    Submarine,
    /// A ballast flora branch body (its user data).
    FloraBranch(u64),
    /// Level rock, or an extra wall of the level with its index.
    Level(Option<usize>),
    /// A level object (its index).
    LevelObject(usize),
    /// No known owner.
    Unknown,
}

impl Owner {
    /// The kind; `None` when unknown.
    pub fn kind(self) -> Option<Kind> {
        Some(match self {
            Self::Structure(_) => Kind::Structure,
            Self::Item(_) => Kind::Item,
            Self::Limb(..) => Kind::Limb,
            Self::Character(_) => Kind::Character,
            Self::Submarine => Kind::Submarine,
            Self::FloraBranch(_) => Kind::FloraBranch,
            Self::Level(_) | Self::LevelObject(_) | Self::Unknown => return None,
        })
    }
}

/// The owner of a body.
pub fn owner_of(world: &World, solver: &Solver, body: BodyHandle) -> Owner {
    if let Some(p) = world.get_resource::<Physics>()
        && (0..p.0.submarine_count()).any(|i| p.0.submarine_body(i) == Some(body))
    {
        return Owner::Submarine;
    }
    if let Some(data) = solver.body(body).map(|b| b.user_data)
        && crate::sim::ballast_flora::decode_body(data).is_some()
    {
        return Owner::FloraBranch(data);
    }
    if let Some(data) = solver.body(body).map(|b| b.user_data)
        && let Some(object) = crate::sim::level_triggers::object_of(data)
    {
        return Owner::LevelObject(object);
    }
    let Some(&fx) = solver.body(body).and_then(|b| b.fixtures().first()) else {
        return Owner::Unknown;
    };
    match classify(world, solver, fx).1 {
        Contacted::Structure(e) => Owner::Structure(e),
        Contacted::Item(e) => Owner::Item(e),
        Contacted::Limb(c, i) => Owner::Limb(c, i),
        Contacted::Collider(c) => Owner::Character(c),
        Contacted::Submarine(_) => Owner::Submarine,
        Contacted::Level(wall) => Owner::Level(wall),
        Contacted::LevelObject(o) => Owner::LevelObject(o),
        Contacted::Other => Owner::Unknown,
    }
}

/// What one hit offers the per-hit effects (§8.1).
#[derive(Debug, Clone, Copy, Default)]
struct Hit {
    item: Option<Entity>,
    structure: Option<Entity>,
    character: Option<Entity>,
    limb: Option<(Entity, u16)>,
}

/// `FixBody` (§7): acts on the hit body; true when it counts as a handled
/// hit for the multi-hit walk.
pub(crate) fn fix_body(
    world: &mut World,
    ctx: &Ctx<'_>,
    space: Option<usize>,
    owner: Owner,
    picked: Vec2,
) -> bool {
    let picked_world = weapons::to_world(world, space, picked);
    match owner {
        Owner::Structure(e) => fix_wall(world, ctx, e, picked_world),
        Owner::Character(c) => fix_character(world, ctx, c, None, picked_world),
        Owner::Limb(c, i) => fix_character(world, ctx, c, Some(i), picked_world),
        Owner::Item(e) => fix_item(world, ctx, e, picked_world),
        // §7.5: fire damage × dt to the branch from the user.
        Owner::FloraBranch(data) => {
            crate::sim::ballast_flora::tool_hit(world, data, ctx.fire_damage * ctx.dt, ctx.user);
            false
        }
        // §7.2: level walls and objects.
        Owner::Level(Some(wall)) => {
            let destructible = world
                .get_resource::<crate::sim::level::LevelState>()
                .and_then(|l| l.runtime.as_ref())
                .is_some_and(|r| r.is_destructible(wall));
            if destructible {
                let amount = -ctx.def.level_wall_fix_amount * ctx.dt;
                crate::sim::sub_level::hit_level_wall(world, wall, picked_world, amount);
            }
            destructible
        }
        // Matches original behaviour: the whole amount in every call.
        Owner::LevelObject(o) => {
            crate::sim::level_triggers::hit(world, o, -ctx.def.level_wall_fix_amount)
        }
        Owner::Level(None) | Owner::Submarine | Owner::Unknown => false,
    }
}

/// §7.1.
fn fix_wall(world: &mut World, ctx: &Ctx<'_>, wall: Entity, picked: [f32; 2]) -> bool {
    let (section, id, sub) = {
        let Some(w) = world.get::<WallState>(wall) else {
            return false;
        };
        if w.platform {
            return false;
        }
        let o = weapons::sub_origin(world, w.sub);
        let rects: Vec<crate::Rect> = w.sections.iter().map(|s| s.rect).collect();
        let local = [picked[0] - o[0], picked[1] - o[1]];
        let Some(section) = w.geometry.find_section(&rects, local, false) else {
            return false;
        };
        (section, w.id, w.sub)
    };
    let facts = world
        .get::<StructureRef>(wall)
        .and_then(|r| {
            world
                .get_resource::<RepairToolLibrary>()?
                .structures
                .get(r.prefab)
                .cloned()
        })
        .unwrap_or_default();
    if !ctx.def.is_fixable(&facts.identifier) {
        return true;
    }
    if ctx.def.is_non_fixable(&facts.identifier, &facts.tags) {
        return false;
    }
    let hit = Hit {
        structure: Some(wall),
        ..Hit::default()
    };
    apply_hit_effects(world, ctx, ActionType::OnUse, hit);
    apply_hit_effects(world, ctx, ActionType::OnSuccess, hit);
    let user_id = ctx.user.and_then(|u| weapons::gid(world, u));
    // §9.1: the bar shows the damage before this call's change.
    if let Some(uid) = user_id
        && let Some(w) = world.get::<WallState>(wall)
        && let Some(s) = w.sections.get(section)
    {
        let o = weapons::sub_origin(world, sub);
        let p = w.geometry.section_position(&s.rect);
        let progress = (w.max_health - s.damage - w.min_health) / (w.max_health - w.min_health);
        let mut r = ProgressRequest::new(
            uid,
            ProgressKey::WallSection { wall: id, section },
            [p[0] + o[0], p[1] + o[1]],
            progress,
        );
        r.size = BAR_SIZE;
        request_progress(world, r);
    }
    hit_event(world, ctx, HitTarget::Structure, picked);
    // §7.1 step 7.
    let amount = ctx.def.structure_fix_amount * ctx.structure_factor(world);
    let fix = if let Some(user) = ctx.user {
        let stat = if amount >= 0.0 {
            StatType::RepairToolStructureRepairMultiplier
        } else {
            StatType::RepairToolStructureDamageMultiplier
        };
        let stat = crate::sim::info::stat_value(world, user, stat.key());
        let quality = weapons::quality_modifier(
            world,
            ctx.item,
            if amount >= 0.0 {
                "repairtoolstructurerepairmultiplier"
            } else {
                "repairtoolstructuredamagemultiplier"
            },
        );
        amount * (1.0 + stat) * (1.0 + quality)
    } else {
        amount
    };
    let outside_leak = |world: &World| {
        world.get::<WallState>(wall).is_some_and(|w| {
            w.is_leaking(section)
                && w.sections[section]
                    .gap
                    .and_then(|g| world.get::<crate::sim::GapState>(g))
                    .is_some_and(|g| !g.is_room_to_room())
        })
    };
    let leaked = outside_leak(world);
    crate::sim::walls::add_damage(world, wall, section, -fix * ctx.dos, user_id, false);
    if leaked
        && !outside_leak(world)
        && let Some(uid) = user_id
    {
        event(world, RepairToolEvent::RepairedOutsideLeak { user: uid });
        if let Some(user) = ctx.user {
            crate::sim::talents::raise_plain(world, user, Trigger::OnRepairedOutsideLeak);
        }
    }
    let neighbours = world
        .get::<WallState>(wall)
        .map(|w| crate::sim::walls::repair_neighbours(w, section))
        .unwrap_or_default();
    for n in neighbours {
        crate::sim::walls::add_damage(world, wall, n, -fix * ctx.dos, None, false);
    }
    true
}

/// §7.3: a character's collider (`limb` = None) or one of its limbs.
fn fix_character(
    world: &mut World,
    ctx: &Ctx<'_>,
    c: Entity,
    limb: Option<usize>,
    picked: [f32; 2],
) -> bool {
    if world.get::<Character>(c).is_none_or(|ch| ch.removed) {
        return false;
    }
    let target = match limb {
        Some(i) => Some(i),
        None => closest_limb(world, c, ctx.tool_world),
    };
    if let Some(i) = target
        && ctx.def.target_force != 0.0
        && let Some(body) = world
            .get::<Ragdoll>(c)
            .and_then(|rd| rd.limbs.get(i).map(|l| l.body))
    {
        let sub = world.get::<Ragdoll>(c).and_then(|rd| rd.sub);
        push(world, body, sub, ctx.tool_world, ctx.def.target_force);
    }
    let hit = Hit {
        character: Some(c),
        limb: target.map(|i| (c, i as u16)),
        ..Hit::default()
    };
    apply_hit_effects(world, ctx, ActionType::OnUse, hit);
    apply_hit_effects(world, ctx, ActionType::OnSuccess, hit);
    hit_event(world, ctx, HitTarget::Character, picked);
    true
}

/// The limb closest to the tool, skipping collision-ignoring, hidden and
/// severed limbs (§7.3).
fn closest_limb(world: &World, c: Entity, tool: [f32; 2]) -> Option<usize> {
    let rd = world.get::<Ragdoll>(c)?;
    let solver = world.get_resource::<Physics>()?.0.solver();
    rd.limbs
        .iter()
        .enumerate()
        .filter(|(_, l)| !l.ignore_collisions && !l.hidden && !l.severed)
        .filter_map(|(i, l)| {
            let p = weapons::to_world(world, rd.sub, solver.body(l.body)?.position());
            let d = (p[0] - tool[0]).powi(2) + (p[1] - tool[1]).powi(2);
            Some((i, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

/// Pushes a body away from the tool with `force`, capped at 10 m/s
/// (§7.3).
fn push(world: &mut World, body: BodyHandle, space: Option<usize>, tool: [f32; 2], force: f32) {
    let Some(p) = world
        .get_resource::<Physics>()
        .and_then(|p| p.0.solver().body(body).map(|b| b.position()))
    else {
        return;
    };
    let target = weapons::to_world(world, space, p);
    let d = [
        (target[0] - tool[0]) * DISPLAY_TO_SIM,
        (target[1] - tool[1]) * DISPLAY_TO_SIM,
    ];
    let len_sq = d[0] * d[0] + d[1] * d[1];
    let dir = if len_sq < PUSH_FALLBACK_DIST_SQ {
        Vec2::new(0.0, 1.0)
    } else {
        let len = len_sq.sqrt();
        Vec2::new(d[0] / len, d[1] / len)
    };
    let Some(mut physics) = world.get_resource_mut::<Physics>() else {
        return;
    };
    let solver = physics.0.solver_mut();
    let Some((velocity, mass)) = solver.body(body).map(|b| (b.linear_velocity(), b.mass())) else {
        return;
    };
    if let Some(f) = limit_force(force * dir, velocity, mass, PUSH_SPEED_CAP) {
        let _ = solver.apply_force_at_origin(body, f);
    }
}

/// §7.4: level resources, doors, damageable items.
fn fix_item(world: &mut World, ctx: &Ctx<'_>, item: Entity, picked: [f32; 2]) -> bool {
    if !ctx.def.hit_items || !interactable(world, ctx.user, item) {
        return false;
    }
    let weld_before = world.get::<DoorState>(item).map_or(0.0, |d| d.stuck);
    let condition_before = world.get::<ItemCondition>(item).map_or(0.0, |c| c.value);
    // Step 3: a level resource on its wall comes loose bit by bit.
    let quality = weapons::quality_modifier(world, ctx.item, "repairtooldeattachtimemultiplier");
    let stat = StatType::RepairToolDeattachTimeMultiplier.key();
    let stat = ctx
        .user
        .map_or(0.0, |u| crate::sim::info::stat_value(world, u, stat));
    let amount = ctx.dt * ctx.def.deattach_speed * (1.0 + stat) * (1.0 + quality);
    if let Some(cut) = crate::sim::level_items::cut(world, item, ctx.item, ctx.user, amount) {
        cut_bar(world, ctx, item, cut.progress);
        if let Some(p) = world.get::<ItemRef>(item).map(|r| r.prefab) {
            hit_event(world, ctx, HitTarget::Item(p), picked);
        }
        return true;
    }
    let prefab = world.get::<ItemRef>(item).map(|r| r.prefab);
    let damaged = prefab
        .and_then(|p| world.get_resource::<WeaponLibrary>()?.facts.get(p))
        .is_some_and(|f| f.durability.damaged_by_repair_tools);
    if damaged {
        let door = world.get::<DoorState>(item).is_some();
        if condition_before <= 0.0 && !(ctx.def.hit_broken_doors && door) {
            return false;
        }
        // Step 4.2 (highlight) is drawn by the client from its focus.
        let hit = Hit {
            item: Some(item),
            ..Hit::default()
        };
        apply_hit_effects(world, ctx, ActionType::OnUse, hit);
        apply_hit_effects(world, ctx, ActionType::OnSuccess, hit);
        if ctx.def.target_force != 0.0
            && let Some((body, space)) = item_body(world, item)
        {
            push(world, body, space, ctx.tool_world, ctx.def.target_force);
        }
        item_bar(world, ctx, item);
        if let Some(p) = prefab {
            hit_event(world, ctx, HitTarget::Item(p), picked);
        }
    }
    // What nests in a vent burns (`home-harbor/08-devices.md` §7).
    let heat = ctx.fire_damage * ctx.dt;
    crate::sim::misc_items::nest::burn(world, item, heat, ctx.user);
    // Step 5: the door's reaction (crew AI hook).
    if let Some(d) = world.get::<DoorState>(item) {
        let condition_now = world.get::<ItemCondition>(item).map_or(0.0, |c| c.value);
        let amount = (condition_before - condition_now) + (d.stuck - weld_before);
        if amount != 0.0
            && let Some(id) = world.get::<GameId>(item).map(|g| g.0)
        {
            let user = ctx.user.and_then(|u| weapons::gid(world, u));
            if let (Some(offender), Some(sub)) = (
                ctx.user,
                world.get::<crate::sim::SubIndex>(item).map(|s| s.0),
            ) {
                crate::sim::ai::vandalism::report(
                    world,
                    crate::sim::ai::vandalism::StructureHit {
                        sub,
                        wall: false,
                        damage: amount,
                        offender,
                    },
                );
            }
            event(
                world,
                RepairToolEvent::DoorDamaged {
                    door: id,
                    amount,
                    user,
                },
            );
        }
    }
    damaged
}

/// An item's own dynamic body and its space.
fn item_body(world: &World, item: Entity) -> Option<(BodyHandle, Option<usize>)> {
    if let Some(b) = world.get::<Weapon>(item).and_then(|w| w.body) {
        return Some((b.handle, b.space));
    }
    let id = world.get::<GameId>(item)?.0;
    let physics = world.get_resource::<Physics>()?;
    let space = physics.0.item_submarine(id);
    physics
        .0
        .dynamic_items()
        .any(|d| d == id)
        .then(|| physics.0.body(id).map(|b| (b, space)))?
}

/// Interactable for the user (`interaction.md` §3.2); no user → yes.
fn interactable(world: &World, user: Option<Entity>, item: Entity) -> bool {
    let Some(u) = user else {
        return true;
    };
    let Some(ii) = world.get::<ItemInteract>(item) else {
        return true;
    };
    if crate::sim::interaction::reach::hidden(world, item) {
        return false;
    }
    let humanoid = world.get::<Character>(u).is_some_and(|c| c.humanoid);
    !ii.non_interactable && !(humanoid && ii.non_player_team_interactable)
}

/// §9.2: the item bar from the second consecutive hit on the same item,
/// only when the value changed.
fn item_bar(world: &mut World, ctx: &Ctx<'_>, item: Entity) {
    let Some(value) = world.get::<ItemCondition>(item).map(|c| c.ratio()) else {
        return;
    };
    let show = {
        let mut states = world.resource_mut::<RepairToolStates>();
        let s = states.get_mut(ctx.item, ctx.k);
        if s.bar_target != Some(item) {
            s.bar_target = Some(item);
            s.bar_value = value;
            None
        } else if !bar_nearly_equal(value, s.bar_value) {
            let fell = value < s.bar_value;
            s.bar_value = value;
            Some(fell)
        } else {
            None
        }
    };
    let Some(fell) = show else {
        return;
    };
    let weld = world.get::<DoorState>(item).map(|d| d.stuck);
    if weld.is_some_and(|w| w > 0.0) {
        return;
    }
    let Some(uid) = ctx.user.and_then(|u| weapons::gid(world, u)) else {
        return;
    };
    let Some(id) = world.get::<GameId>(item).map(|g| g.0) else {
        return;
    };
    let position = crate::sim::effects::item_world_position(world, item);
    let mut r = ProgressRequest::new(uid, ProgressKey::Entity(id), position, value);
    r.text = fell.then(|| "progressbar.cutting".to_owned());
    r.size = BAR_SIZE;
    request_progress(world, r);
}

/// §9.3: the bar of a level resource that is being cut, keyed by the tool.
fn cut_bar(world: &mut World, ctx: &Ctx<'_>, item: Entity, progress: f32) {
    let (Some(uid), Some(tool)) = (
        ctx.user.and_then(|u| weapons::gid(world, u)),
        weapons::gid(world, ctx.item),
    ) else {
        return;
    };
    let position = crate::sim::effects::item_world_position(world, item);
    let mut r = ProgressRequest::new(uid, ProgressKey::Entity(tool), position, progress);
    r.text = Some("progressbar.deattaching".to_owned());
    request_progress(world, r);
}

/// The item bar's "nearly equal" (§9.2).
pub(crate) fn bar_nearly_equal(a: f32, b: f32) -> bool {
    if a == b {
        return true;
    }
    let diff = (a - b).abs();
    if a == 0.0 || b == 0.0 {
        return diff < BAR_EPSILON;
    }
    if a.abs() + b.abs() < BAR_EPSILON {
        return true;
    }
    diff / (a.abs() + b.abs()) < BAR_EPSILON
}

/// A hit emitter event (§10.2).
impl Ctx<'_> {
    /// How much more the ammunition of the tool's turret does to walls.
    fn structure_factor(&self, world: &World) -> f32 {
        let ammo = self.mount.and_then(|m| m.ammo);
        ammo.and_then(|a| world.get::<Weapon>(a))
            .and_then(|w| w.defs.defs.turret_ammo.as_ref())
            .map_or(1.0, |a| a.structure_multiplier)
    }

    /// The prefab of that ammunition.
    pub(super) fn ammo_prefab(&self, world: &World) -> Option<usize> {
        let ammo = self.mount.and_then(|m| m.ammo)?;
        Some(world.get::<ItemRef>(ammo)?.prefab)
    }
}

fn hit_event(world: &mut World, ctx: &Ctx<'_>, target: HitTarget, position: [f32; 2]) {
    let Some(id) = world.get::<GameId>(ctx.item).map(|g| g.0) else {
        return;
    };
    let ammo = ctx.ammo_prefab(world);
    event(
        world,
        RepairToolEvent::Hit {
            item: id,
            prefab: ctx.prefab,
            component: ctx.k,
            target,
            position,
            angle: ctx.emit_angle + std::f32::consts::PI,
            tracer: [ctx.barrel_world, position],
            ammo,
        },
    );
}

/// §8.1: the component's effects of `action` on one hit, each with exactly
/// one target set; then the door bar of §9.4.
fn apply_hit_effects(world: &mut World, ctx: &Ctx<'_>, action: ActionType, hit: Hit) {
    // The tool's own, then those of the ammunition of its turret.
    let mut effects = Vec::new();
    if let Some(fx) = world.get::<ItemFx>(ctx.item)
        && let Some(c) = fx.effects.components.get(ctx.k)
        && c.mask.contains(action)
    {
        let own = |&i: &u32| Some((ctx.item, i, fx.effects.effects.get(i as usize)?.clone()));
        effects.extend(c.effects.iter().filter_map(own));
    }
    if let Some(ammo) = ctx.mount.and_then(|m| m.ammo)
        && let Some(fx) = world.get::<ItemFx>(ammo)
    {
        let hits = fx.effects.components.iter().flat_map(|c| &c.hits);
        let of = |&i: &u32| Some((ammo, i, fx.effects.effects.get(i as usize)?.clone()));
        effects.extend(hits.filter_map(of));
    }
    effects.retain(|(_, _, def)| def.action == action);
    let user = ctx.user.or(ctx.mount.and_then(|m| m.user));
    let user_id = user.and_then(|u| weapons::gid(world, u));
    for (source, i, def) in effects {
        let mut targets = Vec::new();
        if def.targets.any(F::USE_TARGET) {
            if let Some(item) = hit.item {
                crate::sim::effects::target::property_objects(world, item, &mut targets);
            }
            if let Some(s) = hit.structure {
                targets.push(Target::Structure(s));
            }
            if let Some(c) = hit.character {
                targets.push(Target::Character(c));
            }
        } else if def.targets.any(F::CHARACTER) {
            match user {
                Some(u) => targets.push(Target::Character(u)),
                None => continue,
            }
        } else if def.targets.any(F::LIMB) {
            match hit.limb {
                Some((c, l)) => targets.push(Target::Limb(c, l)),
                None => continue,
            }
        } else {
            continue;
        }
        let key = StateKey::Item(source, i);
        if let Some(u) = user_id {
            let mut states = world.get_resource_or_insert_with(EffectStates::default);
            states.0.entry(key).or_default().user = Some(u);
        }
        let eff = EffectRef {
            def: def.clone(),
            key,
        };
        apply_effect_list(
            world,
            &eff,
            action,
            ctx.dt,
            Some(ctx.item),
            targets.clone(),
            None,
        );
        door_bar(world, ctx, &def, &targets);
    }
}

/// §9.4: the door weld/cut bar after an effect that writes `stuck`.
fn door_bar(
    world: &mut World,
    ctx: &Ctx<'_>,
    def: &abyssal_content::status_effects::StatusEffectDef,
    targets: &[Target],
) {
    let Some(uid) = ctx.user.and_then(|u| weapons::gid(world, u)) else {
        return;
    };
    for &t in targets {
        let Target::Component(door, k) = t else {
            continue;
        };
        let is_door = world
            .get::<ItemInteract>(door)
            .and_then(|i| i.components.get(k as usize))
            .is_some_and(|c| c.role == ComponentRole::Door);
        if !is_door || !interactable(world, ctx.user, door) {
            continue;
        }
        for p in def.property_effects.iter().filter(|p| p.name == "stuck") {
            let Some(stuck) = world.get::<DoorState>(door).map(|d| d.stuck) else {
                continue;
            };
            if stuck <= 0.0 {
                continue;
            }
            let Some(id) = world.get::<GameId>(door).map(|g| g.0) else {
                continue;
            };
            let cutting = p.value.number().is_some_and(|v| v < 0.0);
            let position = crate::sim::effects::item_world_position(world, door);
            let mut r = ProgressRequest::new(uid, ProgressKey::Entity(id), position, stuck / 100.0);
            r.colors = ProgressColors::Weld;
            r.text = Some(
                if cutting {
                    "progressbar.cutting"
                } else {
                    "progressbar.welding"
                }
                .to_owned(),
            );
            r.size = BAR_SIZE;
            request_progress(world, r);
            if !cutting {
                event(world, RepairToolEvent::WeldingDoor { user: uid });
            }
        }
    }
}
