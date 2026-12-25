// Copyright (C) 2026 Nikolai and the Abyssal contributors (see AUTHORS.md)
// SPDX-License-Identifier: GPL-3.0-or-later WITH LicenseRef-abyssal-steamworks-exception

//! Talents of characters: the instances on a body, unlocking, resetting,
//! and the stores the abilities write to.
//!
//! Rules: docs/specs/talents/ (§ numbers in the modules name its parts);
//! design: ADR 0028. The game's systems raise triggers through [`hooks`];
//! [`run`] runs ability groups, [`conditions`] and [`abilities`] are the
//! catalogue, [`item_stats`] the stats of items.
//!
//! What a character keeps (unlocked talents, permanent stats) is in its
//! [`Info`]; [`TalentBody`] is built anew for every body.

mod abilities;
mod conditions;
pub mod hooks;
pub mod item_stats;
mod run;

use abyssal_core::collections::HashMap;
use std::sync::Arc;

use abyssal_content::afflictions::AfflictionPrefabs;
use abyssal_content::jobs::Team;
use abyssal_content::prefabs::MapPrefabs;
use abyssal_content::status_effects::{EffectLoadContext, StatusEffectDef};
use abyssal_content::talents::program::{AbilityKind, TalentProgram, Trigger};
use abyssal_content::talents::stats::{StatChange, StatType};
use abyssal_content::talents::{TalentContent, TalentPrefab, TalentTree};
use bevy_ecs::prelude::{Component, Entity, IntoScheduleConfigs, Resource, World};
use bevy_ecs::schedule::Schedule;

use crate::EntityId;
use crate::sim::ai::hulls::friendly;
use crate::sim::campaign::CampaignEvent;
use crate::sim::characters::Character;
use crate::sim::characters::health::{
    AfflictionRegistry, AttackAffliction, Healths, RolledHit, with_healths,
};
use crate::sim::info::{Crew, Info, InfoEvent, InfoEvents, team_of};
use crate::sim::supplies::{SupplyLevel, SupplyMode};
use crate::sim::weapons::WeaponLibrary;
use crate::sim::{EntityIndex, EntityOrder, GameId, Simulation, TickSet};

pub use hooks::{
    AbilityHooks, AbilityObject, AttackData, HitResult, LocationFacts, MissionFacts, SkillGain,
    preview, raise, raise_for_crew, raise_for_session, raise_for_session_once, raise_plain, wanted,
};

/// What an ability remembers. Each kind uses its own part.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct AbilityState {
    /// The conditions held last time (state abilities).
    on: bool,
    /// The stat value given last.
    value: f32,
    /// Items it has seen.
    items: Vec<Entity>,
    /// The skill seen last.
    skill: String,
    /// Afflictions its list has besides its own (§A.26).
    grown: Vec<AttackAffliction>,
    /// Its status effects are being applied.
    busy: bool,
}

/// What a group remembers.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct GroupState {
    triggered: i32,
    /// Time since the last run.
    timer: f32,
    /// How long the conditions have held.
    delay: f32,
    main: Vec<AbilityState>,
    fallback: Vec<AbilityState>,
}

/// One talent on a body.
#[derive(Debug, Clone)]
pub(crate) struct Instance {
    prefab: Arc<TalentPrefab>,
    program: Arc<TalentProgram>,
    serial: u32,
    groups: Vec<GroupState>,
}

/// The talents that act on a body.
#[derive(Component, Debug, Clone, Default)]
pub struct TalentBody {
    pub(crate) instances: Vec<Instance>,
    /// The triggers some instance waits for.
    pub(crate) triggers: u64,
    /// Some instance has a group that runs by time.
    pub(crate) intervals: bool,
    /// It lay as a ragdoll by its own will in the last tick.
    pub(crate) ragdolled: bool,
}

/// Identifiers a character's body was looted under (A.24).
#[derive(Component, Debug, Clone, Default)]
pub(crate) struct Looted(Vec<String>);

/// One ability of one instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AbilityKey {
    owner: Entity,
    serial: u32,
    group: u16,
    fallback: bool,
    index: u16,
}

/// What talents need to know of an item prefab.
#[derive(Debug, Clone, Default)]
pub(crate) struct ItemFacts {
    pub categories: u32,
    /// It can be held or worn.
    pub portable: bool,
}

/// Programs read so far and facts of the item prefabs.
#[derive(Resource, Debug, Default)]
pub(crate) struct TalentLibrary {
    programs: HashMap<String, Arc<TalentProgram>>,
    pub items: Vec<ItemFacts>,
    upgrades: Vec<String>,
    upgrade_categories: Vec<String>,
    next_serial: u32,
}

/// Somebody who died in the round (C.41).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Casualty {
    /// Team.
    pub team: Team,
    /// Job identifier.
    pub job: Option<String>,
}

/// What talents need to know of the round and the campaign.
#[derive(Resource, Debug, Default, Clone)]
pub struct RoundTalents {
    /// The round is ending: items are given at once.
    pub ending: bool,
    /// Who died.
    pub casualties: Vec<Casualty>,
    /// The current location's name identifier and number.
    pub location: Option<(String, usize)>,
    /// Recipes the campaign has unlocked for everybody.
    pub recipes: Vec<String>,
    /// The crew's submarine.
    pub main_sub: Option<usize>,
    /// How containers are filled in this round (A.50).
    pub supplies: Option<(SupplyMode, SupplyLevel)>,
}

/// What a talent asks of the campaign.
#[derive(Debug, Clone, PartialEq)]
pub enum TalentRequest {
    /// Money for the crew.
    Money {
        /// Who earned it (the message appears there).
        character: EntityId,
        /// How much.
        amount: i32,
    },
    /// Money for every mission since the last death.
    Insurance {
        /// The insured.
        character: EntityId,
        /// Money per mission.
        per_mission: i32,
    },
    /// Standing with a faction.
    Reputation {
        /// The faction.
        faction: String,
        /// The change.
        amount: f32,
    },
    /// A whole number in the campaign's metadata.
    Metadata {
        /// Key.
        key: String,
        /// Value.
        value: i32,
    },
    /// The crew learned to make an item.
    Recipe {
        /// Item identifier.
        item: String,
    },
    /// Levels of a submarine upgrade.
    Upgrade {
        /// Upgrade module.
        prefab: String,
        /// Category.
        category: String,
        /// Levels.
        level: i32,
    },
}

/// Fills the resources from the item prefabs.
pub fn build(world: &mut World, records: &crate::World, prefabs: &MapPrefabs) {
    for record in records.submarines.iter().flat_map(|s| &s.entities) {
        if let crate::EntityKind::Item(i) = &record.kind
            && let Some(el) = &i.item_stats
            && let Some(e) = world.resource::<EntityIndex>().get(record.id)
        {
            let saved = item_stats::read(el);
            world.entity_mut(e).insert(saved);
            item_stats::hand_over(world, e);
        }
    }
    let items = prefabs
        .items
        .iter()
        .map(|p| ItemFacts {
            categories: p.categories,
            portable: p.components.iter().any(|c| {
                let n = c.name.to_ascii_lowercase();
                n == "holdable" || n == "wearable" || HOLDABLE_KINDS.contains(&n.as_str())
            }),
        })
        .collect();
    world.insert_resource(TalentLibrary {
        items,
        upgrades: prefabs
            .upgrades
            .modules
            .iter()
            .map(|m| m.identifier.clone())
            .collect(),
        upgrade_categories: prefabs
            .upgrades
            .categories
            .iter()
            .map(|c| c.identifier.clone())
            .collect(),
        ..TalentLibrary::default()
    });
    world.insert_resource(AbilityHooks::default());
    world.insert_resource(RoundTalents::default());
}

/// Components that are holdables too.
const HOLDABLE_KINDS: [&str; 3] = ["meleeweapon", "throwable", "idcard"];

/// Interval groups run before the characters' own update.
pub fn add_systems(schedule: &mut Schedule) {
    schedule.add_systems(
        run::update_intervals
            .in_set(TickSet::Characters)
            .before(crate::sim::interaction::before_characters),
    );
}

/// Names a program may use.
struct LoadContext<'a> {
    afflictions: Option<&'a AfflictionPrefabs>,
    items: Option<&'a WeaponLibrary>,
}

impl EffectLoadContext for LoadContext<'_> {
    fn affliction(&self, identifier: &str) -> Option<String> {
        match self.afflictions {
            Some(a) => a.get(identifier).map(|p| p.identifier.to_lowercase()),
            None => Some(identifier.to_lowercase()),
        }
    }
    fn affliction_by_name(&self, name: &str) -> Option<String> {
        self.afflictions?
            .prefabs
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(name))
            .map(|p| p.identifier.to_lowercase())
    }
    fn affliction_key_known(&self, key: &str) -> bool {
        self.afflictions
            .is_none_or(|a| a.prefabs.iter().any(|p| p.matches(key)))
    }
    fn item_prefab(&self, identifier: &str) -> bool {
        self.items
            .is_none_or(|l| l.by_identifier.contains_key(&identifier.to_lowercase()))
    }
    fn item_by_name_or_tag(&self, name: &str) -> Option<String> {
        self.items?
            .facts
            .iter()
            .find(|f| f.tags.iter().any(|t| t.eq_ignore_ascii_case(name)))
            .map(|f| f.identifier.to_lowercase())
    }
}

pub(crate) fn content(world: &World) -> Option<Arc<TalentContent>> {
    world
        .get_resource::<Crew>()
        .map(|c| Arc::clone(&c.content.talents))
}

/// Reports a talent's error or warning, each text once.
pub(crate) fn complain(world: &mut World, error: bool, text: &str) {
    let mut seen = world.get_resource_or_insert_with(crate::sim::effects::ReportedErrors::default);
    if seen.0.insert(text.to_owned()) {
        if error {
            tracing::error!("{text}");
        } else {
            tracing::warn!("{text}");
        }
    }
}

/// The program of a talent, read when the first character gets it.
fn program(world: &mut World, prefab: &TalentPrefab) -> Arc<TalentProgram> {
    let known = world
        .get_resource::<TalentLibrary>()
        .and_then(|l| l.programs.get(&prefab.identifier).cloned());
    let program = known.unwrap_or_else(|| {
        let ctx = LoadContext {
            afflictions: world.get_resource::<AfflictionRegistry>().map(|r| &*r.0),
            items: world.get_resource::<WeaponLibrary>(),
        };
        let mut p = TalentProgram::read(&prefab.identifier, &prefab.element, &ctx);
        let mut library = world.get_resource_or_insert_with(TalentLibrary::default);
        check_upgrades(&library, prefab, &mut p);
        let p = Arc::new(p);
        library
            .programs
            .insert(prefab.identifier.clone(), Arc::clone(&p));
        p
    });
    for e in &program.errors {
        complain(world, true, e);
    }
    for w in &program.warnings {
        complain(world, false, w);
    }
    program
}

fn check_upgrades(library: &TalentLibrary, prefab: &TalentPrefab, p: &mut TalentProgram) {
    let known = |list: &[String], id: &str| list.iter().any(|x| x.eq_ignore_ascii_case(id));
    let all = p
        .groups
        .iter()
        .flat_map(|g| g.main.iter().chain(&g.fallback));
    let mut errors = Vec::new();
    for a in all {
        if let AbilityKind::UpgradeSubmarine {
            prefab: module,
            category,
            ..
        } = &a.kind
        {
            for (list, id) in [
                (&library.upgrades, module),
                (&library.upgrade_categories, category),
            ] {
                if !known(list, id) {
                    errors.push(format!(
                        "talent \"{}\": no submarine upgrade or category is called \"{id}\"",
                        prefab.identifier
                    ));
                }
            }
        }
    }
    p.errors.extend(errors);
}

/// The living characters with an info on a character's side (README
/// "Friendly crew"), in list order, itself included.
pub fn friendly_crew(world: &World, of: Entity) -> Vec<Entity> {
    let team = team_of(world, of);
    let order = world.get_resource::<EntityOrder>();
    order
        .map(|o| o.characters.as_slice())
        .unwrap_or_default()
        .iter()
        .copied()
        .filter(|&c| {
            world.get::<Info>(c).is_some()
                && world
                    .get::<Character>(c)
                    .is_some_and(|x| x.alive && !x.removed)
                && !is_pet(world, c)
                && (c == of || (team_of(world, c) == team && friendly(world, of, c)))
        })
        .collect()
}

/// The crew of the session, in crew list order.
pub fn session_crew(world: &World) -> Vec<Entity> {
    let (Some(crew), Some(index)) = (
        world.get_resource::<crate::sim::crew::CrewState>(),
        world.get_resource::<EntityIndex>(),
    ) else {
        return Vec::new();
    };
    crew.members
        .iter()
        .filter_map(|id| index.get(*id))
        .collect()
}

pub(crate) fn is_pet(world: &World, e: Entity) -> bool {
    world
        .get::<crate::sim::ai::enemy::Creature>(e)
        .is_some_and(|c| c.pet)
}

pub(crate) fn gid(world: &World, e: Entity) -> Option<EntityId> {
    world.get::<GameId>(e).map(|g| g.0)
}

/// Whether a character has unlocked a talent (§7.3).
pub fn has_talent(world: &World, e: Entity, talent: &str) -> bool {
    world
        .get::<Info>(e)
        .is_some_and(|i| i.0.talents.unlocked.contains(talent))
}

/// Gives a talent (`02` §7.1). `first`: it is unlocked now; false: it comes
/// back with a new body. False when there is nothing to give.
pub fn give(world: &mut World, e: Entity, talent: &str, first: bool) -> bool {
    let Some(prefab) = content(world).and_then(|c| c.talent(talent).cloned()) else {
        tracing::warn!("there is no talent \"{talent}\"");
        return false;
    };
    let Some(mut info) = world.get_mut::<Info>(e) else {
        return false;
    };
    info.0.talents.unlocked.insert(&prefab.identifier);
    if world.get::<TalentBody>(e).is_none() {
        world.entity_mut(e).insert(TalentBody::default());
    }
    let there = world.get::<TalentBody>(e).is_some_and(|b| {
        b.instances
            .iter()
            .any(|i| i.prefab.identifier.eq_ignore_ascii_case(&prefab.identifier))
    });
    if there {
        return false;
    }
    let program = program(world, &prefab);
    let serial = {
        let mut l = world.get_resource_or_insert_with(TalentLibrary::default);
        l.next_serial = l.next_serial.wrapping_add(1);
        l.next_serial
    };
    let groups = program
        .groups
        .iter()
        .map(|g| GroupState {
            main: vec![AbilityState::default(); g.main.len()],
            fallback: vec![AbilityState::default(); g.fallback.len()],
            ..GroupState::default()
        })
        .collect();
    let instance = Instance {
        prefab: Arc::clone(&prefab),
        program,
        serial,
        groups,
    };
    if let Some(mut b) = world.get_mut::<TalentBody>(e) {
        b.instances.push(instance);
    }
    listen(world, e);
    run::activate(world, e, serial, first);
    if first
        && !prefab.hidden_extra
        && let Some(character) = gid(world, e)
        && let Some(mut events) = world.get_resource_mut::<InfoEvents>()
    {
        events.0.push(InfoEvent::TalentUnlocked {
            character,
            talent: prefab.identifier.clone(),
        });
    }
    true
}

/// Notes what the instances of a body wait for.
fn listen(world: &mut World, e: Entity) {
    let Some(mut b) = world.get_mut::<TalentBody>(e) else {
        return;
    };
    let triggers = b.instances.iter().fold(0, |a, i| a | i.program.triggers());
    let intervals = b.instances.iter().any(|i| {
        i.program.groups.iter().any(|g| {
            matches!(
                g.start,
                abyssal_content::talents::program::GroupStart::Interval { .. }
            )
        })
    });
    b.triggers = triggers;
    b.intervals = intervals;
    let mut hooks = world.get_resource_or_insert_with(AbilityHooks::default);
    hooks.triggers |= triggers;
    hooks.intervals |= intervals;
}

/// Brings the unlocked talents back with a new body (`02` §9.2); those that
/// no longer exist are forgotten.
pub fn load(world: &mut World, e: Entity) {
    let Some(info) = world.get::<Info>(e) else {
        return;
    };
    let name = info.0.display_name().to_owned();
    let talents: Vec<String> = info.0.talents.unlocked.iter().map(str::to_owned).collect();
    sync_saved_stats(world, e);
    let gone: Vec<String> = talents
        .into_iter()
        .filter(|t| !give(world, e, t, false))
        .collect();
    if gone.is_empty() {
        return;
    }
    if let Some(mut info) = world.get_mut::<Info>(e) {
        for t in gone {
            tracing::warn!("{name} had the talent \"{t}\", which does not exist");
            info.0.talents.unlocked.remove(&t);
        }
    }
}

/// Resets a character's talents (`01` §6): a refund point is spent, talents
/// and permanent stats go, experience for the resets before. False without
/// a refund point.
pub fn reset(world: &mut World, e: Entity) -> bool {
    let tree = tree_of(world, e);
    let Some(mut info) = world.get_mut::<Info>(e) else {
        return false;
    };
    let Some(reset) = info.0.talents.reset(tree.as_deref()) else {
        return false;
    };
    info.0.reduce_experience(reset.reduction);
    if let Some(mut b) = world.get_mut::<TalentBody>(e) {
        *b = TalentBody::default();
    }
    with_healths(world, &[e], |hc, _, _, _, _| {
        hc.health.stats.clear();
        hc.health.saved_stats.clear();
        hc.health.flags.clear();
        hc.health.ability_resistances.clear();
        hc.health.remove_type(hc.reg, "talentbuff", hc.out);
    });
    for t in &reset.keep {
        give(world, e, t, true);
    }
    true
}

/// The talent tree of a character's job.
pub fn tree_of(world: &World, e: Entity) -> Option<Arc<TalentTree>> {
    let job = world.get::<Info>(e)?.0.job.as_ref()?;
    content(world)?.tree(job.identifier()).cloned()
}

fn with_health(
    world: &mut World,
    e: Entity,
    f: impl FnOnce(&mut crate::sim::characters::health::CharacterHealth),
) {
    if let Some(id) = gid(world, e)
        && let Some(mut h) = world.get_resource_mut::<Healths>()
        && let Some(h) = h.0.get_mut(&id)
    {
        f(h);
    }
}

/// A stat of a character with an info from its health container alone, for
/// places that ask every tick (what it wears is a tick old there).
pub(crate) fn health_stat(world: &World, e: Entity, stat: StatType) -> f32 {
    let health = || {
        world.get::<Info>(e)?;
        let h = world.get_resource::<Healths>()?.0.get(&gid(world, e)?)?;
        let reg = world.get_resource::<AfflictionRegistry>()?;
        Some(h.stat(&reg.0, stat.key()))
    };
    health().unwrap_or(0.0)
}

/// Adds to a temporary stat (§1).
pub(crate) fn change_stat(world: &mut World, e: Entity, stat: StatType, value: f32) {
    with_health(world, e, |h| {
        match h.stats.iter_mut().find(|(k, _)| k == stat.key()) {
            Some((_, v)) => *v += value,
            None => h.stats.push((stat.key().to_owned(), value)),
        }
    });
}

/// Hands the permanent stats of the info to the health container, which
/// sums the stats of a character.
pub(crate) fn sync_saved_stats(world: &mut World, e: Entity) {
    let Some(info) = world.get::<Info>(e) else {
        return;
    };
    let mut sums: Vec<(String, f32)> = Vec::new();
    for (t, s) in info.0.talents.saved.iter() {
        match sums.iter_mut().find(|(k, _)| k == t.key()) {
            Some((_, v)) => *v += s.value,
            None => sums.push((t.key().to_owned(), s.value)),
        }
    }
    with_health(world, e, |h| h.saved_stats = sums);
}

/// Changes a permanent stat (§2.3).
pub fn change_saved_stat(
    world: &mut World,
    e: Entity,
    stat: StatType,
    identifier: &str,
    change: StatChange,
) {
    let Some(mut info) = world.get_mut::<Info>(e) else {
        return;
    };
    if info.0.talents.saved.change(stat, identifier, change) {
        sync_saved_stats(world, e);
    }
}

/// A permanent stat of a character for an identifier (§2.2).
pub fn saved_stat(world: &World, e: Entity, stat: StatType, identifier: &str) -> f32 {
    world
        .get::<Info>(e)
        .map_or(0.0, |i| i.0.talents.saved.matching(stat, identifier))
}

/// Whether a character may make an item that needs a recipe (§6).
pub fn has_recipe(world: &World, e: Entity, item: &str) -> bool {
    let known = |list: &[String]| list.iter().any(|r| r.eq_ignore_ascii_case(item));
    let crew = team_of(world, e) == Team::Team1;
    (crew
        && world
            .get_resource::<RoundTalents>()
            .is_some_and(|r| known(&r.recipes)))
        || world
            .get::<TalentBody>(e)
            .is_some_and(|b| b.instances.iter().any(|i| known(&i.program.recipes)))
}

/// Whom a character ordered last, and before that.
#[derive(Component, Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LastOrdered {
    /// The last one.
    pub last: Option<Entity>,
    /// The one before.
    pub before: Option<Entity>,
}

/// A new order was given (`03` §5 `OnGiveOrder`).
pub(crate) fn order_given(world: &mut World, giver: Option<EntityId>, to: Entity) {
    let Some(giver) = giver.and_then(|g| world.resource::<EntityIndex>().get(g)) else {
        return;
    };
    let mut o = AbilityObject::character(to);
    raise(world, giver, Trigger::OnGiveOrder, &mut o);
    let old = world.get::<LastOrdered>(giver).copied().unwrap_or_default();
    if old.last != Some(to) {
        world.entity_mut(giver).insert(LastOrdered {
            last: Some(to),
            before: old.last,
        });
    }
}

/// The attacker's and the victim's talents change a hit before it is made
/// (`03` §5 `OnAttack`, `OnAttacked`), then the attacker's stats do.
pub(crate) fn begin_attack(
    world: &mut World,
    attack: &crate::sim::weapons::CompiledAttack,
    source: Option<Entity>,
    attacker: Option<Entity>,
    target: Entity,
) -> AttackData {
    let source = source.filter(|&s| world.get::<crate::sim::ItemRef>(s).is_some());
    let Some(attacker) = attacker else {
        return AttackData::new(true, source, None);
    };
    let mut data = AttackData::new(true, source, Some(attacker));
    if wanted(world, Trigger::OnAttack) || wanted(world, Trigger::OnAttacked) {
        let reg = world.get_resource::<AfflictionRegistry>();
        let buffs = attack.def.afflictions.iter().all(|a| {
            reg.and_then(|r| r.0.get(&a.identifier))
                .is_some_and(|p| p.is_buff)
        });
        data.harmful = attack.def.stun > 0.0 || !buffs;
        let mut o = AbilityObject {
            attack: Some(data),
            ..AbilityObject::character(target)
        };
        raise(world, attacker, Trigger::OnAttack, &mut o);
        raise(world, target, Trigger::OnAttacked, &mut o);
        data = match o.attack {
            Some(a) => a,
            None => AttackData::new(true, source, Some(attacker)),
        };
    }
    let stat = |s: StatType| crate::sim::info::stat_value(world, attacker, s.key());
    let mut factor = 1.0 + stat(StatType::AttackMultiplier);
    if team_of(world, attacker) == team_of(world, target) {
        factor *= 1.0 + stat(StatType::TeamAttackMultiplier);
    }
    data.multiplier *= factor;
    data
}

/// The talents of both sides see what a hit did (`03` §5
/// `OnAttackResult`, `OnAttackedResult`).
pub(crate) fn end_attack(
    world: &mut World,
    attacker: Option<Entity>,
    target: Entity,
    admitted: &[(usize, f32)],
) {
    let Some(attacker) = attacker else { return };
    let triggers = [Trigger::OnAttackResult, Trigger::OnAttackedResult];
    if !triggers.iter().any(|t| wanted(world, *t)) {
        return;
    }
    let names = world
        .get_resource::<AfflictionRegistry>()
        .map(|r| {
            admitted
                .iter()
                .filter_map(|(i, _)| r.0.prefabs.get(*i))
                .map(|p| p.identifier.clone())
                .collect()
        })
        .unwrap_or_default();
    let mut o = AbilityObject {
        result: Some(HitResult {
            target: Some(target),
            afflictions: names,
        }),
        ..AbilityObject::default()
    };
    raise(world, attacker, Trigger::OnAttackResult, &mut o);
    raise(world, target, Trigger::OnAttackedResult, &mut o);
}

/// A character's attack damaged a submarine: every character's talents may
/// answer (`03` §5 `AfterSubmarineAttacked`).
pub(crate) fn submarine_attacked(world: &mut World, wall: Entity, attacker: Entity) {
    if !wanted(world, Trigger::AfterSubmarineAttacked) {
        return;
    }
    let mut o = AbilityObject {
        submarine: world.get::<crate::sim::SubIndex>(wall).map(|s| s.0),
        ..AbilityObject::character(attacker)
    };
    let all = world.resource::<EntityOrder>().characters.clone();
    for c in all {
        raise(world, c, Trigger::AfterSubmarineAttacked, &mut o);
    }
}

/// Whether an attacker's talents may change the afflictions of its hits.
pub(crate) fn change_damage_of(world: &World, attacker: Option<EntityId>) -> bool {
    wanted(world, Trigger::OnAddDamageAffliction)
        && attacker
            .and_then(|a| world.get_resource::<EntityIndex>()?.get(a))
            .and_then(|a| world.get::<TalentBody>(a))
            .is_some_and(|b| b.triggers & Trigger::OnAddDamageAffliction.bit() != 0)
}

/// Lets the attacker's talents change the afflictions of a rolled hit.
pub(crate) fn change_damage(
    world: &mut World,
    attacker: Option<EntityId>,
    target: Entity,
    rolled: &mut RolledHit,
) {
    let Some(attacker) = attacker.and_then(|a| world.resource::<EntityIndex>().get(a)) else {
        return;
    };
    for (a, _) in &mut rolled.afflictions {
        let mut o = AbilityObject {
            character: Some(target),
            affliction: Some(a.clone()),
            ..AbilityObject::default()
        };
        raise(world, attacker, Trigger::OnAddDamageAffliction, &mut o);
        if let Some(changed) = o.affliction {
            *a = changed;
        }
    }
}

/// `<TalentTrigger>`s of a status effect on a character.
pub(crate) fn effect_triggers(world: &mut World, c: Entity, triggers: &[String]) {
    for t in triggers {
        let mut o = AbilityObject {
            effect: Some(t.clone()),
            ..AbilityObject::default()
        };
        raise(world, c, Trigger::OnStatusEffectIdentifier, &mut o);
    }
}

/// What a status effect gives to a character: experience, a refund point,
/// talents (`status-effects.md` §11.6).
pub(crate) fn effect_gifts(world: &mut World, c: Entity, def: &StatusEffectDef) {
    for amount in &def.give_experience {
        crate::sim::info::give_experience(world, c, *amount);
    }
    if def.refund_talents > 0
        && let Some(mut info) = world.get_mut::<Info>(c)
    {
        info.0.talents.add_refund_point();
        if let Some(character) = gid(world, c)
            && let Some(mut events) = world.get_resource_mut::<InfoEvents>()
        {
            events.0.push(InfoEvent::RefundPoint { character });
        }
    }
    let Some(tree) = tree_of(world, c).filter(|_| !def.give_talent_infos.is_empty()) else {
        return;
    };
    for g in &def.give_talent_infos {
        if !g.give_random {
            for t in &g.talents {
                give(world, c, t, true);
            }
            continue;
        }
        let fits: Vec<&String> = g
            .talents
            .iter()
            .filter(|t| !has_talent(world, c, t) && !tree.has_talent(t))
            .collect();
        if fits.is_empty() {
            continue;
        }
        let n = fits.len() as i32;
        let rng = &mut world.resource_mut::<crate::sim::Unsynced>().0;
        let i = abyssal_core::random::range_i32(rng, 0, n).clamp(0, n - 1);
        give(world, c, fits[i as usize], true);
    }
}

impl Simulation {
    /// The server has said that the crew can make an item now (`net-campaign.md` §10).
    pub fn told_recipe(&mut self, item: &str) {
        unlock_recipes(self.world_mut(), &[item.to_owned()]);
    }
}

/// The crew learns recipes (`status-effects.md` §11.9).
pub(crate) fn unlock_recipes(world: &mut World, items: &[String]) {
    for item in items {
        let mut round = world.get_resource_or_insert_with(RoundTalents::default);
        if round.recipes.iter().any(|r| r.eq_ignore_ascii_case(item)) {
            continue;
        }
        round.recipes.push(item.clone());
        let request = TalentRequest::Recipe { item: item.clone() };
        crate::sim::campaign::push_event(world, CampaignEvent::Talent(request));
        if let Some(mut events) = world.get_resource_mut::<InfoEvents>() {
            events
                .0
                .push(InfoEvent::RecipeUnlocked { item: item.clone() });
        }
    }
}

/// Notes a death and lets talents answer it: first the victim's, then the
/// crew's and the killer's (`03` §5).
pub(crate) fn character_died(
    world: &mut World,
    victim: Entity,
    killer: Option<Entity>,
    disconnected: bool,
) {
    if !disconnected {
        let casualty = world.get::<Info>(victim).map(|i| Casualty {
            team: i.0.team,
            job: i.0.job.as_ref().map(|j| j.identifier().to_owned()),
        });
        if let (Some(c), Some(mut r)) = (casualty, world.get_resource_mut::<RoundTalents>()) {
            r.casualties.push(c);
        }
        let mut o = AbilityObject {
            character: killer,
            ..AbilityObject::default()
        };
        raise(world, victim, Trigger::OnDieToCharacter, &mut o);
    }
    if let Some(k) = killer {
        let mut o = AbilityObject {
            character: Some(victim),
            killer: Some(k),
            ..AbilityObject::default()
        };
        raise_for_crew(world, k, Trigger::OnCrewKillCharacter, &mut o);
        raise(world, k, Trigger::OnKillCharacter, &mut o);
        crate::sim::ai::objectives::gunnery::killed(world, k, victim);
    }
}

impl Simulation {
    fn talent_owner(&self, id: EntityId) -> Option<Entity> {
        self.world().get_resource::<EntityIndex>()?.get(id)
    }

    /// Gives a character a talent as if it was unlocked now.
    pub fn give_talent(&mut self, character: EntityId, talent: &str) -> bool {
        self.talent_owner(character)
            .is_some_and(|e| give(self.world_mut(), e, talent, true))
    }

    /// The player spends points on `talents`, in this order. On a client the server decides.
    pub fn choose_talents(&mut self, character: EntityId, talents: &[String]) {
        if crate::sim::net::actions::asks(self.world()) {
            // The server wants to hear of all of them, the ones there already too.
            let mut all: Vec<String> = self
                .character_info(character)
                .map(|i| i.talents.unlocked.iter().map(str::to_owned).collect())
                .unwrap_or_default();
            all.extend(talents.iter().cloned());
            let wish = crate::sim::net::NetAction::Talents {
                character,
                talents: all,
            };
            crate::sim::net::actions::note(self.world_mut(), wish);
            return;
        }
        for talent in talents {
            self.give_talent(character, talent);
        }
    }

    /// A talent the server has given; `now`: unlocked in this round.
    pub fn net_give_talent(&mut self, character: EntityId, talent: &str, now: bool) -> bool {
        self.talent_owner(character)
            .is_some_and(|e| give(self.world_mut(), e, talent, now))
    }

    /// A player's choice of talents that came over the network: `talents` are all they want to
    /// have. What they may not have is left out.
    pub fn net_choose_talents(&mut self, character: EntityId, talents: &[String]) {
        let Some(tree) = self
            .talent_owner(character)
            .and_then(|e| tree_of(self.world(), e))
        else {
            return;
        };
        let mut chosen = abyssal_content::talents::record::IdentifierSet::default();
        for talent in talents {
            let viable = self
                .character_info(character)
                .is_some_and(|i| tree.viable(i, talent, &chosen));
            if viable {
                self.give_talent(character, talent);
                chosen.insert(talent);
            } else {
                tracing::debug!("{} may not have the talent {talent}", character.0);
            }
        }
    }

    /// Brings a new body's talents back (at every spawn).
    pub fn load_talents(&mut self, character: EntityId) {
        if let Some(e) = self.talent_owner(character) {
            load(self.world_mut(), e);
        }
    }

    /// Resets a character's talents; false without a refund point.
    pub fn reset_talents(&mut self, character: EntityId) -> bool {
        if crate::sim::net::actions::asks(self.world()) {
            let wish = crate::sim::net::NetAction::ResetTalents { character };
            crate::sim::net::actions::note(self.world_mut(), wish);
            return true;
        }
        self.talent_owner(character)
            .is_some_and(|e| reset(self.world_mut(), e))
    }

    /// The talents that act on a character's body, in the order given.
    pub fn active_talents(&self, character: EntityId) -> Vec<String> {
        self.talent_owner(character)
            .and_then(|e| self.world().get::<TalentBody>(e))
            .map(|b| {
                b.instances
                    .iter()
                    .map(|i| i.prefab.identifier.clone())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// What a talent's elements say, read once and kept.
    pub fn talent_program(&mut self, talent: &str) -> Option<Arc<TalentProgram>> {
        let content = Arc::clone(&self.crew_content().talents);
        let prefab = content.talent(talent)?;
        Some(program(self.world_mut(), prefab))
    }

    /// Runs the groups that go by time once, as a tick does (measurements).
    pub fn run_talent_intervals(&mut self) {
        run::update_intervals(self.world_mut());
    }

    /// Whether a character can make an item that needs a recipe, by its own
    /// talents or the campaign's recipes.
    pub fn has_recipe(&self, character: EntityId, item: &str) -> bool {
        self.talent_owner(character)
            .is_some_and(|e| has_recipe(self.world(), e, item))
    }

    /// Whether the campaign has unlocked an item's recipe for the crew.
    pub fn crew_recipe(&self, item: &str) -> bool {
        self.world()
            .get_resource::<RoundTalents>()
            .is_some_and(|r| r.recipes.iter().any(|x| x.eq_ignore_ascii_case(item)))
    }

    /// Whether a character's talents open the stores for an item with one
    /// of these tags.
    pub fn has_store_access(&self, character: EntityId, tags: &[String]) -> bool {
        let Some(b) = self
            .talent_owner(character)
            .and_then(|e| self.world().get::<TalentBody>(e))
        else {
            return false;
        };
        b.instances
            .iter()
            .flat_map(|i| &i.program.store_tags)
            .any(|t| tags.iter().any(|x| x.eq_ignore_ascii_case(t)))
    }

    /// A stat of a character, permanent values included.
    pub fn stat(&self, character: EntityId, stat: StatType) -> f32 {
        self.talent_owner(character).map_or(0.0, |e| {
            crate::sim::info::stat_value(self.world(), e, stat.key())
        })
    }

    /// A stat of a character without its permanent values.
    pub fn stat_without_saved(&self, character: EntityId, stat: StatType) -> f32 {
        self.talent_owner(character).map_or(0.0, |e| {
            crate::sim::info::skills::stat_without_saved(self.world(), e, stat.key())
        })
    }

    /// What talents know of the round.
    pub fn round_talents_mut(&mut self) -> bevy_ecs::world::Mut<'_, RoundTalents> {
        self.world_mut()
            .get_resource_or_insert_with(RoundTalents::default)
    }

    /// Raises a trigger for a crew member (the campaign layer's places).
    pub fn raise_talents(
        &mut self,
        character: EntityId,
        trigger: Trigger,
        object: &mut AbilityObject,
    ) {
        if let Some(e) = self.talent_owner(character) {
            raise(self.world_mut(), e, trigger, object);
        }
    }

    /// Raises a trigger for the session's crew (`None` = no object).
    pub fn raise_crew_talents(&mut self, trigger: Trigger, object: Option<&mut AbilityObject>) {
        raise_for_session(self.world_mut(), trigger, object);
    }

    /// Raises a trigger once for the crew as a whole.
    pub fn raise_crew_talents_once(&mut self, trigger: Trigger, object: &mut AbilityObject) {
        raise_for_session_once(self.world_mut(), trigger, object);
    }

    /// Changes the object as a character's talents would.
    pub fn preview_talents(
        &self,
        character: EntityId,
        trigger: Trigger,
        object: &mut AbilityObject,
    ) {
        if let Some(e) = self.talent_owner(character) {
            preview(self.world(), e, trigger, object);
        }
    }

    /// Changes the experience of a character's info directly (tests, the
    /// console).
    pub fn edit_character_info(
        &mut self,
        character: EntityId,
        f: impl FnOnce(&mut abyssal_content::jobs::CharacterInfo),
    ) -> bool {
        let Some(e) = self.talent_owner(character) else {
            return false;
        };
        let Some(mut i) = self.world_mut().get_mut::<Info>(e) else {
            return false;
        };
        f(&mut i.0);
        sync_saved_stats(self.world_mut(), e);
        true
    }
}
