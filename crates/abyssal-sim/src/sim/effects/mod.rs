// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Status effects in the simulation: per-instance effect state, target
//! building, conditions, property writes by name, afflictions, the
//! duration and delay lists, and the trigger points of the item loop,
//! containers, fire, characters and afflictions.
//!
//! Rules: `docs/specs/status-effects.md` (§1.2 state, §3.2 call sites, §4
//! targets, §5 pipeline, §6 property writes, §7 afflictions, §8–§9 lists,
//! §10–§11 actions, carried out in `actions`), `docs/specs/conditionals.md` (evaluation over
//! the ECS world). Content parsing lives in
//! `abyssal_content::status_effects`.
//!
//! Design (non-normative notes of the spec, §17): definitions are shared
//! (`Arc<StatusEffectDef>`, compiled once per prefab); the mutable state the
//! original keeps on each effect object lives in [`EffectStates`] keyed by
//! [`StateKey`] (per item instance, per character, or per affliction prefab
//! for the shared affliction objects). Actions whose systems do not exist
//! yet (explosions, item and character spawning, item use, removal,
//! severing, AI, talents, events, sounds and particles) are reported in
//! order as [`EffectHook`]s for the tick.

mod actions;
mod apply;
pub(crate) use apply::{add_item_tag, set_item_tags};
mod env;
pub(crate) mod limbs;
mod lists;
pub(crate) mod props;
pub(crate) mod target;
pub(crate) mod triggers;

#[cfg(test)]
mod tests;

use abyssal_core::collections::{HashMap, HashSet};
use std::sync::Arc;

use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::status_effects::{
    ActionType, EffectLoadContext, ItemEffects, StatusEffectDef, compile_item_effects,
};
use bevy_ecs::prelude::{Component, Entity, IntoScheduleConfigs, Resource, World};
use bevy_ecs::schedule::Schedule;

use crate::EntityId;

pub(crate) use actions::speak as speak_forced_lines;
pub use apply::{
    ApplyArgs, apply_component_effects, apply_effect_list, apply_effect_single, apply_item_effects,
};
pub(crate) use apply::{apply_item_effect, reduce_all_limbs, with_state};
pub(crate) use env::WorldEnv;
pub use props::{PropType, Value};
pub use target::Target;
pub(crate) use target::{
    character_items, component_name, contained_items, container_item, hull_at, item_world_position,
    target_position,
};
pub(crate) use triggers::{
    item_post_components, item_pre_components, on_condition_changed, process_inventory_hooks,
    run_component_on_active,
};

use super::{EntityIndex, EntityOrder, ItemRef, TickCount, TickSet};

/// Identifies one effect object's mutable state (`status-effects.md` §1.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StateKey {
    /// An item-owned effect: index into the prefab's [`ItemEffects`].
    Item(Entity, u32),
    /// A containable rule's effect of a container item: component, list
    /// (0 = main, k + 1 = sub-container k), entry, effect.
    Containable(Entity, u16, u16, u16, u16),
    /// A character's own effect (species file), by index.
    Character(Entity, u32),
    /// An effect of a limb: limb, effect index.
    Limb(Entity, u16, u16),
    /// An affliction prefab's effect, shared by every character: prefab,
    /// effect index (`u16::MAX` = periodic), status effect index.
    Affliction(u32, u16, u16, u16),
    /// Effects run through the API (tests, debug tools).
    External(u64),
    /// An effect of a talent's ability: the ability, effect index.
    Ability(crate::sim::talents::AbilityKey, u16),
}

/// An effect definition and the key of its state.
#[derive(Debug, Clone)]
pub struct EffectRef {
    /// The definition.
    pub def: Arc<StatusEffectDef>,
    /// Its state.
    pub key: StateKey,
}

/// The mutable state of one effect object (§1.2).
#[derive(Debug, Clone)]
pub struct EffectState {
    /// Disabled by one-shot or override reset.
    pub disabled: bool,
    /// Lifetime timer (initialised to `lifetime` on first use).
    pub lifetime: Option<f32>,
    /// Interval timers by entity, in insertion order; `None` until the
    /// first interval write (§5.5).
    pub intervals: Option<Vec<(Entity, f32)>>,
    /// The character blamed (never cleared).
    pub user: Option<EntityId>,
    /// Attack multiplier for the current application.
    pub attack_multiplier: f32,
    /// The limb that executes the effect (attacks of a limb): what the
    /// effect spawns starts there (§10.1).
    pub source_limb: Option<Target>,
    /// The target list the last enqueue filled (delayed entries that follow
    /// their position read it, §9.3).
    pub scratch: Vec<Target>,
}

impl Default for EffectState {
    fn default() -> Self {
        Self {
            disabled: false,
            lifetime: None,
            intervals: None,
            user: None,
            attack_multiplier: 1.0,
            source_limb: None,
            scratch: Vec::new(),
        }
    }
}

/// Effect object states.
#[derive(Resource, Debug, Default)]
pub struct EffectStates(pub HashMap<StateKey, EffectState>);

/// One duration entry (§8.1).
#[derive(Debug, Clone)]
pub struct DurationEntry {
    /// The effect.
    pub effect: EffectRef,
    /// The executing entity.
    pub entity: Option<Entity>,
    /// Copied targets.
    pub targets: Vec<Target>,
    /// Duration (s).
    pub duration: f32,
    /// Remaining time (s).
    pub timer: f32,
    /// The user when the entry was made or reset.
    pub user: Option<EntityId>,
}

/// One delayed entry (§9).
#[derive(Debug, Clone)]
pub struct DelayEntry {
    /// The effect.
    pub effect: EffectRef,
    /// The executing entity.
    pub entity: Option<Entity>,
    /// Stored targets.
    pub targets: Vec<Target>,
    /// Remaining delay (s).
    pub delay: f32,
    /// Stored world position.
    pub position: Option<[f32; 2]>,
    /// The position follows the targets while waiting.
    pub follow: bool,
}

/// The global duration and delay lists (§8, §9).
#[derive(Resource, Debug, Default)]
pub struct EffectLists {
    /// Duration entries.
    pub duration: Vec<DurationEntry>,
    /// Delayed entries.
    pub delayed: Vec<DelayEntry>,
}

/// An action of an effect for a system that does not exist yet.
#[derive(Debug, Clone, PartialEq)]
pub enum HookKind {
    /// `<Explosion>` child `n` at the position (§11.1).
    Explosion(usize),
    /// `<Use>` on the item targets (§11.3), with the core dt.
    Use {
        /// Item targets.
        items: Vec<Target>,
        /// The use-target character or limb.
        use_target: Option<Target>,
        /// Delta time.
        dt: f32,
    },
    /// `<DropItem>` on an item target.
    DropItem(Target),
    /// `<DropContainedItems>` on an item or character target.
    DropContained(Target),
    /// `<Remove>` on an item target (queued removal).
    RemoveItem(Target),
    /// `<RemoveCharacter>` on a character target.
    RemoveCharacter(Target),
    /// `<SeverLimb>` / `<BreakLimb>` on a character or limb target (§11.5).
    SeverLimbs(Target),
    /// `<HideLimb>` on a limb target.
    HideLimb(Target),
    /// `<AITrigger>`s on a character (§11.6).
    AiTriggers(Target),
    /// `<TalentTrigger>`s on a character.
    TalentTriggers(Target),
    /// `<ForceSay>` on a character.
    ForceSay(Target),
    /// Experience, skills, talent refunds, talents and event targets of a
    /// target (authority, §5.3 step 10.8).
    AuthorityActions(Target),
    /// Recipe unlocks (§11.9).
    UnlockRecipes,
    /// Scripted events to trigger with these entity targets (§11.8).
    TriggerEvents(Vec<Target>),
    /// `<SpawnItem>` entry `entry`, `count` times; `target` for the Target
    /// spawn position (§10.1).
    SpawnItem {
        /// Entry index.
        entry: usize,
        /// Count drawn.
        count: i32,
        /// The entity target for `spawnposition="Target"`.
        target: Option<Target>,
    },
    /// `<SpawnCharacter>` entry (§10.2) and the effect's targets.
    SpawnCharacter {
        /// Entry index.
        entry: usize,
        /// The targets (what they carry and suffer can be passed on).
        targets: Vec<Target>,
    },
    /// **[client]** only the sounds: the effect did not run because a
    /// required item is missing (`PlaySoundOnRequiredItemFailure`, the alarm
    /// of a diving suit without a tank).
    Alarm,
    /// **[client]** sounds and particle emitters at the position (§12).
    Presentation {
        /// Play the sound (always in the core apply; first tick of a
        /// duration entry).
        play_sound: bool,
        /// Delta time for the emitters.
        dt: f32,
    },
}

/// One reported action (§10–§12), in application order.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectHook {
    /// The effect.
    pub effect: Arc<StatusEffectDef>,
    /// The effect object's state.
    pub key: StateKey,
    /// The executing entity.
    pub entity: Option<Entity>,
    /// The effect's user.
    pub user: Option<EntityId>,
    /// The limb that executes the effect, if one does.
    pub source_limb: Option<Target>,
    /// The effect position (world px).
    pub position: [f32; 2],
    /// What.
    pub kind: HookKind,
}

/// This tick's hooks (replaced at the next tick).
#[derive(Resource, Debug, Default)]
pub struct EffectHooks {
    /// Tick the events belong to.
    pub tick: u64,
    /// Events in order.
    pub events: Vec<EffectHook>,
}

/// Compiled effects of every item prefab and the per-prefab flags the
/// triggers read.
#[derive(Resource, Debug, Default)]
pub struct EffectLibrary {
    /// By item prefab index; `None` = the prefab has no effects.
    pub items: Vec<Option<Arc<ItemEffects>>>,
    /// Item prefab root attributes are fire-proof (`fireproof`).
    pub fireproof: Vec<bool>,
    /// Item prefabs are waterproof containers (`waterproof`): items inside
    /// stay dry (`status-effects.md` §3.2).
    pub waterproof: Vec<bool>,
    /// Affliction effects compiled for the registry with this address.
    pub afflictions: Option<(usize, Arc<AfflictionEffects>)>,
    /// Character effects and species facts by lower-case species.
    pub characters: HashMap<String, Arc<SpeciesFx>>,
}

/// What effects need of a species.
#[derive(Debug, Default)]
pub struct SpeciesFx {
    /// Species tags (lower-case).
    pub tags: Vec<String>,
    /// Species group.
    pub group: String,
    /// The character file's own `<StatusEffect>`s.
    pub effects: Vec<Arc<StatusEffectDef>>,
}

/// The species group of a species (empty when unknown).
pub(crate) fn species_group(world: &World, species: &str) -> String {
    world
        .get_resource::<EffectLibrary>()
        .and_then(|l| l.characters.get(&species.to_lowercase()))
        .map(|s| s.group.clone())
        .unwrap_or_default()
}

/// Whether a species has a tag.
pub(crate) fn species_has_tag(world: &World, species: &str, tag: &str) -> bool {
    world
        .get_resource::<EffectLibrary>()
        .and_then(|l| l.characters.get(&species.to_lowercase()))
        .is_some_and(|s| s.tags.iter().any(|t| t.eq_ignore_ascii_case(tag)))
}

/// Affliction lookups for effects compiled with a registry.
struct AfflictionContext<'a>(&'a abyssal_content::afflictions::AfflictionPrefabs);

impl EffectLoadContext for AfflictionContext<'_> {
    fn affliction(&self, identifier: &str) -> Option<String> {
        self.0.get(identifier).map(|p| p.identifier.to_lowercase())
    }
    fn affliction_by_name(&self, name: &str) -> Option<String> {
        self.0
            .prefabs
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .map(|p| p.identifier.to_lowercase())
    }
    fn affliction_key_known(&self, key: &str) -> bool {
        self.0.prefabs.iter().any(|p| {
            p.identifier.eq_ignore_ascii_case(key) || p.affliction_type.eq_ignore_ascii_case(key)
        })
    }
    fn item_prefab(&self, _: &str) -> bool {
        true
    }
    fn item_by_name_or_tag(&self, name: &str) -> Option<String> {
        Some(name.to_lowercase())
    }
}

fn compile_all(
    elements: &[abyssal_xml::Element],
    ctx: &dyn EffectLoadContext,
) -> Vec<Arc<StatusEffectDef>> {
    elements
        .iter()
        .map(|el| {
            let (def, issues) =
                abyssal_content::status_effects::parse_status_effect(el, ctx, false);
            for e in issues.errors {
                tracing::debug!("status effect: {e}");
            }
            Arc::new(def)
        })
        .collect()
}

/// A character was spawned: compiles its species' and the afflictions'
/// effects once and runs its OnSpawn effects (`status-effects.md` §3.2).
pub(crate) fn on_character_spawned(
    world: &mut World,
    prefabs: &abyssal_content::characters::CharacterPrefabs,
    prefab: &abyssal_content::characters::CharacterPrefab,
    e: Entity,
) {
    let Some(mut library) = world.get_resource_mut::<EffectLibrary>() else {
        return;
    };
    let reg = prefabs.afflictions.clone();
    let ctx = AfflictionContext(&reg);
    let address = Arc::as_ptr(&reg) as usize;
    if library
        .afflictions
        .as_ref()
        .is_none_or(|(a, _)| *a != address)
    {
        let fx = AfflictionEffects {
            active: reg
                .prefabs
                .iter()
                .map(|p| {
                    p.effects
                        .iter()
                        .map(|eff| compile_all(&eff.status_effects, &ctx))
                        .collect()
                })
                .collect(),
            periodic: reg
                .prefabs
                .iter()
                .map(|p| {
                    p.periodic_effects
                        .iter()
                        .map(|pe| compile_all(&pe.status_effects, &ctx))
                        .collect()
                })
                .collect(),
        };
        library.afflictions = Some((address, Arc::new(fx)));
    }
    let key = prefab.identifier.to_lowercase();
    if let std::collections::hash_map::Entry::Vacant(slot) = library.characters.entry(key) {
        let own: Vec<abyssal_xml::Element> = prefab
            .element
            .children
            .iter()
            .filter(|c| c.is("statuseffect"))
            .cloned()
            .collect();
        slot.insert(Arc::new(SpeciesFx {
            tags: prefab
                .params
                .tags
                .iter()
                .map(|t| t.to_lowercase())
                .collect(),
            group: prefab.params.group.clone(),
            effects: compile_all(&own, &ctx),
        }));
    }
    limbs::compile(world, e);
    triggers::character_action(world, e, ActionType::OnSpawn, 1.0);
}

/// Compiled status effects of every affliction prefab.
#[derive(Debug, Default)]
pub struct AfflictionEffects {
    /// Per prefab: per `<Effect>`: its status effects.
    pub active: Vec<Vec<Vec<Arc<StatusEffectDef>>>>,
    /// Per prefab: per `<PeriodicEffect>`: its status effects.
    pub periodic: Vec<Vec<Vec<Arc<StatusEffectDef>>>>,
}

/// An item's effects and what the triggers remember about it.
#[derive(Component, Debug, Clone)]
pub struct ItemFx {
    /// The prefab's effects.
    pub effects: Arc<ItemEffects>,
    /// Condition > 0 when last seen (OnBroken fires on the crossing).
    pub intact: bool,
}

/// Properties the simulation does not model yet, written by effects and
/// read back (initialised from the prefab element when first read).
#[derive(Resource, Debug, Default)]
pub struct PropBags(pub HashMap<(Target, String), Value>);

/// Client-side interface states that single-player conditionals read
/// (`tutorial-runtime.md` §3.3, §4.5): written by the local HUD every
/// frame through [`crate::Simulation::set_reactor_infographic_visible`]
/// and [`crate::Simulation::set_fabricator_selection`].
#[derive(Resource, Debug, Default)]
pub struct ClientProps {
    /// Reactors whose infographic overlay is shown (`IsInfographicVisible`).
    pub infographic_visible: HashSet<Entity>,
    /// The target item identifier of each fabricator's selected recipe
    /// (`SelectedItemIdentifier`).
    pub fabricator_selection: HashMap<Entity, String>,
}

/// Messages already reported (property errors repeat every tick).
#[derive(Resource, Debug, Default)]
pub struct ReportedErrors(pub HashSet<String>);

/// Stacked speed multipliers written since the last movement update
/// (`status-effects.md` §6.5): (greatest ≥ 1, smallest ≤ 1).
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct SpeedStack {
    /// Greatest value above 1 (1 = none).
    pub greatest: f32,
    /// Smallest value below 1 (1 = none).
    pub smallest: f32,
    /// The multiplier computed at the last movement update.
    pub current: f32,
}

impl Default for SpeedStack {
    fn default() -> Self {
        Self {
            greatest: 1.0,
            smallest: 1.0,
            current: 1.0,
        }
    }
}

impl SpeedStack {
    /// Stacks one written value.
    pub fn push(&mut self, v: f32) {
        if v > 1.0 {
            self.greatest = self.greatest.max(v);
        } else if v < 1.0 {
            self.smallest = self.smallest.min(v);
        }
    }

    /// The movement update: computes the multiplier and resets the stack.
    pub fn resolve(&mut self) -> f32 {
        self.current = (self.greatest - (1.0 - self.smallest)).max(0.0);
        self.greatest = 1.0;
        self.smallest = 1.0;
        self.current
    }
}

/// Item prefab lookups for effects compiled at simulation build;
/// affliction names are resolved when characters exist.
struct PrefabContext<'a>(&'a MapPrefabs);

impl EffectLoadContext for PrefabContext<'_> {
    fn affliction(&self, identifier: &str) -> Option<String> {
        Some(identifier.to_lowercase())
    }
    fn affliction_by_name(&self, name: &str) -> Option<String> {
        Some(name.to_lowercase())
    }
    fn affliction_key_known(&self, _: &str) -> bool {
        true
    }
    fn item_prefab(&self, identifier: &str) -> bool {
        self.0.item(identifier).is_some()
    }
    fn item_by_name_or_tag(&self, name: &str) -> Option<String> {
        self.0
            .items
            .iter()
            .find(|p| {
                p.name.eq_ignore_ascii_case(name)
                    || p.tags.iter().any(|t| t.eq_ignore_ascii_case(name))
            })
            .map(|p| p.identifier.to_lowercase())
    }
}

/// Compiles the item prefabs' effects, gives every item with effects its
/// [`ItemFx`] and inserts the resources. Runs after the inventories exist.
pub fn build(world: &mut World, prefabs: &MapPrefabs) {
    let ctx = PrefabContext(prefabs);
    let mut library = EffectLibrary::default();
    let mut errors = 0usize;
    for p in &prefabs.items {
        let (fx, issues) = compile_item_effects(p, &ctx);
        if !issues.errors.is_empty() {
            errors += issues.errors.len();
            for e in &issues.errors {
                tracing::debug!("status effects of item \"{}\": {e}", p.identifier);
            }
        }
        library.items.push((!fx.is_empty()).then(|| Arc::new(fx)));
        library.fireproof.push(p.fireproof);
        library.waterproof.push(p.inventory.waterproof);
    }
    if errors > 0 {
        tracing::warn!("{errors} status effect load errors in item prefabs (see debug log)");
    }
    let items = world.resource::<EntityOrder>().items.clone();
    for e in items {
        let Some(prefab) = world.get::<ItemRef>(e).map(|r| r.prefab) else {
            continue;
        };
        let Some(Some(fx)) = library.items.get(prefab) else {
            continue;
        };
        let intact = world
            .get::<super::ItemCondition>(e)
            .is_none_or(|c| c.value > 0.0);
        world.entity_mut(e).insert(ItemFx {
            effects: fx.clone(),
            intact,
        });
    }
    world.insert_resource(library);
    world.insert_resource(EffectStates::default());
    world.insert_resource(EffectLists::default());
    world.insert_resource(EffectHooks::default());
    world.insert_resource(PropBags::default());
    world.insert_resource(super::presentation::HiddenFaces::default());
    world.insert_resource(ClientProps::default());
    world.insert_resource(ReportedErrors::default());
    world.insert_resource(target::HullRects(super::signals::logic::hull_rects(world)));
    world.insert_resource(props::PrefabAttributes {
        items: prefabs.items.iter().map(|p| p.attributes.clone()).collect(),
        components: prefabs
            .items
            .iter()
            .map(|p| {
                p.components
                    .iter()
                    .map(|c| c.element.attributes.clone())
                    .collect()
            })
            .collect(),
    });
    world.insert_resource(target::ComponentNames(
        prefabs
            .items
            .iter()
            .map(|p| p.components.iter().map(|c| c.name.clone()).collect())
            .collect(),
    ));
    // OnSpawn at the end of every item's initialisation (§3.2), loaded
    // items included, in item list order.
    let items = world.resource::<EntityOrder>().items.clone();
    for e in items {
        if world
            .get::<ItemFx>(e)
            .is_some_and(|f| f.effects.mask.contains(ActionType::OnSpawn))
        {
            apply_item_effects(world, e, ActionType::OnSpawn, &ApplyArgs::new(1.0));
        }
    }
}

/// Registers the effect systems: the delay and duration lists in
/// [`TickSet::StatusEffects`], OnFire for items after the hulls published
/// their fire areas, character and affliction effects after the character
/// pass, and the speed multiplier stack before the movement update.
pub fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems((
        (
            super::lights::recover_vision,
            super::presentation::recover,
            triggers::character_effects,
            lists::process_lists,
        )
            .chain()
            .in_set(TickSet::StatusEffects),
        triggers::fire_effects.in_set(TickSet::Structures),
        (triggers::container_events, triggers::resolve_speed_stacks)
            .chain()
            .in_set(TickSet::SpawnQueue),
        triggers::late_health_events.in_set(TickSet::Deferred),
        limbs::tick
            .in_set(TickSet::Animation)
            .after(crate::sim::characters::ragdolls),
        clear_hooks.in_set(TickSet::NetworkApply),
    ));
}

/// A new tick starts with no hooks; hooks of the map load (OnSpawn) stay
/// visible through the first tick.
fn clear_hooks(world: &mut World) {
    let tick = world.get_resource::<TickCount>().map_or(0, |t| t.0);
    if let Some(mut hooks) = world.get_resource_mut::<EffectHooks>()
        && hooks.tick != tick
    {
        hooks.tick = tick;
        hooks.events.clear();
    }
}

/// Number of prefab components of an item.
pub(crate) fn component_count(world: &World, item: Entity) -> usize {
    target::component_count(world, item)
}

/// Connection effects (`signals.md` §5.2 step 6, §7 step 3): every effect
/// of the connection is applied as OnUse on the item with the fixed step;
/// the sender side skips them all while the item is broken.
pub(crate) fn connection_effects(
    world: &mut World,
    item: usize,
    conn: super::power::ConnId,
    sender: bool,
) {
    let (e, name) = {
        let Some(net) = world.get_resource::<super::power::PowerNet>() else {
            return;
        };
        let (Some(i), Some(c)) = (
            net.items().get(item),
            net.connections().get(conn.0 as usize),
        ) else {
            return;
        };
        // Asked at both ends of every signal; hardly any item has some.
        let none = world.get::<ItemFx>(i.entity).is_none_or(|f| {
            let mut components = f.effects.components.iter();
            components.all(|c| c.connections.is_empty())
        });
        if none {
            return;
        }
        (i.entity, c.name.to_lowercase())
    };
    let Some(fx) = world.get::<ItemFx>(e).map(|f| f.effects.clone()) else {
        return;
    };
    let list: Vec<u32> = fx
        .components
        .iter()
        .flat_map(|c| c.connections.iter())
        .filter(|(n, _)| *n == name)
        .flat_map(|(_, l)| l.iter().copied())
        .collect();
    if list.is_empty() {
        return;
    }
    if sender
        && world
            .get::<super::ItemCondition>(e)
            .is_some_and(|c| c.value <= 0.0)
    {
        return;
    }
    let step = super::clock::STEP as f32;
    for i in list {
        let eff = EffectRef {
            def: fx.effects[i as usize].clone(),
            key: StateKey::Item(e, i),
        };
        apply_item_effect(
            world,
            e,
            &eff,
            ActionType::OnUse,
            &ApplyArgs::new(step),
            true,
        );
    }
}

/// Clears the lists at round start/end (§8.3).
pub fn clear_lists(world: &mut World) {
    if let Some(mut l) = world.get_resource_mut::<EffectLists>() {
        l.duration.clear();
        l.delayed.clear();
    }
}

/// Pushes a hook for this tick.
pub(crate) fn push_hook(world: &mut World, hook: EffectHook) {
    let tick = world.get_resource::<TickCount>().map_or(0, |t| t.0);
    if let Some(mut hooks) = world.get_resource_mut::<EffectHooks>() {
        if hooks.tick != tick {
            hooks.tick = tick;
            hooks.events.clear();
        }
        hooks.events.push(hook);
    }
}

/// Sets the user of one effect object's state (attack and explosion
/// effects compiled outside the item library).
pub(crate) fn set_state_user(world: &mut World, key: StateKey, user: Option<EntityId>) {
    if user.is_some() {
        with_state(world, key, |s| s.user = user);
    }
}

/// Every effect of every component of an item gets `user` (spawned items,
/// `status-effects.md` §10.1; thrown items, `handheld-weapons.md` §5.3).
pub(crate) fn set_item_user(world: &mut World, item: Entity, user: EntityId) {
    let Some(fx) = world.get::<ItemFx>(item).map(|f| f.effects.clone()) else {
        return;
    };
    for i in 0..fx.effects.len() {
        with_state(world, StateKey::Item(item, i as u32), |s| {
            s.user = Some(user)
        });
    }
}

/// Reports an error once (logged, never fatal).
pub(crate) fn report(world: &mut World, message: String) {
    if let Some(mut r) = world.get_resource_mut::<ReportedErrors>()
        && r.0.insert(message.clone())
    {
        tracing::warn!("status effect: {message}");
    }
}

impl super::Simulation {
    /// This tick's effect hooks (explosions, spawns, item use, sounds, …).
    pub fn effect_hooks(&self) -> &[EffectHook] {
        self.world
            .get_resource::<EffectHooks>()
            .map_or(&[], |h| h.events.as_slice())
    }

    /// The duration and delay lists.
    pub fn effect_lists(&self) -> Option<&EffectLists> {
        self.world.get_resource::<EffectLists>()
    }

    /// Applies one item's effects of `action` through the item entry point
    /// (§4.1, the merged component lists), e.g. OnUse from a tool. Returns
    /// false for unknown items.
    pub fn apply_item_effects(&mut self, item: EntityId, action: ActionType, dt: f32) -> bool {
        let Some(e) = self.world.resource::<EntityIndex>().get(item) else {
            return false;
        };
        apply_item_effects(&mut self.world, e, action, &ApplyArgs::new(dt));
        true
    }

    /// A switch property that effects write on some component of an item is
    /// on (`DisableControls`).
    pub fn component_flag(&self, item: EntityId, name: &str) -> bool {
        let Some(e) = self.world.resource::<EntityIndex>().get(item) else {
            return false;
        };
        self.world.get_resource::<PropBags>().is_some_and(|b| {
            (0..component_count(&self.world, e) as u16).any(|k| {
                let key = (Target::Component(e, k), name.to_owned());
                b.0.get(&key) == Some(&Value::Bool(true))
            })
        })
    }

    /// Reads a property of a target by its original name (lower-case), as
    /// effects and conditionals see it.
    pub fn effect_property(&self, target: Target, name: &str) -> Option<Value> {
        props::read(&self.world, target, &name.to_lowercase())
    }
}
