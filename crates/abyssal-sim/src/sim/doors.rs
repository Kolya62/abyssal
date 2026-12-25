// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Doors and hatches: open state, animation, the linked gap and the door
//! body. Rules: `docs/specs/doors.md`.
//!
//! Signals (§5.2): the inputs are handled by [`door_signal`], `state_out`
//! is sent by the item loop after [`update_door`].
//!
//! Broken doors (§7.1–§7.3) follow the item condition: at 0 the body turns
//! into a sensor and the gap opens; repaired above 50 % they close again.
//!
//! What stands in the doorway (§9, §10): [`super::door_push`].

use abyssal_content::prefabs::MapPrefabs;
use abyssal_xml::{Element, values};
use bevy_ecs::prelude::{Component, Entity, World};
use bevy_ecs::world::EntityRef;

use super::interaction::{InteractionEvent, emit};
use super::signals::Signal;
use super::water::GapState;
use super::{DoorSnapshot, EntityIndex, GameId, Physics};
use crate::entities::{EntityKind, Item, MapEntity};

/// One tick in seconds (`f32` view of [`super::STEP`]).
const STEP: f32 = super::clock::STEP as f32;

// Matches original behaviour: doors.md §1.2.
const DEFAULT_SPEED: f32 = 3.0;
const DEFAULT_TOGGLE_COOLDOWN: f32 = 1.0;
const STUCK_REDUCTION_ON_OPEN: f32 = 30.0;
const WELDED_AT: f32 = 99.0;
const WINDOW_MARGIN: f32 = 10.0;

/// State of a door item (doors.md §2).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct DoorState {
    /// Hatch: the leaf lies horizontally (§2.1).
    pub horizontal: bool,
    /// Body stays solid when open (ducts).
    pub impassable: bool,
    /// Opening speed per second.
    pub opening_speed: f32,
    /// Closing speed per second.
    pub closing_speed: f32,
    /// `ToggleCoolDown`.
    pub toggle_cooldown: f32,
    /// Toggle cooldown timer (never clamped).
    pub cooldown_timer: f32,
    /// Weld amount 0…100.
    pub stuck: f32,
    /// Welded flag.
    pub is_stuck: bool,
    /// Jammed (§6.3: blocks like a weld, not saved; set by the ballast
    /// flora's defence).
    pub jammed: bool,
    /// Open flag: the logical target.
    pub open: bool,
    /// Open amount 0…1.
    pub amount: f32,
    /// Broken flag (condition ≤ 0 at load).
    pub broken: bool,
    /// Item condition in percent (synced from the item every update).
    pub condition: f32,
    /// The linked gap.
    pub gap: Option<Entity>,
    /// The character that last toggled the door (§5.4; `None` = a circuit
    /// or nobody).
    pub last_user: Option<Entity>,
    /// Width and height of the leaf sprite (px, scaled).
    pub leaf: [f32; 2],
    /// Seconds since the door was last seen broken.
    pub since_broken: f32,
    /// `BotsShouldKeepOpen`: bots leave it open behind them (§6 of
    /// `ai-pathfinding.md`; their closing rule asks for it).
    pub bots_keep_open: bool,
    /// Window (x, y, w, h from the top left corner; unscaled), if any.
    pub window: Option<[f32; 4]>,
    /// Until the next sound of a pushed limb (s).
    pub damage_sound_cooldown: f32,
    /// Body state last applied to the physics scene.
    body_enabled: bool,
}

impl DoorState {
    /// A point (px, in the space of the door's rectangle: left, top, width)
    /// lies on the window (doors.md §11). Hatches never let anybody look
    /// through (quirk).
    pub fn on_window(&self, left_top: [f32; 2], width: f32, p: [f32; 2]) -> bool {
        self.window.filter(|_| !self.horizontal).is_some_and(|w| {
            // Matches original behaviour: the window is not scaled.
            let y = left_top[1] + w[1];
            (y..=y + w[3]).contains(&p[1])
                && (left_top[0] - WINDOW_MARGIN..=left_top[0] + width + WINDOW_MARGIN)
                    .contains(&p[0])
        })
    }

    /// State after loading (§3, §17): prefab values, then the saved element's
    /// attributes in file order through the property setters.
    pub fn from_record(item: &Item, scale: f32, prefabs: &MapPrefabs) -> Option<Self> {
        let prefab = prefabs.items.get(item.prefab)?;
        let door = prefab.door.as_ref()?;
        let prefab_element = prefab.components.get(door.component).map(|c| &c.element);
        let f = |el: Option<&Element>, name: &str, default: f32| {
            el.and_then(|e| e.attr(name))
                .and_then(|v| values::parse_f32(v.trim()).ok())
                .unwrap_or(default)
        };
        let mut state = Self {
            horizontal: door.horizontal,
            impassable: door.impassable,
            opening_speed: f(prefab_element, "openingspeed", DEFAULT_SPEED),
            closing_speed: f(prefab_element, "closingspeed", DEFAULT_SPEED),
            toggle_cooldown: f(prefab_element, "togglecooldown", DEFAULT_TOGGLE_COOLDOWN),
            cooldown_timer: 0.0,
            stuck: 0.0,
            is_stuck: false,
            jammed: false,
            open: false,
            amount: 0.0,
            broken: false,
            condition: item.condition,
            gap: None,
            last_user: None,
            leaf: door.sprite.as_ref().map_or([0.0; 2], |s| {
                [0, 1].map(|k| s.source[k + 2] * s.size[k] * scale)
            }),
            since_broken: f32::INFINITY,
            bots_keep_open: prefab_element
                .and_then(|e| e.attr("botsshouldkeepopen"))
                .is_some_and(|v| values::parse_bool(v.trim()).unwrap_or(false)),
            window: door.window.filter(|w| *w != [0.0; 4]),
            damage_sound_cooldown: 0.0,
            body_enabled: true,
        };
        if let Some(Some(saved)) = item.components.get(door.component) {
            for (name, value) in &saved.attributes {
                let value = value.trim();
                let number = || values::parse_f32(value).ok();
                match name.to_ascii_lowercase().as_str() {
                    "isopen" => {
                        if let Ok(open) = values::parse_bool(value) {
                            state.set_is_open(open);
                        }
                    }
                    "openingspeed" => state.opening_speed = number().unwrap_or(state.opening_speed),
                    "closingspeed" => state.closing_speed = number().unwrap_or(state.closing_speed),
                    "togglecooldown" => {
                        state.toggle_cooldown = number().unwrap_or(state.toggle_cooldown);
                    }
                    "stuck" => {
                        if let Some(v) = number() {
                            state.set_stuck(v);
                        }
                    }
                    "botsshouldkeepopen" => {
                        state.bots_keep_open =
                            values::parse_bool(value).unwrap_or(state.bots_keep_open);
                    }
                    "isstuck" => {
                        if let Ok(v) = values::parse_bool(value) {
                            state.is_stuck = v;
                        }
                    }
                    _ => {}
                }
            }
        }
        // §3.4 step 5, §7.2 step 4: a broken door is closed.
        if state.condition <= 0.0 {
            state.broken = true;
            state.set_is_open(false);
        }
        state.body_enabled = state.impassable || state.broken || state.amount < 1.0;
        Some(state)
    }

    /// `IsOpen` setter: flag and amount at once, no animation (§2.2).
    pub fn set_is_open(&mut self, open: bool) {
        self.open = open;
        self.amount = if open { 1.0 } else { 0.0 };
    }

    /// Weld amount setter (§6.1).
    pub fn set_stuck(&mut self, value: f32) {
        if self.open || self.broken {
            return;
        }
        self.stuck = value.clamp(0.0, 100.0);
        if self.stuck <= 0.0 {
            self.is_stuck = false;
        } else if self.stuck >= WELDED_AT {
            self.is_stuck = true;
        }
    }

    /// The weld absorbs damage (§6.1, `repair.md` §1.2 step 4): a
    /// condition write from `current` down to `value` while welded first
    /// lowers the weld by the drop `d`. Returns the value to store, or
    /// `None` when the condition stays unchanged. Once the weld is gone the
    /// value is lowered again by `d − weld before`, so the condition drops
    /// by `2d − weld before` (matches the original).
    pub fn absorb_damage(&mut self, current: f32, value: f32) -> Option<f32> {
        let d = current - value;
        if !self.is_stuck || d <= 0.0 {
            return Some(value);
        }
        let before = self.stuck;
        self.set_stuck(before - d);
        if self.is_stuck {
            return None;
        }
        let rest = d - before;
        if rest < 0.0 {
            return None;
        }
        Some(value - rest)
    }

    /// Set state (§5.1, authority): changes the target, not the amount.
    /// Returns false when refused (welded or already in that state).
    pub fn set_state(&mut self, open: bool) -> bool {
        if self.is_stuck || open == self.open {
            return false;
        }
        self.open = open;
        if open {
            // Written directly: the welded flag is not re-evaluated.
            self.stuck = (self.stuck - STUCK_REDUCTION_ON_OPEN).clamp(0.0, 100.0);
        }
        true
    }

    /// The animation step (§4.2); returns true while closing (§4.1 step 4).
    fn animate(&mut self, dt: f32) -> bool {
        let speed = if self.open {
            self.opening_speed
        } else {
            -self.closing_speed
        };
        let next = self.amount + dt * speed;
        // The setter clamps; a NaN would pass `clamp`, keep the old value.
        if !next.is_nan() {
            self.amount = next.clamp(0.0, 1.0);
        }
        self.amount > 0.0 && self.amount < 1.0 && !self.open
    }
}

/// What the client draws of one door.
pub(super) fn snapshot(item: EntityRef<'_>) -> Option<DoorSnapshot> {
    let d = item.get::<DoorState>()?;
    let condition = item.get::<super::ItemCondition>()?;
    let threshold = item
        .get::<super::repair::ItemRepair>()
        .and_then(|r| {
            let of = r.units.iter().map(|u| u.def.repair_threshold);
            of.reduce(f32::min)
        })
        .map_or(condition.max, |t| t / 100.0 * condition.max);
    Some(DoorSnapshot {
        id: item.get::<GameId>()?.0,
        amount: d.amount,
        open: d.open,
        broken: d.broken,
        horizontal: d.horizontal,
        stuck: d.stuck,
        condition: condition.ratio(),
        health: condition.value / threshold,
    })
}

/// Finds each door's linked gap: the first gap in the item's links (§3.4).
pub fn link_doors(world: &mut World, entities: &[(Entity, &MapEntity)]) {
    let links: Vec<(Entity, Option<Entity>)> = {
        let index = world.resource::<EntityIndex>();
        entities
            .iter()
            .filter(|(_, e)| matches!(e.kind, EntityKind::Item(_)))
            .map(|(door, e)| {
                let gap = e
                    .links
                    .iter()
                    .filter_map(|id| index.get(*id))
                    .find(|g| world.get::<GapState>(*g).is_some());
                (*door, gap)
            })
            .collect()
    };
    for (door, gap) in links {
        let Some(mut state) = world.get_mut::<DoorState>(door) else {
            continue;
        };
        state.gap = gap;
        let open = if state.broken { 1.0 } else { state.amount };
        if let Some(g) = gap
            && let Some(mut gap) = world.get_mut::<GapState>(g)
        {
            gap.set_open(open);
        }
    }
}

/// §4.1 for one door, called by the item loop in component order. Returns
/// the open flag when `state_out` must be sent (§4.1 step 6: not while
/// broken).
pub(crate) fn update_door(world: &mut World, e: Entity) -> Option<bool> {
    let dt = STEP;
    let id = world.get::<GameId>(e)?.0;
    let condition = world
        .get::<super::ItemCondition>(e)
        .map(|c| c.ratio() * 100.0);
    let repair_multiplier = world
        .get::<super::repair::Durability>(e)
        .map_or(1.0, |d| d.repair_multiplier);
    let (gap, amount, body, closing) = {
        let mut door = world.get_mut::<DoorState>(e)?;
        // The item condition is authoritative (`game-loop.md` §3.4).
        if let Some(c) = condition {
            door.condition = c;
        }
        // §7.1: at condition ≤ 0 only the broken update runs.
        if door.condition <= 0.0 {
            if !door.broken {
                door.broken = true;
                // §7.2 step 4: closed at once.
                door.set_is_open(false);
                let (gap, impassable, enabled) = (door.gap, door.impassable, door.body_enabled);
                disable_body(world, id, gap, impassable, enabled);
            }
            return None;
        }
        door.cooldown_timer -= dt;
        door.damage_sound_cooldown -= dt;
        door.since_broken += dt;
        if door.broken {
            door.since_broken = 0.0;
            // §7.3: repaired above 50 % (strictly) clears the flag and
            // enables the body; the update stops for this tick.
            if door.condition * repair_multiplier.max(1.0) > 50.0 {
                door.broken = false;
                let enabled = door.body_enabled;
                world
                    .resource_mut::<Physics>()
                    .0
                    .set_door_physics(id, enabled, false, enabled);
                super::door_push::push_characters(world, e);
            }
            return None;
        }
        if door.open && (door.is_stuck || door.jammed) {
            // §4.2: an open welded door keeps its amount and its gap.
            return Some(door.open);
        }
        let closing = door.animate(dt);
        let mut body = None;
        if !closing {
            // §4.5: off only while fully open, unless impassable.
            let enabled = door.impassable || door.amount < 1.0;
            if enabled != door.body_enabled {
                door.body_enabled = enabled;
                body = Some(enabled);
            }
        }
        (door.gap, door.amount, body, closing)
    };
    if let Some(g) = gap
        && let Some(mut gap) = world.get_mut::<GapState>(g)
    {
        gap.set_open(amount);
    }
    if let Some(enabled) = body {
        world
            .resource_mut::<Physics>()
            .0
            .set_door_physics(id, enabled, false, enabled);
        if !enabled && world.get::<DoorState>(e).is_some_and(|d| d.horizontal) {
            refresh_floors_above(world, e);
        }
    }
    if closing {
        super::door_push::while_closing(world, e);
    }
    world.get::<DoorState>(e).map(|d| d.open)
}

/// §7.2 "disable body": the interior body becomes a sensor (impassable
/// doors stay solid), the outside fixture stops colliding, the gap opens
/// fully. The enabled flag is not touched: repair-tool rays still hit a
/// broken closed door.
fn disable_body(
    world: &mut World,
    id: crate::EntityId,
    gap: Option<Entity>,
    impassable: bool,
    enabled: bool,
) {
    world
        .resource_mut::<Physics>()
        .0
        .set_door_physics(id, enabled, !impassable, false);
    if let Some(g) = gap
        && let Some(mut gap) = world.get_mut::<GapState>(g)
    {
        gap.set_open(1.0);
    }
}

/// The broken flag as a server tells it (`IsBroken`): breaking opens the way, repairing closes it.
pub(crate) fn set_broken(world: &mut World, e: Entity, broken: bool) {
    let Some(id) = world.get::<GameId>(e).map(|g| g.0) else {
        return;
    };
    let Some(mut door) = world.get_mut::<DoorState>(e) else {
        return;
    };
    if door.broken == broken {
        return;
    }
    door.broken = broken;
    let (gap, impassable, enabled) = (door.gap, door.impassable, door.body_enabled);
    if broken {
        disable_body(world, id, gap, impassable, enabled);
    } else {
        world
            .resource_mut::<Physics>()
            .0
            .set_door_physics(id, enabled, false, enabled);
        super::door_push::push_characters(world, e);
    }
}

/// §4.5 step 3: a hatch whose body just switched off makes every character
/// standing (or climbing) over it look for its floor again at once, so it
/// does not wait to move before noticing the floor is gone.
fn refresh_floors_above(world: &mut World, e: Entity) {
    let (Some(rect), Some(sub)) = (
        world.get::<super::LocalRect>(e).map(|r| r.0),
        world.get::<super::SubIndex>(e).map(|s| s.0),
    ) else {
        return;
    };
    let origin = world
        .get_resource::<super::water::SubFrames>()
        .and_then(|f| f.world.get(sub).copied())
        .unwrap_or([0.0; 2]);
    let left = origin[0] + rect.x as f32;
    let right = left + rect.w as f32;
    let y = origin[1] + rect.center()[1];
    let Some(index) = world.get_resource::<EntityIndex>() else {
        return;
    };
    let over: Vec<Entity> = super::characters::snapshot(world)
        .into_iter()
        .filter(|c| {
            let p = c.collider.position;
            p[0] >= left && p[0] <= right && p[1] >= y
        })
        .filter_map(|c| index.get(c.id))
        .collect();
    for c in over {
        if let Some(mut rd) = world.get_mut::<super::characters::Ragdoll>(c) {
            rd.force_floor_refresh();
        }
    }
}

/// A signal into a door's connection `name` (§5.2).
pub(crate) fn door_signal(world: &mut World, e: Entity, name: &str, signal: &Signal) {
    let Some(mut door) = world.get_mut::<DoorState>(e) else {
        return;
    };
    // Welded or jammed (§6.3).
    if door.is_stuck || door.jammed {
        return;
    }
    match name {
        "toggle" => {
            if !signal.is_true() {
                return;
            }
            if door.cooldown_timer > 0.0 && signal.sender != door.last_user {
                // Failure (§5.4): no state change, the door rattles.
                let character = signal.sender;
                emit(world, InteractionEvent::DoorFailed { item: e, character });
                return;
            }
            door.cooldown_timer = door.toggle_cooldown;
            door.last_user = signal.sender;
            let target = !door.open;
            move_door(world, e, target);
        }
        "set_state" => move_door(world, e, signal.is_true()),
        _ => {}
    }
}

/// Set state (§5.1): a door that changes ends the crowbar work on it and
/// reports the change.
fn move_door(world: &mut World, e: Entity, open: bool) {
    if !world
        .get_mut::<DoorState>(e)
        .is_some_and(|mut d| d.set_state(open))
    {
        return;
    }
    super::interaction::picking::cancel_item(world, e);
    let changed = InteractionEvent::DoorToggled {
        item: e,
        open,
        forced: false,
    };
    emit(world, changed);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn door() -> DoorState {
        DoorState {
            horizontal: false,
            impassable: false,
            opening_speed: 3.0,
            closing_speed: 3.0,
            toggle_cooldown: 1.0,
            cooldown_timer: 0.0,
            stuck: 0.0,
            is_stuck: false,
            jammed: false,
            open: false,
            amount: 0.0,
            broken: false,
            condition: 100.0,
            gap: None,
            last_user: None,
            leaf: [24.0, 136.0],
            since_broken: f32::INFINITY,
            bots_keep_open: false,
            window: None,
            damage_sound_cooldown: 0.0,
            body_enabled: true,
        }
    }

    fn ticks_to(d: &mut DoorState, target: f32) -> u32 {
        let mut n = 0;
        while d.amount != target {
            d.animate(STEP);
            n += 1;
            assert!(n < 10_000);
        }
        n
    }

    #[test]
    fn full_swing_tick_counts_match_the_table() {
        // §4.2 table, computed in f32.
        for (speed, ticks) in [
            (5.0, 13),
            (3.0, 20),
            (2.0, 30),
            (1.5, 41),
            (1.0, 61),
            (0.1, 601),
        ] {
            let mut d = door();
            d.opening_speed = speed;
            d.closing_speed = speed;
            d.set_state(true);
            assert_eq!(ticks_to(&mut d, 1.0), ticks, "open at {speed}");
            d.set_state(false);
            assert_eq!(ticks_to(&mut d, 0.0), ticks, "close at {speed}");
        }
    }

    #[test]
    fn closing_is_reported_only_between_the_ends() {
        let mut d = door();
        d.set_is_open(true);
        d.set_state(false);
        assert!(d.animate(STEP), "0.95 while closing");
        let mut last = true;
        while d.amount > 0.0 {
            last = d.animate(STEP);
        }
        assert!(!last, "the tick that reaches 0 is not closing");
    }

    #[test]
    fn weld_absorbs_damage() {
        let mut d = door();
        d.set_stuck(100.0);
        d.set_stuck(30.0);
        assert!(d.is_stuck, "hysteresis keeps the flag");
        // doors.md §6.1 example: condition 100, weld 30, hit 60 → weld 0,
        // flag cleared, condition 100 − 60 − 30 = 10.
        assert_eq!(d.absorb_damage(100.0, 40.0), Some(10.0));
        assert_eq!(d.stuck, 0.0);
        assert!(!d.is_stuck);
        // Not welded: unchanged writes.
        assert_eq!(d.absorb_damage(100.0, 40.0), Some(40.0));
        // Welded with a weld larger than the hit: all absorbed.
        d.set_stuck(100.0);
        assert_eq!(d.absorb_damage(100.0, 80.0), None);
        assert_eq!(d.stuck, 80.0);
        // Increases pass.
        assert_eq!(d.absorb_damage(50.0, 60.0), Some(60.0));
    }

    #[test]
    fn weld_rules() {
        let mut d = door();
        d.set_stuck(100.0);
        assert!(d.is_stuck);
        assert!(!d.set_state(true), "a welded door refuses");
        d.set_stuck(50.0);
        assert!(d.is_stuck, "hysteresis keeps the flag");
        d.set_stuck(0.0);
        assert!(!d.is_stuck);
        d.set_stuck(40.0);
        assert!(d.set_state(true));
        assert_eq!(d.stuck, 10.0, "opening removes 30");
        d.set_stuck(90.0);
        assert_eq!(d.stuck, 10.0, "ignored while open");
    }
}
