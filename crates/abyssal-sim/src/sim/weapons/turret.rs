// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Turrets: barrel rotation with skill, charging, firing (power check,
//! ammunition through loaders and ammo boxes, battery drain, reload and
//! bursts), the hand-off to the projectile, and the turret's signals.
//!
//! Rules: `docs/specs/turrets.md` §2.3 (state), §3 (geometry), §4 (aiming
//! inputs and users), §5 (rotation), §6 (charging), §7 (firing), §8 (one
//! shot), §9 (ammunition), §10 (power), §11 (signals), §13 (the client
//! pose of a shot's `Fired` event: the end-of-tick barrel).
//!
//! Not modelled (hooks): auto-operate (§12, AI), talents and
//! tinkering (their terms are 0), flips (§3.5), ropes, lights turned with
//! the barrel, network events. Links are taken as loaders without the
//! prefab's allowed-links filter.

use std::f32::consts::{PI, TAU};

use abyssal_content::prefabs::weapons::{TurretAmmoDef, TurretParams, mirrored_barrel};
use abyssal_content::status_effects::ActionType;
use abyssal_content::talents::stats::StatType;
use abyssal_core::random::range_f32;
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::projectile::Launch;
use super::{DT, Weapon, gid, to_space};
use crate::EntityId;
use crate::physics::category;
use crate::sim::effects::{ApplyArgs, apply_component_effects};
use crate::sim::inventory::{Inventories, PutOptions, with_world_inventories};
use crate::sim::net::{NetAction, actions};
use crate::sim::power::{PowerNet, Role};
use crate::sim::{ItemCondition, LocalRect, Physics, SubIndex, Unsynced};

/// Charging state (§6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Charging {
    /// No charge.
    #[default]
    Inactive,
    /// Charge decreasing.
    WindingDown,
    /// Charge increasing or full.
    WindingUp,
}

/// Runtime state of a `Turret` (§2.3).
#[derive(Debug, Clone, PartialEq)]
pub struct TurretState {
    /// Rotation limits (rad).
    pub limits: [f32; 2],
    /// Barrel rotation (rad, clockwise convention §3.1).
    pub rotation: f32,
    /// Target rotation (rad).
    pub target: f32,
    /// Angular velocity (rad/s).
    pub omega: f32,
    /// Reload timer (s).
    pub reload: f32,
    /// The last applied reload (s).
    pub last_reload: f32,
    /// Prefab of the ammunition the last shot took (§8 step 1).
    pub last_ammo: Option<usize>,
    /// Shots of the current burst.
    pub burst: i32,
    /// Charge (s).
    pub charge: f32,
    /// A shot was attempted this tick.
    pub trying: bool,
    /// Charging state.
    pub charging: Charging,
    /// Failed launch attempts in a row.
    pub failed_attempts: u32,
    /// Next loader index.
    pub loader_index: usize,
    /// Alternating firing offset flag.
    pub flip: bool,
    /// Projectiles fired and still active.
    pub active_projectiles: Vec<Entity>,
    /// The user (operator).
    pub user: Option<Entity>,
    /// "Actively used" timer (s, 1 s).
    pub active_timer: f32,
    /// User timer (s, 10 s).
    pub user_timer: f32,
    /// A use is running (re-entrancy guard, §7).
    pub launching: bool,
    /// The instance's parameters when its saved `<Turret>` element sets any
    /// (every attribute naming a property wins, §2.1); `None` = the
    /// prefab's.
    pub instance: Option<Box<TurretParams>>,
    /// The barrel poses of this tick's shots, for moving their `Fired`
    /// events to the end-of-tick pose ([`anchor_shots`]).
    pub(crate) shots: Vec<ShotAnchor>,
    /// It finds its targets and fires by itself (§12).
    pub auto_operate: bool,
    /// The line it points with (Home & Harbor).
    pub line: Option<super::guide::Line>,
    /// `OffsetOnSelectedMultiplier` of its item (upgrades): gunners see and
    /// shoot this much farther.
    pub sight: f32,
}

/// The barrel pose a shot left from (§13, Abyssal timing note).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ShotAnchor {
    /// The barrel pivot at the shot (world px).
    pivot: [f32; 2],
    /// The barrel rotation at the shot; `None` with a fixed firing position
    /// (the shot direction does not follow the barrel, §3.3).
    rotation: Option<f32>,
}

impl TurretState {
    /// Fresh state: barrel and target in the middle of the limits.
    pub fn new(p: &TurretParams) -> Self {
        let limits = [to_rad(p.rotation_limits[0]), to_rad(p.rotation_limits[1])];
        let mid = (limits[0] + limits[1]) / 2.0;
        Self {
            limits,
            rotation: mid,
            target: mid,
            omega: 0.0,
            reload: 0.0,
            last_reload: 0.0,
            last_ammo: None,
            burst: 0,
            charge: 0.0,
            trying: false,
            charging: Charging::Inactive,
            failed_attempts: 0,
            loader_index: 0,
            flip: false,
            active_projectiles: Vec::new(),
            user: None,
            active_timer: 0.0,
            user_timer: 0.0,
            launching: false,
            instance: None,
            shots: Vec::new(),
            auto_operate: p.auto_operate,
            line: None,
            sight: 1.0,
        }
    }

    /// Sets the limits from degrees (§3.4): a changed min is clamped to
    /// [max − 2π, max], a changed max to [min, min + 2π]; the barrel and the
    /// target go to the middle.
    pub fn set_limits(&mut self, degrees: [f32; 2]) {
        let new = [to_rad(degrees[0]), to_rad(degrees[1])];
        let min_changed = (new[0] - self.limits[0]).abs() > 0.02;
        let max_changed = (new[1] - self.limits[1]).abs() > 0.02;
        let mut l = new;
        if min_changed && !max_changed {
            l[0] = l[0].clamp(l[1] - TAU, l[1]);
        } else if max_changed && !min_changed {
            l[1] = l[1].clamp(l[0], l[0] + TAU);
        }
        self.limits = l;
        self.rotation = (l[0] + l[1]) / 2.0;
        self.target = self.rotation;
    }

    /// Being actively used (§4.2).
    pub fn actively_used(&self) -> bool {
        self.user.is_some() && self.active_timer > 0.0
    }
}

/// `WrapAngle` (XNA, MIT): the IEEE remainder by 2π in double precision,
/// then −π (single) maps to +π: range (−π, π].
pub fn wrap_angle(a: f32) -> f32 {
    // Matches original behaviour: the constants are the single-precision
    // 2π and π the helper uses.
    const TWO_PI: f64 = 6.283_185_482_025_146_5;
    let x = f64::from(a);
    let r = (x - TWO_PI * (x / TWO_PI).round_ties_even()) as f32;
    if r <= -PI {
        r + TAU
    } else if r > PI {
        r - TAU
    } else {
        r
    }
}

/// Degrees → radians like the original's helper (double product, cast).
pub fn to_rad(degrees: f32) -> f32 {
    (f64::from(degrees) * 0.017_453_292_519_943_295) as f32
}

/// Aiming constants for a skill `s` (§5 step 2): stiffness, damping, max
/// speed, interpolated (unclamped) between the low and high skill values.
pub fn spring(p: &TurretParams, degree: Option<f32>) -> (f32, f32, f32) {
    let mut s = degree.unwrap_or(0.5);
    if s < 0.5 {
        s *= s;
    }
    let lerp = |a: [f32; 2]| a[0] + (a[1] - a[0]) * s;
    (
        lerp(p.spring_stiffness),
        lerp(p.spring_damping),
        lerp(p.rotation_speed),
    )
}

/// One rotation update (§5 steps 1, 5–7) in single precision.
pub fn rotate_step(st: &mut TurretState, k: f32, c: f32, v: f32, dt: f32) {
    let [min, max] = st.limits;
    let middle = (min + max) / 2.0;
    let half = (max - min) / 2.0;
    // 1. Clamp the target by the sign of its offset from the middle.
    let d = wrap_angle(st.target - middle);
    if d.abs() > half {
        st.target = if d < 0.0 { min } else { max };
    }
    // 5. Path choice.
    let mut e = wrap_angle(st.target - st.rotation);
    if max - min < TAU {
        let m = wrap_angle(st.rotation - middle);
        let to_max = wrap_angle(st.target - max).abs();
        let to_min = wrap_angle(st.target - min).abs();
        if to_max < to_min && m < 0.0 && e < 0.0 {
            e += TAU;
        } else if to_min < to_max && m > 0.0 && e > 0.0 {
            e -= TAU;
        }
    }
    // 6. Spring.
    st.omega += (e * k - st.omega * c) * dt;
    st.omega = st.omega.clamp(-v, v);
    st.rotation += st.omega * dt;
    // 7. Bounce.
    let m = wrap_angle(st.rotation - middle);
    if m < -half {
        st.rotation = min;
        st.omega *= -0.5;
    } else if m > half {
        st.rotation = max;
        st.omega *= -0.5;
    }
}

/// After the map has loaded (§3.4, §2.1): the saved instance values of
/// each turret replace the prefab's (all of them, saveable or not) and its
/// saved rotation limits are applied; the barrel starts in the middle.
pub(crate) fn map_loaded(
    world: &mut World,
    records: &crate::World,
    prefabs: &abyssal_content::prefabs::MapPrefabs,
) {
    for sub in &records.submarines {
        for e in &sub.entities {
            let crate::EntityKind::Item(item) = &e.kind else {
                continue;
            };
            let Some(entity) = super::entity_of(world, e.id) else {
                continue;
            };
            let Some(k) = world
                .get::<Weapon>(entity)
                .and_then(|w| w.defs.defs.turret.as_ref().map(|t| t.component))
            else {
                continue;
            };
            let sight = item
                .upgraded_properties
                .iter()
                .find(|(n, _)| n == "offsetonselectedmultiplier")
                .and_then(|(_, v)| v.trim().parse().ok());
            if let Some(x) = sight {
                with_turret(world, entity, |t| t.sight = x);
            }
            let Some(saved) = item.components.get(k).and_then(Option::as_ref) else {
                continue;
            };
            let Some(base) = prefabs
                .items
                .get(item.prefab)
                .and_then(|p| p.components.get(k))
                .map(|c| &c.element)
            else {
                continue;
            };
            let merged = with_instance_values(base, saved);
            let child_lights = world
                .get::<Weapon>(entity)
                .and_then(|w| w.defs.defs.turret.as_ref().map(|t| t.child_lights.clone()))
                .unwrap_or_default();
            let mut instance = TurretParams {
                child_lights,
                ..abyssal_content::prefabs::weapons::parse_turret(&merged, k)
            };
            if item.flipped[0] {
                let width = e.rect.w as f32 / e.scale;
                let (barrel, fixed) = mirrored(&instance, width);
                instance.barrel_pos = barrel;
                instance.fixed_firing_pos = fixed;
            }
            let limits = saved
                .attr("rotationlimits")
                .and_then(|v| abyssal_xml::values::parse_vec2(v).ok());
            if let Some(mut w) = world.get_mut::<Weapon>(entity)
                && let Some(t) = w.turret.as_mut()
            {
                if let Some(l) = limits {
                    t.set_limits(l);
                }
                t.auto_operate = instance.auto_operate;
                t.instance = Some(Box::new(instance));
            }
        }
    }
}

/// The barrel pivot and the fixed firing position of a turret that was
/// loaded mirrored (§3.5), `width` = its width without its scale (px).
fn mirrored(p: &TurretParams, width: f32) -> ([f32; 2], Option<[f32; 2]>) {
    let barrel = mirrored_barrel(p.barrel_pos, p.rotation_limits, width);
    // Matches original behaviour: from the barrel's x, not its own.
    (
        barrel,
        p.fixed_firing_pos.map(|f| [width - barrel[0], f[1]]),
    )
}

/// The prefab element with the saved element's attributes put over it
/// (names compared ignoring case).
fn with_instance_values(
    base: &abyssal_xml::Element,
    saved: &abyssal_xml::Element,
) -> abyssal_xml::Element {
    let mut out = base.clone();
    for (name, value) in &saved.attributes {
        match out
            .attributes
            .iter_mut()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
        {
            Some(slot) => slot.1.clone_from(value),
            None => out.attributes.push((name.clone(), value.clone())),
        }
    }
    out
}

pub(super) fn params(world: &World, e: Entity) -> Option<TurretParams> {
    let w = world.get::<Weapon>(e)?;
    match w.turret.as_ref().and_then(|t| t.instance.as_deref()) {
        Some(p) => Some(p.clone()),
        None => w.defs.defs.turret.clone(),
    }
}

pub(super) fn with_turret<R>(
    world: &mut World,
    e: Entity,
    f: impl FnOnce(&mut TurretState) -> R,
) -> Option<R> {
    let mut w = world.get_mut::<Weapon>(e)?;
    w.turret.as_mut().map(f)
}

/// Sets the operator (§4.2): 1 s active use, 10 s user.
fn set_user(st: &mut TurretState, user: Option<Entity>) {
    st.user = user;
    if user.is_some() {
        st.active_timer = 1.0;
        st.user_timer = 10.0;
    }
}

/// A bot at the periscope is the turret's user.
/// Nobody is at the turret any more.
pub(crate) fn leave(world: &mut World, e: Entity) {
    with_turret(world, e, |t| set_user(t, None));
}

pub(crate) fn take_seat(world: &mut World, e: Entity, user: Entity) {
    with_turret(world, e, |st| set_user(st, Some(user)));
}

/// `TickSet::Items`: users, reload, charge, rotation, `position_out`.
/// Broken turrets do not update (§16).
pub(crate) fn update(world: &mut World, e: Entity) {
    let Some(p) = params(world, e) else {
        return;
    };
    if world
        .get::<ItemCondition>(e)
        .is_some_and(|c| c.value <= 0.0)
        || world.get::<crate::sim::Disabled>(e).is_some()
    {
        return;
    }
    let user_removed = world
        .get::<Weapon>(e)
        .and_then(|w| w.turret.as_ref()?.user)
        .is_some_and(|u| {
            world
                .get::<crate::sim::characters::Character>(u)
                .is_none_or(|c| c.removed)
        });
    let user = world.get::<Weapon>(e).and_then(|w| w.turret.as_ref()?.user);
    let degree = user.map(|u| super::degree_of_success(world, e, p.component, Some(u)));
    let ammo_charge = active_ammo(world, e).map_or(1.0, |a| a.max_charge_time_multiplier);
    let max_charge = if p.max_charge_time > 0.0 {
        p.max_charge_time * ammo_charge
    } else {
        0.0
    };
    let faster = 1.0 + user_stat(world, user, StatType::TurretChargeSpeed);
    let mut winding_up = false;
    let mut rotated = false;
    with_turret(world, e, |st| {
        st.reload -= DT;
        if user_removed {
            st.user = None;
        }
        if st.user.is_some() {
            st.active_timer -= DT;
            st.user_timer -= DT;
            if st.user_timer <= 0.0 {
                st.user = None;
            }
        }
        // §6 charging.
        let before = st.charge;
        if p.single_charged_shot && st.reload > 0.0 {
            let r = if st.last_reload > 0.0 {
                st.last_reload
            } else {
                p.reload
            };
            st.charge = if r <= 0.0 {
                0.0
            } else {
                (max_charge * (st.reload / r - 0.5)).clamp(0.0, max_charge)
            };
        } else {
            if st.trying {
                st.charge += DT * faster;
            } else {
                st.charge -= DT;
            }
            st.charge = st.charge.clamp(0.0, max_charge);
        }
        st.trying = false;
        st.charging = if st.charge <= 0.0 {
            Charging::Inactive
        } else if st.charge < before {
            Charging::WindingDown
        } else {
            Charging::WindingUp
        };
        winding_up = st.charging == Charging::WindingUp;
        // §5 rotation.
        if (st.limits[1] - st.limits[0]).abs() > 1e-4 {
            let (k, c, mut v) = spring(&p, degree);
            if max_charge > 0.0 {
                let t = st.charge / max_charge;
                let ease = 1.0 - (t * std::f32::consts::FRAC_PI_2).cos();
                v *= 1.0 + (p.firing_rotation_speed_modifier - 1.0) * ease;
            }
            rotate_step(st, k, c, v, DT);
            rotated = true;
        }
    });
    // §5 step 4: weapons skill gain per second of operation (no gain in a
    // campaign's friendly outpost level).
    if rotated
        && let Some(u) = user
        && world.get::<crate::sim::info::Info>(u).is_some()
        && !world
            .get_resource::<crate::sim::npcs::NpcState>()
            .is_some_and(|n| n.campaign && n.outpost_level)
    {
        let g = crate::sim::info::skills::site_gain(
            world,
            abyssal_content::jobs::settings::GainKind::Turret,
        );
        crate::sim::info::skills::apply_skill_gain(
            world,
            u,
            "weapons",
            g * DT,
            abyssal_content::jobs::info::DEFAULT_MAX_GAIN,
        );
    }
    if winding_up {
        let args = ApplyArgs {
            character: user,
            user: user.and_then(|u| gid(world, u)),
            ..ApplyArgs::new(DT)
        };
        apply_component_effects(world, e, p.component, ActionType::OnSecondaryUse, &args);
    }
    let auto = world
        .get::<Weapon>(e)
        .and_then(|w| w.turret.as_ref())
        .is_some_and(|t| t.auto_operate && !t.actively_used());
    if auto && has_power(world, e, &p) {
        let rules = super::auto_turret::AutoRules {
            ignore_power: false,
            friendly: "",
            ignore_team: false,
        };
        super::auto_turret::operate(world, e, &rules);
    }
    // Forget projectiles that are no longer active.
    let active: Vec<Entity> = world
        .get::<Weapon>(e)
        .and_then(|w| w.turret.as_ref().map(|t| t.active_projectiles.clone()))
        .unwrap_or_default()
        .into_iter()
        .filter(|&x| {
            world
                .get::<Weapon>(x)
                .and_then(|w| w.projectile.as_ref())
                .is_some_and(|pr| pr.active)
        })
        .collect();
    with_turret(world, e, |st| st.active_projectiles = active);
    super::guide::point(world, e);
    // §11: position_out in whole degrees.
    if let Some(id) = gid(world, e)
        && let Some(net) = world.get_resource::<PowerNet>()
        && let Some(item) = net.item_index(id)
        && net.item_connection_named(item, "position_out").is_some()
    {
        let deg = world
            .get::<Weapon>(e)
            .and_then(|w| {
                w.turret
                    .as_ref()
                    .map(|t| t.rotation.to_degrees().trunc() as i32)
            })
            .unwrap_or(0);
        crate::sim::signals::send_named(
            world,
            item,
            "position_out",
            crate::sim::signals::Signal::new(deg.to_string()),
        );
    }
}

/// A signal into a turret (§11). Called by the item's signal delivery.
pub(crate) fn signal(
    world: &mut World,
    e: Entity,
    connection: &str,
    s: &crate::sim::signals::Signal,
) {
    let Some(p) = params(world, e) else {
        return;
    };
    match connection.to_ascii_lowercase().as_str() {
        "position_in" => {
            let Ok(v) = s.value.trim().parse::<f32>() else {
                return;
            };
            if !v.is_finite() {
                return;
            }
            with_turret(world, e, |st| {
                st.target = to_rad(v);
                set_user(st, s.sender);
            });
        }
        "trigger_in" => {
            if s.value == "0" {
                return;
            }
            let character_usable = world
                .get::<crate::sim::interaction::ItemInteract>(e)
                .and_then(|ii| ii.components.get(p.component).map(|c| c.character_usable))
                .unwrap_or(false);
            with_turret(world, e, |st| set_user(st, s.sender));
            match s.sender {
                Some(sender) if !character_usable => {
                    try_launch(world, e, Some(sender), false);
                }
                sender => {
                    super::item_use::use_without_character(world, e, None, DT, sender);
                }
            }
        }
        name @ ("set_auto_operate" | "toggle_auto_operate") => {
            if !p.allow_auto_operate_with_wiring {
                return;
            }
            let on = s.value != "0";
            with_turret(world, e, |st| {
                if name == "set_auto_operate" {
                    st.auto_operate = on;
                } else if on {
                    st.auto_operate = !st.auto_operate;
                }
            });
        }
        // Child lights (§11): `toggle_light` non-"0" toggles each,
        // `set_light` sets them on iff the value is not "0".
        name @ ("toggle_light" | "set_light") => {
            let toggle = name == "toggle_light";
            if toggle && s.value == "0" {
                return;
            }
            let Some(id) = gid(world, e) else {
                return;
            };
            let mut net = world.resource_mut::<PowerNet>();
            for &k in &p.child_lights {
                if let Some(d) = net.device_of_mut(id, k) {
                    let on = if toggle {
                        !d.is_active()
                    } else {
                        s.value != "0"
                    };
                    d.set_active(on);
                }
            }
        }
        _ => {}
    }
}

/// The turret's `TurretAmmo` of the ammunition it would fire next (§9.2).
pub(crate) fn active_ammo(world: &World, e: Entity) -> Option<&TurretAmmoDef> {
    let item = active_ammo_item(world, e)?;
    world.get::<Weapon>(item)?.defs.defs.turret_ammo.as_ref()
}

/// What a tool that is part of a turret has to know about it
/// (`docs/specs/home-harbor/08-devices.md` §3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Mount {
    /// The muzzle (world px).
    pub muzzle: [f32; 2],
    /// Direction of the barrel (rad, counter-clockwise).
    pub angle: f32,
    /// Direction of the shots (rad, counter-clockwise).
    pub aim: f32,
    /// The gunner.
    pub user: Option<Entity>,
    /// The ammunition in use.
    pub ammo: Option<Entity>,
}

/// The turret a tool or a discharger is part of.
pub(crate) fn mount(world: &World, e: Entity) -> Option<Mount> {
    let t = world.get::<Weapon>(e)?.turret.as_ref()?;
    let (angle, user) = (-t.rotation, t.user);
    let pose = firing_pose(world, e, &params(world, e)?)?;
    Some(Mount {
        muzzle: pose.position,
        angle,
        aim: -pose.rotation,
        user,
        ammo: active_ammo_item(world, e),
    })
}

/// The prefab of the ammunition of a turret's last shot.
pub(crate) fn last_ammo_prefab(world: &World, e: Entity) -> Option<usize> {
    world.get::<Weapon>(e)?.turret.as_ref()?.last_ammo
}

/// What the ammunition of a turret's last shot was (`TurretAmmo`).
pub(crate) fn last_ammo(world: &World, e: Entity) -> Option<&TurretAmmoDef> {
    let prefab = last_ammo_prefab(world, e)?;
    let library = world.get_resource::<super::WeaponLibrary>()?;
    library.weapons(prefab)?.defs.turret_ammo.as_ref()
}

/// The item that is the active ammunition (§9.2).
fn active_ammo_item(world: &World, e: Entity) -> Option<Entity> {
    let store = world.get_resource::<Inventories>()?;
    let id = gid(world, e)?;
    let is_proj = |x: Entity| {
        world
            .get::<Weapon>(x)
            .is_some_and(|w| w.projectile.is_some())
    };
    let holds_proj = |x: Entity| {
        let Some(xid) = gid(world, x) else {
            return false;
        };
        store
            .owned_by(xid)
            .iter()
            .filter_map(|&i| store.get(i))
            .flat_map(|i| i.all_items())
            .filter_map(|i| super::entity_of(world, i))
            .any(is_proj)
    };
    for inv in store.owned_by(id) {
        for i in store.get(*inv)?.all_items() {
            let Some(x) = super::entity_of(world, i) else {
                continue;
            };
            if is_proj(x) || holds_proj(x) {
                return Some(x);
            }
        }
    }
    for l in links(world, e) {
        if world
            .get::<ItemCondition>(l)
            .is_some_and(|c| c.value <= 0.0)
        {
            continue;
        }
        let Some(lid) = gid(world, l) else {
            continue;
        };
        for inv in store.owned_by(lid) {
            for i in store.get(*inv).map(|i| i.all_items()).unwrap_or_default() {
                let Some(x) = super::entity_of(world, i) else {
                    continue;
                };
                if is_proj(x)
                    || holds_proj(x)
                    || world.get::<ItemCondition>(x).is_some_and(|c| c.value > 0.0)
                {
                    return Some(x);
                }
            }
        }
    }
    None
}

pub(super) fn links(world: &World, e: Entity) -> Vec<Entity> {
    world
        .get::<crate::sim::interaction::ItemInteract>(e)
        .map(|ii| ii.links.clone())
        .unwrap_or_default()
        .into_iter()
        .filter(|&l| world.get::<crate::sim::ItemRef>(l).is_some())
        .collect()
}

/// §9.1 for one container item: `Found(list)`, `Stop` (an intact item that
/// holds nothing yet), or `Continue`.
enum Search {
    Found(Vec<Entity>),
    Stop,
    Continue,
}

fn search_container(world: &World, container: Entity) -> Search {
    if world
        .get::<ItemCondition>(container)
        .is_some_and(|c| c.value <= 0.0)
    {
        return Search::Continue;
    }
    let Some(store) = world.get_resource::<Inventories>() else {
        return Search::Continue;
    };
    let Some(cid) = gid(world, container) else {
        return Search::Continue;
    };
    let has_body = |x: Entity| {
        world
            .get::<crate::sim::ItemRef>(x)
            .and_then(|r| {
                world
                    .get_resource::<super::WeaponLibrary>()?
                    .facts
                    .get(r.prefab)
                    .map(|f| f.body.is_some())
            })
            .unwrap_or(false)
    };
    let is_proj = |x: Entity| {
        world
            .get::<Weapon>(x)
            .is_some_and(|w| w.projectile.is_some())
            && has_body(x)
    };
    for inv in store.owned_by(cid) {
        let Some(i) = store.get(*inv) else {
            continue;
        };
        for item in i.all_items() {
            let Some(x) = super::entity_of(world, item) else {
                continue;
            };
            if is_proj(x) {
                return Search::Found(vec![x]);
            }
            let xid = item;
            let inner: Vec<Entity> = store
                .owned_by(xid)
                .iter()
                .filter_map(|&j| store.get(j))
                .flat_map(|j| j.all_items())
                .filter_map(|j| super::entity_of(world, j))
                .filter(|&j| is_proj(j))
                .collect();
            if !inner.is_empty() {
                return Search::Found(inner);
            }
            if world.get::<ItemCondition>(x).is_some_and(|c| c.value > 0.0) {
                return Search::Stop;
            }
        }
    }
    Search::Continue
}

/// §9.1: the turret itself, then the loaders from the current index.
pub(super) fn find_loaded(world: &World, e: Entity) -> Vec<Entity> {
    if let Search::Found(v) = search_container(world, e) {
        return v;
    }
    let ls = links(world, e);
    if ls.is_empty() {
        return Vec::new();
    }
    let start = world
        .get::<Weapon>(e)
        .and_then(|w| w.turret.as_ref().map(|t| t.loader_index))
        .unwrap_or(0);
    for n in 0..ls.len() {
        let l = ls[(start + n) % ls.len()];
        match search_container(world, l) {
            Search::Found(v) => return v,
            Search::Stop => return Vec::new(),
            Search::Continue => {}
        }
    }
    Vec::new()
}

/// Energy one shot costs (§10.1).
fn shot_energy(world: &World, e: Entity, p: &TurretParams) -> f32 {
    let cost =
        p.power_consumption * active_ammo(world, e).map_or(1.0, |a| a.power_consumption_multiplier);
    let user = world.get::<Weapon>(e).and_then(|w| w.turret.as_ref()?.user);
    cost / (1.0 + user_stat(world, user, StatType::TurretPowerCostReduction))
}

/// A stat of who operates a turret.
fn user_stat(world: &World, user: Option<Entity>, stat: StatType) -> f32 {
    user.map_or(0.0, |u| crate::sim::info::stat_value(world, u, stat.key()))
}

/// The turret's powered device index.
pub(super) fn device(world: &World, e: Entity, k: usize) -> Option<usize> {
    let id = gid(world, e)?;
    let net = world.get_resource::<PowerNet>()?;
    let item = net.item_index(id)?;
    net.items()[item]
        .devices
        .iter()
        .copied()
        .find(|&d| net.devices()[d].component == k)
}

/// §10.1: the instantaneous power of the directly wired batteries covers
/// one shot.
pub(super) fn has_power(world: &mut World, e: Entity, p: &TurretParams) -> bool {
    let need = shot_energy(world, e, p);
    let Some(d) = device(world, e, p.component) else {
        return need <= 0.0;
    };
    let available = world.resource_mut::<PowerNet>().direct_battery_power(d);
    available >= need
}

/// What the commander of a crew asks about a turret (`ship-command.md` §3,
/// §5).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Gun {
    /// Rotation limits (rad, clockwise).
    pub limits: [f32; 2],
    /// It cannot turn, or fires from a fixed place.
    pub fixed: bool,
    /// Where a shot starts (world px).
    pub muzzle: [f32; 2],
    /// Where it goes (unit vector, world).
    pub direction: [f32; 2],
    /// `AIRange` (px).
    pub range: f32,
    /// Its batteries can fire a shot.
    pub powered: bool,
    /// Ammunition is loaded.
    pub loaded: bool,
    /// Somebody operates it.
    pub operated: bool,
}

/// The state of turret `e`.
pub(crate) fn gun(world: &mut World, e: Entity) -> Option<Gun> {
    let p = params(world, e)?;
    let powered = has_power(world, e, &p);
    let (limits, operated) = world
        .get::<Weapon>(e)?
        .turret
        .as_ref()
        .map(|t| (t.limits, t.user.is_some()))?;
    let pose = firing_pose(world, e, &p)?;
    let (sin, cos) = (-pose.rotation).sin_cos();
    Some(Gun {
        limits,
        fixed: p.fixed_firing_pos.is_some() || (limits[1] - limits[0]).abs() < 1e-4,
        muzzle: pose.position,
        direction: [cos, sin],
        range: p.ai_range,
        powered,
        loaded: !find_loaded(world, e).is_empty(),
        operated,
    })
}

/// The turret HUD's battery status (`turret-hud.md` §4.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HudPower {
    /// Σ charge of the directly wired batteries (kW·min).
    pub charge: f32,
    /// Σ their effective capacity.
    pub capacity: f32,
    /// E: Σ `PowerConsumption` of every powered component of the item
    /// (the turret's × the active ammunition's power multiplier).
    pub consumption: f32,
    /// The turret's own `PowerConsumption` (the required-charge marker).
    pub own_consumption: f32,
    /// The batteries' instantaneous power covers one shot (§10.1).
    pub has_power: bool,
}

/// The battery status of turret `e` for its operator HUD.
pub(crate) fn hud_power(world: &mut World, e: Entity) -> Option<HudPower> {
    let p = params(world, e)?;
    let id = gid(world, e)?;
    let multiplier = active_ammo(world, e).map_or(1.0, |a| a.power_consumption_multiplier);
    let has_power = has_power(world, e, &p);
    let own = device(world, e, p.component);
    let mut net = world.resource_mut::<PowerNet>();
    let item = net.item_index(id)?;
    let consumption: f32 = net.items()[item]
        .devices
        .iter()
        .map(|&d| {
            let dev = &net.devices()[d];
            if dev.component == p.component {
                dev.power_consumption * multiplier
            } else {
                dev.power_consumption
            }
        })
        .sum();
    let (mut charge, mut capacity) = (0.0, 0.0);
    if let Some(d) = own {
        for b in net.direct_batteries(d) {
            if let Role::Battery(bt) = &net.devices()[b].role {
                charge += bt.charge();
                capacity += bt.effective_capacity();
            }
        }
    }
    Some(HudPower {
        charge,
        capacity,
        consumption,
        own_consumption: p.power_consumption,
        has_power,
    })
}

/// §10.2: drains one shot's energy from the directly wired batteries.
fn drain(world: &mut World, e: Entity, p: &TurretParams) {
    let mut needed = shot_energy(world, e, p);
    let Some(d) = device(world, e, p.component) else {
        return;
    };
    let mut tapped = Vec::new();
    let mut net = world.resource_mut::<PowerNet>();
    for _ in 0..64 {
        if needed <= 0.0001 {
            break;
        }
        let batteries: Vec<usize> = net
            .direct_batteries(d)
            .into_iter()
            .filter(|&b| match &net.devices()[b].role {
                Role::Battery(bt) => bt.charge() > 0.0001 && bt.max_output > 0.0001,
                _ => false,
            })
            .collect();
        if batteries.is_empty() {
            break;
        }
        let limit = batteries
            .iter()
            .filter_map(|&b| match &net.devices()[b].role {
                Role::Battery(bt) => Some((bt.charge() * 3600.0).min(bt.max_output)),
                _ => None,
            })
            .fold(f32::MAX, f32::min);
        let share = (needed / batteries.len() as f32).min(limit);
        for b in batteries {
            if let Some(Role::Battery(bt)) = net.devices_mut().get_mut(b).map(|d| &mut d.role) {
                let c = bt.charge() - share / 3600.0;
                bt.set_charge(c.max(0.0));
            }
            tapped.push(b);
            needed -= share;
        }
    }
    note_tapped(world, &tapped);
}

/// Clients hear at once of the charge that a shot took.
pub(crate) fn note_tapped(world: &mut World, batteries: &[usize]) {
    if !actions::tells(world) {
        return;
    }
    let net = world.resource::<PowerNet>();
    let of = |&b: &usize| {
        let d = net.devices().get(b)?;
        Some((net.items().get(d.item)?.id, d.component))
    };
    let mut told: Vec<_> = batteries.iter().filter_map(of).collect();
    told.sort_unstable_by_key(|(id, k)| (id.0, *k));
    told.dedup();
    for (item, component) in told {
        actions::note(world, NetAction::BatteryTapped { item, component });
    }
}

/// `TryLaunch` (§7). Returns true when the turret "fired".
pub(crate) fn try_launch(
    world: &mut World,
    e: Entity,
    user: Option<Entity>,
    ignore_power: bool,
) -> bool {
    if crate::sim::net::must_wait(world) {
        return false;
    }
    let Some(p) = params(world, e) else {
        return false;
    };
    let guard = with_turret(world, e, |st| {
        st.trying = true;
        std::mem::replace(&mut st.launching, true)
    });
    if guard != Some(false) {
        return false;
    }
    let fired = launch_checked(world, e, &p, user, ignore_power);
    with_turret(world, e, |st| st.launching = false);
    fired
}

fn launch_checked(
    world: &mut World,
    e: Entity,
    p: &TurretParams,
    user: Option<Entity>,
    ignore_power: bool,
) -> bool {
    let Some(st) = world.get::<Weapon>(e).and_then(|w| w.turret.clone()) else {
        return false;
    };
    let max_charge = if p.max_charge_time > 0.0 {
        p.max_charge_time * active_ammo(world, e).map_or(1.0, |a| a.max_charge_time_multiplier)
    } else {
        0.0
    };
    // §7.1.
    if st.charge < max_charge || st.reload > 0.0 {
        return false;
    }
    if p.max_active_projectiles >= 0
        && st.active_projectiles.len() as i32 >= p.max_active_projectiles
    {
        return false;
    }
    if !ignore_power && !has_power(world, e, p) {
        with_turret(world, e, |s| {
            s.reload = s.reload.max(p.reload_when_out_of_power)
        });
        refused(world, e, user, super::LaunchRefusal::LowPower);
        return false;
    }
    // §7.2.
    let mut launched_any: Option<Entity> = None;
    // Every loader asked so far lacks the items it requires.
    let mut missing = true;
    for _ in 0..p.projectile_count.max(0) {
        let mut loader_broken = false;
        let mut found = find_loaded(world, e);
        if let Some(&first) = found.first() {
            if let Some(container) = crate::sim::effects::container_item(world, first)
                && container != e
            {
                super::item_use::use_without_character(world, container, None, 1.0, None);
            }
        } else {
            let ls = links(world, e);
            let start = st.loader_index;
            for n in 0..ls.len() {
                let l = ls[(start + n) % ls.len()];
                if world
                    .get::<ItemCondition>(l)
                    .is_some_and(|c| c.value <= 0.0)
                {
                    loader_broken = true;
                    continue;
                }
                use_loader(world, l, &mut missing);
                found = find_loaded(world, e);
                if !found.is_empty() {
                    break;
                }
            }
            // The turret's own container reacts too: turrets without a
            // loader refill themselves this way.
            use_loader(world, e, &mut missing);
            if found.is_empty() {
                found = find_loaded(world, e);
            }
        }
        if (found.is_empty() && !p.launch_without_projectile)
            || (missing && !p.launch_without_required_items_in_loaders)
        {
            with_turret(world, e, |s| s.failed_attempts += 1);
            refused(
                world,
                e,
                user,
                super::LaunchRefusal::NoAmmo { loader_broken },
            );
            return false;
        }
        with_turret(world, e, |s| s.failed_attempts = 0);
        // 7. Battery drain.
        if !ignore_power {
            drain(world, e, p);
        }
        // The turret's AI target sound to its maximum (`turrets.md`).
        crate::sim::ai::targets::raise_to_max(world, e, false);
        if found.is_empty() {
            launch_one(world, e, p, user, None);
        } else {
            let container = found
                .first()
                .and_then(|&f| crate::sim::effects::container_item(world, f));
            for &proj in &found {
                launch_one(world, e, p, user, Some(proj));
                launched_any = Some(proj);
            }
            if let Some(c) = container {
                shift_items(world, c);
            }
        }
        let n = links(world, e).len();
        if n > 0 {
            with_turret(world, e, |s| s.loader_index = (s.loader_index + 1) % n);
        }
    }
    let _ = launched_any;
    true
}

/// The item has a container of its own.
pub(super) fn containers(world: &World, e: Entity) -> bool {
    gid(world, e).is_some_and(|id| {
        world
            .get_resource::<Inventories>()
            .is_some_and(|s| !s.owned_by(id).is_empty())
    })
}

/// §7.2 step 3 for one loader (or the turret itself): notes whether it has
/// the items it requires, then uses it without a user. Links without a
/// container are no loaders.
fn use_loader(world: &mut World, l: Entity, missing: &mut bool) {
    use abyssal_content::prefabs::interaction::ComponentRole;
    if !containers(world, l) {
        return;
    }
    if *missing {
        let k = world
            .get::<crate::sim::interaction::ItemInteract>(l)
            .and_then(|ii| {
                ii.components
                    .iter()
                    .position(|c| matches!(c.role, ComponentRole::ItemContainer(_)))
            })
            .unwrap_or(0);
        *missing = !super::item_use::has_contained(world, l, k);
    }
    super::item_use::use_without_character(world, l, None, 1.0, None);
}

/// A server told that the turret fired `projectile` (or nothing) in this direction
/// (`net-client-simulation.md`, "Item components"). The barrel, which may lag behind, points
/// there for the shot only.
pub(crate) fn fire(world: &mut World, e: Entity, projectile: Option<Entity>, rotation: f32) {
    let Some(p) = params(world, e) else {
        return;
    };
    let Some((barrel, user)) = with_turret(world, e, |t| {
        (std::mem::replace(&mut t.rotation, rotation), t.user)
    }) else {
        return;
    };
    launch_one(world, e, &p, user, projectile);
    with_turret(world, e, |t| t.rotation = barrel);
}

/// Reports a refused launch attempt to the client (`turret-hud.md` §8.1,
/// §18: the flashes are the client's).
fn refused(world: &mut World, e: Entity, user: Option<Entity>, kind: super::LaunchRefusal) {
    let Some(item) = gid(world, e) else {
        return;
    };
    let user = user.and_then(|u| gid(world, u));
    super::event(
        world,
        super::WeaponEvent::LaunchRefused { item, user, kind },
    );
}

/// §9.4: packs a container's items towards slot 0.
fn shift_items(world: &mut World, container: Entity) {
    let Some(cid) = gid(world, container) else {
        return;
    };
    let Some(&inv) = world
        .get_resource::<Inventories>()
        .and_then(|s| s.owned_by(cid).first())
    else {
        return;
    };
    for _ in 0..64 {
        let moved = with_world_inventories(world, |s, f| {
            let Some(i) = s.get(inv) else {
                return false;
            };
            let n = i.slots.len();
            let mut moved = false;
            for slot in 1..n {
                let items = s
                    .get(inv)
                    .map(|i| i.slots[slot].clone())
                    .unwrap_or_default();
                for item in items {
                    if s.can_put_in_slot(f, item, inv, slot - 1, false, false)
                        && s.put_at(f, item, inv, slot - 1, PutOptions::plain(None))
                    {
                        moved = true;
                    }
                }
            }
            moved
        })
        .unwrap_or(false);
        if !moved {
            break;
        }
    }
}

/// The world-space rect top-left and the transformed barrel position
/// (§3.2), in world px.
fn barrel_frame(world: &World, e: Entity, p: &TurretParams) -> Option<([f32; 2], [f32; 2], f32)> {
    let rect = world.get::<LocalRect>(e)?.0;
    let o = world
        .get::<SubIndex>(e)
        .map_or([0.0; 2], |s| super::sub_origin(world, s.0));
    let id = gid(world, e)?;
    let (scale, rotation) = world
        .get_resource::<crate::sim::inventory::Placements>()
        .and_then(|pl| pl.0.get(&id).map(|x| (x.scale, x.rotation)))
        .unwrap_or((1.0, 0.0));
    let half = [rect.w as f32 / 2.0, rect.h as f32 / 2.0];
    let b = [
        p.barrel_pos[0] * scale - half[0],
        p.barrel_pos[1] * scale - half[1],
    ];
    let (s, c) = rotation.sin_cos();
    let tb = [b[0] * c - b[1] * s + half[0], b[0] * s + b[1] * c + half[1]];
    Some(([o[0] + rect.x as f32, o[1] + rect.y as f32], tb, scale))
}

/// The barrel pivot in world px (§3.2, no offset).
pub fn barrel_pivot(world: &World, e: Entity) -> Option<[f32; 2]> {
    let p = params(world, e)?;
    let (tl, tb, _) = barrel_frame(world, e, &p)?;
    Some([tl[0] + tb[0], tl[1] - tb[1]])
}

/// Some turret has a shot for [`anchor_shots`].
#[derive(Resource)]
struct ShotsToAnchor;

/// The end of the tick (`TickSet::Deferred`, after deferred signals):
/// every turret's `Fired` events of this tick move to the barrel pose the
/// client draws (§13, Abyssal timing note). A shot keeps its geometry
/// relative to the barrel: its firing point moves rigidly with the pivot
/// (submarine motion of the physics step) and turns by the barrel's
/// rotation since the shot (a periscope shot runs before the item stage
/// turns the barrel). The projectile itself is not moved.
pub(crate) fn anchor_shots(world: &mut World) {
    // Nearly no tick has a shot, and there are hundreds of weapons.
    if world.remove_resource::<ShotsToAnchor>().is_none() {
        return;
    }
    let mut turrets = world.query::<(Entity, &Weapon)>();
    let pending: Vec<Entity> = turrets
        .iter(world)
        .filter(|(_, w)| w.turret.as_ref().is_some_and(|t| !t.shots.is_empty()))
        .map(|(e, _)| e)
        .collect();
    for e in pending {
        let shots = with_turret(world, e, |st| std::mem::take(&mut st.shots)).unwrap_or_default();
        let (Some(id), Some(pivot)) = (gid(world, e), barrel_pivot(world, e)) else {
            continue;
        };
        let rotation = world
            .get::<Weapon>(e)
            .and_then(|w| w.turret.as_ref().map(|t| t.rotation))
            .unwrap_or(0.0);
        let Some(mut events) = world.get_resource_mut::<super::WeaponEvents>() else {
            continue;
        };
        // Newest shot ↔ newest event: events drained by the client before
        // the end of the tick (API calls between ticks) just pair with
        // nothing.
        let fired = events.0.iter_mut().rev().filter_map(|ev| match ev {
            super::WeaponEvent::Fired {
                item,
                position,
                angle,
                ..
            } if *item == id => Some((position, angle)),
            _ => None,
        });
        for ((position, angle), shot) in fired.zip(shots.iter().rev()) {
            *position = shot.re_anchored(*position, pivot, rotation);
            if let Some(then) = shot.rotation {
                *angle -= rotation - then;
            }
        }
    }
}

impl ShotAnchor {
    /// `point` (world px) of a shot from this pose, moved to the barrel at
    /// `pivot` with barrel `rotation`: offset from the old pivot, turned
    /// clockwise (§3.1) by the rotation since the shot, from the new pivot.
    fn re_anchored(&self, point: [f32; 2], pivot: [f32; 2], rotation: f32) -> [f32; 2] {
        let v = [point[0] - self.pivot[0], point[1] - self.pivot[1]];
        let d = self.rotation.map_or(0.0, |then| rotation - then);
        let (s, c) = d.sin_cos();
        [
            pivot[0] + v[0] * c + v[1] * s,
            pivot[1] - v[0] * s + v[1] * c,
        ]
    }
}

/// Where a turret's shots leave it (§3.2, §3.3).
pub(super) struct FiringPose {
    /// Firing position (world px).
    pub(super) position: [f32; 2],
    /// Firing rotation (rad, clockwise).
    pub(super) rotation: f32,
    /// Barrel pivot (world px).
    pivot: [f32; 2],
}

pub(super) fn firing_pose(world: &World, e: Entity, p: &TurretParams) -> Option<FiringPose> {
    let (rotation, flip) = world
        .get::<Weapon>(e)
        .and_then(|w| w.turret.as_ref().map(|t| (t.rotation, t.flip)))
        .unwrap_or((0.0, false));
    let firing_rotation = match p.fixed_firing_pos {
        Some(_) => {
            let id = gid(world, e);
            let r = id
                .and_then(|id| {
                    world
                        .get_resource::<crate::sim::inventory::Placements>()?
                        .0
                        .get(&id)
                        .map(|x| x.rotation)
                })
                .unwrap_or(0.0);
            r - std::f32::consts::FRAC_PI_2
        }
        None => rotation,
    };
    let (tl, tb, scale) = barrel_frame(world, e, p)?;
    let firing = match p.fixed_firing_pos {
        Some(f) => {
            let fp = TurretParams {
                barrel_pos: f,
                ..p.clone()
            };
            let (tl2, tb2, _) = barrel_frame(world, e, &fp).unwrap_or((tl, tb, scale));
            [tl2[0] + tb2[0], tl2[1] - tb2[1]]
        }
        None => {
            let mut fo = p.firing_offset;
            if flip {
                fo[0] = -fo[0];
            }
            let off = [-fo[1] * scale, -fo[0] * scale];
            let (s, c) = (-rotation).sin_cos();
            let r = [off[0] * c - off[1] * s, off[0] * s + off[1] * c];
            [tl[0] + tb[0] + r[0], tl[1] - tb[1] + r[1]]
        }
    };
    Some(FiringPose {
        position: firing,
        rotation: firing_rotation,
        pivot: [tl[0] + tb[0], tl[1] - tb[1]],
    })
}

/// A weapon that is winding up or down, for its charge particles
/// (`turrets.md` §13, `handheld-weapons.md` §3.6).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChargeView {
    /// The weapon.
    pub item: EntityId,
    /// Its prefab.
    pub prefab: usize,
    /// The weapon component.
    pub component: usize,
    /// Charge ÷ the charge a shot needs, 0–1.
    pub ratio: f32,
    /// The muzzle (world px): of a turret without its barrel's charge
    /// movement.
    pub muzzle: [f32; 2],
    /// Emission angle (rad, counter-clockwise); 0 for handheld weapons.
    pub angle: f32,
    /// Barrel pivot of a turret (world px).
    pub pivot: Option<[f32; 2]>,
}

/// A turret's charge ÷ the charge its next shot needs (§6).
fn charge_ratio(world: &World, e: Entity) -> Option<f32> {
    let charge = world.get::<Weapon>(e)?.turret.as_ref()?.charge;
    let most = params(world, e)?.max_charge_time
        * active_ammo(world, e).map_or(1.0, |a| a.max_charge_time_multiplier);
    Some(if most > 0.0 {
        (charge / most).clamp(0.0, 1.0)
    } else {
        0.0
    })
}

fn charge_view(world: &World, e: Entity) -> Option<ChargeView> {
    let w = world.get::<Weapon>(e)?;
    let item = gid(world, e)?;
    if let Some(st) = &w.turret {
        // A turret glows only while it winds up.
        if st.charging != Charging::WindingUp {
            return None;
        }
        let p = params(world, e)?;
        let pose = firing_pose(world, e, &p)?;
        return Some(ChargeView {
            item,
            prefab: w.prefab,
            component: p.component,
            ratio: charge_ratio(world, e)?,
            muzzle: pose.position,
            angle: -pose.rotation,
            pivot: Some(pose.pivot),
        });
    }
    let (st, def) = (w.ranged.as_ref()?, w.defs.defs.ranged.as_ref()?);
    if st.charging == Charging::Inactive || def.max_charge_time <= 0.0 {
        return None;
    }
    let pose = super::hold::pose(world, w.hold.holder?, e)?;
    let muzzle = pose.point(def.barrel_pos, super::item_scale(world, e));
    Some(ChargeView {
        item,
        prefab: w.prefab,
        component: def.component,
        ratio: st.charge / def.max_charge_time,
        muzzle: super::to_world(world, pose.space, muzzle),
        angle: 0.0,
        pivot: None,
    })
}

impl crate::sim::Simulation {
    /// Every weapon that is charging after the last tick.
    pub fn charging_weapons(&self) -> Vec<ChargeView> {
        let world = self.world();
        crate::sim::having::having::<super::guide::TurretOrCharged>(
            world,
            &world.resource::<crate::sim::EntityOrder>().items,
        )
        .filter_map(|e| charge_view(world, e))
        .collect()
    }

    /// A turret's charge ÷ the charge its next shot needs, 0–1.
    pub fn turret_charge_ratio(&self, turret: EntityId) -> f32 {
        super::entity_of(self.world(), turret)
            .and_then(|e| charge_ratio(self.world(), e))
            .unwrap_or(0.0)
    }

    /// The prefabs of a turret's ammunition: what the next shot takes, and
    /// what the last one took (`turrets.md` §9.2; ammunition recolours the
    /// turret's particles).
    pub fn turret_ammo(&self, turret: EntityId) -> [Option<usize>; 2] {
        let world = self.world();
        let Some(e) = super::entity_of(world, turret) else {
            return [None; 2];
        };
        let prefab = |x: Entity| world.get::<crate::sim::ItemRef>(x).map(|r| r.prefab);
        [
            active_ammo_item(world, e).and_then(prefab),
            world
                .get::<Weapon>(e)
                .and_then(|w| w.turret.as_ref()?.last_ammo),
        ]
    }
}

/// §8: one shot.
fn launch_one(
    world: &mut World,
    e: Entity,
    p: &TurretParams,
    user: Option<Entity>,
    projectile: Option<Entity>,
) {
    // 2. Reload.
    let reload_factor = active_ammo(world, e).map_or(1.0, |a| a.reload_multiplier);
    let ammo_prefab = active_ammo_item(world, e)
        .and_then(|x| world.get::<crate::sim::ItemRef>(x))
        .map(|r| r.prefab);
    let faster = 1.0 + user_stat(world, user, StatType::TurretAttackSpeed);
    let reload = with_turret(world, e, |st| {
        let mut r = p.reload * reload_factor;
        if p.shots_per_burst > 1 {
            st.burst += 1;
            if st.burst >= p.shots_per_burst {
                r += p.delay_between_bursts;
                st.burst = 0;
            }
        }
        r /= faster;
        st.reload = r;
        st.last_reload = r;
        st.last_ammo = ammo_prefab;
        if p.alternating_firing_offset && projectile.is_some() {
            st.flip = !st.flip;
        }
        r
    })
    .unwrap_or(p.reload);
    let Some(FiringPose {
        position: firing,
        rotation: firing_rotation,
        pivot,
    }) = firing_pose(world, e, p)
    else {
        return;
    };
    let rotation = world
        .get::<Weapon>(e)
        .and_then(|w| w.turret.as_ref())
        .map_or(0.0, |t| t.rotation);
    if actions::tells(world)
        && let Some(item) = gid(world, e)
    {
        let shot = NetAction::TurretShot {
            item,
            component: p.component,
            projectile: projectile.and_then(|x| gid(world, x)),
            rotation: firing_rotation,
        };
        actions::note(world, shot);
    }
    if let Some(proj) = projectile {
        // 4.3 Spread (unsynced).
        let spread = {
            let mut rng = world.resource_mut::<Unsynced>();
            p.spread.to_radians() * range_f32(&mut rng.0, -0.5, 0.5)
        };
        // 4.4 Wall ray from the turret to the spawn point.
        let item_world = super::item_world_position(world, e);
        let own_sub = world.get::<SubIndex>(e).map(|s| s.0);
        let mut spawn = firing;
        if let Some(physics) = world.get_resource::<Physics>() {
            let solver = physics.0.solver();
            let own_body = own_sub.and_then(|s| physics.0.submarine_body(s));
            let a = Vec2::new(item_world[0] / 100.0, item_world[1] / 100.0);
            let b = Vec2::new(firing[0] / 100.0, firing[1] / 100.0);
            let mut best: Option<(f32, Vec2)> = None;
            solver.ray_cast_filtered(a, b, category::WALL, |fx, point, _, fraction| {
                let Some(f) = solver.fixture(fx) else {
                    return -1.0;
                };
                if Some(f.body()) == own_body {
                    return -1.0;
                }
                best = Some((fraction, point));
                fraction
            });
            if let Some((_, pt)) = best {
                spawn = [pt.x * 100.0, pt.y * 100.0];
            }
        }
        let space = super::projectile::space_at(world, own_sub, spawn);
        let position = to_space(world, space, spawn);
        world
            .entity_mut(proj)
            .insert(SubIndex(own_sub.unwrap_or(0)));
        let launch = Launch {
            user,
            launcher: Some(e),
            space,
            position,
            rotation: -firing_rotation + spread,
            ignored: Vec::new(),
            damage_multiplier: p.damage_multiplier,
            extra_impulse: p.launch_impulse,
        };
        let previous = world
            .get::<Weapon>(e)
            .and_then(|w| w.turret.as_ref())
            .and_then(|t| t.active_projectiles.last().copied());
        super::projectile::internal_launch(world, proj, &launch);
        // The rope between turret and projectile (§8 step 7, `ropes.md`
        // §4.3).
        crate::sim::ropes::turret_launched(world, e, proj, previous);
        with_turret(world, e, |st| st.active_projectiles.push(proj));
        // 8.8 Inherit the submarine's velocity.
        if let (Some(s), Some(b)) = (own_sub, world.get::<Weapon>(proj).and_then(|w| w.body))
            && let Some(mut physics) = world.get_resource_mut::<Physics>()
        {
            let sub_v = physics.0.submarine_velocity(s);
            let solver = physics.0.solver_mut();
            if let Some(v) = solver.body(b.handle).map(|x| x.linear_velocity()) {
                let sum = v + sub_v;
                if sum.length_squared() < 64.0 * 64.0 * 0.9 {
                    let _ = solver.set_linear_velocity(b.handle, sum);
                }
            }
        }
    }
    // 6. OnUse: dt 1 when Reload > 0.
    let dt = if p.reload > 0.0 { 1.0 } else { DT };
    let args = ApplyArgs {
        character: user,
        user: user.and_then(|u| gid(world, u)),
        ..ApplyArgs::new(dt)
    };
    apply_component_effects(world, e, p.component, ActionType::OnUse, &args);
    let _ = reload;
    if let (Some(id), Some(prefab)) = (gid(world, e), world.get::<Weapon>(e).map(|w| w.prefab)) {
        let anchor = ShotAnchor {
            pivot,
            rotation: p.fixed_firing_pos.is_none().then_some(rotation),
        };
        with_turret(world, e, |st| st.shots.push(anchor));
        world.insert_resource(ShotsToAnchor);
        super::event(
            world,
            super::WeaponEvent::Fired {
                item: id,
                prefab,
                component: p.component,
                position: firing,
                angle: -firing_rotation,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coilgun() -> TurretParams {
        TurretParams {
            component: 0,
            reload: 0.25,
            reload_when_out_of_power: 0.0,
            shots_per_burst: 1,
            delay_between_bursts: 0.0,
            projectile_count: 1,
            launch_impulse: 80.0,
            spread: 0.0,
            damage_multiplier: 1.0,
            max_charge_time: 0.0,
            single_charged_shot: false,
            firing_rotation_speed_modifier: 1.0,
            rotation_limits: [180.0, 360.0],
            base_rotation: 0.0,
            barrel_pos: [126.0, 82.0],
            firing_offset: [0.0, -190.0],
            alternating_firing_offset: false,
            fixed_firing_pos: None,
            spring_stiffness: [2.0, 50.0],
            spring_damping: [0.5, 10.0],
            rotation_speed: [1.0, 8.0],
            launch_without_projectile: false,
            launch_without_required_items_in_loaders: true,
            max_active_projectiles: -1,
            ai_range: 3500.0,
            max_angle_offset: 10.0,
            auto_operate: false,
            auto: Default::default(),
            allow_auto_operate_with_wiring: false,
            power_consumption: 1000.0,
            recoil_distance: 50.0,
            recoil_time: 0.1,
            retraction_delay: 0.0,
            retraction_duration_multiplier: 1.0,
            child_lights: Vec::new(),
        }
    }

    /// §3.5: a turret loaded mirrored has its barrel on the other side,
    /// unless it turns all the way round.
    #[test]
    fn a_mirrored_turret_moves_its_barrel() {
        let mut t = coilgun();
        t.barrel_pos = [30.0, 50.0];
        t.fixed_firing_pos = Some([10.0, 5.0]);
        t.rotation_limits = [180.0, 360.0];
        assert_eq!(mirrored(&t, 200.0), ([170.0, 50.0], Some([30.0, 5.0])));
        t.rotation_limits = [0.0, 360.0];
        assert_eq!(mirrored(&t, 200.0).0, [30.0, 50.0]);
    }

    #[test]
    fn skilled_gunner_rotation_example() {
        // turrets.md §5.2: s = 0.5 → k 26, c 5.25, v 4.5; 270° → 300°.
        let p = coilgun();
        let (k, c, v) = spring(&p, Some(0.5));
        assert_eq!((k, c, v), (26.0, 5.25, 4.5));
        let mut st = TurretState::new(&p);
        st.rotation = 270f32.to_radians();
        st.target = 300f32.to_radians();
        let expected = [
            (0.226_893, 4.716_17),
            (0.432_294, 4.723_375),
            (0.616_6, 4.733_652),
        ];
        for (omega, barrel) in expected {
            rotate_step(&mut st, k, c, v, DT);
            assert!((st.omega - omega).abs() < 2e-5, "{} vs {omega}", st.omega);
            assert!(
                (st.rotation - barrel).abs() < 2e-5,
                "{} vs {barrel}",
                st.rotation
            );
        }
        // Unskilled (weapons 0 → s 0.25 → 0.0625).
        let (k, c, v) = spring(&p, Some(0.25));
        assert!((k - 5.0).abs() < 1e-5 && (c - 1.09375).abs() < 1e-5 && (v - 1.4375).abs() < 1e-5);
    }

    #[test]
    fn target_clamp_by_sign() {
        // §18 item 2: limits 180–360.
        let p = coilgun();
        let mut st = TurretState::new(&p);
        for (target, expected) in [(120.0f32, 180.0f32), (60.0, 360.0)] {
            st.rotation = to_rad(270.0);
            st.omega = 0.0;
            st.target = to_rad(target);
            rotate_step(&mut st, 0.0, 0.0, 0.0, DT);
            assert!(
                (st.target - expected.to_radians()).abs() < 1e-4,
                "{target}: {}",
                st.target.to_degrees()
            );
        }
    }

    #[test]
    fn path_avoids_forbidden_arc() {
        // §18 item 1: barrel at 190°, target 350° must rotate through 270°
        // (positive direction), not across 0°.
        let p = coilgun();
        let mut st = TurretState::new(&p);
        st.rotation = 190f32.to_radians();
        st.target = 350f32.to_radians();
        rotate_step(&mut st, 26.0, 5.25, 4.5, DT);
        assert!(st.omega > 0.0);
    }

    #[test]
    fn fire_rate_ticks() {
        // §15.1: coilgun reload 0.25 → a shot every 16 ticks; chaingun 0.1 → 7.
        // In single precision 2 s takes 121 ticks (the spec's table says
        // 120, computed without rounding; reported as a spec question).
        for (reload, ticks) in [(0.25f32, 16), (0.1, 7), (2.0, 121)] {
            let mut r = reload;
            let mut n = 0;
            while r > 0.0 {
                r -= DT;
                n += 1;
            }
            assert_eq!(n, ticks, "reload {reload}");
        }
    }

    #[test]
    fn wrap_of_minus_half_turn() {
        // §16: π maps to π; −π (single) to +π.
        assert_eq!(wrap_angle(PI), PI);
        assert_eq!(wrap_angle(-PI), PI);
        // §18 item 2, target 90° with limits 180–360: the spec reads the
        // offset as exactly −180° (→ max); in single precision it is
        // slightly above −π, so it clamps to the min (spec question).
        let d = wrap_angle(to_rad(90.0) - (to_rad(180.0) + to_rad(360.0)) / 2.0);
        assert!(d < 0.0 || d == PI, "{d}");
    }

    #[test]
    fn limits_middle() {
        let p = coilgun();
        let st = TurretState::new(&p);
        assert!((st.rotation - 270f32.to_radians()).abs() < 1e-5);
    }

    #[test]
    fn shot_follows_the_barrel_and_its_submarine() {
        let close =
            |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3;
        // Shot at 270° (up, §3.1) 100 px from the pivot; the barrel turned
        // 30° clockwise and the submarine moved by (5, −3).
        let shot = ShotAnchor {
            pivot: [10.0, 20.0],
            rotation: Some(270f32.to_radians()),
        };
        let p = shot.re_anchored([10.0, 120.0], [15.0, 17.0], 300f32.to_radians());
        let d = [300f32.to_radians().cos(), -300f32.to_radians().sin()];
        assert!(
            close(p, [15.0 + 100.0 * d[0], 17.0 + 100.0 * d[1]]),
            "{p:?}"
        );
        // A fixed firing position does not turn with the barrel.
        let fixed = ShotAnchor {
            rotation: None,
            ..shot
        };
        let p = fixed.re_anchored([40.0, 0.0], [15.0, 17.0], 300f32.to_radians());
        assert!(close(p, [45.0, -3.0]), "{p:?}");
    }
}
