// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Characters: ECS entities with a ragdoll body.
//!
//! Rules: docs/specs/ragdoll.md (the body), docs/specs/animation.md (the
//! controllers: input → target movement, humanoid and fish animation);
//! spawning `ragdoll.md` §12.5, ids `submarine-format.md` §4.4. No AI or
//! health yet beyond the hooks the specs name.
//!
//! Design: every character is an entity with [`GameId`], [`Character`]
//! (identity, the health and control state the body reads) and [`Ragdoll`]
//! (body handles and body state). The bodies live in the one solver world
//! of [`PhysicsScene`](crate::PhysicsScene); the handles stay with the
//! character, so the scene does not need to know about characters.
//! [`EntityOrder::characters`] is the original's character list, which is
//! also the ragdoll list (both in creation order). The tick systems are
//! exclusive and walk that list in order:
//!
//! - `TickSet::Characters`: knockback and impact timers, stun decay, the
//!   ragdolling decision, control (input → target movement),
//!   simple-physics switching ([`control`], [`anim`]);
//! - `TickSet::CapturePrevious`: previous transforms (§11);
//! - `TickSet::Animation`: the animation controllers ([`humanoid`],
//!   [`fish`], [`ladder`]), then the ragdoll pass ([`update`]);
//! - `TickSet::Physics`: the step with the character collision handler
//!   ([`contact`]); queued impacts and stairs are written back after it.

pub mod anim;
pub mod armour;
pub mod blink;
pub mod build;
pub mod contact;
pub mod control;
pub mod cpr;
pub mod drag;
pub mod env;
pub mod fish;
pub mod health;
pub mod humanoid;
pub mod ladder;
pub mod limbs;
pub mod math;
pub mod prosthetics;
pub mod ragdoll;
pub mod sever;
pub mod slowdown;
pub mod studio;
pub mod sub_contact;
pub mod update;
pub mod use_item;

use abyssal_core::collections::{HashMap, HashSet};
use std::sync::Arc;

use abyssal_content::characters::{CharacterPrefabs, LimbType, RagdollBuilds};
use abyssal_physics::{BodyHandle, NoListener, Vec2};
use bevy_ecs::prelude::{Component, Entity, IntoScheduleConfigs, Mut, Resource};
use bevy_ecs::schedule::Schedule;
use bevy_ecs::world::World;

use crate::sim::components::{EntityIndex, EntityOrder, GameId, Physics, TickCount, Unsynced};
use crate::sim::interaction::Interactor;
use crate::sim::mod_bodies::{ModBodies, Touches};
use crate::sim::schedule::TickSet;
use crate::sim::walls::Ids;
use crate::sim::water::HullState;
use crate::sim::{STEP, Simulation};
use crate::{EntityId, IdError};

pub use anim::{AnimState, Animator, LadderGrip, MovementInput};

/// A character's networked control state, read as plain values for the networking layer to compose
/// an outgoing position message (no networking types here). The `cursor` is a world-pixel point (the
/// net layer turns it into the wire's cursor angle relative to the character); `target_movement` is
/// in m/s (the wire's ±20 range).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CharacterNetState {
    /// Aim key held.
    pub aim: bool,
    /// Shoot key held.
    pub shoot: bool,
    /// Use key held.
    pub use_tool: bool,
    /// Attack key held.
    pub attack: bool,
    /// Crouching (from the movement input of the controlled character).
    pub crouch: bool,
    /// Incapacitated or dead.
    pub incapacitated: bool,
    /// Facing right (`Ragdoll::dir > 0`).
    pub facing_right: bool,
    /// Cursor position in world pixels, when the character has one.
    pub cursor: Option<[f32; 2]>,
    /// Wanted movement (m/s).
    pub target_movement: [f32; 2],
    /// Selected item entity id, if any.
    pub selected_item: Option<EntityId>,
    /// Selected secondary item entity id, if any.
    pub secondary_item: Option<EntityId>,
    /// Selected character entity id, if any.
    pub selected_character: Option<EntityId>,
    /// Performing CPR.
    pub cpr: bool,
}
pub use control::CharacterSession;
pub use env::{CharacterStatics, StructureInfo, StructureKind};
pub use ragdoll::{Collider, Limb, LimbJoint, Part, Pose, QueuedImpact, Ragdoll};

use contact::{CharacterContacts, ContactChar};
use env::Env;
use update::{Cx, PassOut};

/// Display → sim (`physics.md` §1.1).
pub const DISPLAY_TO_SIM: f32 = crate::physics::DISPLAY_TO_SIM;
/// Sim → display.
pub const SIM_TO_DISPLAY: f32 = crate::physics::SIM_TO_DISPLAY;

fn dt() -> f32 {
    STEP as f32
}

/// Camera shake a character's own body causes in one tick (`camera.md` §11).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Jolt {
    /// Something was hit: the strongest impact past the tolerance so far.
    pub impact: Option<f32>,
    /// The pull of water flowing through gaps.
    pub flow: f32,
}

/// The state of a character that its body reads and writes. Health,
/// control and AI own most of it later; until then it is set through the
/// [`Simulation`] methods.
#[derive(Component, Debug, Clone)]
pub struct Character {
    /// Game id.
    pub id: EntityId,
    /// Species identifier.
    pub species: String,
    /// Humanoid controller (vs fish).
    pub humanoid: bool,
    /// Alive.
    pub alive: bool,
    /// Unconscious or paralysed (`character-health.md` hook).
    pub incapacitated: bool,
    /// Strength of the stun affliction (seconds left).
    pub stun: f32,
    /// Ragdolled this tick (§9.3).
    pub ragdolled: bool,
    /// The ragdoll input (AI must request it every tick).
    pub ragdoll_input: bool,
    /// Impact damage is ignored while > 0 (§8.3).
    pub impact_damage_timer: f32,
    /// Knockback cooldown (§9.8).
    pub knockback_cooldown: f32,
    /// Strongest impact of this tick, turned into a stun by the controller.
    pub strongest_impact: f32,
    /// What this tick's impacts and currents do to the view of whoever
    /// controls it (`camera.md` §11).
    pub jolt: Jolt,
    /// Impact tolerance (m/s), the variant's override applied.
    pub impact_tolerance: f32,
    /// Maximum vitality (caps impact damage).
    pub max_vitality: f32,
    /// `deadbuoyancymultiplier`.
    pub dead_buoyancy_multiplier: f32,
    /// `simplephysicsdistanceindoors` (px).
    pub simple_physics_indoors: f32,
    /// `simplephysicsdistanceoutdoors` (px).
    pub simple_physics_outdoors: f32,
    /// Flow resistance stat (talents and items), 0 = none.
    pub flow_resistance: f32,
    /// Character-level hull (§12.3).
    pub hull: Option<Entity>,
    /// Enabled (distance rules, `game-loop.md` §4.1).
    pub enabled: bool,
    /// Removed from the game.
    pub removed: bool,
    /// Movement input of a controlled character (`animation.md` §4.1);
    /// `None`: AI or tests write the target movement.
    pub input: Option<MovementInput>,
    /// The controlled character's cursor (world px), for facing and looking.
    pub cursor: Option<[f32; 2]>,
    /// Network-remote: this character's movement and facing are applied from the network, not
    /// derived from its keys (`docs/specs/net-character-control.md` §6). The control step keeps the
    /// networked `target_movement`/`dir` and only follows the sent crouch key.
    pub net_remote: bool,
    /// Lock timer of the controlled character's ragdolling (`ragdoll.md`
    /// §9.3).
    pub ragdoll_lock: f32,
    /// Damage modifiers of every limb, own then worn
    /// (`character-health.md` §5.5.1; [`armour`]).
    pub armour: health::LimbModifiers,
}

impl Character {
    /// Stun as read (§9.1): 1 while ragdolled, else the affliction.
    pub fn stun_value(&self) -> f32 {
        if self.ragdolled { 1.0 } else { self.stun }
    }

    /// Input allowed (§9.1). Dead characters count as incapacitated.
    pub fn input_allowed(&self) -> bool {
        !self.removed && self.alive && !self.incapacitated && self.stun_value() <= 0.0
    }

    /// Can move (§9.1).
    pub fn can_move(&self, rd: &Ragdoll) -> bool {
        (rd.in_water || rd.params.can_walk) && self.input_allowed()
    }

    /// Alive, not stunned and not incapacitated: the collider bottom then
    /// includes the legs (§6.4).
    pub fn upright(&self) -> bool {
        self.alive && self.stun_value() <= 0.0 && !self.incapacitated
    }

    /// Buoyancy multiplier of the water forces (§3.3 step 3, §5 step 15).
    pub fn buoyancy_multiplier(&self) -> f32 {
        if self.alive {
            1.0
        } else {
            self.dead_buoyancy_multiplier
        }
    }

    /// The stun setter (§9.1, single player): stuns shorter than one tick
    /// are dropped when not stunned, and a stun is never lowered unless
    /// `allow_lower`. Returns true when the sign changed (the caller resets
    /// the pull joints).
    pub fn set_stun(&mut self, value: f32, allow_lower: bool, dt: f32) -> bool {
        if value.is_nan() {
            return false;
        }
        if self.stun <= 0.0 && value < dt {
            return false;
        }
        if !allow_lower && value < self.stun {
            return false;
        }
        let was = self.stun > 0.0;
        self.stun = value.max(0.0);
        was != (self.stun > 0.0)
    }
}

/// Something the body did that health, effects or the client react to.
#[derive(Debug, Clone, PartialEq)]
pub enum CharacterEvent {
    /// A closing door pushed a limb away (`doors.md` §9; at most every
    /// 0.5 s per door): the client plays the blunt hit sound.
    PushedByDoor {
        /// The character.
        character: EntityId,
        /// Where the limb is (world px).
        point: [f32; 2],
    },
    /// Impact damage to apply as an affliction (§8.3 step 4).
    ImpactDamage {
        /// The character.
        character: EntityId,
        /// Affliction strength.
        amount: f32,
        /// Contact point (world px).
        point: [f32; 2],
        /// The limb hit, `None` for the collider.
        limb: Option<usize>,
        /// How fast it hit (m/s).
        velocity: [f32; 2],
    },
    /// A joint was severed (§9.5 step 5 hooks: decals, gibs, sounds,
    /// network event, OnSevered effects).
    Severed {
        /// The character.
        character: EntityId,
        /// Joint index.
        joint: usize,
        /// Limbs that became severed.
        limbs: Vec<usize>,
        /// Midpoint of the two limbs (world px).
        point: [f32; 2],
        /// "Disable sever effects" (`ragdoll.md` §9.5, `decals.md` §7): set
        /// only when existing state is restored (loading `severedjoints`,
        /// husk conversion, prosthesis removal); no blood decal, gibs or
        /// sounds then.
        disable_effects: bool,
    },
    /// A limb crossed the surface of a hull's water at more than 5 m/s
    /// (§7.3 step 3).
    Splash {
        /// The character.
        character: EntityId,
        /// The hull.
        hull: EntityId,
        /// The limb's x and the surface (world px).
        at: [f32; 2],
        /// The limb's velocity (m/s; falling in: y < 0).
        velocity: [f32; 2],
    },
    /// A foot step (`animation.md` §18); sounds and particles are client
    /// consumers.
    Step {
        /// The character.
        character: EntityId,
        /// The foot's limb id.
        limb: usize,
        /// On a ladder.
        climbing: bool,
    },
}

/// Outbox of [`CharacterEvent`]s, drained by [`Simulation::take_character_events`].
#[derive(Resource, Debug, Default)]
pub struct CharacterEvents(pub Vec<CharacterEvent>);

/// Ragdoll parameter instances as this session mutates them (variant scale
/// applied once per instance, `character-params.md` §3.3).
#[derive(Resource, Debug, Default)]
pub struct Builds(pub RagdollBuilds);

/// Why a character could not be spawned.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum SpawnError {
    /// No such species.
    #[error("unknown species \"{0}\"")]
    UnknownSpecies(String),
    /// The species has no ragdoll.
    #[error("species \"{0}\" has no ragdoll")]
    NoRagdoll(String),
    /// The ragdoll could not be built.
    #[error(transparent)]
    Build(#[from] build::BuildError),
    /// No id.
    #[error(transparent)]
    Id(#[from] IdError),
    /// The server of the multiplayer round decides who appears.
    #[error("a client creates characters only when the server says so")]
    NotTold,
}

/// A body's transform for drawing (world px, Y up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BodySnapshot {
    /// Position after the last tick.
    pub position: [f32; 2],
    /// Angle after the last tick (rad).
    pub rotation: f32,
    /// Position at the previous-transform capture.
    pub prev_position: [f32; 2],
    /// Angle at the previous-transform capture.
    pub prev_rotation: f32,
    /// The body is enabled (resting corpses and inactive bodies are not).
    pub enabled: bool,
}

/// One limb for drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct LimbSnapshot {
    /// Limb id (index into the ragdoll's limb params).
    pub index: usize,
    /// Role.
    pub limb_type: LimbType,
    /// Transform.
    pub body: BodySnapshot,
    /// Facing (+1 right, −1 left); drawn rotation is rotation − π when −1
    /// for mirroring limbs (`ragdoll.md` §4).
    pub dir: f32,
    /// Severed.
    pub severed: bool,
    /// Seconds since severing (fades out in the last second of the fade
    /// time, `ragdoll.md` §3.4).
    pub fade_timer: f32,
    /// Fade time.
    pub fade_time: f32,
    /// Hidden (`hide`).
    pub hidden: bool,
    /// In water.
    pub in_water: bool,
    /// The sprite origin a blink left (`animation.md` §3.8.1).
    pub blink_origin: Option<[f32; 2]>,
}

/// One character for drawing.
#[derive(Debug, Clone, PartialEq)]
pub struct CharacterSnapshot {
    /// Game id.
    pub id: EntityId,
    /// Species identifier.
    pub species: String,
    /// Submarine the character is in.
    pub submarine: Option<usize>,
    /// Current hull.
    pub hull: Option<EntityId>,
    /// The active collider.
    pub collider: BodySnapshot,
    /// Facing (+1 right, −1 left).
    pub dir: f32,
    /// Flipped.
    pub flipped: bool,
    /// Alive.
    pub alive: bool,
    /// Ragdolled.
    pub ragdolled: bool,
    /// Stun as read.
    pub stun: f32,
    /// In water.
    pub in_water: bool,
    /// On the ground.
    pub on_ground: bool,
    /// Simple physics (limbs glued to the collider).
    pub simple_physics: bool,
    /// Limbs by id.
    pub limbs: Vec<LimbSnapshot>,
    /// Health (`character-health.md`); `None` without a health container.
    pub health: Option<health::HealthSnapshot>,
    /// The husk afflictions its appendages belong to, in the order of their
    /// limbs, which follow those of the species' ragdoll.
    pub appendages: Vec<String>,
    /// Character info (`character-info.md`): name, job, head, team.
    pub info: Option<crate::sim::info::InfoSnapshot>,
    /// Items worn as wearables, in equip order (`character-rendering.md`
    /// §5.6).
    pub worn: Vec<crate::sim::weapons::hold::WornItemSnapshot>,
    /// Items in the hands, right hand first (`character-rendering.md` §4.4).
    pub held: Vec<crate::sim::weapons::hold::HeldItemSnapshot>,
}

/// Registers the character systems.
pub fn add_systems(schedule: &mut Schedule) {
    // The interaction stage runs around the body update (`interaction.md`
    // §15).
    schedule.add_systems(
        (
            crate::sim::interaction::before_characters,
            update_characters,
            crate::sim::interaction::after_characters,
        )
            .chain()
            .in_set(TickSet::Characters),
    );
    schedule.add_systems(
        (prosthetics::reconcile, armour::refresh)
            .chain()
            .in_set(TickSet::Level),
    );
    schedule.add_systems(capture_previous.in_set(TickSet::CapturePrevious));
    schedule.add_systems(
        (controllers, ragdolls, crate::sim::gap_barriers::update)
            .chain()
            .in_set(TickSet::Animation),
    );
    schedule.add_systems(
        (
            crate::sim::water::sync_submarine_water,
            crate::sim::sub_level::submarine_level_update,
            step_physics,
        )
            .chain()
            .in_set(TickSet::Physics),
    );
    schedule.add_systems(sub_contact::deferred_entries.in_set(TickSet::Deferred));
    health::add_systems(schedule);
}

/// Resources the character systems need.
pub fn insert_resources(world: &mut World, statics: CharacterStatics) {
    world.insert_resource(statics);
    world.insert_resource(CharacterEvents::default());
    world.insert_resource(prosthetics::Prostheses::default());
    world.insert_resource(prosthetics::ProstheticEvents::default());
    world.insert_resource(prosthetics::Known::default());
    world.insert_resource(Builds::default());
    world.insert_resource(CharacterSession::default());
    sub_contact::insert_resources(world);
    health::insert_resources(world);
}

pub(crate) fn game_time(world: &World) -> f64 {
    world
        .get_resource::<TickCount>()
        .map_or(0.0, |t| t.0 as f64 * STEP)
}

/// The rooms and openings as they were when an explosion began to hurt
/// people: every limb it hits is a call of [`for_characters`], and looking at
/// the whole submarine each time took most of the time of a crushed hull.
#[derive(Resource, Clone)]
struct KeptEnv(Arc<Env>);

/// What [`keep_env`] replaced (an explosion inside an explosion).
pub(crate) struct KeptSurroundings(KeptEnv);

/// Keeps the surroundings of the characters for the calls until
/// [`release_env`]. Returns what was kept before.
pub(crate) fn keep_env(world: &mut World) -> Option<KeptSurroundings> {
    let before = world.remove_resource::<KeptEnv>();
    let env = world
        .get_resource::<Physics>()
        .map(|p| Arc::new(Env::capture(world, p)));
    if let Some(env) = env {
        world.insert_resource(KeptEnv(env));
    }
    before.map(KeptSurroundings)
}

/// Ends [`keep_env`].
pub(crate) fn release_env(world: &mut World, before: Option<KeptSurroundings>) {
    match before {
        Some(KeptSurroundings(env)) => world.insert_resource(env),
        None => {
            world.remove_resource::<KeptEnv>();
        }
    }
}

/// Runs `f` for each character in `entities` with a full context.
pub(crate) fn for_characters(
    world: &mut World,
    entities: &[Entity],
    mut f: impl FnMut(&mut Cx<'_>, &mut Character, &mut Ragdoll),
) {
    if entities.is_empty() {
        return;
    }
    let time = game_time(world);
    let mut out = PassOut::default();
    let kept = world.get_resource::<KeptEnv>().map(|k| Arc::clone(&k.0));
    world.resource_scope(|world, mut physics: Mut<Physics>| {
        let env = kept.unwrap_or_else(|| Arc::new(Env::capture(world, &physics)));
        world.resource_scope(|world, mut rng: Mut<Unsynced>| {
            world.resource_scope(|world, statics: Mut<CharacterStatics>| {
                let mut q = world.query::<(&mut Character, &mut Ragdoll)>();
                for &e in entities {
                    let Ok((mut ch, mut rd)) = q.get_mut(world, e) else {
                        continue;
                    };
                    let mut cx = Cx {
                        solver: physics.0.solver_mut(),
                        env: &env,
                        statics: &statics,
                        rng: &mut rng.0,
                        time,
                        dt: dt(),
                        out: &mut out,
                    };
                    f(&mut cx, &mut ch, &mut rd);
                }
            });
        });
    });
    apply_out(world, out);
}

/// Enables or disables a character: the flag, every non-severed limb body
/// and the collider (§13).
fn set_enabled(
    solver: &mut abyssal_physics::World,
    ch: &mut Character,
    rd: &Ragdoll,
    enabled: bool,
) {
    ch.enabled = enabled;
    for l in &rd.limbs {
        if !l.severed {
            ragdoll::warn_err("limb", solver.set_enabled(l.body, enabled, &mut NoListener));
        }
    }
    if let Some(c) = rd.collider() {
        ragdoll::warn_err(
            "collider",
            solver.set_enabled(c.body, enabled, &mut NoListener),
        );
    }
}

/// Disables characters in the given order (the submarine depth kill,
/// `physics.md` §6.8.4).
pub(crate) fn disable_characters(world: &mut World, entities: &[Entity]) {
    for_characters(world, entities, |cx, ch, rd| {
        set_enabled(cx.solver, ch, rd, false);
    });
}

/// Removes a character entity (§2.10): holders let go and its own hold
/// ends (`cpr-and-dragging.md` §2.4), bodies and joints destroyed, id
/// freed, left out of the lists.
pub(crate) fn remove_entity(world: &mut World, e: Entity) {
    let Some(id) = world.get::<Character>(e).map(|c| c.id) else {
        return;
    };
    drag::clear(world, e);
    drag::release_holders_of(world, e);
    crate::sim::creatures::remove_belongings(world, e);
    if let Some(rd) = world.get::<Ragdoll>(e).cloned() {
        let mut physics = world.resource_mut::<Physics>();
        let solver = physics.0.solver_mut();
        for j in rd.joints.iter().flatten() {
            ragdoll::warn_err("joint", solver.destroy_joint(j.handle));
        }
        for l in &rd.limbs {
            if let Some(j) = l.pull_joint {
                ragdoll::warn_err("pull joint", solver.destroy_joint(j));
            }
            ragdoll::warn_err("limb", solver.destroy_body(l.body, &mut NoListener));
        }
        for c in &rd.colliders {
            ragdoll::warn_err("collider", solver.destroy_body(c.body, &mut NoListener));
        }
    }
    world
        .resource_mut::<EntityOrder>()
        .characters
        .retain(|&c| c != e);
    // Nothing may take somebody with the same id later for this one.
    if let Some(mut crew) = world.get_resource_mut::<crate::sim::crew::CrewState>() {
        crew.infos.retain(|m| *m != id);
    }
    if let Some(mut ais) = world.get_resource_mut::<crate::sim::ai::enemy::EnemyAis>() {
        ais.0.remove(&e);
    }
    if let Some(mut healths) = world.get_resource_mut::<health::Healths>() {
        healths.0.remove(&id);
    }
    world.resource_mut::<EntityIndex>().0.remove(&id);
    world.resource_mut::<Ids>().0.free(id);
    world.despawn(e);
}

fn apply_out(world: &mut World, out: PassOut) {
    for (hull, column, dv) in out.waves {
        if let Some(mut h) = world.get_mut::<HullState>(hull)
            && let Some(v) = h.velocities.get_mut(column)
        {
            *v += dv;
        }
    }
    let mut found = out.events;
    for s in out.splashes {
        if let Some(hull) = world.get::<GameId>(s.hull) {
            found.push(CharacterEvent::Splash {
                character: s.character,
                hull: hull.0,
                at: s.at,
                velocity: s.velocity,
            });
        }
    }
    if !found.is_empty()
        && let Some(mut events) = world.get_resource_mut::<CharacterEvents>()
    {
        events.0.extend(found);
    }
}

fn update_characters(world: &mut World) {
    let entities = control::order(world);
    let session = world
        .get_resource::<CharacterSession>()
        .copied()
        .unwrap_or_default();
    let mut health = health::Pass::begin(world);
    for_characters(world, &entities, |cx, ch, rd| {
        let (env, dt, rng) = (cx.env, cx.dt, &mut *cx.rng);
        let mut hook =
            |solver: &mut abyssal_physics::World, ch: &mut Character, rd: &mut Ragdoll| {
                health.update(solver, env, rng, dt, ch, rd)
            };
        control::update_character(cx.solver, env, session, dt, ch, rd, &mut hook);
    });
    health.finish(world);
}

fn capture_previous(world: &mut World) {
    let entities = control::order(world);
    // Only the bodies are read: no need for the rooms and openings that
    // [`for_characters`] gathers.
    world.resource_scope(|world, physics: Mut<Physics>| {
        let mut q = world.query::<&mut Ragdoll>();
        for &e in &entities {
            if let Ok(mut rd) = q.get_mut(world, e) {
                rd.capture_previous(physics.0.solver());
            }
        }
    });
}

/// The animation controllers (first pass of `TickSet::Animation`): each
/// holder gets the character it holds for the drag step and CPR
/// (`cpr-and-dragging.md` §3, §4, §7); breaks and CPR health work are
/// applied right after the pass.
fn controllers(world: &mut World) {
    let entities = control::order(world);
    if entities.is_empty() {
        return;
    }
    let holds = drag::prepare(world, &entities);
    let time = game_time(world);
    let mut out = PassOut::default();
    let mut result = drag::PassResult::default();
    world.resource_scope(|world, mut physics: Mut<Physics>| {
        let env = Env::capture(world, &physics);
        world.resource_scope(|world, mut rng: Mut<Unsynced>| {
            world.resource_scope(|world, statics: Mut<CharacterStatics>| {
                let mut q = world.query::<(&mut Character, &mut Ragdoll)>();
                for &e in &entities {
                    let mut cx = Cx {
                        solver: physics.0.solver_mut(),
                        env: &env,
                        statics: &statics,
                        rng: &mut rng.0,
                        time,
                        dt: dt(),
                        out: &mut out,
                    };
                    let hold = holds.get(&e).filter(|h| h.target != e);
                    if let Some(hold) = hold
                        && let Ok([(mut ch, mut rd), (mut tch, mut trd)]) =
                            q.get_many_mut(world, [e, hold.target])
                    {
                        let mut held = drag::Held {
                            hold,
                            ch: &mut tch,
                            rd: &mut trd,
                        };
                        control::controller(
                            &mut cx,
                            e,
                            &mut ch,
                            &mut rd,
                            Some(&mut held),
                            &mut result,
                        );
                        continue;
                    }
                    let Ok((mut ch, mut rd)) = q.get_mut(world, e) else {
                        continue;
                    };
                    control::controller(&mut cx, e, &mut ch, &mut rd, None, &mut result);
                }
            });
        });
    });
    apply_out(world, out);
    drag::finish(world, &result);
    cpr::finish(world, &result.cpr);
    drag::finish_eating(world, &result.eating);
}

/// Switches the active collider (`ragdoll.md` §2.4) with the upward wall
/// ray that ignores submarine bodies; false when refused.
pub(crate) fn switch_collider(cx: &mut Cx<'_>, rd: &mut Ragdoll, index: usize) -> bool {
    let subs = cx.env.sub_bodies.clone();
    rd.switch_collider(cx.solver, index, |solver, a, b| {
        let mut hit = false;
        solver.ray_cast_filtered(a, b, crate::physics::category::WALL, |fh, _, _, _| {
            let sub = solver
                .fixture(fh)
                .is_some_and(|f| subs.contains(&Some(f.body())));
            if sub {
                -1.0
            } else {
                hit = true;
                0.0
            }
        });
        hit
    })
}

pub(super) fn ragdolls(world: &mut World) {
    let entities = control::order(world);
    for_characters(world, &entities, update::update);
}

/// Steps the scene with `listener`, noting what loose items hit.
fn step_noting_blows<L: abyssal_physics::ContactListener + ?Sized>(
    scene: &mut crate::PhysicsScene,
    items: &HashMap<BodyHandle, crate::sim::item_contacts::Watched>,
    out: &mut crate::sim::item_contacts::Noted,
    own: Option<&mut ModBodies>,
    listener: &mut L,
) {
    let mut blows = crate::sim::item_contacts::Blows {
        inner: listener,
        items,
        out,
    };
    match own {
        Some(own) => scene.step_with(&mut Touches {
            inner: &mut blows,
            own: Some(own),
        }),
        None => scene.step_with(&mut blows),
    }
}

/// The physics step with the character collision handler (§8).
fn step_physics(world: &mut World) {
    use crate::sim::sub_level::LevelContacts;
    let entities = control::order(world);
    // Submarine bodies' level contacts (physics.md §6.7.5) are recorded
    // around every other handler.
    let sub_bodies_level = crate::sim::sub_level::submarine_bodies(world);
    let mut level_impacts = crate::sim::sub_level::Queued::default();
    let mut blows = crate::sim::item_contacts::Noted::default();
    crate::sim::sub_level::note_sub_sides(world);
    // One record counter for limb and level records (physics.md §6.8.6).
    let seq = std::cell::Cell::new(crate::sim::sub_level::next_record(world));
    let mut own = world.remove_resource::<ModBodies>();
    let weapon_results = world.resource_scope(|world, mut physics: Mut<Physics>| {
        // Weapon bodies (projectiles, melee swings, thrown items) filter
        // their contacts next to the character handler.
        let mut weapons = crate::sim::weapons::contacts::WeaponContacts::new(world, &physics.0);
        let items = crate::sim::item_contacts::watched(world, &physics.0);
        if entities.is_empty() {
            let mut none = NoListener;
            let mut level =
                LevelContacts::new(&mut none, &sub_bodies_level, &mut level_impacts, &seq);
            step_noting_blows(
                &mut physics.0,
                &items,
                &mut blows,
                own.as_mut(),
                &mut weapons.with(&mut level),
            );
            return weapons.finish();
        }
        let Some(statics) = world.get_resource::<CharacterStatics>() else {
            let mut none = NoListener;
            let mut level =
                LevelContacts::new(&mut none, &sub_bodies_level, &mut level_impacts, &seq);
            step_noting_blows(
                &mut physics.0,
                &items,
                &mut blows,
                own.as_mut(),
                &mut weapons.with(&mut level),
            );
            return weapons.finish();
        };
        let mut parts = HashMap::default();
        let mut chars = Vec::new();
        let mut skip = HashSet::default();
        let mut slots = Vec::new();
        {
            let solver = physics.0.solver();
            for &e in &entities {
                let (Some(ch), Some(rd)) = (world.get::<Character>(e), world.get::<Ragdoll>(e))
                else {
                    continue;
                };
                let slot = chars.len();
                for (i, c) in rd.colliders.iter().enumerate() {
                    parts.insert(c.body, (slot, Part::Collider(i)));
                }
                for l in &rd.limbs {
                    parts.insert(l.body, (slot, Part::Limb(l.id)));
                    if rd.skip_contacts && !l.severed {
                        skip.insert(l.body);
                    }
                }
                let cp = rd.collider_pose(solver).unwrap_or_default();
                chars.push(ContactChar {
                    sub: rd.sub,
                    has_hull: rd.hull.is_some(),
                    partial: rd.can_enter()
                        == abyssal_content::characters::CanEnterSubmarine::Partial,
                    can_enter: rd.can_enter(),
                    limb_can_enter: rd.limbs.iter().map(|l| l.can_enter_submarine).collect(),
                    collider_velocity: rd
                        .collider()
                        .map_or(Vec2::ZERO, |c| ragdoll::velocity(solver, c.body)),
                    collider_bottom: rd.collider_bottom(solver, ch.upright()).y,
                    collider_y: cp.position.y,
                    ignore_platforms: rd.ignore_platforms,
                    raw_target_y: rd.target_movement.y,
                    in_water: rd.in_water,
                    stairs: rd.stairs,
                    dragger: None,
                    impacts: Vec::new(),
                });
                slots.push(e);
            }
            for (slot, &e) in slots.iter().enumerate() {
                if world.get::<Ragdoll>(e).is_some_and(|rd| rd.dragged) {
                    chars[slot].dragger = world
                        .get::<Interactor>(e)
                        .and_then(|i| i.selected_by)
                        .and_then(|d| slots.iter().position(|&x| x == d));
                }
            }
        }
        let sub_bodies: HashMap<BodyHandle, usize> = (0..physics.0.submarine_count())
            .filter_map(|i| physics.0.submarine_body(i).map(|b| (b, i)))
            .collect();
        let sub_velocities = (0..physics.0.submarine_count())
            .map(|i| physics.0.submarine_velocity(i))
            .collect();
        // The submarine handler (physics.md §6.7) needs hulls, gaps and
        // broken walls only while someone is outside.
        let outside = chars
            .iter()
            .any(|c| c.sub.is_none())
            .then(|| env::Outside::new(world, &physics));
        let pushers = world
            .get_resource::<crate::sim::weapons::hold::pusher::Pushers>()
            .map(|p| {
                let slot = |e| slots.iter().position(|&s| s == e);
                p.0.values().map(|p| (p.body, slot(p.holder))).collect()
            })
            .unwrap_or_default();
        let mut listener = CharacterContacts {
            parts,
            chars,
            sub_bodies,
            sub_velocities,
            statics,
            skip,
            outside: outside.as_ref(),
            entries: Vec::new(),
            limb_hits: Vec::new(),
            pushers,
            fences: crate::sim::misc_items::fence::who_passes(world, &slots),
            seq: &seq,
        };
        let mut level =
            LevelContacts::new(&mut listener, &sub_bodies_level, &mut level_impacts, &seq);
        step_noting_blows(
            &mut physics.0,
            &items,
            &mut blows,
            own.as_mut(),
            &mut weapons.with(&mut level),
        );
        let weapon_results = weapons.finish();
        let entries: Vec<(Entity, Entity)> = listener
            .entries
            .iter()
            .filter_map(|&(slot, hull)| {
                let e = *slots.get(slot)?;
                Some((e, outside.as_ref()?.env().hulls.get(hull)?.entity))
            })
            .collect();
        let limb_hits: Vec<sub_contact::LimbHit> = listener
            .limb_hits
            .iter()
            .filter_map(|&(sub, slot, limb, velocity, point, seq)| {
                Some(sub_contact::LimbHit {
                    sub,
                    character: *slots.get(slot)?,
                    limb,
                    velocity,
                    point,
                    seq,
                })
            })
            .collect();
        let results = std::mem::take(&mut listener.chars);
        for (e, c) in slots.into_iter().zip(results) {
            if let Some(mut rd) = world.get_mut::<Ragdoll>(e) {
                rd.impacts = c.impacts;
                rd.stairs = c.stairs;
                rd.skip_contacts = false;
            }
        }
        if let Some(mut p) = world.get_resource_mut::<sub_contact::PendingEntries>() {
            p.0.extend(entries);
        }
        if let Some(mut q) = world.get_resource_mut::<sub_contact::SubmarineImpacts>() {
            q.0.extend(limb_hits);
        }
        weapon_results
    });
    crate::sim::weapons::contacts::apply(world, weapon_results);
    crate::sim::item_contacts::store(world, blows);
    if let Some(own) = own {
        world.insert_resource(own);
        crate::sim::mod_bodies::ask(world);
    }
    crate::sim::sub_level::queue(world, level_impacts, seq.get());
}

/// `vitality` of the species' first `health` element (default 100).
fn max_vitality(prefabs: &CharacterPrefabs, species: &str) -> f32 {
    prefabs
        .get(species)
        .and_then(|p| p.element.child("health"))
        .and_then(|h| h.attr("vitality"))
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite())
        .unwrap_or(100.0)
}

/// Spawns a character (§12.5) at a world position (px).
pub fn spawn(
    world: &mut World,
    prefabs: &CharacterPrefabs,
    species: &str,
    position: [f32; 2],
    id: Option<EntityId>,
) -> Result<EntityId, SpawnError> {
    if crate::sim::net::is_client(world) && world.resource::<Ids>().0.given().is_none() {
        return Err(SpawnError::NotTold);
    }
    let prefab = prefabs
        .get(species)
        .ok_or_else(|| SpawnError::UnknownSpecies(species.to_owned()))?;
    let params = world
        .resource_mut::<Builds>()
        .0
        .build(prefabs, species)
        .cloned()
        .ok_or_else(|| SpawnError::NoRagdoll(species.to_owned()))?;
    // A new character has no submarine yet, so its id is the first free
    // one from 1 (`submarine-format.md` §4.4).
    let id = {
        let mut ids = world.resource_mut::<Ids>();
        match id {
            Some(id) => ids.0.take(id)?,
            None => ids.0.take_first_free(1)?,
        }
    };
    let impact_tolerance = prefab.impact_tolerance(&params);
    let mut issues = Vec::new();
    let built = {
        let mut physics = world.resource_mut::<Physics>();
        build::build(physics.0.solver_mut(), params, id, &mut issues)
    };
    let mut rd = match built {
        Ok(rd) => rd,
        Err(e) => {
            world.resource_mut::<Ids>().0.free(id);
            return Err(e.into());
        }
    };
    for issue in &issues {
        tracing::warn!("character {species}: {issue}");
    }
    let mut animator = Animator::new(prefabs, species, &rd, game_time(world));
    animator.slow_climber = prefab.params.force_slow_climbing;
    humanoid::refresh_heights(&animator, prefab.params.humanoid, &mut rd);
    rd.anim = animator;
    let ch = Character {
        id,
        species: prefab.identifier.clone(),
        humanoid: prefab.params.humanoid,
        alive: true,
        incapacitated: false,
        stun: 0.0,
        ragdolled: false,
        ragdoll_input: false,
        impact_damage_timer: 0.0,
        knockback_cooldown: 0.0,
        strongest_impact: 0.0,
        jolt: Jolt::default(),
        impact_tolerance,
        max_vitality: max_vitality(prefabs, species),
        dead_buoyancy_multiplier: prefab.params.dead_buoyancy_multiplier,
        simple_physics_indoors: prefab.params.simple_physics_distance_indoors,
        simple_physics_outdoors: prefab.params.simple_physics_distance_outdoors,
        flow_resistance: 0.0,
        hull: None,
        enabled: true,
        removed: false,
        input: None,
        cursor: None,
        net_remote: false,
        ragdoll_lock: 0.0,
        armour: Default::default(),
    };
    let e = world.spawn((GameId(id), ch, rd)).id();
    crate::sim::creatures::on_spawn(world, prefab, e);
    world.resource_mut::<EntityOrder>().characters.push(e);
    world.resource_mut::<EntityIndex>().0.insert(id, e);
    crate::sim::interaction::on_spawn(world, e, &prefab.params);
    crate::sim::occupant::on_spawn(world, e, prefab);
    let mass = world.get::<Ragdoll>(e).map_or(0.0, |rd| rd.mass);
    let light = mass <= abyssal_content::characters::CONTAINABLE_MASS;
    world
        .entity_mut(e)
        .insert(crate::sim::interaction::data::Containable(
            prefab.containable.unwrap_or(light),
        ));
    if let Some(m) = health::on_spawn(world, prefabs, prefab, id)
        && let Some(mut ch) = world.get_mut::<Character>(e)
    {
        ch.max_vitality = m;
    }
    let target = Vec2::new(position[0] * DISPLAY_TO_SIM, position[1] * DISPLAY_TO_SIM);
    for_characters(world, &[e], |cx, ch, rd| {
        rd.place(cx.solver, target, true, false);
        update::find_hull(cx, ch, rd, None, true);
        ch.hull = rd.hull;
    });
    // A husk's own appendages, before its AI looks for attacks.
    limbs::grow_natural(world, e, prefab);
    crate::sim::effects::on_character_spawned(world, prefabs, prefab, e);
    // AI target and enemy AI (`ai-core.md` §2.1, §4.1).
    crate::sim::ai::enemy::on_spawn_target(world, prefab, e);
    // Blood decals of hits and severing (`decals.md` §7).
    crate::sim::decals::on_character_spawned(world, e, &prefab.params.blood_decal);
    crate::sim::scripting::created(world, e);
    crate::sim::ai::enemy::on_spawn(world, prefabs, prefab, e);
    Ok(id)
}

fn body_snapshot(
    solver: &abyssal_physics::World,
    body: BodyHandle,
    prev: Pose,
    offset: [f32; 2],
) -> BodySnapshot {
    let p = ragdoll::pose(solver, body);
    let px = |v: Vec2| {
        [
            v.x * SIM_TO_DISPLAY + offset[0],
            v.y * SIM_TO_DISPLAY + offset[1],
        ]
    };
    BodySnapshot {
        position: px(p.position),
        rotation: p.angle,
        prev_position: px(prev.position),
        prev_rotation: prev.angle,
        enabled: ragdoll::enabled(solver, body),
    }
}

/// Characters as they are drawn: [`snapshot`] with the gliding offsets of
/// the limbs (`ragdoll.md` §11).
pub fn drawn(world: &World) -> Vec<CharacterSnapshot> {
    drawn_from(world, snapshot(world))
}

/// [`drawn`] from a [`snapshot`] of the same moment.
pub fn drawn_from(world: &World, mut out: Vec<CharacterSnapshot>) -> Vec<CharacterSnapshot> {
    let rds = control::order(world)
        .into_iter()
        .filter_map(|e| Some((world.get::<Character>(e)?.id, world.get::<Ragdoll>(e)?)));
    for (id, rd) in rds {
        let Some(c) = out.iter_mut().find(|c| c.id == id) else {
            continue;
        };
        for (l, s) in rd.limbs.iter().zip(&mut c.limbs) {
            let g = l.glide;
            for (k, d) in [g.offset.x, g.offset.y].into_iter().enumerate() {
                s.body.position[k] += d * SIM_TO_DISPLAY;
                s.body.prev_position[k] += d * SIM_TO_DISPLAY;
            }
            s.body.rotation += g.angle;
            s.body.prev_rotation += g.angle;
        }
    }
    out
}

/// Characters where their bodies are, in list order.
pub fn snapshot(world: &World) -> Vec<CharacterSnapshot> {
    snapshot_of(world, control::order(world))
}

/// The drawing state of one character.
pub fn snapshot_one(world: &World, id: EntityId) -> Option<CharacterSnapshot> {
    let e = world.get_resource::<EntityIndex>()?.get(id)?;
    snapshot_of(world, vec![e]).pop()
}

/// Where the parts of a character are, for those who ask nothing else.
pub(crate) struct Parts {
    /// The collider (world px).
    pub collider: [f32; 2],
    /// The limbs in order.
    pub limbs: Vec<[f32; 2]>,
}

/// [`Parts`] of a character, where [`snapshot`] shows them.
pub(crate) fn parts(world: &World, e: Entity) -> Option<Parts> {
    let physics = world.get_resource::<Physics>()?;
    let rd = world.get::<Ragdoll>(e)?;
    let offset = Env::submarines(world, physics).sub_position(rd.sub);
    let at = |body, prev| body_snapshot(physics.0.solver(), body, prev, offset).position;
    let c = rd.collider()?;
    Some(Parts {
        collider: at(c.body, c.prev),
        limbs: rd.limbs.iter().map(|l| at(l.body, l.prev)).collect(),
    })
}

fn snapshot_of(world: &World, characters: Vec<Entity>) -> Vec<CharacterSnapshot> {
    let Some(physics) = world.get_resource::<Physics>() else {
        return Vec::new();
    };
    let env = Env::submarines(world, physics);
    let solver = physics.0.solver();
    characters
        .into_iter()
        .filter_map(|e| {
            let ch = world.get::<Character>(e)?;
            let rd = world.get::<Ragdoll>(e)?;
            let c = rd.collider()?;
            let offset = env.sub_position(rd.sub);
            Some(CharacterSnapshot {
                id: ch.id,
                species: ch.species.clone(),
                submarine: rd.sub,
                hull: rd.hull.and_then(|h| world.get::<GameId>(h)).map(|g| g.0),
                collider: body_snapshot(solver, c.body, c.prev, offset),
                dir: rd.dir,
                flipped: rd.flipped,
                alive: ch.alive,
                ragdolled: ch.ragdolled,
                stun: ch.stun_value(),
                in_water: rd.in_water,
                on_ground: rd.on_ground,
                simple_physics: rd.simple_physics,
                limbs: rd
                    .limbs
                    .iter()
                    .map(|l| LimbSnapshot {
                        index: l.id,
                        limb_type: l.limb_type,
                        body: body_snapshot(solver, l.body, l.prev, offset),
                        dir: l.dir,
                        severed: l.severed,
                        fade_timer: l.fade_timer,
                        fade_time: l.fade_time,
                        hidden: l.hidden,
                        in_water: l.in_water,
                        blink_origin: l.blink.origin,
                    })
                    .collect(),
                health: health::snapshot_of(world, ch, rd),
                appendages: world
                    .get::<limbs::Appendages>(e)
                    .map_or_else(Vec::new, |a| {
                        a.0.iter().map(|a| a.affliction.clone()).collect()
                    }),
                info: crate::sim::info::snapshot_of(world, e),
                worn: crate::sim::weapons::hold::worn_snapshot(world, ch.id),
                held: crate::sim::weapons::hold::held_snapshot(world, ch.id),
            })
        })
        .collect()
}

fn put_at(cx: &mut Cx<'_>, ch: &mut Character, rd: &mut Ragdoll, position: [f32; 2]) {
    rd.hull = None;
    rd.sub = None;
    ch.hull = None;
    let target = Vec2::new(position[0] * DISPLAY_TO_SIM, position[1] * DISPLAY_TO_SIM);
    rd.place(cx.solver, target, true, false);
    update::find_hull(cx, ch, rd, None, false);
    ch.hull = rd.hull;
}

/// Puts a character somewhere (world px), at rest (`interaction.md` §9.4
/// step 6).
pub(crate) fn teleport(world: &mut World, e: Entity, position: [f32; 2]) {
    for_characters(world, &[e], |cx, ch, rd| {
        put_at(cx, ch, rd, position);
        if let Some(c) = rd.collider() {
            ragdoll::reset_dynamics(cx.solver, c.body);
        }
        for l in rd.limbs.iter().filter(|l| !l.severed) {
            ragdoll::reset_dynamics(cx.solver, l.body);
        }
    });
}

impl Simulation {
    pub(crate) fn character_entity(&self, id: EntityId) -> Option<Entity> {
        let e = self.world.resource::<EntityIndex>().get(id)?;
        self.world.get::<Character>(e).is_some().then_some(e)
    }

    /// Spawns a character of `species` at a world position (px): builds its
    /// ragdoll, places it and finds its hull (`ragdoll.md` §12.5). The id is
    /// the first free one.
    pub fn spawn_character(
        &mut self,
        prefabs: &CharacterPrefabs,
        species: &str,
        position: [f32; 2],
    ) -> Result<EntityId, SpawnError> {
        spawn(&mut self.world, prefabs, species, position, None)
    }

    /// [`Self::spawn_character`] with a given id (network spawns, saves).
    pub fn spawn_character_with_id(
        &mut self,
        prefabs: &CharacterPrefabs,
        species: &str,
        position: [f32; 2],
        id: EntityId,
    ) -> Result<EntityId, SpawnError> {
        spawn(&mut self.world, prefabs, species, position, Some(id))
    }

    /// A character's state and body.
    pub fn character(&self, id: EntityId) -> Option<(&Character, &Ragdoll)> {
        let e = self.character_entity(id)?;
        Some((
            self.world.get::<Character>(e)?,
            self.world.get::<Ragdoll>(e)?,
        ))
    }

    /// The entity ids of the live characters, in creation order (the networked-entity list the
    /// server composes character positions for).
    pub fn character_ids(&self) -> Vec<EntityId> {
        self.world
            .resource::<EntityOrder>()
            .characters
            .iter()
            .filter_map(|&e| self.world.get::<GameId>(e).map(|g| g.0))
            .collect()
    }

    /// The character's **aim reference** point in world pixels (`docs/specs/net-character-control.md`
    /// §4): the humanoid shoulder (`collider + (sin(-rot), cos(-rot)) * collider_height/2`) or, for a
    /// non-humanoid, the collider centre — converted to display units and offset by the submarine.
    /// The networking layer measures the cursor angle from this point. `None` for an unknown id or a
    /// character without a collider body.
    pub fn character_aim_reference(&self, id: EntityId) -> Option<[f32; 2]> {
        let e = self.character_entity(id)?;
        let ch = self.world.get::<Character>(e)?;
        let rd = self.world.get::<Ragdoll>(e)?;
        let physics = self.world.resource::<Physics>();
        let pose = rd.collider_pose(physics.0.solver())?;
        let aim = if ch.humanoid {
            let h = rd.collider().map_or(0.0, |c| c.height) / 2.0;
            [
                pose.position.x + (-pose.angle).sin() * h,
                pose.position.y + (-pose.angle).cos() * h,
            ]
        } else {
            [pose.position.x, pose.position.y]
        };
        // Collider (sim) → world display: ×100 then the submarine offset, exactly as `control.rs`
        // and the snapshot compute a character's world position (the submarine's own hidden-space
        // placement is folded into this offset).
        let offset = Env::submarines(&self.world, physics).sub_position(rd.sub);
        Some([aim[0] * 100.0 + offset[0], aim[1] * 100.0 + offset[1]])
    }

    /// Reads a character's networked control state (input keys, cursor, facing, target movement,
    /// selection, CPR) as plain values, for the networking layer to compose an outgoing position
    /// message. `None` for an unknown id. The interaction component may be absent on a non-humanoid,
    /// in which case the action keys and selection read as empty.
    pub fn character_net_state(&self, id: EntityId) -> Option<CharacterNetState> {
        let e = self.character_entity(id)?;
        let ch = self.world.get::<Character>(e)?;
        let rd = self.world.get::<Ragdoll>(e)?;
        let interactor = self.world.get::<Interactor>(e);
        let id_of =
            |ent: Option<Entity>| ent.and_then(|x| self.world.get::<GameId>(x)).map(|g| g.0);
        Some(CharacterNetState {
            aim: interactor.is_some_and(|i| i.input.aim.held),
            shoot: interactor.is_some_and(|i| i.input.shoot.held),
            use_tool: interactor.is_some_and(|i| i.input.use_key.held),
            attack: interactor.is_some_and(|i| i.input.attack.held),
            crouch: ch.input.is_some_and(|i| i.crouch),
            incapacitated: ch.incapacitated || !ch.alive,
            facing_right: rd.dir > 0.0,
            cursor: ch.cursor,
            target_movement: [rd.target_movement.x, rd.target_movement.y],
            selected_item: id_of(interactor.and_then(|i| i.selected)),
            secondary_item: id_of(interactor.and_then(|i| i.secondary)),
            selected_character: id_of(interactor.and_then(|i| i.selected_character)),
            cpr: rd.anim.state == AnimState::Cpr,
        })
    }

    /// Runs `f` on one character with a full context; `None` for unknown
    /// ids.
    pub(crate) fn with_character<R>(
        &mut self,
        id: EntityId,
        f: impl FnOnce(&mut Cx<'_>, &mut Character, &mut Ragdoll) -> R,
    ) -> Option<R> {
        let e = self.character_entity(id)?;
        let mut f = Some(f);
        let mut result = None;
        for_characters(&mut self.world, &[e], |cx, ch, rd| {
            if let Some(f) = f.take() {
                result = Some(f(cx, ch, rd));
            }
        });
        result
    }

    /// Sets the stun affliction through the stun setter (health hook).
    pub fn set_character_stun(&mut self, id: EntityId, seconds: f32, allow_lower: bool) -> bool {
        self.with_character(id, |cx, ch, rd| {
            if ch.set_stun(seconds, allow_lower, cx.dt) {
                rd.reset_pull_joints(cx.solver);
            }
        })
        .is_some()
    }

    /// Sets the unconscious/paralysed flag (health hook).
    pub fn set_character_incapacitated(&mut self, id: EntityId, value: bool) -> bool {
        self.with_character(id, |_, ch, _| ch.incapacitated = value)
            .is_some()
    }

    /// Requests ragdolling for the next character update (the Ragdoll input,
    /// AI must request it every tick, §9.3).
    pub fn request_ragdoll(&mut self, id: EntityId) -> bool {
        self.with_character(id, |_, ch, _| ch.ragdoll_input = true)
            .is_some()
    }

    /// Kills a character (body effects of §9.6).
    pub fn kill_character(&mut self, id: EntityId) -> bool {
        self.with_character(id, |cx, ch, rd| {
            if ch.alive {
                ch.alive = false;
                rd.on_death(cx.solver, cx.dt);
            }
        })
        .is_some()
    }

    /// Writes the wanted movement (m/s), clamped to ±20 per component
    /// (`animation.md` §3.1), the way AI steering does; characters with a
    /// movement input overwrite it every tick.
    pub fn set_target_movement(&mut self, id: EntityId, movement: [f32; 2]) -> bool {
        self.with_character(id, |_, _, rd| {
            anim::write_target_movement(rd, Vec2::new(movement[0], movement[1]));
        })
        .is_some()
    }

    /// Sets (or with `None` clears) a character's movement input: while
    /// set, the character is the controlled one and the control step turns
    /// the keys into its target movement (`animation.md` §4.1). A debug
    /// path for driving a character with the keyboard.
    pub fn set_character_input(&mut self, id: EntityId, input: Option<MovementInput>) -> bool {
        self.with_character(id, |_, ch, _| {
            ch.input = input;
            if input.is_none() {
                ch.ragdoll_lock = 0.0;
            }
        })
        .is_some()
    }

    /// Sets the controlled character's cursor (world px): a humanoid on foot
    /// faces it (`animation.md` §3.7) and looks at it (§12.3). Without a
    /// cursor the debug control faces the horizontal input.
    pub fn set_character_cursor(&mut self, id: EntityId, cursor: Option<[f32; 2]>) -> bool {
        self.with_character(id, |_, ch, _| ch.cursor = cursor)
            .is_some()
    }

    /// Sets the wanted facing (+1 right, −1 left) as AI would; the
    /// controller turns the character (`animation.md` §15, §16.6).
    pub fn set_character_facing(&mut self, id: EntityId, dir: f32) -> bool {
        self.with_character(id, |_, _, rd| {
            if dir != 0.0 && dir.is_finite() {
                rd.anim.target_dir = dir.signum();
            }
        })
        .is_some()
    }

    /// Grabs (or with `None` lets go of) a ladder (`animation.md` §10): a
    /// debug path beside selecting ladder items (`interaction.md` §8).
    pub fn set_character_ladder(&mut self, id: EntityId, ladder: Option<LadderGrip>) -> bool {
        self.with_character(id, |_, _, rd| match ladder {
            Some(l) => anim::start_climbing(&mut rd.anim, l),
            None => {
                anim::stop_climbing(&mut rd.anim);
                rd.ignore_platforms = false;
            }
        })
        .is_some()
    }

    /// Turns a character around (`ragdoll.md` §4, ragdoll part); the wanted
    /// facing follows so the controller does not turn it back.
    pub fn flip_character(&mut self, id: EntityId) -> bool {
        self.with_character(id, |cx, _, rd| {
            rd.flip(cx.solver);
            rd.anim.target_dir = rd.dir;
        })
        .is_some()
    }

    /// Marks a character as network-remote (its movement and facing come from the network, so the
    /// control step keeps them instead of deriving from keys — `docs/specs/net-character-control.md`
    /// §6). Set it alongside a movement input so the interaction stage still runs.
    pub fn set_character_net_remote(&mut self, id: EntityId, remote: bool) -> bool {
        self.with_character(id, |_, ch, _| ch.net_remote = remote)
            .is_some()
    }

    /// Turns multiplayer mode on or off for the character stage. In multiplayer the "frozen" flag is
    /// not cleared every tick (`docs/specs/net-character-control.md` §5).
    pub fn set_multiplayer(&mut self, multiplayer: bool) {
        self.world.resource_mut::<CharacterSession>().multiplayer = multiplayer;
    }

    /// Whether this is a round of a multiplayer session.
    pub fn is_multiplayer(&self) -> bool {
        self.world.resource::<CharacterSession>().multiplayer
    }

    /// Sets a character's facing **absolutely** (networked apply): flips the ragdoll if its current
    /// `dir` does not already face the wanted way, so `dir` ends `+1` (right) or `-1` (left). Unlike
    /// [`set_character_facing`](Self::set_character_facing), which only nudges the eased wanted dir.
    pub fn set_character_dir(&mut self, id: EntityId, facing_right: bool) -> bool {
        let want = if facing_right { 1.0 } else { -1.0 };
        self.with_character(id, |cx, _, rd| {
            if rd.dir.signum() != want {
                rd.flip(cx.solver);
            }
            rd.anim.target_dir = want;
        })
        .is_some()
    }

    /// Severs a limb joint (§9.5). Returns the newly severed limbs, `None`
    /// when refused or unknown.
    pub fn sever_joint(&mut self, id: EntityId, joint: usize) -> Option<Vec<usize>> {
        self.with_character(id, |cx, ch, rd| {
            let (a, b) = rd
                .joints
                .get(joint)
                .and_then(|j| j.as_ref())
                .map(|j| (j.limb_a, j.limb_b))?;
            let limbs = rd.sever(cx.solver, joint, cx.rng)?;
            let pa = ragdoll::pose(cx.solver, rd.limbs.get(a)?.body).position;
            let pb = ragdoll::pose(cx.solver, rd.limbs.get(b)?.body).position;
            let mid = math::mul(pa + pb, 0.5);
            let point = cx.world_px(rd, mid);
            cx.out.events.push(CharacterEvent::Severed {
                character: ch.id,
                joint,
                limbs: limbs.clone(),
                point,
                disable_effects: false,
            });
            Some(limbs)
        })
        .flatten()
    }

    /// Switches the active collider (crouching, §2.4); false when refused.
    pub fn switch_collider(&mut self, id: EntityId, index: usize) -> bool {
        self.with_character(id, |cx, _, rd| switch_collider(cx, rd, index))
            .unwrap_or(false)
    }

    /// Simple physics on or off (§10), overriding the distance rule until
    /// it decides again.
    pub fn set_simple_physics(&mut self, id: EntityId, on: bool) -> bool {
        self.with_character(id, |cx, _, rd| rd.set_simple_physics(cx.solver, on))
            .is_some()
    }

    /// Frozen on or off (§9.4). Single player clears it again in the next
    /// character update of a living character (§13 step 12); see
    /// [`CharacterSession::multiplayer`].
    pub fn set_character_frozen(&mut self, id: EntityId, frozen: bool) -> bool {
        self.with_character(id, |cx, _, rd| rd.set_frozen(cx.solver, frozen, cx.dt))
            .is_some()
    }

    /// Teleports a character to a world position (px) (§12.5): hulls and
    /// submarine cleared, placed in world space, then the hull lookup moves
    /// it into a submarine's space when it lands in a hull.
    pub fn teleport_character(&mut self, id: EntityId, position: [f32; 2]) -> bool {
        self.with_character(id, |cx, ch, rd| put_at(cx, ch, rd, position))
            .is_some()
    }

    /// Enables or disables a character (§13: every non-severed limb body
    /// and the collider follow).
    pub fn set_character_enabled(&mut self, id: EntityId, enabled: bool) -> bool {
        self.with_character(id, |cx, ch, rd| set_enabled(cx.solver, ch, rd, enabled))
            .is_some()
    }

    /// Removes a character: bodies and joints destroyed, id freed, left
    /// out of the lists (§2.10).
    pub fn remove_character(&mut self, id: EntityId) -> bool {
        let Some(e) = self.character_entity(id) else {
            return false;
        };
        remove_entity(&mut self.world, e);
        true
    }

    /// Where simple-physics distances are measured from (§10); `None`
    /// turns the distance rule off.
    pub fn set_simple_physics_reference(&mut self, reference: Option<[f32; 2]>) {
        self.world
            .resource_mut::<CharacterSession>()
            .simple_physics_reference = reference;
    }

    /// Drains the character event outbox (impact damage, severing).
    pub fn take_character_events(&mut self) -> Vec<CharacterEvent> {
        // Severing blood decals read the events first (`decals.md` §7).
        crate::sim::decals::before_character_events_drained(&mut self.world);
        std::mem::take(&mut self.world.resource_mut::<CharacterEvents>().0)
    }
}
