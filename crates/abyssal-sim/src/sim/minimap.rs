// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The `MiniMap` component (status monitors): properties, per-hull data
//! records with received detector data, the stale-data reset, distortion
//! and the hull status values the interface shows.
//! Rules: `docs/specs/status-monitor.md` §2–§4, §9.1, §10.
//!
//! The records live on the item; the interface runs the HUD-update rules
//! through [`Simulation::status_monitor_update`] while it is open.

use abyssal_core::collections::{HashMap, HashSet};

use abyssal_content::prefabs::MapPrefabs;
use bevy_ecs::prelude::{Component, Entity, Resource, World};

use super::doors::DoorState;
use super::power::PowerNet;
use super::repair::ItemRepair;
use super::water::{GapState, HullState};
use super::{EntityIndex, EntityOrder, GameId, ItemCondition, ItemRef, Simulation, SubIndex};
use crate::{EntityId, EntityKind};

// Matches original behaviour: status-monitor.md §3.4, §3.5.
const STALE_SECONDS: f64 = 1.0;
const DISTORT_TIMER: (f32, f32) = (1.0, 10.0);

/// One hull's data on a monitor (§3.3).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HullRecord {
    /// Received oxygen (signals).
    pub received_oxygen: Option<f32>,
    /// Received water (signals).
    pub received_water: Option<f32>,
    /// Total time of the last oxygen signal.
    pub last_oxygen: f64,
    /// Total time of the last water signal.
    pub last_water: f64,
    /// Distorted (damaged monitor).
    pub distorted: bool,
    /// Distortion timer (s).
    pub distort_timer: f32,
    /// Linked hulls (recursive, the hull itself included when linked);
    /// empty for records created by a signal (quirk).
    pub linked: Vec<Entity>,
}

/// A `MiniMap` component (§2.2).
#[derive(Component, Debug, Clone, PartialEq)]
pub struct MiniMapState {
    /// Component index.
    pub component: usize,
    /// `RequireWaterDetectors`.
    pub require_water: bool,
    /// `RequireOxygenDetectors`.
    pub require_oxygen: bool,
    /// `ShowHullIntegrity`.
    pub show_hull_integrity: bool,
    /// `EnableHullStatus`, `EnableElectricalView`, `EnableItemFinder`.
    pub enable: [bool; 3],
    /// `IsUsableOutsidePlayerSub`.
    pub usable_outside: bool,
    /// Records by hull.
    pub records: HashMap<Entity, HullRecord>,
    /// Wall-clock time of the next stale reset.
    pub next_stale: f64,
}

/// Facts the mini map needs from the prefabs and records.
#[derive(Resource, Debug, Clone, Default)]
pub struct MiniMapLibrary {
    /// Prefabs with a `WaterDetector`.
    pub water_detectors: HashSet<usize>,
    /// Room names of hulls.
    pub room_names: HashMap<Entity, String>,
}

impl Simulation {
    /// The room name (a text key, may be empty) of a hull, docking tunnels
    /// included.
    pub fn room_name_key(&self, hull: EntityId) -> Option<&str> {
        let world = self.world();
        let names = &world.get_resource::<MiniMapLibrary>()?.room_names;
        let indexed = world.resource::<EntityIndex>().get(hull);
        // The id of a tunnel's room is not in the index.
        let entity = indexed.filter(|e| names.contains_key(e)).or_else(|| {
            let hulls = &world.resource::<EntityOrder>().hulls;
            let has_id = |e: Entity| world.get::<GameId>(e).is_some_and(|g| g.0 == hull);
            hulls.iter().copied().find(|&e| has_id(e))
        })?;
        names.get(&entity).map(String::as_str)
    }
}

fn bool_attr(el: &abyssal_xml::Element, name: &str) -> Option<bool> {
    el.attributes
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .and_then(|(_, v)| abyssal_xml::values::parse_bool(v.trim()).ok())
}

/// Creates the component states of the loaded items.
pub fn build(world: &mut World, records: &crate::World, prefabs: &MapPrefabs) {
    let mut lib = MiniMapLibrary::default();
    for (i, p) in prefabs.items.iter().enumerate() {
        if p.components
            .iter()
            .any(|c| c.name.eq_ignore_ascii_case("waterdetector"))
        {
            lib.water_detectors.insert(i);
        }
    }
    let index = world.resource::<EntityIndex>().0.clone();
    for sub in &records.submarines {
        for e in &sub.entities {
            let Some(&entity) = index.get(&e.id) else {
                continue;
            };
            match &e.kind {
                EntityKind::Hull(h) => {
                    lib.room_names.insert(entity, h.room_name.clone());
                }
                EntityKind::Item(item) => {
                    let Some(prefab) = prefabs.items.get(item.prefab) else {
                        continue;
                    };
                    for (k, def) in prefab.components.iter().enumerate() {
                        if !def.name.eq_ignore_ascii_case("minimap") {
                            continue;
                        }
                        let saved = item.components.get(k).and_then(Option::as_ref);
                        let get = |n: &str, d: bool| {
                            saved
                                .and_then(|s| bool_attr(s, n))
                                .or_else(|| bool_attr(&def.element, n))
                                .unwrap_or(d)
                        };
                        world.entity_mut(entity).insert(MiniMapState {
                            component: k,
                            require_water: get("requirewaterdetectors", false),
                            require_oxygen: get("requireoxygendetectors", true),
                            show_hull_integrity: get("showhullintegrity", true),
                            enable: [
                                get("enablehullstatus", true),
                                get("enableelectricalview", true),
                                get("enableitemfinder", true),
                            ],
                            usable_outside: get("isusableoutsideplayersub", false),
                            records: HashMap::default(),
                            next_stale: 0.0,
                        });
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    world.insert_resource(lib);
}

/// All hulls linked to `hull` (recursively), the hull itself included
/// when it has a link (§3.3).
pub(crate) fn linked_hulls(world: &World, hull: Entity) -> Vec<Entity> {
    let mut out: Vec<Entity> = Vec::new();
    let mut todo = vec![hull];
    while let Some(h) = todo.pop() {
        let Some(s) = world.get::<HullState>(h) else {
            continue;
        };
        for &l in &s.linked {
            if !out.contains(&l) {
                out.push(l);
                todo.push(l);
            }
        }
    }
    out
}

/// The water detector percentage of a hull (§3.3): 0 when water ÷ width
/// ≤ 1, else clamp(ceil(water %), 0, 100).
pub fn detector_water(h: &HullState) -> f32 {
    if h.rect.w <= 0 || h.water / h.rect.w as f32 <= 1.0 {
        return 0.0;
    }
    (h.water_percentage()).ceil().clamp(0.0, 100.0)
}

/// Oxygen percentage of a hull (100 when the volume is ≤ 0).
pub fn oxygen_percentage(h: &HullState) -> f32 {
    let v = h.volume();
    if v <= 0.0 {
        100.0
    } else {
        h.oxygen / v * 100.0
    }
}

/// A signal into `water_data_in` / `oxygen_data_in` of a monitor (§3.3).
/// `source` is the sending item entity, `now` total time.
pub fn signal(
    world: &mut World,
    monitor: Entity,
    name: &str,
    value: &str,
    source: Option<Entity>,
    now: f64,
) -> bool {
    let water = name.eq_ignore_ascii_case("water_data_in");
    let oxygen = name.eq_ignore_ascii_case("oxygen_data_in");
    if (!water && !oxygen) || world.get::<MiniMapState>(monitor).is_none() {
        return false;
    }
    let Some(src) = source else { return true };
    let Some(hull) = super::effects::target::item_hull(world, src) else {
        return true;
    };
    if world
        .get::<MiniMapState>(monitor)
        .and_then(|m| m.records.get(&hull))
        .is_some_and(|r| r.distorted)
    {
        return true;
    }
    let detector = world.get::<ItemRef>(src).is_some_and(|r| {
        world
            .resource::<MiniMapLibrary>()
            .water_detectors
            .contains(&r.prefab)
    });
    let direct: Vec<Entity> = world
        .get::<HullState>(hull)
        .map(|h| h.linked.clone())
        .unwrap_or_default();
    let water_of = |world: &World, h: Entity| {
        detector
            .then(|| world.get::<HullState>(h).map(detector_water))
            .flatten()
    };
    let oxygen_value = if oxygen {
        abyssal_xml::values::parse_f32(value.trim())
            .ok()
            .unwrap_or_else(|| {
                let mut rng = world.resource_mut::<super::Unsynced>();
                abyssal_core::random::range_f32(&mut rng.0, 0.0, 100.0)
            })
    } else {
        0.0
    };
    let mut values: Vec<(Entity, Option<f32>, bool)> = Vec::new();
    values.push((
        hull,
        if water {
            water_of(world, hull)
        } else {
            Some(oxygen_value)
        },
        true,
    ));
    for l in direct {
        values.push((
            l,
            if water {
                water_of(world, l)
            } else {
                Some(oxygen_value)
            },
            false,
        ));
    }
    let Some(mut m) = world.get_mut::<MiniMapState>(monitor) else {
        return true;
    };
    for (h, v, own) in values {
        let r = m.records.entry(h).or_default();
        if water {
            r.received_water = v;
            if own {
                r.last_water = now;
            }
        } else {
            r.received_oxygen = v;
            if own {
                r.last_oxygen = now;
            }
        }
    }
    true
}

/// One hull as the hull status mode shows it (§9.1, §9.6).
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorHull {
    /// Game id.
    pub id: EntityId,
    /// Sub-local rectangle: x, top y, width, height (y up).
    pub rect: [f32; 4],
    /// Room name (text key or raw).
    pub name: String,
    /// Wet room.
    pub wet: bool,
    /// Oxygen shown (none = unavailable).
    pub oxygen: Option<f32>,
    /// Water shown (none = unavailable).
    pub water: Option<f32>,
    /// The hull's own water for the fill (§9.4).
    pub fill_water: Option<f32>,
    /// Breach sum (0 without `ShowHullIntegrity`).
    pub breach: f32,
    /// Linked hulls (indices into the hull list).
    pub linked: Vec<usize>,
    /// The record is distorted.
    pub distorted: bool,
}

/// A breach to the outside (§9.5.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorGap {
    /// Sub-local rectangle (x, top, w, h).
    pub rect: [f32; 4],
    /// Open amount 0…1.
    pub open: f32,
}

/// A door point of interest (§6.5).
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorDoor {
    /// The door item.
    pub id: EntityId,
    /// Sub-local rectangle.
    pub rect: [f32; 4],
}

/// A device of the electrical view (§10).
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorDevice {
    /// The item.
    pub id: EntityId,
    /// Prefab index.
    pub prefab: usize,
    /// Sub-local rectangle.
    pub rect: [f32; 4],
    /// Durability percentage.
    pub durability: i32,
    /// Battery charge percentage.
    pub battery: Option<i32>,
    /// Junction box grid power and load.
    pub junction: Option<(i32, i32)>,
}

/// What the interface of a status monitor shows this frame.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MonitorView {
    /// Has power.
    pub powered: bool,
    /// The submarine it is in (load index).
    pub sub: Option<usize>,
    /// In a sub and the portable rule passes.
    pub in_sub: bool,
    /// The modes' `Enable…` properties.
    pub enable: [bool; 3],
    /// `ShowHullIntegrity`.
    pub show_hull_integrity: bool,
    /// Borders of the shown sub: x, top, w, h (sub-local).
    pub borders: [f32; 4],
    /// Hulls in hull-list order.
    pub hulls: Vec<MonitorHull>,
    /// Outer breaches of the item's sub.
    pub gaps: Vec<MonitorGap>,
    /// Doors.
    pub doors: Vec<MonitorDoor>,
    /// Devices with a `Repairable`.
    pub devices: Vec<MonitorDevice>,
    /// The monitor's (or holder's) sub-local position and hull index.
    pub you_are_here: Option<(usize, [f32; 2])>,
}

/// Total time of the current tick (s).
pub(crate) fn total_time(world: &World) -> f64 {
    let tick = world.get_resource::<super::TickCount>().map_or(0, |t| t.0);
    (tick + 1) as f64 * super::clock::STEP
}

fn local_rect(r: crate::Rect) -> [f32; 4] {
    [r.x as f32, r.y as f32, r.w as f32, r.h as f32]
}

impl Simulation {
    /// The mini map of item `id`.
    pub fn status_monitor(&self, id: EntityId) -> Option<&MiniMapState> {
        let e = self.world().resource::<EntityIndex>().get(id)?;
        self.world().get::<MiniMapState>(e)
    }

    /// The HUD update of a status monitor (§3.4, §3.5, §9.1, §10): stale
    /// reset at wall-clock `clock`, distortion rolls with `dt`, then the
    /// values of every hull. `holder` is the character holding a
    /// handheld monitor ("you are here").
    #[allow(clippy::too_many_lines)]
    pub fn status_monitor_update(
        &mut self,
        id: EntityId,
        dt: f32,
        clock: f64,
        holder: Option<EntityId>,
    ) -> Option<MonitorView> {
        let world = self.world_mut();
        let e = world.resource::<EntityIndex>().get(id)?;
        let now = total_time(world);
        let state = world.get::<MiniMapState>(e)?.clone();
        // Power (§3.1).
        let powered = {
            let net = world.resource::<PowerNet>();
            net.device_of(id, state.component)
                .is_none_or(|d| net.has_power(d))
        };
        // Distortion strength (§3.5).
        let d = match (world.get::<ItemRepair>(e), world.get::<ItemCondition>(e)) {
            (Some(r), Some(c)) if c.max > 0.0 => {
                let pct = c.value / c.max * 100.0;
                if r.units.iter().any(|u| pct < u.def.repair_threshold) {
                    1.0 - c.value / c.max
                } else {
                    0.0
                }
            }
            _ => 0.0,
        };
        let sub = world.get::<SubIndex>(e).map(|s| s.0);
        let hull_list: Vec<Entity> = world
            .resource::<EntityOrder>()
            .hulls
            .iter()
            .copied()
            .filter(|&h| {
                world
                    .get::<HullState>(h)
                    .is_some_and(|s| Some(s.sub) == sub)
            })
            .collect();
        // Records (step 4 of §9.1 creates them with their linked lists).
        let mut m = state;
        if powered {
            for &h in &hull_list {
                m.records.entry(h).or_insert_with(|| HullRecord {
                    linked: linked_hulls(world, h),
                    ..HullRecord::default()
                });
            }
        }
        // Stale reset (§3.4), once per wall-clock second.
        if clock >= m.next_stale {
            m.next_stale = clock + 1.0;
            for r in m.records.values_mut().filter(|r| !r.distorted) {
                if now > r.last_oxygen + STALE_SECONDS {
                    r.received_oxygen = None;
                }
                if now > r.last_water + STALE_SECONDS {
                    r.received_water = None;
                }
            }
        }
        // Distortion (§3.5).
        {
            let mut rng = world.resource_mut::<super::Unsynced>();
            let mut keys: Vec<Entity> = m.records.keys().copied().collect();
            keys.sort();
            for k in keys {
                let Some(r) = m.records.get_mut(&k) else {
                    continue;
                };
                r.distort_timer -= dt;
                if r.distort_timer <= 0.0 {
                    let roll = abyssal_core::random::range_f32(&mut rng.0, 0.0, 1.0);
                    r.distorted = roll < d * d;
                    if r.distorted {
                        r.received_oxygen =
                            Some(abyssal_core::random::range_f32(&mut rng.0, 0.0, 100.0));
                        r.received_water =
                            Some(abyssal_core::random::range_f32(&mut rng.0, 0.0, 100.0));
                    }
                    r.distort_timer = abyssal_core::random::range_f32(
                        &mut rng.0,
                        DISTORT_TIMER.0,
                        DISTORT_TIMER.1,
                    );
                }
            }
        }
        // Outer gaps and their hulls (§9.1 step 9, §9.5.1).
        let door_gaps: HashSet<Entity> = world
            .resource::<EntityOrder>()
            .items
            .iter()
            .filter_map(|&i| world.get::<DoorState>(i).and_then(|d| d.gap))
            .collect();
        let mut gaps = Vec::new();
        let mut breach_of: HashMap<Entity, f32> = HashMap::default();
        for &g in &world.resource::<EntityOrder>().gaps {
            let Some(s) = world.get::<GapState>(g) else {
                continue;
            };
            if s.links.len() != 1 || s.disabled {
                continue;
            }
            *breach_of.entry(s.links[0]).or_default() += s.open;
            if Some(s.sub) == sub && !door_gaps.contains(&g) {
                gaps.push(MonitorGap {
                    rect: local_rect(s.rect),
                    open: s.open,
                });
            }
        }
        let names = world
            .get_resource::<MiniMapLibrary>()
            .cloned()
            .unwrap_or_default();
        let mut hulls = Vec::new();
        for &h in &hull_list {
            let Some(hs) = world.get::<HullState>(h) else {
                continue;
            };
            let gid = world.get::<GameId>(h).map_or(EntityId(0), |g| g.0);
            let rec = m.records.get(&h).cloned().unwrap_or_default();
            let wet = hs.is_wet_room || {
                let n = names
                    .room_names
                    .get(&h)
                    .map(|s| s.to_lowercase())
                    .unwrap_or_default();
                ["ballast", "bilge", "airlock", "dockingport"]
                    .iter()
                    .any(|k| n.contains(k))
            };
            let linked_states: Vec<&HullState> = rec
                .linked
                .iter()
                .filter_map(|&l| world.get::<HullState>(l))
                .collect();
            let oxygen = if m.require_oxygen {
                rec.received_oxygen
            } else if !linked_states.is_empty() {
                Some(
                    linked_states
                        .iter()
                        .map(|s| oxygen_percentage(s))
                        .sum::<f32>()
                        / linked_states.len() as f32,
                )
            } else {
                Some(oxygen_percentage(hs))
            };
            let water = if m.require_water {
                rec.received_water
            } else if !linked_states.is_empty() {
                let wet_ones: Vec<&&HullState> = linked_states
                    .iter()
                    .filter(|s| detector_water(s) > 0.0)
                    .collect();
                let w: f32 = wet_ones.iter().map(|s| s.water).sum();
                let v: f32 = wet_ones.iter().map(|s| s.volume()).sum();
                Some(if w > 1.0 && v > 0.0 {
                    (w / v * 100.0).ceil().clamp(0.0, 100.0)
                } else {
                    0.0
                })
            } else {
                Some(detector_water(hs))
            };
            let fill_water = if m.require_water {
                water
            } else {
                Some(detector_water(hs))
            };
            let breach = if m.show_hull_integrity {
                let own = breach_of.get(&h).copied().unwrap_or(0.0);
                let linked: f32 = rec
                    .linked
                    .iter()
                    .map(|l| breach_of.get(l).copied().unwrap_or(0.0))
                    .sum();
                (own + linked) / (1.0 + rec.linked.len() as f32)
            } else {
                0.0
            };
            hulls.push(MonitorHull {
                id: gid,
                rect: local_rect(hs.rect),
                name: names.room_names.get(&h).cloned().unwrap_or_default(),
                wet,
                oxygen,
                water,
                fill_water,
                breach,
                linked: rec
                    .linked
                    .iter()
                    .filter_map(|l| hull_list.iter().position(|x| x == l))
                    .collect(),
                distorted: rec.distorted,
            });
        }
        // Borders: hulls and walls of the sub (§6.1).
        let mut bounds: Option<[f32; 4]> = None;
        let mut grow = |r: [f32; 4]| {
            bounds = Some(match bounds {
                None => [r[0], r[1], r[0] + r[2], r[1] - r[3]],
                Some(b) => [
                    b[0].min(r[0]),
                    b[1].max(r[1]),
                    b[2].max(r[0] + r[2]),
                    b[3].min(r[1] - r[3]),
                ],
            });
        };
        for h in &hulls {
            grow(h.rect);
        }
        for &s in &world.resource::<EntityOrder>().structures {
            if world.get::<super::walls::WallState>(s).is_some()
                && world.get::<SubIndex>(s).map(|x| x.0) == sub
                && let Some(r) = world.get::<super::LocalRect>(s)
            {
                grow(local_rect(r.0));
            }
        }
        let borders = bounds.map_or([0.0; 4], |b| [b[0], b[1], b[2] - b[0], b[1] - b[3]]);
        // Doors and devices (§6.5).
        let mut doors = Vec::new();
        let mut devices = Vec::new();
        let items = world.resource::<EntityOrder>().items.clone();
        let net = world.resource::<PowerNet>();
        for i in items {
            if world.get::<SubIndex>(i).map(|x| x.0) != sub {
                continue;
            }
            let (Some(gid), Some(r)) = (world.get::<GameId>(i), world.get::<super::LocalRect>(i))
            else {
                continue;
            };
            if world.get::<DoorState>(i).is_some() {
                doors.push(MonitorDoor {
                    id: gid.0,
                    rect: local_rect(r.0),
                });
            }
            if let (Some(rep), Some(c), Some(p)) = (
                world.get::<ItemRepair>(i),
                world.get::<ItemCondition>(i),
                world.get::<ItemRef>(i),
            ) && !rep.units.is_empty()
            {
                let durability = if c.max > 0.0 {
                    (c.value / c.max * 100.0) as i32
                } else {
                    0
                };
                let mut battery = None;
                let mut junction = None;
                for k in 0..16 {
                    let Some(dv) = net.device_of(gid.0, k) else {
                        continue;
                    };
                    match &dv.role {
                        super::power::Role::Battery(b) => {
                            let cap = b.effective_capacity();
                            battery = Some(if cap > 0.0 {
                                (b.charge() / cap * 100.0) as i32
                            } else {
                                0
                            });
                        }
                        super::power::Role::Transfer(_) | super::power::Role::Relay(..) => {
                            let g = dv
                                .power_in
                                .or_else(|| dv.power_outs.first().copied())
                                .and_then(|c| net.connection_grid(c));
                            junction = Some(g.map_or((0, 0), |g| (g.0 as i32, g.1 as i32)));
                        }
                        _ => {}
                    }
                }
                devices.push(MonitorDevice {
                    id: gid.0,
                    prefab: p.prefab,
                    rect: local_rect(r.0),
                    durability,
                    battery,
                    junction,
                });
            }
        }
        // You are here (§9.5.3): the monitor, or the holder of a handheld.
        let here = holder
            .and_then(|h| world.resource::<EntityIndex>().get(h))
            .and_then(|c| {
                let rd = world.get::<super::characters::Ragdoll>(c)?;
                let hull = rd.hull?;
                let p = super::effects::target::character_world_position(world, c)?;
                let o = super::effects::target::sub_origin(world, rd.sub?);
                Some((hull, [p[0] - o[0], p[1] - o[1]]))
            })
            .or_else(|| {
                let hull = super::effects::target::item_hull(world, e)?;
                let p = super::effects::target::item_local_position(world, e)?;
                Some((hull, p))
            })
            .and_then(|(h, p)| hull_list.iter().position(|&x| x == h).map(|k| (k, p)));
        let enable = m.enable;
        let show = m.show_hull_integrity;
        if let Some(mut s) = world.get_mut::<MiniMapState>(e) {
            *s = m;
        }
        Some(MonitorView {
            powered,
            sub,
            in_sub: sub.is_some(),
            enable,
            show_hull_integrity: show,
            borders,
            hulls,
            gaps,
            doors,
            devices,
            you_are_here: here,
        })
    }
}
