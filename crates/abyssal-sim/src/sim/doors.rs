// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Doors and hatches: open state, animation, the linked gap and the door
//! body. Rules: `docs/specs/doors.md`.
//!
//! Not yet (no characters, signals or damage): pushing characters out of
//! the doorway (§9), the other-submarine check (§10), signals (§5.2),
//! interaction (§5.3), jamming (§6.3), condition changes (§7.1, §7.3).

use abyssal_content::prefabs::MapPrefabs;
use abyssal_xml::{Element, values};
use bevy_ecs::prelude::{Component, Entity, IntoScheduleConfigs, Query, Res, ResMut};
use bevy_ecs::schedule::Schedule;

use super::water::GapState;
use super::{EntityIndex, EntityOrder, GameId, Physics, TickSet};
use crate::entities::{EntityKind, Item, MapEntity};

/// One tick in seconds (`f32` view of [`super::STEP`]).
const STEP: f32 = super::clock::STEP as f32;

// Matches original behaviour: doors.md §1.2.
const DEFAULT_SPEED: f32 = 3.0;
const DEFAULT_TOGGLE_COOLDOWN: f32 = 1.0;
const STUCK_REDUCTION_ON_OPEN: f32 = 30.0;
const WELDED_AT: f32 = 99.0;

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
    /// Open flag: the logical target.
    pub open: bool,
    /// Open amount 0…1.
    pub amount: f32,
    /// Broken flag (condition ≤ 0 at load).
    pub broken: bool,
    /// Item condition in percent (doors are not damaged yet).
    pub condition: f32,
    /// The linked gap.
    pub gap: Option<Entity>,
    /// Body state last applied to the physics scene.
    body_enabled: bool,
}

impl DoorState {
    /// State after loading (§3, §17): prefab values, then the saved element's
    /// attributes in file order through the property setters.
    pub fn from_record(item: &Item, prefabs: &MapPrefabs) -> Option<Self> {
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
            open: false,
            amount: 0.0,
            broken: false,
            condition: item.condition,
            gap: None,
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

/// Finds each door's linked gap: the first gap in the item's links (§3.4).
pub fn link_doors(world: &mut bevy_ecs::world::World, entities: &[(Entity, &MapEntity)]) {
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

/// Adds the door system to the item stage.
pub fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(update_doors.in_set(TickSet::Items));
}

/// §4.1 for every door in item list order.
pub(crate) fn update_doors(
    order: Res<EntityOrder>,
    mut doors: Query<(&GameId, &mut DoorState)>,
    mut gaps: Query<&mut GapState>,
    mut physics: ResMut<Physics>,
) {
    let dt = STEP;
    for &e in &order.items {
        let Ok((id, mut door)) = doors.get_mut(e) else {
            continue;
        };
        // §7.1: at condition ≤ 0 only the broken update runs (nothing yet).
        if door.condition <= 0.0 {
            continue;
        }
        door.cooldown_timer -= dt;
        if door.broken {
            // §7.3: repair clears the flag above 50 % (no repairs yet).
            continue;
        }
        if door.open && door.is_stuck {
            // §4.2: an open welded door keeps its amount and its gap.
            continue;
        }
        let closing = door.animate(dt);
        if let Some(g) = door.gap
            && let Ok(mut gap) = gaps.get_mut(g)
        {
            gap.set_open(door.amount);
        }
        if !closing {
            // §4.5: off only while fully open, unless impassable.
            let enabled = door.impassable || door.amount < 1.0;
            if enabled != door.body_enabled {
                door.body_enabled = enabled;
                physics.0.set_door_physics(id.0, enabled, false, enabled);
            }
        }
    }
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
            open: false,
            amount: 0.0,
            broken: false,
            condition: 100.0,
            gap: None,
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
