// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Repair tools (the `RepairTool` item component): the welding tool, the
//! plasma cutter, the fire extinguisher, flamers and the alien beam
//! weapons. Each use casts a ray from the tool's barrel and acts on what it
//! hits: wall sections are repaired or damaged, doors welded or cut, items
//! damaged, characters burnt and pushed, fires along the ray put out.
//!
//! Rules: `docs/specs/repair-tool.md` (§4 use cycle, §5 ray queries, §6 the
//! repair pass, §7 fixing one body, §8 status effects, §9 HUD progress, §10
//! particles and light, §11 sounds, §16 tick placement, §17 quirks).
//!
//! Design: the prefab data is parsed once into the [`RepairToolLibrary`]
//! (`abyssal_content::prefabs::repair_tool`); the per-item runtime state
//! (active timer, the item bar's memory) lives in [`RepairToolStates`]
//! keyed by the item entity, so runtime-spawned tools need no setup. A
//! character's use comes from the interaction `Control` step
//! (`TickSet::Characters`, `crate::sim::interaction::usage`); a use without
//! a character (`<Use>` effects, turrets) from the weapons' item use. The
//! active timer runs in `TickSet::Items`. What the client draws (barrel
//! and hit emitters) and the hooks of systems that do not exist yet (AI
//! reaction to door damage, talents) are [`RepairToolEvent`]s; HUD bars go
//! through [`crate::sim::hud`]; the use loop sound is played by the client
//! from the `Used` interaction event like every component `OnUse` sound.
//!
//! Hooks (systems that do not exist yet): level walls and level objects
//! (§7.2), turret-mounted barrels and ammo multipliers (§4.7), engine
//! parents (§4.6), AI use (§4.1), talents and stats (every stat reads 0),
//! item quality (level 0), karma.

mod fix;
mod pass;
pub mod pick;
pub mod ray;
#[cfg(test)]
mod tests;

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::prefabs::repair_tool::{RepairToolDef, RepairToolDefs, UsableIn};
use abyssal_content::status_effects::ActionType;
use abyssal_core::random::range_f32;
use bevy_ecs::prelude::{Entity, IntoScheduleConfigs, Resource, World};
use bevy_ecs::schedule::Schedule;

pub use pick::LastPick;

use super::effects::{ApplyArgs, apply_component_effects};
use super::interaction::{Interactor, ItemInteract};
use super::{EntityOrder, GameId, ItemRef, Simulation, TickSet, Unsynced};
use crate::EntityId;

/// One tick in seconds.
const STEP: f32 = super::clock::STEP as f32;

// Matches original behaviour: constants of repair-tool.md §1.
/// Seconds a tool stays active after its last successful use (§4.6).
pub const ACTIVE_TIME: f32 = 0.1;
/// Degree of success without a character (§4.3).
pub const DOS_WITHOUT_CHARACTER: f32 = 0.5;
/// Size of the wall, item and door bars (§9).
pub const BAR_SIZE: [f32; 2] = [60.0, 20.0];

/// What the tool needs of a structure prefab.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StructureFacts {
    /// Identifier, lowercase.
    pub identifier: String,
    /// Tags, lowercase.
    pub tags: Vec<String>,
}

/// Prefab data of the repair tools.
#[derive(Resource, Debug, Default)]
pub struct RepairToolLibrary {
    /// By item prefab index; `None` = no repair tool.
    pub items: Vec<Option<Arc<RepairToolDefs>>>,
    /// By structure prefab index.
    pub structures: Vec<StructureFacts>,
}

impl RepairToolLibrary {
    /// The tools of an item prefab.
    pub fn tools(&self, prefab: usize) -> Option<&Arc<RepairToolDefs>> {
        self.items.get(prefab)?.as_ref()
    }
}

/// Runtime state of one tool component.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ToolState {
    /// Component index.
    pub component: usize,
    /// Active (updates run, the light child is lit).
    pub active: bool,
    /// Seconds left of the active state.
    pub active_timer: f32,
    /// The firing flag (debug drawing only).
    pub firing: bool,
    /// The item the item bar remembers (§9.2).
    pub bar_target: Option<Entity>,
    /// Its last condition value (percentage / 100).
    pub bar_value: f32,
}

/// Tool states by item entity.
#[derive(Resource, Debug, Default)]
pub struct RepairToolStates(pub HashMap<Entity, Vec<ToolState>>);

impl RepairToolStates {
    /// The state of an item's component, created on first use.
    pub fn get_mut(&mut self, item: Entity, k: usize) -> &mut ToolState {
        let list = self.0.entry(item).or_default();
        if let Some(i) = list.iter().position(|s| s.component == k) {
            return &mut list[i];
        }
        list.push(ToolState {
            component: k,
            ..ToolState::default()
        });
        let last = list.len() - 1;
        &mut list[last]
    }

    /// The state of an item's component, if it was ever used.
    pub fn get(&self, item: Entity, k: usize) -> Option<&ToolState> {
        self.0.get(&item)?.iter().find(|s| s.component == k)
    }
}

/// What a hit emitter is emitted for (§10.2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum HitTarget {
    /// A wall section (`<ParticleEmitterHitStructure>`).
    Structure,
    /// A character or limb (`<ParticleEmitterHitCharacter>`).
    Character,
    /// An item of this prefab (`<ParticleEmitterHitItem>`, filtered by
    /// identifiers and tags on the client).
    Item(usize),
}

/// Client presentation and hooks of systems that do not exist yet.
#[derive(Debug, Clone, PartialEq)]
pub enum RepairToolEvent {
    /// A sprayer was used (`decals.md` §8.3).
    Spray {
        /// The sprayer.
        item: EntityId,
        /// Its prefab.
        prefab: usize,
        /// Component index.
        component: usize,
        /// The barrel (world px).
        position: [f32; 2],
        /// Direction of the barrel (rad).
        angle: f32,
        /// How far the spray flies (px).
        distance: f32,
        /// Where it meets a wall (world px).
        hit: Option<[f32; 2]>,
        /// Colour of the liquid.
        color: [u8; 3],
    },
    /// Barrel emitters after a successful use (§10.1).
    Barrel {
        /// The tool item.
        item: EntityId,
        /// Its prefab.
        prefab: usize,
        /// Component index.
        component: usize,
        /// World ray start (px).
        position: [f32; 2],
        /// Emission angle (rad, Y up).
        angle: f32,
        /// Tracer: barrel → ray end at the last pass's picked fraction.
        tracer: [[f32; 2]; 2],
        /// The prefab of its turret's ammunition: it colours particles.
        ammo: Option<usize>,
    },
    /// Hit emitters at a picked point (§10.2).
    Hit {
        /// The tool item.
        item: EntityId,
        /// Its prefab.
        prefab: usize,
        /// Component index.
        component: usize,
        /// What was hit.
        target: HitTarget,
        /// World position (px).
        position: [f32; 2],
        /// Emission angle (rad): the barrel angle + π.
        angle: f32,
        /// Tracer: barrel → the hit point.
        tracer: [[f32; 2]; 2],
        /// The prefab of its turret's ammunition: it colours particles.
        ammo: Option<usize>,
    },
    /// A door took repair-tool damage (§7.4 step 5): condition loss plus
    /// weld gain, for the crew AI's "structure damaged" reaction
    /// (`doors.md` §14).
    DoorDamaged {
        /// The door item.
        door: EntityId,
        /// The amount.
        amount: f32,
        /// The tool user.
        user: Option<EntityId>,
    },
    /// The user closed a leak to the outside (§7.1 step 9, talent hook).
    RepairedOutsideLeak {
        /// The user.
        user: EntityId,
    },
    /// The user is welding a door (§9.4 hint hook).
    WeldingDoor {
        /// The user.
        user: EntityId,
    },
}

/// Outbox of [`RepairToolEvent`]s.
#[derive(Resource, Debug, Default)]
pub struct RepairToolEvents(pub Vec<RepairToolEvent>);

/// Pushes an event (bounded when nobody drains it).
pub(crate) fn event(world: &mut World, e: RepairToolEvent) {
    let mut out = world.get_resource_or_insert_with(RepairToolEvents::default);
    out.0.push(e);
    if out.0.len() > 4096 {
        out.0.drain(..2048);
    }
}

/// An active tool for the client (light child, §10.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ActiveRepairTool {
    /// The item.
    pub item: EntityId,
    /// Its prefab.
    pub prefab: usize,
    /// Component index.
    pub component: usize,
    /// World position (px).
    pub position: [f32; 2],
    /// Body rotation (rad).
    pub rotation: f32,
    /// World position at the previous placement (px): a held tool is drawn
    /// between the two.
    pub prev_position: [f32; 2],
    /// Body rotation at the previous placement (rad).
    pub prev_rotation: f32,
    /// Facing (±1).
    pub dir: f32,
}

/// Builds the library and the empty state.
pub fn build(world: &mut World, prefabs: &MapPrefabs) {
    let mut items = Vec::with_capacity(prefabs.items.len());
    for p in &prefabs.items {
        let defs = RepairToolDefs::parse(p);
        for e in &defs.errors {
            tracing::warn!("item \"{}\": {e}", p.identifier);
        }
        items.push((!defs.tools.is_empty()).then(|| Arc::new(defs)));
    }
    let structures = prefabs
        .structures
        .iter()
        .map(|s| StructureFacts {
            identifier: s.identifier.to_ascii_lowercase(),
            tags: s.tags.iter().map(|t| t.to_ascii_lowercase()).collect(),
        })
        .collect();
    world.insert_resource(RepairToolLibrary { items, structures });
    world.insert_resource(RepairToolStates::default());
    world.insert_resource(RepairToolEvents::default());
    world.insert_resource(LastPick::default());
}

/// Schedules the per-item update (§4.6, §16).
pub fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(update.in_set(TickSet::Items));
}

/// The tool definition of an item's component `k`.
pub(crate) fn tool_def(
    world: &World,
    item: Entity,
    k: usize,
) -> Option<(Arc<RepairToolDefs>, usize)> {
    let prefab = world.get::<ItemRef>(item)?.prefab;
    let defs = world
        .get_resource::<RepairToolLibrary>()?
        .tools(prefab)?
        .clone();
    let i = defs.tools.iter().position(|t| t.component == k)?;
    Some((defs, i))
}

/// Whether component `k` of the item is a repair tool.
pub(crate) fn is_tool(world: &World, item: Entity, k: usize) -> bool {
    tool_def(world, item, k).is_some()
}

/// §4.6: the active timer of every tool, in item list order. With
/// dt = f32(1/60) the timer is still positive after 6 decrements, so the
/// 7th update after the last use turns the tool off.
fn update(world: &mut World) {
    let items = world.resource::<EntityOrder>().items.clone();
    let mut states = std::mem::take(&mut *world.resource_mut::<RepairToolStates>());
    states.0.retain(|&e, _| world.get_entity(e).is_ok());
    for e in items {
        let Some(list) = states.0.get_mut(&e) else {
            continue;
        };
        for s in list.iter_mut() {
            // Tools inside an engine use themselves while it runs (hook:
            // the engine parent is not modelled, §4.6).
            if !s.active {
                continue;
            }
            s.active_timer -= STEP;
            if s.active_timer <= 0.0 {
                s.active = false;
                s.firing = false;
            }
        }
    }
    *world.resource_mut::<RepairToolStates>() = states;
}

/// The component use by a character (§4.3); returns true when used.
pub(crate) fn use_by_character(world: &mut World, user: Entity, item: Entity, k: usize) -> bool {
    use_tool(world, Some(user), item, k, STEP)
}

/// The component use without a character (`<Use>` effects, turrets,
/// §4.1 item 3): degree of success 0.5.
pub(crate) fn use_without_character(world: &mut World, item: Entity, k: usize, dt: f32) -> bool {
    use_tool(world, None, item, k, dt)
}

/// The fire damage an effect has given the tool (`FireDamage`).
fn fire_damage(world: &World, item: Entity, k: usize) -> Option<f32> {
    let bags = world.get_resource::<super::effects::PropBags>()?;
    let part = super::effects::Target::Component(item, k as u16);
    bags.0.get(&(part, "firedamage".to_owned()))?.as_f32()
}

/// One use call of component `k` (§4.3).
pub(crate) fn use_tool(
    world: &mut World,
    user: Option<Entity>,
    item: Entity,
    k: usize,
    dt: f32,
) -> bool {
    let Some((defs, index)) = tool_def(world, item, k) else {
        return false;
    };
    let def = &defs.tools[index];
    // 1.
    if let Some(u) = user {
        if def.disallow_using_by_characters {
            return false;
        }
        let require_aim = world
            .get::<ItemInteract>(item)
            .is_some_and(|i| i.def.require_aim_to_use);
        let aiming = world.get::<Interactor>(u).is_some_and(|i| i.input.aim.held);
        if require_aim && !aiming {
            return false;
        }
    }
    // 2.
    let dos = match user {
        Some(u) => super::weapons::degree_of_success(world, item, k, Some(u)),
        None => DOS_WITHOUT_CHARACTER,
    };
    let user_id = user.and_then(|u| super::weapons::gid(world, u));
    let args = ApplyArgs {
        character: user,
        user: user_id,
        ..ApplyArgs::new(dt)
    };
    // 3.–5.: every check runs; OnFailure may apply twice.
    let mut failed = false;
    let roll = range_f32(&mut world.resource_mut::<Unsynced>().0, 0.0, 0.5);
    if roll > dos {
        apply_component_effects(world, item, k, ActionType::OnFailure, &args);
        failed = true;
    }
    if def.usable_in == UsableIn::None {
        apply_component_effects(world, item, k, ActionType::OnFailure, &args);
        failed = true;
    }
    let frame = ray::tool_frame(world, item, user);
    let in_water = ray::in_water(world, &frame);
    if (in_water && def.usable_in == UsableIn::Air)
        || (!in_water && def.usable_in == UsableIn::Water)
    {
        apply_component_effects(world, item, k, ActionType::OnFailure, &args);
        failed = true;
    }
    // 6.
    if failed {
        apply_component_effects(world, item, k, ActionType::OnUse, &args);
        return false;
    }
    // 7.
    let r = ray::setup(world, def, &frame, user, dos);
    // 8.
    {
        let mut states = world.resource_mut::<RepairToolStates>();
        let s = states.get_mut(item, k);
        s.active = true;
        s.firing = true;
        s.active_timer = ACTIVE_TIME;
    }
    let prefab = world.get::<ItemRef>(item).map_or(0, |r| r.prefab);
    let ctx = pass::Ctx {
        item,
        prefab,
        k,
        def,
        user,
        mount: frame
            .mount
            .and_then(|_| super::weapons::turret::mount(world, item)),
        dos,
        fire_damage: fire_damage(world, item, k).unwrap_or(def.fire_damage),
        dt,
        hull: frame.hull,
        barrel_world: r.barrel_world,
        emit_angle: r.emit_angle,
        tool_world: frame.world_position(world),
        frame_space: frame.space,
    };
    let ammo = ctx.ammo_prefab(world);
    let fraction = pass::run(world, &ctx, &r);
    // §10.1: the barrel emitters.
    if let Some(id) = world.get::<GameId>(item).map(|g| g.0) {
        let ray = [
            r.world_end[0] - r.world_start[0],
            r.world_end[1] - r.world_start[1],
        ];
        event(
            world,
            RepairToolEvent::Barrel {
                item: id,
                prefab,
                component: k,
                position: r.world_start,
                angle: r.emit_angle,
                tracer: [
                    r.barrel_world,
                    [
                        r.world_start[0] + ray[0] * fraction,
                        r.world_start[1] + ray[1] * fraction,
                    ],
                ],
                ammo,
            },
        );
    }
    true
}

/// The definition of a tool component (for callers outside the module).
pub fn tool(defs: &RepairToolDefs, k: usize) -> Option<&RepairToolDef> {
    defs.tool(k)
}

impl Simulation {
    /// The repair-tool events since the last call (client particles,
    /// hooks).
    pub fn take_repair_tool_events(&mut self) -> Vec<RepairToolEvent> {
        self.world_mut()
            .get_resource_mut::<RepairToolEvents>()
            .map(|mut e| std::mem::take(&mut e.0))
            .unwrap_or_default()
    }

    /// Whether a tool component is active (used within the last 0.1 s,
    /// §4.6).
    pub fn repair_tool_active(&self, item: EntityId, component: usize) -> bool {
        let world = self.world();
        let Some(e) = super::weapons::entity_of(world, item) else {
            return false;
        };
        world
            .get_resource::<RepairToolStates>()
            .and_then(|s| s.get(e, component))
            .is_some_and(|s| s.active)
    }

    /// Every active tool component with its pose (the light child, §10.3).
    pub fn active_repair_tools(&self) -> Vec<ActiveRepairTool> {
        let world = self.world();
        let Some(states) = world.get_resource::<RepairToolStates>() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for &e in &world.resource::<EntityOrder>().items {
            let Some(list) = states.0.get(&e) else {
                continue;
            };
            let (Some(id), Some(prefab)) = (
                world.get::<GameId>(e).map(|g| g.0),
                world.get::<ItemRef>(e).map(|r| r.prefab),
            ) else {
                continue;
            };
            for s in list.iter().filter(|s| s.active) {
                let frame = ray::tool_frame(world, e, None);
                let holder = world
                    .get::<super::weapons::Weapon>(e)
                    .and_then(|w| w.hold.holder);
                let frame = match holder {
                    Some(h) => ray::tool_frame(world, e, Some(h)),
                    None => frame,
                };
                let position = frame.world_position(world);
                let rotation = frame.rotation.unwrap_or(0.0);
                let before = world
                    .get::<super::weapons::Weapon>(e)
                    .filter(|_| holder.is_some())
                    .and_then(|w| w.hold.prev_pose);
                out.push(ActiveRepairTool {
                    item: id,
                    prefab,
                    component: s.component,
                    position,
                    rotation,
                    prev_position: before.map_or(position, |p| {
                        super::weapons::to_world(world, p.space, p.position)
                    }),
                    prev_rotation: before.map_or(rotation, |p| p.angle),
                    dir: frame.dir,
                });
            }
        }
        out
    }

    /// The global last-pick state (§5, tests and debugging).
    pub fn last_pick(&self) -> LastPick {
        self.world()
            .get_resource::<LastPick>()
            .copied()
            .unwrap_or_default()
    }
}
