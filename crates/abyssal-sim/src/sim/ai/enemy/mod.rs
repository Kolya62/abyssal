// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! The enemy AI: monsters' controller, its states, perception and target
//! choice, attacks with limb attack definitions, latching, entering subs,
//! eating, fleeing, swarms and the reactions to being attacked.
//!
//! Rules: docs/specs/ai-enemy.md (section numbers in each module),
//! docs/specs/ai-core.md §2–§3 (controller host, visible hulls, steering
//! manager choice, gap steering), docs/specs/ai-pathfinding.md §6–§7
//! (steering primitives, shared with the human AI).
//!
//! Design: every character whose species is not `human` and has no
//! `usehumanai` gets an [`Enemy`] at spawn ([`on_spawn`]), kept in the
//! [`EnemyAis`] resource. The decisions run in the character stage after
//! the human AI, in character list order (`ai-core.md` §2.4). Damage done
//! by attacks is queued in [`AiAttacked`] by the attack code and handed to
//! the victims' controllers at the start of the next AI stage (the original
//! calls `OnAttacked` synchronously; the reactions only change timers,
//! memory and target entries, which are read by the next decision anyway).
//! Sounds: the client plays idle/attack sounds from [`Simulation::enemy_state`]
//! and the [`EnemyEvent`] outbox (`world-audio.md` §8.3).

pub mod attack;
pub mod latch;
pub mod perception;
pub mod reactions;
pub mod restrictions;
pub mod states;
pub mod swarm;
#[cfg(test)]
mod tests;
pub mod walls;

use std::collections::HashMap;
use std::sync::Arc;

use abyssal_content::characters::ai::{
    AiParams, AiState, EnemyAiDef, LatchParams, LimbAttackAi, SwarmParams,
};
use abyssal_content::characters::{CharacterPrefab, CharacterPrefabs};
use abyssal_physics::Vec2;
use bevy_ecs::prelude::{Entity, Resource, World};

use super::body::{Body, collider_size, look_ahead, origin};
use super::steering::Steering;
use crate::EntityId;
use crate::sim::characters::health::Healths;
use crate::sim::characters::{Character, Ragdoll};
use crate::sim::water::HullState;
use crate::sim::weapons::CompiledAttack;
use crate::sim::{EntityOrder, STEP, Simulation, Unsynced};

pub use abyssal_content::characters::ai::AiState as EnemyState;

// Matches original behaviour: constants of ai-enemy.md §20.
const TARGET_INTERVAL: f32 = 1.0;
const FADE_INTERVAL: f32 = 1.0;
const IGNORE_TIME: f32 = 10.0;
const STATE_RESET_TIME: f32 = 10.0;
const PLAY_DEAD_COOLDOWN: f32 = 60.0;
const VISIBLE_RESET: f32 = 0.5;
const INDOOR_SWIM_CAP: f32 = 5.0;
const STEERING_BUFFER: [f32; 2] = [500.0, 5000.0];
/// Wall section length (px).
pub const SECTION: f32 = crate::sim::walls::SECTION_SIZE as f32;

/// One remembered target (§6.8).
#[derive(Debug, Clone, PartialEq)]
pub struct Memory {
    /// The target.
    pub target: Entity,
    /// Remembered world position (px).
    pub location: [f32; 2],
    /// Priority [1, 100].
    pub priority: f32,
}

/// A limb with an attack and its timers (§2.3, §9).
#[derive(Debug, Clone)]
pub struct LimbAttack {
    /// Index into the ragdoll's limbs.
    pub limb: usize,
    /// AI fields.
    pub ai: LimbAttackAi,
    /// Damage data.
    pub attack: Arc<CompiledAttack>,
    /// Attack timer (s); running while `running`.
    pub timer: f32,
    /// The attack is running.
    pub running: bool,
    /// Cooldown timer (s).
    pub cooldown: f32,
    /// Secondary cooldown timer (s).
    pub secondary: f32,
    /// The random part of the last cooldown (for the after-attack delay).
    pub random_part: f32,
    /// Forces already applied this attack (`applyforcesonlyonce`).
    pub forces_applied: bool,
}

impl LimbAttack {
    /// Cooldown running.
    pub fn cooling(&self) -> bool {
        self.cooldown > 0.0
    }
}

/// Attack capabilities (§2.6).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Caps {
    /// Can attack walls.
    pub walls: bool,
    /// Can attack (break) doors.
    pub doors: bool,
    /// Can attack items.
    pub items: bool,
    /// Can attack characters.
    pub characters: bool,
}

/// Derived sizes (§2.7).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Sizes {
    /// Collider width (px).
    pub width: f32,
    /// Collider length (px).
    pub length: f32,
    /// Minimum gap (px).
    pub min_gap: f32,
    /// Look-ahead (m).
    pub look_ahead: f32,
    /// Hole sections needed to pass.
    pub holes: usize,
}

impl Sizes {
    /// The sizes of a collider (width, height, radius in sim units).
    pub fn of(width: f32, height: f32, radius: f32) -> Self {
        let (size, extent) = collider_size(width, height, radius);
        let w = size[0] * 100.0;
        let l = size[1] * 100.0;
        Self {
            width: w,
            length: l,
            min_gap: w.min(l),
            look_ahead: look_ahead(extent),
            holes: (w / SECTION).ceil().max(1.0) as usize,
        }
    }
}

/// The wall target (§7.1).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallTarget {
    /// The wall.
    pub wall: Entity,
    /// Section index.
    pub section: usize,
    /// Surface point (sub-local px).
    pub point: [f32; 2],
}

/// The escape search state (`ai-core.md` §3.8).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EscapeState {
    /// Target gap.
    pub gap: Option<Entity>,
    /// All gaps searched.
    pub searched: bool,
    /// Retry timer.
    pub timer: f32,
    /// Unreachable gaps.
    pub unreachable: Vec<Entity>,
}

/// The enemy AI controller of one character.
#[derive(Debug, Clone)]
pub struct Enemy {
    /// Species identifier.
    pub species: String,
    /// `group`.
    pub group: String,
    /// Species `tags`.
    pub tags: Vec<String>,
    /// Parameters (an instance copy: target entries change at run time).
    pub params: AiParams,
    /// The XML entries (§11.6 reset).
    pub original: Vec<abyssal_content::characters::ai::TargetParams>,
    /// Latch data.
    pub latch_def: Option<LatchParams>,
    /// Swarm data.
    pub swarm_def: Option<SwarmParams>,
    /// Has pet behaviour.
    pub pet: bool,
    /// Enabled (false without AI parameters).
    pub enabled: bool,
    /// State.
    pub state: AiState,
    /// Previous state.
    pub prev_state: AiState,
    /// Steering managers.
    pub steering: Steering,
    /// Visible hulls.
    pub visible: Vec<Entity>,
    visible_counter: f32,
    /// Selected AI target.
    pub selected: Option<Entity>,
    /// The value before the last assignment ("just changed", §8.5).
    pub previous: Option<Entity>,
    /// The last non-null different target.
    pub last: Option<Entity>,
    /// The current target entry (index into `params.targets`).
    pub entry: Option<usize>,
    /// Memories.
    pub memory: Vec<Memory>,
    /// Ignored targets.
    pub ignored: Vec<Entity>,
    ignore_timer: f32,
    /// Target update timer.
    pub target_timer: f32,
    /// Avoid timer.
    pub avoid_timer: f32,
    fade_timer: f32,
    /// State reset timer (§11).
    pub reset_timer: f32,
    /// Target states were changed (§11).
    pub states_changed: bool,
    /// Tags whose entries were modified (§11.2).
    pub modified: Vec<String>,
    /// The wall target.
    pub wall_target: Option<WallTarget>,
    /// Limb attacks.
    pub limbs: Vec<LimbAttack>,
    /// The attack limb (index into `limbs`).
    pub attack_limb: Option<usize>,
    /// The previous attack limb.
    pub prev_limb: Option<usize>,
    /// Attack limb re-selection timer.
    pub reselect_timer: f32,
    /// After-attack timer (§8.5).
    pub after_timer: f32,
    /// Fall-back vector (§8.6).
    pub fallback: Option<Vec2>,
    /// Reach timer (§8.7).
    pub reach_timer: f32,
    /// Sweep time (§8.7).
    pub sweep_time: f32,
    /// Capabilities.
    pub caps: Caps,
    /// Sizes.
    pub sizes: Sizes,
    /// Latch state.
    pub latch: latch::Latch,
    /// Swarm members (including itself).
    pub swarm: Vec<Entity>,
    /// Damage others did to it (decays, `ai-core.md` findings).
    pub attackers: Vec<(Entity, f32)>,
    /// Line-of-sight cache (timer, value, target).
    los: (f32, bool),
    /// Reverse flag.
    pub reverse: bool,
    /// Run this decision.
    pub run: bool,
    /// Use the steering length as speed.
    pub use_steering_length: bool,
    /// Steering through a gap.
    pub through_gap: bool,
    /// Escape state.
    pub escape: EscapeState,
    /// The last attack and its remaining activity (§9.6).
    pub active_attack: Option<(f32, f32)>,
    /// Play dead allowed (§1.2 step 8).
    pub can_play_dead: bool,
    play_dead_timer: f32,
    /// Idle stand-still timers.
    stand_timer: f32,
    wander_timer: f32,
    /// Steering buffer (§3 step 10).
    steering_buffer: f32,
    /// `usepathfinding` of the species.
    pub use_pathfinding: bool,
    /// `caneat`.
    pub can_eat: bool,
    /// Health regeneration while eating (> 0: eating preference).
    pub regen_when_eating: f32,
    /// Seconds since the last "set attack target" (sound throttle hook).
    pub attack_event_timer: f32,
    /// Targeting restriction state seen last (§3 step 9).
    restrictions_seen: u32,
    /// The movement margin of follow/observe states.
    pub margin: f32,
    /// The observe timer.
    pub observe_timer: f32,
    /// Escape when outside the level: return timer (no level: unused).
    pub return_timer: f32,
    /// The creature's hull at its last decision (`None` = outside).
    pub inside_hint: Option<Entity>,
}

impl Enemy {
    /// The current entry.
    pub fn current(&self) -> Option<&abyssal_content::characters::ai::TargetParams> {
        self.entry.and_then(|i| self.params.targets.get(i))
    }

    /// Memory of a target.
    pub fn memory_of(&self, t: Entity) -> Option<&Memory> {
        self.memory.iter().find(|m| m.target == t)
    }

    /// Memory of a target, created (priority 10) and kept alive (≥ 10)
    /// when `keep_alive`.
    pub fn memory_mut(&mut self, t: Entity, pos: [f32; 2], keep_alive: bool) -> &mut Memory {
        let i = match self.memory.iter().position(|m| m.target == t) {
            Some(i) => i,
            None => {
                self.memory.push(Memory {
                    target: t,
                    location: pos,
                    priority: 10.0,
                });
                self.memory.len() - 1
            }
        };
        let m = &mut self.memory[i];
        if keep_alive {
            m.priority = m.priority.max(10.0);
        }
        m
    }

    /// The attack limb's data.
    pub fn limb(&self) -> Option<&LimbAttack> {
        self.attack_limb.and_then(|i| self.limbs.get(i))
    }

    /// Latched onto a submarine (§7.6).
    pub fn latched_to_sub(&self) -> bool {
        self.latch.attached && self.latch.sub.is_some()
    }

    /// The AI's can-enter value (§7.6).
    pub fn can_enter(
        &self,
        ragdoll: abyssal_content::characters::CanEnterSubmarine,
    ) -> abyssal_content::characters::CanEnterSubmarine {
        if self.latched_to_sub() {
            abyssal_content::characters::CanEnterSubmarine::False
        } else {
            ragdoll
        }
    }
}

/// Every enemy controller by character entity.
#[derive(Resource, Debug, Default)]
pub struct EnemyAis(pub HashMap<Entity, Enemy>);

/// Debug switches (`debug-console.md` §10.6).
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct EnemySettings {
    /// Enemy AI disabled.
    pub disabled: bool,
    /// The targeting restriction set ([`restrictions`] flags).
    pub restrictions: u32,
    /// Bumped on every restriction change.
    pub version: u32,
}

impl EnemySettings {
    /// Monsters ignore player characters.
    pub fn ignore_players(&self) -> bool {
        self.restrictions & restrictions::PLAYER_CHARACTERS != 0
    }

    /// Monsters ignore player subs.
    pub fn ignore_player_subs(&self) -> bool {
        self.restrictions & restrictions::PLAYER_SUBMARINES != 0
    }
}

/// One damage report for `OnAttacked` (§10).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Attacked {
    /// The damaged character.
    pub victim: Entity,
    /// The attacker.
    pub attacker: Option<Entity>,
    /// Damage.
    pub damage: f32,
}

/// Queue of damage reports (filled by the attack code).
#[derive(Resource, Debug, Default)]
pub struct AiAttacked(pub Vec<Attacked>);

/// What the client hears of the enemy AI (`world-audio.md` §8.3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EnemyEvent {
    /// Play an `Attack` sound (min gap 3 s on the client).
    AttackSound {
        /// The monster.
        character: EntityId,
    },
    /// A character took damage from an attack (`Damage` sound, min gap 2 s).
    Damaged {
        /// The character.
        character: EntityId,
        /// Damage.
        damage: f32,
        /// There was an attacker.
        attacker: bool,
    },
}

/// The outbox of [`EnemyEvent`]s.
#[derive(Resource, Debug, Default)]
pub struct EnemyEvents(pub Vec<EnemyEvent>);

/// Records damage for the AI (called by the attack code).
pub fn report_attack(world: &mut World, victim: Entity, attacker: Option<Entity>, damage: f32) {
    // The human AI's attack responses (`ai-human.md` §6.4).
    super::report_human_attack(world, victim, attacker, damage);
    if let Some(mut q) = world.get_resource_mut::<AiAttacked>() {
        q.0.push(Attacked {
            victim,
            attacker,
            damage,
        });
    }
    let id = world.get::<Character>(victim).map(|c| c.id);
    if let (Some(id), Some(mut ev)) = (id, world.get_resource_mut::<EnemyEvents>()) {
        ev.0.push(EnemyEvent::Damaged {
            character: id,
            damage,
            attacker: attacker.is_some(),
        });
    }
}

/// An unsynced U(a, b) draw.
pub fn rand(world: &mut World, a: f32, b: f32) -> f32 {
    let mut rng = world.resource_mut::<Unsynced>();
    abyssal_core::random::range_f32(&mut rng.0, a, b)
}

/// An unsynced `Value()`.
pub fn value(world: &mut World) -> f32 {
    rand(world, 0.0, 1.0)
}

/// Builds the limb attacks of a ragdoll (§2.3).
fn limb_attacks(world: &World, rd: &Ragdoll) -> Vec<LimbAttack> {
    let ctx = world
        .get_resource::<crate::sim::weapons::WeaponLibrary>()
        .map(crate::sim::weapons::LibraryContext);
    let mut out = Vec::new();
    for (i, l) in rd.limbs.iter().enumerate() {
        let Some(p) = rd.params.limbs.iter().find(|p| p.id as usize == l.id) else {
            continue;
        };
        let Some(el) = p.element.child("attack") else {
            continue;
        };
        let mut errors = Vec::new();
        let ai = LimbAttackAi::read(el, &mut errors);
        let def = abyssal_content::prefabs::weapons::AttackDef::parse(el, &mut errors);
        for e in &errors {
            tracing::debug!("limb attack of limb {}: {e}", l.id);
        }
        let effects = match &ctx {
            Some(ctx) => def
                .status_effects
                .iter()
                .map(|s| {
                    Arc::new(abyssal_content::status_effects::parse_status_effect(s, ctx, false).0)
                })
                .collect(),
            None => Vec::new(),
        };
        out.push(LimbAttack {
            limb: i,
            ai,
            attack: Arc::new(CompiledAttack {
                def,
                effects,
                key_base: 0xE000_0000_0000
                    | (u64::from(rd.params.limbs.len() as u32) << 8)
                    | i as u64,
            }),
            timer: 0.0,
            running: false,
            cooldown: 0.0,
            secondary: 0.0,
            random_part: 0.0,
            forces_applied: false,
        });
    }
    out
}

/// Attack capabilities over the limbs that are not severed (§2.6).
pub fn capabilities(
    limbs: &[LimbAttack],
    severed: impl Fn(usize) -> bool,
    latch_to_sub: bool,
) -> Caps {
    let mut c = Caps {
        walls: latch_to_sub,
        ..Caps::default()
    };
    for la in limbs {
        if severed(la.limb) {
            continue;
        }
        let t = la.ai.target_type;
        let accepts_structure = t.any || t.structure;
        let accepts_item = t.any || t.item;
        let d = &la.attack.def;
        if d.structure_damage > 0.0 || (la.ai.ranged && accepts_structure) {
            c.walls = true;
        }
        if (d.item_damage > 0.0 || la.ai.ranged) && accepts_structure {
            c.doors = true;
        }
        if (d.item_damage > 0.0 || la.ai.ranged) && (accepts_structure || accepts_item) {
            c.items = true;
        }
        if t.any || t.character {
            c.characters = true;
        }
    }
    c.items |= c.doors;
    c
}

/// Creates the enemy controller of a spawned character (`ai-core.md`
/// §2.1–§2.2, §1.2): non-human species without `usehumanai`.
pub(crate) fn on_spawn(
    world: &mut World,
    prefabs: &CharacterPrefabs,
    prefab: &CharacterPrefab,
    e: Entity,
) {
    if prefab.identifier.eq_ignore_ascii_case("human")
        || prefab
            .element
            .attr("usehumanai")
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("true"))
    {
        return;
    }
    let Some(id) = world.get::<Character>(e).map(|c| c.id) else {
        return;
    };
    // The original seeds with the character's seed string; Abyssal uses
    // the species and id (deterministic per spawn).
    let seed = format!("{}{}", prefab.identifier, id.0);
    let def: EnemyAiDef = abyssal_content::characters::ai::choose(&prefab.element, &seed);
    for err in &def.errors {
        tracing::warn!("enemy AI of \"{}\": {err}", prefab.identifier);
    }
    let _ = prefabs;
    let Some(rd) = world.get::<Ragdoll>(e) else {
        return;
    };
    let limbs = limb_attacks(world, rd);
    let attach_to_sub = def.latch.as_ref().is_some_and(|l| l.attach_to_sub);
    let caps = capabilities(
        &limbs,
        |i| rd.limbs.get(i).is_none_or(|l| l.severed),
        attach_to_sub,
    );
    let sizes = rd
        .collider()
        .map(|c| Sizes::of(c.width, c.height, c.radius))
        .unwrap_or_default();
    let use_pathfinding = prefab
        .element
        .attr("usepathfinding")
        .is_none_or(|v| !v.trim().eq_ignore_ascii_case("false"));
    let regen_when_eating = prefab
        .element
        .child("health")
        .and_then(|h| h.attr("healthregenerationwheneating"))
        .and_then(|v| v.trim().parse::<f32>().ok())
        .unwrap_or(0.0);
    let enabled = def.params.is_some();
    let params = def.params.clone().unwrap_or_else(|| {
        let el = abyssal_xml::Element::default();
        AiParams::read(&el, &mut Vec::new())
    });
    let wander = rand(world, 0.0, std::f32::consts::TAU);
    let path_timer = rand(world, 0.0, 1.0);
    let mut steering = Steering::new(wander, path_timer);
    steering.indoor = false;
    let can_play_dead =
        params.play_dead_probability > 0.0 && value(world) <= params.play_dead_probability;
    let mut en = Enemy {
        species: prefab.identifier.clone(),
        group: prefab.params.group.clone(),
        tags: prefab.params.tags.clone(),
        original: params.targets.clone(),
        params,
        latch_def: def.latch.clone(),
        swarm_def: def.swarm.clone(),
        pet: def.pet,
        enabled,
        state: AiState::Idle,
        prev_state: AiState::Idle,
        steering,
        visible: Vec::new(),
        visible_counter: 0.0,
        selected: None,
        previous: None,
        last: None,
        entry: None,
        memory: Vec::new(),
        ignored: Vec::new(),
        ignore_timer: 0.0,
        target_timer: 0.0,
        avoid_timer: 0.0,
        fade_timer: 0.0,
        reset_timer: 0.0,
        states_changed: false,
        modified: Vec::new(),
        wall_target: None,
        limbs,
        attack_limb: None,
        prev_limb: None,
        reselect_timer: 0.0,
        after_timer: 0.0,
        fallback: None,
        reach_timer: 0.0,
        sweep_time: 0.0,
        caps,
        sizes,
        latch: latch::Latch::default(),
        swarm: Vec::new(),
        attackers: Vec::new(),
        los: (0.0, false),
        reverse: false,
        run: false,
        use_steering_length: false,
        through_gap: false,
        escape: EscapeState::default(),
        active_attack: None,
        can_play_dead,
        play_dead_timer: 0.0,
        stand_timer: 0.0,
        wander_timer: 0.0,
        steering_buffer: STEERING_BUFFER[0],
        use_pathfinding,
        can_eat: prefab.params.can_eat,
        regen_when_eating,
        attack_event_timer: 0.0,
        restrictions_seen: 0,
        margin: 0.0,
        observe_timer: 0.0,
        return_timer: 0.0,
        inside_hint: None,
    };
    if !en.enabled {
        tracing::error!(
            "enemy AI of \"{}\" has no AI parameters: disabled",
            prefab.identifier
        );
    }
    en.restrictions_seen = world
        .get_resource::<EnemySettings>()
        .map_or(0, |s| s.version);
    // Visibility and noise of the species for its AI target.
    let vis = prefab.params.visibility;
    let noise = prefab.params.noise;
    world
        .entity_mut(e)
        .insert(super::targets::AiTarget::character(vis, noise));
    if let Some(mut ais) = world.get_resource_mut::<EnemyAis>() {
        ais.0.insert(e, en);
    }
}

/// Gives any character its AI target with the species' visibility and
/// noise (human characters too).
pub(crate) fn on_spawn_target(world: &mut World, prefab: &CharacterPrefab, e: Entity) {
    if world.get::<super::targets::AiTarget>(e).is_none() {
        world
            .entity_mut(e)
            .insert(super::targets::AiTarget::character(
                prefab.params.visibility,
                prefab.params.noise,
            ));
    }
}

/// Resources of the enemy AI.
pub(crate) fn insert_resources(world: &mut World) {
    world.insert_resource(EnemyAis::default());
    world.insert_resource(EnemySettings::default());
    world.insert_resource(AiAttacked::default());
    world.insert_resource(EnemyEvents::default());
}

/// Health in percent (`max(vitality / max, …) × 100`), `None` without
/// health.
pub fn health_pct(world: &World, e: Entity) -> Option<f32> {
    let id = world.get::<Character>(e)?.id;
    let h = world.get_resource::<Healths>()?.0.get(&id)?;
    if h.max_vitality <= 0.0 {
        return Some(0.0);
    }
    Some(h.vitality / h.max_vitality * 100.0)
}

/// Current vitality.
pub fn vitality(world: &World, e: Entity) -> Option<f32> {
    let id = world.get::<Character>(e)?.id;
    Some(world.get_resource::<Healths>()?.0.get(&id)?.vitality)
}

/// Hands the physics scene the character mass of every limb body, for
/// the attached-character term of the sub drag (`physics.md` §6.4,
/// `ai-enemy.md` §15.8).
fn refresh_limb_masses(world: &mut World) {
    let chars = world.resource::<EntityOrder>().characters.clone();
    let mut map = HashMap::new();
    for e in chars {
        if let Some(rd) = world.get::<Ragdoll>(e) {
            for l in &rd.limbs {
                map.insert(l.body, rd.mass);
            }
        }
    }
    if let Some(mut p) = world.get_resource_mut::<crate::sim::Physics>() {
        p.0.set_limb_masses(map);
    }
}

/// The enemy AI stage: OnAttacked reports, then one decision per enemy
/// character in list order.
pub(crate) fn decisions(world: &mut World) {
    if !world.contains_resource::<EnemyAis>() {
        return;
    }
    super::targets::update_characters(world);
    refresh_limb_masses(world);
    let dt = STEP as f32;
    // OnAttacked (§10).
    let reports = std::mem::take(&mut world.resource_mut::<AiAttacked>().0);
    for r in reports {
        let Some(mut en) = world.resource_mut::<EnemyAis>().0.remove(&r.victim) else {
            continue;
        };
        reactions::on_attacked(world, r.victim, &mut en, r.attacker, r.damage);
        world.resource_mut::<EnemyAis>().0.insert(r.victim, en);
    }
    let disabled = world
        .get_resource::<EnemySettings>()
        .is_some_and(|s| s.disabled);
    let chars = world.resource::<EntityOrder>().characters.clone();
    for &e in &chars {
        let Some(mut en) = world.resource_mut::<EnemyAis>().0.remove(&e) else {
            continue;
        };
        // Limb timers count down every update (§9.3), and the active attack
        // stays for its duration after the last call (§9.6).
        for l in &mut en.limbs {
            l.cooldown = (l.cooldown - dt).max(0.0);
            l.secondary = (l.secondary - dt).max(0.0);
        }
        if let Some((m, t)) = en.active_attack {
            en.active_attack = (t - dt > 0.0).then_some((m, t - dt));
        }
        en.attack_event_timer += dt;
        for a in &mut en.attackers {
            let rate = if a.1 < 2.0 { 0.5 } else { 1.0 };
            a.1 = (a.1 - rate * dt).max(0.0);
        }
        en.attackers.retain(|a| a.1 > 0.0);
        let controlled = world.get::<Character>(e).is_none_or(|c| c.input.is_some())
            || world
                .get_resource::<crate::sim::crew::CrewState>()
                .is_some_and(|s| {
                    s.controlled.is_some()
                        && s.controlled == world.get::<Character>(e).map(|c| c.id)
                });
        let runs = world.get::<Character>(e).is_some_and(|c| {
            c.enabled && !c.removed && c.alive && !c.incapacitated && c.stun <= 0.0
        });
        if !runs {
            if world.get::<Character>(e).is_some_and(|c| !c.alive) && en.latch.attached {
                latch::detach(world, e, &mut en, None, true);
            }
        } else if en.enabled && !disabled && !controlled {
            decide(world, e, &mut en);
        }
        world.resource_mut::<EnemyAis>().0.insert(e, en);
    }
}

/// The decision update (§3).
fn decide(world: &mut World, e: Entity, en: &mut Enemy) {
    let dt = STEP as f32;
    let Some(mut body) = Body::read(world, e) else {
        return;
    };
    en.inside_hint = body.hull;
    // 1. Visible hulls (`ai-core.md` §3.3).
    if en.visible_counter > 0.0 {
        en.visible_counter -= 1.0;
    } else {
        en.visible_counter = VISIBLE_RESET;
        en.visible = super::hulls::visible(world, body.hull, body.pos);
    }
    // 3. Inputs, gap flag, reverse.
    en.through_gap = false;
    en.reverse = false;
    if let Some(mut ch) = world.get_mut::<Character>(e) {
        ch.ragdoll_input = false;
    }
    // 5. Platforms (§13.7, without ladders).
    if let Some(mut rd) = world.get_mut::<Ragdoll>(e) {
        let tm = rd.target_movement;
        rd.ignore_platforms = tm.y < -0.5 && tm.y.abs() > tm.x.abs();
    }
    // 7. State reset in Idle/Patrol.
    if en.states_changed && matches!(en.state, AiState::Idle | AiState::Patrol) {
        en.reset_timer -= dt;
        if en.reset_timer <= 0.0 {
            reactions::reset_original(en);
        }
    }
    // 8. Ignore list, avoid timer, memory.
    if en.ignore_timer > 0.0 {
        en.ignore_timer -= dt;
    } else {
        en.ignored.clear();
        en.ignore_timer = IGNORE_TIME;
    }
    en.avoid_timer = (en.avoid_timer - dt).max(0.0);
    perception::update_selected_memory(world, e, &body, en);
    en.fade_timer -= dt;
    if en.fade_timer <= 0.0 {
        perception::fade_memories(world, en);
        en.fade_timer = FADE_INTERVAL;
    }
    // 9. Flee check or target update.
    let health = health_pct(world, e).unwrap_or(100.0);
    if health.max(0.0) < en.params.flee_health_threshold && en.selected.is_some() {
        let cause = en
            .selected
            .and_then(|t| perception::character_behind(world, t));
        let flee = cause.is_some_and(|c| {
            let human = world
                .get::<Character>(c)
                .is_some_and(|ch| ch.species.eq_ignore_ascii_case("human"));
            (human && perception::can_perceive(world, &body, en, c, None, false))
                || perception::is_chasing(world, c, e)
        });
        en.wall_target = None;
        if flee {
            set_state(world, e, en, AiState::Flee);
        } else {
            set_state(world, e, en, AiState::Idle);
            select(en, None);
            en.last = None;
        }
    } else {
        let version = world
            .get_resource::<EnemySettings>()
            .map_or(0, |s| s.version);
        if version != en.restrictions_seen {
            en.restrictions_seen = version;
            en.target_timer = 0.0;
            select(en, None);
        }
        if en.target_timer > 0.0 {
            en.target_timer -= dt;
        } else if en.avoid_timer <= 0.0 {
            perception::update_targets(world, e, &body, en);
        }
    }
    // 10. Steering manager.
    choose_manager(world, &body, en, dt);
    // 11. State.
    en.run = false;
    en.use_steering_length = false;
    let aborted = states::run_state(world, e, &mut body, en);
    if aborted {
        sync_flags(world, e, en);
        return;
    }
    // 12. Latching, swarm.
    let simple = world.get::<Ragdoll>(e).is_some_and(|r| r.simple_physics);
    if !simple && en.latch_def.is_some() {
        latch::update(world, e, &body, en, dt);
    }
    en.through_gap = false;
    swarm::update(world, e, &body, en);
    // 13. Movement.
    movement(world, e, &body, en);
    sync_flags(world, e, en);
}

/// Writes the animation hooks (reverse, flip permission, §7.7).
fn sync_flags(world: &mut World, e: Entity, en: &Enemy) {
    let reverse = en.reverse;
    let eating = en.state == AiState::Eat
        && en
            .selected
            .is_some_and(|t| world.get::<Character>(t).is_some());
    let latched = en.latched_to_sub();
    let tight = world.get::<Ragdoll>(e).is_some_and(|rd| {
        rd.in_water
            && rd
                .hull
                .and_then(|h| world.get::<HullState>(h))
                .is_some_and(|h| {
                    (h.rect.w.min(h.rect.h) as f32) <= en.sizes.width.max(en.sizes.length)
                })
    });
    if let Some(mut rd) = world.get_mut::<Ragdoll>(e) {
        rd.anim.ai_reverse = reverse;
        rd.anim.ai_no_flip = reverse || eating || latched || tight;
    }
}

/// §3 step 10: the steering manager.
fn choose_manager(world: &World, body: &Body, en: &mut Enemy, dt: f32) {
    let indoor = if en.use_pathfinding
        && en.params.use_pathfinding_to_get_inside
        && en.params.can_open_doors
    {
        let target_sub = en.selected.and_then(|t| perception::sub_of(world, t));
        let near = target_sub.is_some_and(|s| {
            let (centre, half) = sub_extent(world, s);
            let d = dist(body.world, centre);
            en.steering.has_valid_path(true, true) && d < half + 5000.0
                || d < half + en.steering_buffer
        });
        body.sub.is_some() || near
    } else {
        body.sub.is_some() && en.use_pathfinding
    };
    if indoor {
        en.steering_buffer += 100.0 * dt;
        if !en.steering.indoor {
            en.steering.indoor = true;
            en.steering.reset();
        }
    } else {
        en.steering_buffer = STEERING_BUFFER[0];
        if en.steering.indoor {
            en.steering.indoor = false;
            en.steering.reset();
        }
    }
    en.steering_buffer = en
        .steering_buffer
        .clamp(STEERING_BUFFER[0], STEERING_BUFFER[1]);
}

/// §3 step 13: the steering update and the movement limits.
fn movement(world: &mut World, e: Entity, body: &Body, en: &mut Enemy) {
    let (humanoid, mult, can_run) = world.get::<Ragdoll>(e).map_or((false, 1.0, true), |rd| {
        let run = if rd.in_water || !rd.params.can_walk {
            rd.anim.swim_fast.is_some()
        } else {
            rd.anim.run.is_some()
        };
        (body.humanoid, rd.anim.speed_multiplier, run)
    });
    let speed = body.speeds[usize::from(en.run && can_run)];
    let steering = en.steering.update(speed.max(1.0), false);
    let with = if en.use_steering_length {
        steering.length()
    } else {
        speed
    };
    let mut tm = super::controller::ai_movement(steering, with, body.in_water, humanoid, mult);
    if body.hull.is_some() && body.in_water && tm.length() > INDOOR_SWIM_CAP {
        tm = (INDOOR_SWIM_CAP / tm.length()) * tm;
    }
    if let Some(mut rd) = world.get_mut::<Ragdoll>(e) {
        crate::sim::characters::anim::write_target_movement(&mut rd, tm);
    }
}

/// Sets the state (§4.1).
pub fn set_state(world: &mut World, e: Entity, en: &mut Enemy, state: AiState) {
    if state == en.state {
        return;
    }
    if en.state == AiState::PlayDead && state == AiState::Idle {
        return;
    }
    if en.state == AiState::Eat {
        crate::sim::characters::drag::release(world, e);
    }
    en.prev_state = en.state;
    if en.latch.attached || en.latch.target_body.is_some() {
        latch::detach(world, e, en, None, true);
    }
    en.attack_limb = None;
    en.margin = 0.0;
    en.escape = EscapeState::default();
    if en.states_changed && state == AiState::Idle {
        en.reset_timer = STATE_RESET_TIME * rand(world, 0.75, 1.25);
    }
    en.reach_timer = 0.0;
    if state != AiState::Idle {
        en.play_dead_timer = PLAY_DEAD_COOLDOWN;
    }
    if state == AiState::Attack
        && let Some(id) = world.get::<Character>(e).map(|c| c.id)
        && let Some(mut ev) = world.get_resource_mut::<EnemyEvents>()
    {
        ev.0.push(EnemyEvent::AttackSound { character: id });
    }
    en.state = state;
}

/// The selected-target setter (§4.2, `ai-core.md` §3.4); returns whether
/// the target changed.
pub fn select(en: &mut Enemy, target: Option<Entity>) -> bool {
    let prev = en.selected;
    en.previous = prev;
    en.selected = target;
    if prev == target {
        return false;
    }
    if prev.is_some() {
        en.last = prev;
    }
    true
}

/// Applies the bookkeeping of a real target change (§4.2) after
/// [`select`] reported one.
pub fn on_target_changed(world: &mut World, e: Entity, en: &mut Enemy) {
    let keep_latch = en.latched_to_sub()
        && en.selected.is_some_and(|t| {
            world
                .get::<crate::sim::walls::WallState>(t)
                .is_some_and(|w| Some(w.sub) == en.latch.sub && !walls::any_passable(w, en))
        });
    if en.latched_to_sub() && !keep_latch {
        latch::detach(world, e, en, None, true);
        en.wall_target = None;
    } else if !en.latched_to_sub() {
        en.wall_target = None;
    }
    if en.selected.is_some() {
        if let Some(t) = en.current().map(|c| c.timer) {
            en.observe_timer = t * rand(world, 0.75, 1.25);
        }
        en.reach_timer = 0.0;
    }
}

/// Sets the target with the change bookkeeping.
pub fn set_target(world: &mut World, e: Entity, en: &mut Enemy, target: Option<Entity>) {
    if select(en, target) {
        on_target_changed(world, e, en);
    }
}

/// `SelectTarget` (§6.8): explicit selection with a memory priority.
pub fn select_target(
    world: &mut World,
    e: Entity,
    en: &mut Enemy,
    target: Entity,
    priority: Option<f32>,
) {
    en.ignored.retain(|t| *t != target);
    set_target(world, e, en, Some(target));
    let pos = perception::world_pos(world, target).unwrap_or([0.0; 2]);
    let m = en.memory_mut(target, pos, true);
    m.priority = priority.unwrap_or(100.0).clamp(1.0, 100.0);
}

/// Ignores a target (§6.9).
pub fn ignore(world: &mut World, en: &mut Enemy, target: Entity) {
    if !en.ignored.contains(&target) {
        en.ignored.push(target);
    }
    en.ignore_timer = IGNORE_TIME * rand(world, 0.75, 1.25);
}

/// Ignores the selected target, goes Idle and drops it.
pub fn give_up(world: &mut World, e: Entity, en: &mut Enemy) {
    if let Some(t) = en.selected {
        ignore(world, en, t);
    }
    set_state(world, e, en, AiState::Idle);
    set_target(world, e, en, None);
}

/// A sub's centre (world px) and half its larger border side.
pub fn sub_extent(world: &World, sub: usize) -> ([f32; 2], f32) {
    let b = world
        .get_resource::<SubInfo>()
        .and_then(|s| s.subs.get(sub).copied())
        .map_or(crate::Rect::default(), |s| s.borders);
    let o = origin(world, Some(sub));
    let c = [
        b.x as f32 + b.w as f32 / 2.0 + o[0],
        b.y as f32 - b.h as f32 / 2.0 + o[1],
    ];
    (c, b.w.max(b.h) as f32 / 2.0)
}

/// What the AI knows of each submarine.
#[derive(Resource, Debug, Default)]
pub struct SubInfo {
    /// By sub index.
    pub subs: Vec<SubFacts>,
}

/// One sub.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SubFacts {
    /// Hull bounds (sub-local, y = top).
    pub borders: crate::Rect,
    /// A player sub.
    pub player: bool,
    /// A wreck or beacon station.
    pub wreck: bool,
    /// An outpost.
    pub outpost: bool,
    /// A ruin.
    pub ruin: bool,
}

/// Builds [`SubInfo`].
pub(crate) fn build_subs(world: &mut World, records: &crate::World) {
    let subs = records
        .submarines
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let t = s.sub_type.to_ascii_lowercase();
            SubFacts {
                borders: crate::physics::hull_bounds(s).unwrap_or_default(),
                player: t == "player" || (i == 0 && t.is_empty()),
                wreck: t == "wreck" || t == "beaconstation",
                outpost: t == "outpost" || t == "outpostmodule",
                ruin: t == "ruin",
            }
        })
        .collect();
    world.insert_resource(SubInfo { subs });
}

/// Distance between world points.
pub fn dist(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// A world point in the host frame of `body` (m).
pub fn host_m(world: &World, body: &Body, p: [f32; 2]) -> Vec2 {
    let o = origin(world, body.sub);
    Vec2::new((p[0] - o[0]) * 0.01, (p[1] - o[1]) * 0.01)
}

impl Simulation {
    /// The enemy AI state of a character (`None` without enemy AI).
    pub fn enemy_state(&self, id: EntityId) -> Option<AiState> {
        let world = self.world();
        let e = super::items::entity_of(world, id)?;
        Some(world.get_resource::<EnemyAis>()?.0.get(&e)?.state)
    }

    /// The selected target of a monster (debug, tests).
    pub fn enemy_target(&self, id: EntityId) -> Option<EntityId> {
        let world = self.world();
        let e = super::items::entity_of(world, id)?;
        let t = world.get_resource::<EnemyAis>()?.0.get(&e)?.selected?;
        perception::game_id(world, t)
    }

    /// The controller of a monster (tests, debug).
    pub fn enemy_ai(&self, id: EntityId) -> Option<&Enemy> {
        let world = self.world();
        let e = super::items::entity_of(world, id)?;
        world.get_resource::<EnemyAis>()?.0.get(&e)
    }

    /// The controller of a monster, mutable (tests, debug).
    pub fn enemy_ai_mut(&mut self, id: EntityId) -> Option<&mut Enemy> {
        let e = super::items::entity_of(self.world(), id)?;
        self.world_mut()
            .get_resource_mut::<EnemyAis>()?
            .into_inner()
            .0
            .get_mut(&e)
    }

    /// Turns the enemy AI on or off (`disableenemyai`).
    pub fn set_enemy_ai_enabled(&mut self, enabled: bool) {
        if let Some(mut s) = self.world_mut().get_resource_mut::<EnemySettings>() {
            s.disabled = !enabled;
        }
    }

    /// The enemy AI is on.
    pub fn enemy_ai_enabled(&self) -> bool {
        self.world()
            .get_resource::<EnemySettings>()
            .is_none_or(|s| !s.disabled)
    }

    /// Sets the monster targeting restriction set ([`restrictions`]
    /// flags; unknown bits are kept). Monsters re-target at their next
    /// decision.
    pub fn set_monster_restrictions(&mut self, set: u32) {
        if let Some(mut s) = self.world_mut().get_resource_mut::<EnemySettings>() {
            if s.restrictions != set {
                s.version = s.version.wrapping_add(1);
            }
            s.restrictions = set;
        }
    }

    /// The monster targeting restriction set.
    pub fn monster_restrictions(&self) -> u32 {
        self.world()
            .get_resource::<EnemySettings>()
            .map_or(0, |s| s.restrictions)
    }

    /// Makes characters one swarm (§16.2: monsters spawned as a group).
    pub fn set_swarm(&mut self, members: &[EntityId]) {
        let world = self.world_mut();
        let ents: Vec<Entity> = members
            .iter()
            .filter_map(|&m| super::items::entity_of(world, m))
            .collect();
        let mut ais = world.resource_mut::<EnemyAis>();
        for e in &ents {
            if let Some(en) = ais.0.get_mut(e)
                && en.swarm_def.is_some()
            {
                en.swarm.clone_from(&ents);
            }
        }
    }

    /// Reports damage to a character's AI as an attack would (`OnAttacked`,
    /// §10): for damage applied outside the attack code (debug, tests).
    pub fn report_ai_attack(&mut self, victim: EntityId, attacker: Option<EntityId>, damage: f32) {
        let world = self.world_mut();
        let Some(v) = super::items::entity_of(world, victim) else {
            return;
        };
        let a = attacker.and_then(|a| super::items::entity_of(world, a));
        report_attack(world, v, a, damage);
    }

    /// Drains the enemy AI events (sounds).
    pub fn take_enemy_events(&mut self) -> Vec<EnemyEvent> {
        self.world_mut()
            .get_resource_mut::<EnemyEvents>()
            .map(|mut e| std::mem::take(&mut e.0))
            .unwrap_or_default()
    }
}

/// The active attack's submarine impact multiplier of a character (§9.6),
/// 1 without one.
pub fn impact_multiplier(world: &World, e: Entity) -> f32 {
    world
        .get_resource::<EnemyAis>()
        .and_then(|a| a.0.get(&e))
        .and_then(|en| en.active_attack)
        .map_or(1.0, |(m, _)| m)
}

/// The AI forbids entering a sub (latched, §7.6).
pub fn refuses_entry(world: &World, e: Entity) -> bool {
    world
        .get_resource::<EnemyAis>()
        .and_then(|a| a.0.get(&e))
        .is_some_and(Enemy::latched_to_sub)
}
