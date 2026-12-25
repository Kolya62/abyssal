// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Health and damage, withering, self-destruction, regeneration, power
//! drain, toxins, removal and death.
//!
//! Rules: `docs/specs/ballast-flora.md` §9.1 (drain), §10 (damage,
//! explosions, tools, fires, withering, self-destruction, regeneration,
//! anger), §12 (toxins), §13 (removal, kill, removing the flora).

use abyssal_content::talents::stats::StatType;
use abyssal_core::random;
use bevy_ecs::prelude::{Entity, World};

use super::{
    DT, Flora, FloraEvent, Floras, STEM, ToxinSpawn, event, opposite, origin, rng, with_flora,
};
use crate::sim::fire::HullFires;
use crate::sim::net::deeds::{self, What};
use crate::sim::power::{PowerNet, Role};
use crate::sim::water::HullState;
use crate::sim::{EntityOrder, Physics};

// Matches original behaviour: timers and factors of §10–§12.
const FIRE_CHECK_INTERVAL: f32 = 10.0;
const TOXINS_WINDOW: f32 = 25.0;
const TOXINS_COOLDOWN: f32 = 60.0;
const ANGER_PER_DAMAGE: f32 = 0.001;
const ANGER_PER_REMOVAL: f32 = 0.01;
const BATTERY_DRAIN: f32 = 0.1;

/// Attack types of the damage routine (§10.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttackType {
    /// Fires, repair tools, flamers.
    Fire,
    /// Explosions.
    Explosives,
    /// Anything else (stuck self-damage).
    Other,
    /// Withering (never removes the branch directly).
    CutFromRoot,
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// §10.1: the branch is below the surface of its own hull while the root
/// hull holds water (the mixed rule, §22 item 8).
fn in_water(world: &World, f: &Flora, i: usize) -> bool {
    let b = &f.arena[i];
    let Some(h) = b.hull.and_then(|h| world.get::<HullState>(h)) else {
        return false;
    };
    let root_water = world.get::<HullState>(f.hull).map_or(0.0, |r| r.water);
    if root_water <= 0.0 {
        return false;
    }
    let o = origin(world, f);
    o.local_of(b.position)[1] < h.surface
}

/// §10.1: the damage routine.
pub(super) fn damage(
    world: &mut World,
    f: &mut Flora,
    i: usize,
    amount: f32,
    kind: AttackType,
    attacker: Option<Entity>,
) {
    let external = matches!(kind, AttackType::Fire | AttackType::Explosives);
    // 1.
    if external {
        f.arena[i].shake_timer = 1.0;
    }
    // 2.
    if f.arena[i].is_root_growth
        && let Some(r) = f.root
        && f.arena[r].health() > 0.0
    {
        return;
    }
    // 3.
    if external {
        f.arena[i].accumulated += amount;
        let anger = f.props.anger() + amount * ANGER_PER_DAMAGE;
        f.props.set_anger(anger);
    }
    // 4. A client shows the damage; what it does to the plant the server says.
    if crate::sim::net::is_client(world) {
        return;
    }
    // 5.
    if attacker.is_some() && f.toxins_cooldown <= 0.0 {
        f.toxins_timer = TOXINS_WINDOW;
        f.toxins_cooldown = TOXINS_COOLDOWN;
    }
    let mut amount = amount;
    // 6.
    if kind == AttackType::Fire {
        if let Some(a) = attacker {
            let stat = StatType::BallastFloraDamageMultiplier.key();
            amount *= 1.0 + crate::sim::info::stat_value(world, a, stat);
        }
        if in_water(world, f, i) {
            amount *= 1.0 - f.props.submerged_water_resistance;
        }
        super::state::defence_check(world, f, i, attacker);
    }
    // 7–8.
    let b = &mut f.arena[i];
    if amount > 0.0 {
        amount = amount.min(b.health());
    } else if amount < 0.0 {
        amount = amount.max(b.health() - b.max_health);
    }
    let h = b.health() - amount;
    b.set_health(h);
    let gone = b.health() <= 0.0;
    // 9.
    deeds::plain(world, attacker, What::Flora(amount));
    // 10.
    if gone && kind != AttackType::CutFromRoot {
        let was_root = f.arena[i].is_root;
        remove_branch(world, f, i);
        if was_root {
            kill(world, f);
        }
    }
}

/// §13.1: removes a branch (every call, even for a removed one).
pub(super) fn remove_branch(world: &mut World, f: &mut Flora, i: usize) {
    let client = crate::sim::net::is_client(world);
    // 1.
    let anger = f.props.anger() + ANGER_PER_REMOVAL;
    f.props.set_anger(anger);
    // 2.
    f.list.retain(|&j| j != i);
    f.arena[i].removed = true;
    // 3.
    propagate_disconnection(f);
    // 4.
    if let Some(body) = f.arena[i].body.take() {
        if let Some(mut physics) = world.get_resource_mut::<Physics>() {
            physics.0.destroy_body(body);
        }
        let connections = f.arena[i].connections.clone();
        for (side, n) in connections {
            let opp = opposite(side);
            let nb = &mut f.arena[n];
            nb.blocked &= !opp;
            nb.connected &= !opp;
            super::growth::recompute_type(nb);
            if !client && !nb.is_root && (nb.tile == STEM || nb.connected == 0) {
                remove_branch(world, f, n);
            }
        }
    }
    // 5.
    let position = origin(world, f).world_of(f.arena[i].position);
    event(
        world,
        FloraEvent::Death {
            prefab: f.prefab_index,
            position,
        },
    );
    // 6. What else goes with it the server says.
    if client {
        return;
    }
    // 7.
    if f.root_growths() > f.desired_root_growths()
        && let Some(&last) = f.list.iter().rev().find(|&&j| f.arena[j].is_root_growth)
    {
        remove_branch(world, f, last);
    }
    // 8.
    if let Some(item) = f.arena[i].claimed {
        super::targets::release(world, f, item);
    }
    // 9.
    if f.arena[i].is_root {
        kill(world, f);
    }
}

/// §13.1 step 3: every branch whose parent is removed or disconnected
/// becomes disconnected, until nothing changes.
pub(super) fn propagate_disconnection(f: &mut Flora) {
    loop {
        let mut changed = false;
        for k in 0..f.list.len() {
            let i = f.list[k];
            if f.arena[i].disconnected {
                continue;
            }
            if let Some(p) = f.arena[i].parent
                && (f.arena[p].removed || f.arena[p].disconnected)
            {
                f.arena[i].disconnected = true;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
}

/// §13.3: kills the flora (the root stays unless it was removed).
pub(super) fn kill(world: &mut World, f: &mut Flora) {
    f.dead = true;
    for &i in &f.list {
        f.arena[i].disconnected = true;
    }
    for item in f.claimed.clone() {
        super::targets::release(world, f, item);
    }
    super::state::exit_current(world, f);
}

/// §13.4: removes the flora from the game.
pub(super) fn remove_flora(world: &mut World, f: &mut Flora) {
    kill(world, f);
    for i in f.list.clone() {
        remove_branch(world, f, i);
    }
    f.list.clear();
    let bodies: Vec<_> = f.arena.iter_mut().filter_map(|b| b.body.take()).collect();
    if let Some(mut physics) = world.get_resource_mut::<Physics>() {
        for b in bodies {
            physics.0.destroy_body(b);
        }
    }
    if let Some(mut floras) = world.get_resource_mut::<Floras>() {
        let hull = f.hull;
        floras.infectors.retain(|_, (h, _)| *h != hull);
    }
    f.gone = true;
}

/// §9.1: the drain cycle on claimed junction boxes and batteries.
pub(super) fn drain_power(world: &mut World, f: &mut Flora) {
    let duration = f.props.power_consumption_duration;
    f.drain_timer += DT;
    if f.drain_timer > duration {
        f.drain_timer = 0.0;
    }
    let (max, min) = (f.props.power_consumption_max, f.props.power_consumption_min);
    let c = lerp(max, min, f.drain_timer / duration);
    let a = c * DT;
    let now = (world.resource::<crate::sim::TickCount>().0 + 1) as f64 * crate::sim::STEP;
    let Some(mut net) = world.get_resource_mut::<PowerNet>() else {
        return;
    };
    for &(id, k) in &f.claimed_boxes {
        let Some(d) = net.device_of(id, k) else {
            continue;
        };
        let extra = match &d.role {
            Role::Transfer(t) | Role::Relay(t, _) | Role::Distributor(t, _) => t.extra_load,
            _ => continue,
        };
        if extra > min.max(max) {
            continue;
        }
        net.set_extra_load(id, k, c, now);
        let consumption = net.device_of(id, k).map_or(0.0, |d| -d.curr_consumption);
        let stored = f.props.available_power();
        if consumption > a {
            f.props.set_available_power(stored + a);
        } else {
            f.props.set_available_power(stored + consumption * DT);
        }
    }
    for &(id, k) in &f.claimed_batteries {
        let Some(d) = net.device_of_mut(id, k) else {
            continue;
        };
        let Role::Battery(b) = &mut d.role else {
            continue;
        };
        let take = b.max_output.min(a * BATTERY_DRAIN);
        if b.charge() > take {
            let left = b.charge() - take;
            b.set_charge(left);
            let stored = f.props.available_power();
            f.props.set_available_power(stored + take);
        }
    }
}

/// §10.7: regeneration (per tick, not scaled by dt).
pub(super) fn regenerate(f: &mut Flora) {
    let Some(root) = f.root else { return };
    if f.arena[root].removed || f.props.health_regen_per_branch <= 0.0 {
        return;
    }
    let connected = f
        .branches()
        .filter(|b| !b.is_root && !b.is_root_growth && !b.disconnected)
        .count();
    let h = connected as f32 * f.props.health_regen_per_branch;
    let d = f.props.max_branch_health_regen_distance as f32;
    for &i in &f.list {
        let b = &mut f.arena[i];
        if b.disconnected || b.health() > b.max_health * 0.9 {
            continue;
        }
        let amount = (d - b.depth as f32) / d * h;
        if amount > 0.0 {
            let before = b.health();
            b.set_health(before + amount);
            b.accumulated -= b.health() - before;
        }
    }
}

/// §10.4: fire-vulnerable branches, refreshed every 10 s.
pub(super) fn fire_check(world: &mut World, f: &mut Flora) {
    f.fire_cooldown -= DT;
    if f.fire_cooldown <= 0.0 {
        f.fire_cooldown = FIRE_CHECK_INTERVAL;
        let o = origin(world, f);
        let mut list = Vec::new();
        for &i in &f.list {
            let b = &f.arena[i];
            let Some(h) = b.hull else { continue };
            let (Some(fires), Some(hull)) = (world.get::<HullFires>(h), world.get::<HullState>(h))
            else {
                continue;
            };
            let p = o.local_of(b.position);
            for fire in &fires.real {
                if fire.in_range_box(p, fire.damage_range(), hull.rect.y as f32) {
                    list.push(i);
                }
            }
        }
        f.fire_branches = list;
    }
    let amount = f.props.fire_vulnerability * DT;
    for i in f.fire_branches.clone() {
        if !f.arena[i].removed {
            damage(world, f, i, amount, AttackType::Fire, None);
        }
    }
}

/// §10.6: a boxed-in flora damages itself before breakthrough.
pub(super) fn self_damage(world: &mut World, f: &mut Flora) {
    if f.self_damage_timer > 0.0 {
        return;
    }
    if !f.props.has_broken_through && !f.branches().any(super::Branch::can_grow_more) {
        for i in f.list.clone() {
            let m = if f.arena[i].is_root {
                f.props.root_health
            } else {
                f.props.branch_health
            } as f32;
            let amount = random::range_f32(rng(world), 1.0, m);
            damage(world, f, i, amount, AttackType::Other, None);
        }
    }
    f.self_damage_timer = 1.0;
}

/// §10.5: withering of cut branches and removal of dead ones.
pub(super) fn wither(world: &mut World, f: &mut Flora) {
    let mut marked = Vec::new();
    for i in f.list.clone() {
        if f.arena[i].removed {
            continue;
        }
        let b = &f.arena[i];
        if !b.is_root {
            let parent = b.parent.map(|p| &f.arena[p]);
            let cut =
                parent.is_none() || b.disconnected || parent.is_some_and(|p| p.health() <= 0.0);
            if cut {
                let ratio = parent.map_or(0.0, |p| {
                    if p.max_health > 0.0 {
                        p.health() / p.max_health
                    } else {
                        0.0
                    }
                });
                let s = lerp(5.0, 0.1, ratio);
                damage(world, f, i, s * s * DT, AttackType::CutFromRoot, None);
            }
        }
        if f.arena[i].health() <= 0.0 {
            if let Some(item) = f.arena[i].claimed {
                super::targets::release(world, f, item);
            }
            f.arena[i].remove_timer -= DT;
            if f.arena[i].remove_timer <= 0.0 {
                marked.push(i);
            }
        }
    }
    for i in marked {
        remove_branch(world, f, i);
    }
}

/// §12: the toxin window spawns one emitter per flowered hull.
pub(super) fn toxins(world: &mut World, f: &mut Flora) {
    if f.toxins_timer <= 0.1 {
        return;
    }
    f.toxins_spawn_timer -= DT;
    if !f.props.attack_item_prefab.is_empty() && f.toxins_spawn_timer <= 0.0 {
        f.toxins_spawn_timer = 1.0;
        let mut groups: Vec<(Entity, Vec<usize>)> = Vec::new();
        for &i in &f.list {
            let b = &f.arena[i];
            let Some(h) = b.hull else { continue };
            if b.flower.variant < 0 || b.disconnected {
                continue;
            }
            match groups.iter_mut().find(|(g, _)| *g == h) {
                Some((_, v)) => v.push(i),
                None => groups.push((h, vec![i])),
            }
        }
        let prefab = world
            .get_resource::<crate::sim::weapons::WeaponLibrary>()
            .and_then(|l| {
                l.by_identifier
                    .get(&f.props.attack_item_prefab.to_lowercase())
                    .copied()
            });
        let o = origin(world, f);
        for (_, group) in groups {
            let live = group.iter().any(|&b| {
                f.arena[b].spawning
                    || f.arena[b]
                        .attack_item
                        .is_some_and(|e| world.get_entity(e).is_ok())
            });
            if live {
                continue;
            }
            let Some(k) = random::random_index(rng(world), group.len()) else {
                continue;
            };
            let b = group[k];
            f.arena[b].spawning = true;
            let Some(prefab) = prefab else {
                tracing::warn!(
                    "ballast flora: attack item \"{}\" not found",
                    f.props.attack_item_prefab
                );
                continue;
            };
            let spawn = ToxinSpawn {
                hull: f.hull,
                branch: b,
                prefab,
                position: o.world_of(f.arena[b].position),
                sub: f.sub,
            };
            if let Some(mut floras) = world.get_resource_mut::<Floras>() {
                floras.toxins.push(spawn);
            }
        }
    }
    f.toxins_timer -= DT;
}

/// The spawn queue stage: queued toxin items appear and become their
/// branches' attack items (§12 step 1.2, `game-loop.md` §3.7).
pub(super) fn spawn_toxins(world: &mut World) {
    let queued = match world.get_resource_mut::<Floras>() {
        Some(mut f) if !f.toxins.is_empty() => std::mem::take(&mut f.toxins),
        _ => return,
    };
    for s in queued {
        let e = crate::sim::weapons::spawn::spawn_item(
            world,
            s.prefab,
            crate::sim::weapons::spawn::Place::World {
                position: s.position,
                sub: Some(s.sub),
            },
        );
        with_flora(world, s.hull, |_, f| {
            if let Some(b) = f.arena.get_mut(s.branch) {
                b.attack_item = e;
                b.spawning = false;
            }
        });
    }
}

/// §10.2: an explosion damages every flora's branches within its range.
pub(crate) fn explosion(
    world: &mut World,
    centre: [f32; 2],
    range: f32,
    flora_damage: f32,
    falloff: bool,
    attacker: Option<Entity>,
) {
    if flora_damage <= 0.0 {
        return;
    }
    let roots = super::root_hulls(world);
    if roots.is_empty() {
        return;
    }
    let order = world.resource::<EntityOrder>().hulls.clone();
    for hull in order.into_iter().filter(|h| roots.contains(h)) {
        with_flora(world, hull, |world, f| {
            let o = origin(world, f);
            for i in f.list.clone() {
                let w = o.world_of(f.arena[i].position);
                let d = (w[0] - centre[0]).hypot(w[1] - centre[1]);
                if d >= range {
                    continue;
                }
                let mut factor = if falloff { 1.0 - d / range } else { 1.0 };
                let space = Some(f.sub);
                let target = crate::sim::weapons::to_space(world, space, w);
                let c = crate::sim::weapons::to_space(world, space, centre);
                factor *= crate::sim::weapons::explosion::obstacle_multiplier(
                    world, space, target, c, None,
                );
                factor *= if f.props.has_broken_through {
                    1.0
                } else {
                    1.0 - f.props.explosion_resistance
                };
                damage(
                    world,
                    f,
                    i,
                    flora_damage * factor,
                    AttackType::Explosives,
                    attacker,
                );
            }
        });
    }
}

/// §10.3: a repair tool's ray hit a branch body: `amount` (fire damage ×
/// dt) as fire from the user.
pub(crate) fn tool_hit(world: &mut World, body_data: u64, amount: f32, user: Option<Entity>) {
    let Some((hull_id, i)) = super::growth::decode_body(body_data) else {
        return;
    };
    let Some(hull) = super::entity(world, hull_id) else {
        return;
    };
    with_flora(world, hull, |world, f| {
        if i < f.arena.len() {
            damage(world, f, i, amount, AttackType::Fire, user);
        }
    });
}
